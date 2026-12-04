//! 引擎线程的集成测试：证明"引擎独立于 UI 持续运行"这一 P0 验收项。

use std::{thread::sleep, time::Duration};

use if_core::{Engine, EngineConfig};

#[test]
fn engine_advances_time_and_rev() {
    let handle = Engine::start(EngineConfig::fast());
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
}

#[test]
fn pause_freezes_game_time_but_not_the_thread() {
    let handle = Engine::start(EngineConfig::fast());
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
    let handle = Engine::start(EngineConfig::fast());
    handle.set_background(true);
    sleep(Duration::from_millis(500));
    let snapshot = handle.snapshot();
    handle.shutdown();

    assert!(handle_is_background(&snapshot), "后台节拍应放缓");
}

fn handle_is_background(snapshot: &if_core::Snapshot) -> bool {
    snapshot.tick_interval_ms >= 200
}

#[test]
fn shutdown_is_idempotent() {
    let handle = Engine::start(EngineConfig::fast());
    sleep(Duration::from_millis(200));
    handle.shutdown();
    handle.shutdown();
    let snapshot = handle.snapshot();
    assert!(snapshot.rev >= 1, "至少应发布过初始快照");
    assert!(snapshot.tick > 0, "关闭前引擎应已推进过节拍");
}
