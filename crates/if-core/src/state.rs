//! 游戏状态（纯数据，可整体序列化）。
//!
//! 约束（任务书 §14.2 / 开发计划 §3.2）：
//! - `GameState` 只放数据，不放行为依赖，也不碰文件系统与线程；
//! - 只有一个所有者（引擎线程），其他线程只能读快照；
//! - 存档 = 这个结构 + 版本化信封（见 `save.rs`），字段变更必须升 schema 版本。
//!
//! P1 的状态只有时间、速度、暂停与元数据；P2 起资源/设备/科技等子系统
//! 以字段形式逐个加入，每个字段都必须能从旧存档迁移（serde default）。

use serde::{Deserialize, Serialize};

/// 允许的时间倍率。锁定集合而不是任意浮点，避免玩家改注册表破坏确定性。
pub const SPEEDS: [f64; 4] = [1.0, 2.0, 5.0, 10.0];

/// 默认倍率。
pub const DEFAULT_SPEED: f64 = 1.0;

/// 判断倍率是否合法。
pub fn is_valid_speed(speed: f64) -> bool {
    SPEEDS.iter().any(|allowed| (*allowed - speed).abs() < 1e-9)
}

/// 把所有倍率收敛到最近的合法值（用于读档容错）。
fn normalize_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        return DEFAULT_SPEED;
    }
    SPEEDS
        .iter()
        .copied()
        .min_by(|a, b| {
            (a - speed)
                .abs()
                .partial_cmp(&(b - speed).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(DEFAULT_SPEED)
}

/// 一局游戏的完整状态根。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameState {
    /// 存档创建时间（Unix 毫秒）。
    pub created_at_ms: u64,

    /// 随机种子。所有随机系统由它派生，保证同种子可复现。
    pub seed: u64,

    /// 游戏时间（游戏秒），唯一时间真值。
    pub game_seconds: f64,

    /// 累计游玩时长（现实秒，含离线补算的时长），用于统计与成就。
    pub play_seconds: f64,

    /// 时间倍率 ∈ `SPEEDS`。
    pub speed: f64,

    /// 暂停：游戏时间不推进，但引擎节拍与快照继续。
    pub paused: bool,

    /// 最后一次心跳/落盘时的现实墙钟（Unix 毫秒）。**只用于离线补算**。
    pub last_seen_wall_ms: u64,

    /// 引擎节拍累计（诊断用，跨存档保留）。
    pub tick: u64,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            created_at_ms: 0,
            seed: 0,
            game_seconds: 0.0,
            play_seconds: 0.0,
            speed: DEFAULT_SPEED,
            paused: false,
            last_seen_wall_ms: 0,
            tick: 0,
        }
    }
}

impl GameState {
    /// 新开一局：从第 1 年 1 月 1 日 0 点开始。
    pub fn new(now_wall_ms: u64, seed: u64) -> Self {
        Self {
            created_at_ms: if now_wall_ms == 0 { 1 } else { now_wall_ms },
            seed,
            game_seconds: 0.0,
            play_seconds: 0.0,
            speed: DEFAULT_SPEED,
            paused: false,
            last_seen_wall_ms: now_wall_ms,
            tick: 0,
        }
    }

    /// 推进一个节拍。
    ///
    /// - `dt`：现实秒。非有限值或非正数直接忽略，避免污染状态。
    /// - 暂停时游戏时间不推进，但 `play_seconds` 也不计（暂停不算游玩）。
    pub fn advance(&mut self, dt: f64) {
        if self.paused || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let scaled = dt * self.speed;
        if !scaled.is_finite() || scaled < 0.0 {
            return;
        }
        self.game_seconds += scaled;
        self.play_seconds += dt;
    }

    /// 设置倍率。返回是否被接受（非法值原样拒绝）。
    pub fn set_speed(&mut self, speed: f64) -> bool {
        if is_valid_speed(speed) {
            self.speed = speed;
            true
        } else {
            false
        }
    }

    /// 读取时的容错修正。返回是否发生了修正。
    ///
    /// 存档是外部输入（可能被手改、可能来自旧版本），所以加载后必须清洗：
    /// 时间不能为负/NaN，倍率必须在白名单内，节拍计数不能倒退。
    pub fn sanitize(&mut self) -> bool {
        let mut changed = false;
        if !self.game_seconds.is_finite() || self.game_seconds < 0.0 {
            self.game_seconds = 0.0;
            changed = true;
        }
        if !self.play_seconds.is_finite() || self.play_seconds < 0.0 {
            self.play_seconds = 0.0;
            changed = true;
        }
        if !is_valid_speed(self.speed) {
            self.speed = normalize_speed(self.speed);
            changed = true;
        }
        if self.last_seen_wall_ms > i64::MAX as u64 {
            self.last_seen_wall_ms = 0;
            changed = true;
        }
        changed
    }

    /// 严格校验，用于存档加载的最终闸门。
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.game_seconds.is_finite() || self.game_seconds < 0.0 {
            return Err("gameSeconds 非法");
        }
        if !self.play_seconds.is_finite() || self.play_seconds < 0.0 {
            return Err("playSeconds 非法");
        }
        if !is_valid_speed(self.speed) {
            return Err("speed 不在白名单内");
        }
        if self.created_at_ms > i64::MAX as u64 || self.last_seen_wall_ms > i64::MAX as u64 {
            return Err("时间戳超出范围");
        }
        Ok(())
    }

    /// 按日历算出的当前年份（1 基）。
    pub fn year(&self, calendar: &crate::calendar::Calendar) -> u32 {
        calendar.year_at(self.game_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_accumulates_by_speed() {
        let mut state = GameState::new(1_000, 7);
        state.set_speed(5.0);
        state.advance(2.0);
        assert!((state.game_seconds - 10.0).abs() < 1e-9);
        assert!((state.play_seconds - 2.0).abs() < 1e-9);
    }

    #[test]
    fn pause_freezes_game_time() {
        let mut state = GameState::new(1_000, 7);
        state.paused = true;
        state.advance(1.0);
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.play_seconds, 0.0);
    }

    #[test]
    fn advance_ignores_invalid_input() {
        let mut state = GameState::new(1_000, 7);
        state.advance(-1.0);
        state.advance(f64::NAN);
        state.advance(0.0);
        assert_eq!(state.game_seconds, 0.0);
    }

    #[test]
    fn only_whitelisted_speeds_are_accepted() {
        let mut state = GameState::default();
        assert!(state.set_speed(2.0));
        assert!((state.speed - 2.0).abs() < 1e-9);
        assert!(!state.set_speed(3.0));
        assert!(!state.set_speed(f64::NAN));
        assert!((state.speed - 2.0).abs() < 1e-9);
    }

    #[test]
    fn sanitize_repairs_hostile_values() {
        let mut state = GameState {
            game_seconds: -5.0,
            play_seconds: f64::NAN,
            speed: 3.7,
            ..GameState::default()
        };
        assert!(state.sanitize());
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.play_seconds, 0.0);
        assert!(is_valid_speed(state.speed));
        assert!(state.validate().is_ok());
    }

    #[test]
    fn new_state_starts_at_epoch() {
        let state = GameState::new(1234, 42);
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.created_at_ms, 1234);
        assert_eq!(state.seed, 42);
        assert_eq!(state.speed, DEFAULT_SPEED);
        assert!(!state.paused);
    }
}
