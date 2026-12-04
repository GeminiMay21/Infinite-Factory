//! 离线补算：用现实墙钟差把「关掉游戏的这段时间」折算成游戏时间。
//!
//! 设计原则（开发计划 §3.6）：
//! - 离线不是另一套算法。P1 只推进时间；P2 起会调用与在线完全相同的
//!   `advance()`，用事件边界分段压缩长离线。
//! - **不信任墙钟**：用户可能改系统时间、可能从休眠恢复。所以有上限、
//!   有"时间倒退"检测、有"可疑跳跃"标记，结果以 `OfflineReport` 交给 UI 说明。
//! - 补算必须在引擎启动**之前**完成，这样第一帧快照就是补算后的状态。

use serde::Serialize;

use crate::{
    archive,
    calendar::Calendar,
    defs::GameDefs,
    production::{self, StepReport},
    state::GameState,
};

/// 默认离线补算上限：30 天。
///
/// 挂机游戏的离线收益通常有上限；这里锁 30 天，既不会让"回来一刻数值爆炸"，
/// 也足以覆盖长假。P8 用 `if-sim` 校准。
pub const DEFAULT_OFFLINE_CAP_SECONDS: f64 = 30.0 * 24.0 * 3600.0;

/// 超过 7 天的离线视为"可疑"，UI 会额外提示（可能是改表或休眠异常）。
pub const SUSPICIOUS_GAP_SECONDS: f64 = 7.0 * 24.0 * 3600.0;

/// 小于 1 秒的"时间倒退"视为毫秒取整误差，不报警。
const CLOCK_SKEW_TOLERANCE_MS: u64 = 1_000;

/// 一次离线补算的结果，随快照下发给 UI。
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineReport {
    /// 现实离开时长（秒）。
    pub away_seconds: f64,
    /// 实际折算出的游戏秒（已乘倍率、已截断上限）。
    pub simulated_seconds: f64,
    /// 是否因为超过上限而被截断。
    pub capped: bool,
    /// 检测到墙钟倒退。
    pub clock_skew: bool,
    /// 离线时长过于可疑（> 7 天）。
    pub suspicious: bool,
    /// 补算前的游戏秒。
    pub from_game_seconds: f64,
    /// 补算后的游戏秒。
    pub to_game_seconds: f64,
    /// 使用的倍率。
    pub speed: f64,
}

impl OfflineReport {
    fn empty(game_seconds: f64, speed: f64) -> Self {
        Self {
            away_seconds: 0.0,
            simulated_seconds: 0.0,
            capped: false,
            clock_skew: false,
            suspicious: false,
            from_game_seconds: game_seconds,
            to_game_seconds: game_seconds,
            speed,
        }
    }

    /// 是否发生了任何补算（UI 据此决定要不要弹报告）。
    pub fn is_empty(&self) -> bool {
        self.away_seconds <= 0.0 && self.simulated_seconds <= 0.0
    }
}

/// 按墙钟差补算离线时间，并返回报告。
///
/// - `now_wall_ms`：当前现实时间（Unix 毫秒）。
/// - `cap_seconds`：补算上限（现实秒）。非有限值会退回默认上限。
///
/// 副作用仅限 `state`：`game_seconds`、`play_seconds`、`last_seen_wall_ms`。
pub fn catch_up(state: &mut GameState, now_wall_ms: u64, cap_seconds: f64) -> OfflineReport {
    let mut report = OfflineReport::empty(state.game_seconds, state.speed);
    let last_seen = state.last_seen_wall_ms;

    // 首次运行（没有锚点）：只记录锚点，不补算。
    if last_seen == 0 || now_wall_ms == 0 {
        state.last_seen_wall_ms = now_wall_ms;
        return report;
    }

    // 墙钟倒退：不补算，但把锚点拉回现在，避免下一次补算出天文数字。
    if now_wall_ms < last_seen {
        report.clock_skew = now_wall_ms + CLOCK_SKEW_TOLERANCE_MS < last_seen;
        state.last_seen_wall_ms = now_wall_ms;
        report.to_game_seconds = state.game_seconds;
        return report;
    }

    let away_seconds = (now_wall_ms - last_seen) as f64 / 1000.0;
    if !away_seconds.is_finite() || away_seconds <= 0.0 {
        state.last_seen_wall_ms = now_wall_ms;
        return report;
    }

    let cap = if cap_seconds.is_finite() && cap_seconds >= 0.0 {
        cap_seconds
    } else {
        DEFAULT_OFFLINE_CAP_SECONDS
    };

    let counted_real_seconds = away_seconds.min(cap);
    report.away_seconds = away_seconds;
    report.capped = away_seconds > cap;
    report.suspicious = away_seconds > SUSPICIOUS_GAP_SECONDS;

    // 暂停期间不推进时间：玩家主动停机，回来不应有"离线收益"。
    let simulated = if state.paused {
        0.0
    } else {
        counted_real_seconds * state.speed
    };

    if simulated.is_finite() && simulated > 0.0 {
        state.game_seconds += simulated;
    }
    if counted_real_seconds.is_finite() && counted_real_seconds > 0.0 {
        state.play_seconds += counted_real_seconds;
    }
    state.last_seen_wall_ms = now_wall_ms;

    report.simulated_seconds = simulated;
    report.to_game_seconds = state.game_seconds;
    report
}

/// 一次离线补算的完整结果：时间 + 生产。
#[derive(Debug, Clone)]
pub struct OfflineOutcome {
    pub report: OfflineReport,
    /// 补算期间的产出/消耗账本。
    pub production: StepReport,
}

impl OfflineOutcome {
    /// 生产账本里是否有任何产出。
    pub fn has_production(&self) -> bool {
        self.production
            .produced
            .values()
            .any(|amount| *amount > crate::num::Dec::ZERO)
    }
}

/// 离线补算 + 生产结算。
///
/// 时间先由 [`catch_up`] 折算，再把这批游戏秒一次性喂给与在线相同的
/// `production::advance()`。因为生产速率只依赖状态、不依赖绝对时间，
/// 「先补时间再算生产」与「边补时间边算生产」等价——测试用同一函数对比验证。
pub fn catch_up_factory(
    state: &mut GameState,
    defs: &GameDefs,
    calendar: &Calendar,
    now_wall_ms: u64,
    cap_seconds: f64,
) -> OfflineOutcome {
    let report = catch_up(state, now_wall_ms, cap_seconds);
    let mut production = StepReport::default();

    if report.simulated_seconds > 0.0 {
        // 按年份边界切块推进：每跨一年就生成一份年报（离线也要逐年出报告）。
        let end_time = state.game_seconds;
        let mut cursor = end_time - report.simulated_seconds;
        let mut remaining = report.simulated_seconds;
        let mut guard = 0u32;

        while remaining > 1e-9 && guard < 100_000 {
            let boundary = calendar.next_year_boundary(cursor).max(cursor);
            let chunk = (boundary - cursor).min(remaining);
            let chunk = if chunk <= 1e-9 { remaining } else { chunk };

            let step = production::advance(state, defs, chunk);
            archive::accumulate(state, &step);
            production.merge(step);

            cursor += chunk;
            remaining -= chunk;
            state.game_seconds = cursor;
            let _ = archive::close_year_if_needed(state, calendar);
            guard += 1;
        }

        state.game_seconds = end_time;
    }

    OfflineOutcome { report, production }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const HOUR_MS: u64 = 3_600_000;

    fn state_at(last_seen: u64) -> GameState {
        let mut state = GameState::new(1_000_000, 1);
        state.last_seen_wall_ms = last_seen;
        state
    }

    #[test]
    fn first_run_only_records_anchor() {
        let mut state = GameState::new(0, 1);
        let report = catch_up(&mut state, 5_000, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!(report.is_empty());
        assert_eq!(state.last_seen_wall_ms, 5_000);
        assert_eq!(state.game_seconds, 0.0);
    }

    #[test]
    fn one_hour_offline_adds_one_hour_of_game_time() {
        let mut state = state_at(10 * HOUR_MS);
        let report = catch_up(&mut state, 11 * HOUR_MS, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!((report.away_seconds - 3600.0).abs() < 1e-6);
        assert!((report.simulated_seconds - 3600.0).abs() < 1e-6);
        assert!(!report.capped);
        assert!((state.game_seconds - 3600.0).abs() < 1e-6);
        assert!((state.play_seconds - 3600.0).abs() < 1e-6);
        assert_eq!(state.last_seen_wall_ms, 11 * HOUR_MS);
    }

    #[test]
    fn speed_multiplies_offline_gain() {
        let mut state = state_at(0);
        state.last_seen_wall_ms = 1_000;
        state.set_speed(10.0);
        let report = catch_up(&mut state, 1_000 + HOUR_MS, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!((report.simulated_seconds - 36_000.0).abs() < 1e-6);
        assert!((state.game_seconds - 36_000.0).abs() < 1e-6);
    }

    #[test]
    fn caps_long_absences() {
        let mut state = state_at(1_000);
        let ten_years_ms = 10 * 365 * 24 * HOUR_MS;
        let report = catch_up(&mut state, 1_000 + ten_years_ms, 3600.0);
        assert!(report.capped);
        assert!((report.simulated_seconds - 3600.0).abs() < 1e-6);
        assert!(report.suspicious);
    }

    #[test]
    fn paused_state_does_not_progress() {
        let mut state = state_at(1_000);
        state.paused = true;
        let report = catch_up(&mut state, 1_000 + HOUR_MS, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!(report.away_seconds > 3000.0);
        assert_eq!(report.simulated_seconds, 0.0);
        assert_eq!(state.game_seconds, 0.0);
        // 现实时长仍算作"陪伴时间"。
        assert!((state.play_seconds - 3600.0).abs() < 1e-6);
    }

    #[test]
    fn detects_clock_skew() {
        let mut state = state_at(10 * HOUR_MS);
        let report = catch_up(&mut state, 9 * HOUR_MS, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!(report.clock_skew);
        assert_eq!(report.simulated_seconds, 0.0);
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.last_seen_wall_ms, 9 * HOUR_MS);
    }

    #[test]
    fn tiny_backwards_jitter_is_not_alarming() {
        let mut state = state_at(10 * HOUR_MS);
        let report = catch_up(
            &mut state,
            10 * HOUR_MS - 200,
            DEFAULT_OFFLINE_CAP_SECONDS,
        );
        assert!(!report.clock_skew);
        assert!(report.is_empty());
    }

    #[test]
    fn huge_negative_jump_recovers_anchor() {
        let mut state = state_at(u64::MAX / 2);
        let report = catch_up(&mut state, 1_000, DEFAULT_OFFLINE_CAP_SECONDS);
        assert!(report.clock_skew);
        assert_eq!(state.last_seen_wall_ms, 1_000);
    }

    #[test]
    fn nan_cap_falls_back_to_default() {
        let mut state = state_at(1_000);
        let report = catch_up(&mut state, 1_000 + HOUR_MS, f64::NAN);
        assert!((report.simulated_seconds - 3600.0).abs() < 1e-6);
    }

    #[test]
    fn offline_generates_annual_reports() {
        let config = Config::embedded().expect("config");
        let calendar = Calendar::from_config(config.eras());
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.last_seen_wall_ms = 1_000;

        let cap = 4_000.0;
        let outcome = catch_up_factory(
            &mut state,
            config.defs(),
            &calendar,
            1_000 + (cap * 1_000.0) as u64,
            cap,
        );
        assert!((outcome.report.simulated_seconds - cap).abs() < 1.0);
        assert!(
            state.archive.reports.len() >= 3,
            "离线数年应生成多份年报：{}",
            state.archive.reports.len()
        );
        let years: Vec<u32> = state
            .archive
            .reports
            .iter()
            .map(|report| report.year)
            .collect();
        assert!(
            years.windows(2).all(|pair| pair[0] < pair[1]),
            "报告年份必须递增：{years:?}"
        );
    }

    #[test]
    fn offline_production_matches_online() {
        use crate::config::Config;

        let config = Config::embedded().expect("config");
        let defs = config.defs();
        let calendar = Calendar::from_config(config.eras());

        let mut online = GameState::starter(defs, 1_000, 1);
        for _ in 0..3600 {
            online.game_seconds += 1.0;
            production::advance(&mut online, defs, 1.0);
        }

        let mut offline = GameState::starter(defs, 1_000, 1);
        offline.last_seen_wall_ms = 1_000;
        let outcome = catch_up_factory(
            &mut offline,
            defs,
            &calendar,
            1_000 + HOUR_MS,
            DEFAULT_OFFLINE_CAP_SECONDS,
        );

        assert!((outcome.report.simulated_seconds - 3600.0).abs() < 1e-6);
        assert!(outcome.has_production());
        for res in ["iron_ore", "coal", "iron_ingot", "steel"] {
            let a = online.amount(res);
            let b = offline.amount(res);
            assert!(
                a.approx_eq(b, 1e-6),
                "{res} 离线与在线不一致：{} vs {}",
                a.to_wire(),
                b.to_wire()
            );
        }
    }

    #[test]
    fn paused_offline_skips_production_too() {
        use crate::config::Config;

        let config = Config::embedded().expect("config");
        let calendar = Calendar::from_config(config.eras());
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.paused = true;
        state.last_seen_wall_ms = 1_000;

        let outcome = catch_up_factory(
            &mut state,
            config.defs(),
            &calendar,
            1_000 + HOUR_MS,
            DEFAULT_OFFLINE_CAP_SECONDS,
        );
        assert_eq!(outcome.report.simulated_seconds, 0.0);
        assert!(!outcome.has_production());
        assert_eq!(state.amount("iron_ingot"), crate::num::Dec::ZERO);
    }
}
