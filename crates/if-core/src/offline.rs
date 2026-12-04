//! 离线补算：用现实墙钟差把「关掉游戏的这段时间」折算成游戏时间。
//!
//! 设计原则（开发计划 §3.6）：
//! - 离线不是另一套算法。P1 只推进时间；P2 起会调用与在线完全相同的
//!   `advance()`，用事件边界分段压缩长离线。
//! - **不信任墙钟**：用户可能改系统时间、可能从休眠恢复。所以有上限、
//!   有"时间倒退"检测、有"可疑跳跃"标记，结果以 `OfflineReport` 交给 UI 说明。
//! - 补算必须在引擎启动**之前**完成，这样第一帧快照就是补算后的状态。

use serde::Serialize;

use crate::state::GameState;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
