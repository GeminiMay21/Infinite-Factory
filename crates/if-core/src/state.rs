//! 游戏状态（纯数据）。
//!
//! 设计约束：`GameState` 只放数据，不放行为依赖，可整体序列化。
//! P0 只有时间与节拍；P1 起逐步加入资源、设备、科技等子系统状态。

use serde::{Deserialize, Serialize};

use crate::calendar::{self, CalendarDate};

/// 一局游戏的完整状态根。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    /// 游戏时间（游戏秒），唯一时间真值。
    pub game_seconds: f64,
    /// 引擎节拍计数，用于验证"引擎真的在跑"。
    pub tick: u64,
    /// 暂停标志：暂停时游戏时间不推进，但引擎节拍继续。
    pub paused: bool,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            game_seconds: 0.0,
            tick: 0,
            paused: false,
        }
    }
}

impl GameState {
    /// 推进游戏时间。
    ///
    /// - `dt`：现实秒。非有限值或负数直接忽略，避免污染状态。
    /// - `speed`：时间倍率（P0 固定 1.0，P5 起由玩家/开发者切换）。
    pub fn advance(&mut self, dt: f64, speed: f64) {
        if !dt.is_finite() || dt <= 0.0 || !speed.is_finite() || speed <= 0.0 {
            return;
        }
        let scaled = dt * speed;
        if scaled.is_finite() {
            self.game_seconds += scaled;
        }
    }

    pub fn date(&self) -> CalendarDate {
        calendar::from_game_seconds(self.game_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_accumulates() {
        let mut s = GameState::default();
        s.advance(1.0, 1.0);
        s.advance(0.5, 2.0);
        assert!((s.game_seconds - 2.0).abs() < 1e-9);
    }

    #[test]
    fn advance_ignores_invalid_input() {
        let mut s = GameState::default();
        s.advance(-1.0, 1.0);
        s.advance(f64::NAN, 1.0);
        s.advance(1.0, 0.0);
        assert_eq!(s.game_seconds, 0.0);
    }
}
