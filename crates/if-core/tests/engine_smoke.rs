//! 引擎线程的集成测试。
//!
//! 覆盖 P1 验收项：
//! - 引擎独立于 UI 持续运行（关窗口后仍在推进）；
//! - 暂停只冻结游戏时间，不冻结线程；
//! - 倍率切换、非法倍率拒绝；
//! - 自动存档按间隔发生，退出时一定有一次最终存档。

use std::{
    sync::{Arc, Mutex},
    thread::sleep,
    time::Duration,
};

use if_core::{
    num::Dec,
    save::{SaveOutcome, SaveSink, SaveStatus},
    Config, Engine, EngineConfig, EngineSession, GameState, SaveReason,
};

fn session(state: GameState) -> EngineSession {
    let config = Arc::new(Config::embedded().expect("仓库内配置必须通过校验"));
    EngineSession::new(config, state)
}

fn fresh_state() -> GameState {
    GameState::new(1_000, 42)
}

#[test]
fn engine_advances_time_and_rev() {
    let handle = Engine::start(EngineConfig::fast(), session(fresh_state()));
    sleep(Duration::from_millis(250));
    let first = handle.snapshot();
    sleep(Duration::from_millis(250));
    let second = handle.snapshot();
    handle.shutdown();

    assert!(first.tick > 0, "节拍应持续推进，实际 {}", first.tick);
    assert!(second.rev > first.rev, "快照版本应单调递增");
    assert!(
        second.game_seconds > first.game_seconds,
        "游戏时间应推进：{} -> {}",
        first.game_seconds,
        second.game_seconds
    );
    assert_eq!(second.engine_thread, "if-engine");
    assert_eq!(second.year, 1);
}

#[test]
fn pause_freezes_game_time_but_not_the_thread() {
    let handle = Engine::start(EngineConfig::fast(), session(fresh_state()));
    sleep(Duration::from_millis(150));

    let ack = handle.set_paused(true);
    assert!(ack.ok, "暂停命令应被接受");
    assert!(handle.snapshot().paused);

    let frozen = handle.snapshot();
    sleep(Duration::from_millis(300));
    let later = handle.snapshot();
    handle.shutdown();

    assert!(
        (later.game_seconds - frozen.game_seconds).abs() < 1e-6,
        "暂停后游戏时间必须冻结：{} -> {}",
        frozen.game_seconds,
        later.game_seconds
    );
    assert!(later.tick > frozen.tick, "暂停只冻结时间，不冻结线程");
}

#[test]
fn background_mode_uses_slower_tick() {
    let handle = Engine::start(EngineConfig::fast(), session(fresh_state()));
    handle.set_background(true);
    sleep(Duration::from_millis(500));
    let snapshot = handle.snapshot();
    handle.shutdown();

    assert!(
        snapshot.tick_interval_ms >= 200,
        "后台节拍应放缓，实际 {}ms",
        snapshot.tick_interval_ms
    );
}

#[test]
fn speed_command_changes_rate_and_rejects_invalid() {
    let handle = Engine::start(EngineConfig::fast(), session(fresh_state()));
    sleep(Duration::from_millis(150));

    let accepted = handle.set_speed(10.0);
    assert!(accepted.ok);

    sleep(Duration::from_millis(150));
    let after = handle.snapshot();
    assert_eq!(after.speed, 10.0);

    let rejected = handle.set_speed(3.0);
    assert!(!rejected.ok, "白名单外的倍率应被拒绝");
    assert_eq!(rejected.code, Some("E_INVALID"));
    assert_eq!(handle.snapshot().speed, 10.0, "拒绝后倍率不应变化");

    handle.shutdown();
}

#[test]
fn shutdown_is_idempotent() {
    let handle = Engine::start(EngineConfig::fast(), session(fresh_state()));
    sleep(Duration::from_millis(200));
    handle.shutdown();
    handle.shutdown();
    let snapshot = handle.snapshot();
    assert!(snapshot.rev >= 1, "至少应发布过初始快照");
    assert!(snapshot.tick > 0, "关闭前引擎应已推进过节拍");
    assert!(!handle.is_running(), "关闭后线程不应仍在运行");
}

/// 记录型存储后端：不碰文件系统，只记录"谁在什么时候要求存档"。
#[derive(Debug, Default)]
struct RecordingSink {
    calls: Mutex<Vec<SaveReason>>,
    waits: Mutex<Vec<bool>>,
    status: Mutex<SaveStatus>,
}

impl RecordingSink {
    fn new() -> Self {
        Self {
            status: Mutex::new(SaveStatus {
                enabled: true,
                ..SaveStatus::default()
            }),
            ..Self::default()
        }
    }

    fn reasons(&self) -> Vec<SaveReason> {
        self.calls.lock().expect("poisoned").clone()
    }
}

impl SaveSink for RecordingSink {
    fn enqueue(&self, _state: GameState, reason: SaveReason, wait: bool) -> SaveOutcome {
        self.calls.lock().expect("poisoned").push(reason);
        self.waits.lock().expect("poisoned").push(wait);
        let mut status = self.status.lock().expect("poisoned");
        status.writes += 1;
        status.last_ok_ms = 1;
        status.last_duration_ms = 1;
        status.last_bytes = 64;
        SaveOutcome {
            ok: true,
            reason,
            saved_at_ms: 1,
            bytes: 64,
            duration_ms: 1,
            error: None,
        }
    }

    fn status(&self) -> SaveStatus {
        self.status.lock().expect("poisoned").clone()
    }
}

#[test]
fn autosave_fires_on_interval_and_on_shutdown() {
    let sink = Arc::new(RecordingSink::new());
    let session = session(fresh_state()).with_save(sink.clone());
    let handle = Engine::start(EngineConfig::fast(), session);

    sleep(Duration::from_millis(220));
    assert!(!sink.reasons().is_empty(), "自动存档应按 50ms 间隔触发");
    assert!(handle.snapshot().save.writes > 0, "快照应反映存档状态");

    handle.shutdown();
    let reasons = sink.reasons();
    assert_eq!(
        reasons.last(),
        Some(&SaveReason::Shutdown),
        "退出时必须有一次最终存档，实际 {reasons:?}"
    );
    // 退档是等待落盘的（wait = true），自动存档不等待。
    let waits = sink.waits.lock().expect("poisoned").clone();
    assert_eq!(waits.last(), Some(&true));
    assert!(
        waits.iter().filter(|wait| **wait).count() >= 1,
        "至少有一次同步等待的写档"
    );
}

#[test]
fn production_runs_inside_engine() {
    let config = Arc::new(Config::embedded().expect("config"));
    let state = GameState::starter(config.defs(), 1_000, 1);
    let handle = Engine::start(
        EngineConfig::fast(),
        EngineSession::new(Arc::clone(&config), state),
    );

    sleep(Duration::from_millis(700));
    let snapshot = handle.snapshot();
    handle.shutdown();

    let ingot = snapshot
        .resources
        .iter()
        .find(|resource| resource.id == "iron_ingot")
        .expect("iron ingot row");
    assert_ne!(ingot.amount, "0", "引擎应真的在冶炼铁锭");
    assert_eq!(snapshot.buildings.len(), 8);
}

#[test]
fn building_commands_apply_and_reject_with_codes() {
    let config = Arc::new(Config::embedded().expect("config"));
    let state = GameState::starter(config.defs(), 1_000, 1);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    // 升级铁矿场：资金足够、无材料要求。
    let upgrade = handle.upgrade_building("iron_mine");
    assert!(upgrade.ok, "{upgrade:?}");
    let snapshot = handle.snapshot();
    let mine = snapshot
        .buildings
        .iter()
        .find(|building| building.def_id == "iron_mine")
        .expect("iron mine");
    assert_eq!(mine.level, 2);

    // 炼钢厂要 40 铁锭，刚开局没有 → 材料不足。
    let build = handle.build_building("steel_mill", 1);
    assert!(!build.ok);
    assert_eq!(build.code, Some("E_MATERIAL"));

    // 未知建筑 → 参数错误。
    let unknown = handle.build_building("nope", 1);
    assert_eq!(unknown.code, Some("E_INVALID"));

    handle.shutdown();
}

#[test]
fn market_sell_command_turns_stock_into_money() {
    let config = Arc::new(Config::embedded().expect("config"));
    let mut state = GameState::starter(config.defs(), 1_000, 1);
    state.set_amount("steel", Dec::from_u64(10));
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let ack = handle.sell_resource("steel", None);
    assert!(ack.ok, "{ack:?}");

    sleep(Duration::from_millis(80));
    let snapshot = handle.snapshot();
    // 初始 2000 + 10 吨钢材 × 24 = 2240。
    assert_eq!(snapshot.money, "2240");
    let steel = snapshot
        .resources
        .iter()
        .find(|resource| resource.id == "steel")
        .expect("steel row");
    assert_eq!(steel.amount, "0");

    handle.shutdown();
}

#[test]
fn research_and_automation_commands_work() {
    let config = Arc::new(Config::embedded().expect("config"));
    let state = GameState::starter(config.defs(), 1_000, 1);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let ack = handle.research_enqueue("std_jigs");
    assert!(ack.ok, "{ack:?}");
    let duplicate = handle.research_enqueue("std_jigs");
    assert!(!duplicate.ok);
    assert_eq!(duplicate.code, Some("E_INVALID"));
    assert!(handle.research_cancel("std_jigs").ok);

    let rule = if_core::AutomationRule {
        id: "sell_steel".to_string(),
        resource: "steel".to_string(),
        threshold: Dec::from_u64(10),
        cooldown_sec: 1.0,
        enabled: true,
    };
    assert!(handle.upsert_automation(rule).ok);
    assert!(handle.set_automation_enabled(false).ok);
    assert!(handle.delete_automation("sell_steel").ok);

    handle.shutdown();
}

#[test]
fn prestige_and_permanent_commands_work() {
    let config = Arc::new(Config::embedded().expect("config"));
    let mut state = GameState::starter(config.defs(), 1_000, 1);
    state.civilization.lifetime_revenue = Dec::from_u64(200_000);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let preview = handle.prestige_preview("reorg").expect("preview");
    assert!(preview.reward > Dec::ZERO, "{preview:?}");

    let ack = handle.prestige_execute("reorg", vec![]);
    assert!(ack.ok, "{ack:?}");

    let bought = handle.buy_permanent("tooling");
    assert!(bought.ok, "{bought:?}");

    handle.shutdown();
}

#[test]
fn build_into_locked_region_is_rejected() {
    let config = Arc::new(Config::embedded().expect("config"));
    let mut state = GameState::starter(config.defs(), 1_000, 1);
    state.money = Dec::from_u64(100_000);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let locked = handle.build_building_in("iron_mine", 1, Some("city"));
    assert!(!locked.ok);
    assert_eq!(locked.code, Some("E_LOCKED"));

    let ack = handle.unlock_region("complex");
    assert!(ack.ok, "{ack:?}");
    let built = handle.build_building_in("iron_mine", 1, Some("complex"));
    assert!(built.ok, "{built:?}");

    sleep(Duration::from_millis(80));
    let snapshot = handle.snapshot();
    let mine = snapshot
        .buildings
        .iter()
        .find(|building| building.def_id == "iron_mine")
        .expect("mine");
    assert!(
        mine.regions
            .iter()
            .any(|region| region.region_id == "complex" && region.count >= 1),
        "{:?}",
        mine.regions
    );

    handle.shutdown();
}

#[test]
fn region_unlock_command_works() {
    let config = Arc::new(Config::embedded().expect("config"));
    let mut state = GameState::starter(config.defs(), 1_000, 1);
    state.money = Dec::from_u64(1_000_000);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let ack = handle.unlock_region("complex");
    assert!(ack.ok, "{ack:?}");
    sleep(Duration::from_millis(80));
    let snapshot = handle.snapshot();
    let unlocked: Vec<&str> = snapshot
        .regions
        .regions
        .iter()
        .filter(|region| region.unlocked)
        .map(|region| region.id.as_str())
        .collect();
    assert!(unlocked.contains(&"complex"), "{unlocked:?}");

    let locked = handle.unlock_region("planet");
    assert!(!locked.ok);

    handle.shutdown();
}

#[test]
fn save_export_and_import_roundtrip() {
    let config = Arc::new(Config::embedded().expect("config"));
    let mut state = GameState::starter(config.defs(), 1_000, 1);
    state.money = Dec::from_u64(4_321);
    let handle = Engine::start(EngineConfig::fast(), EngineSession::new(config, state));

    let hex = handle.export_save().expect("export");
    assert!(hex.len() > 100, "导出内容过短");

    let ack = handle.import_save(&hex);
    assert!(ack.ok, "{ack:?}");

    sleep(Duration::from_millis(80));
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.money.replace(',', ""), "4321");

    handle.shutdown();
}

#[test]
fn manual_save_is_accepted_and_visible_in_snapshot() {
    let sink = Arc::new(RecordingSink::new());
    let session = session(fresh_state()).with_save(sink.clone());
    let handle = Engine::start(EngineConfig::fast(), session);

    let ack = handle.save_now(SaveReason::Manual, false);
    assert!(ack.ok);
    assert!(ack.rev >= 1);
    assert!(sink.reasons().contains(&SaveReason::Manual));

    handle.shutdown();
}
