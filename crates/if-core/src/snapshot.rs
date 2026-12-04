//! 不可变快照：引擎线程与 UI 之间唯一的数据契约。
//!
//! 引擎线程独占 `GameState`，每拍构建一份 `Snapshot` 存入 `ArcSwap`；
//! 读侧（IPC / 托盘）只读快照，不加锁、不阻塞引擎。

use serde::Serialize;

use crate::state::GameState;

/// 当前时代的占位名称。P5 由 `eras.json` 驱动。
pub const ERA_PLACEHOLDER: &str = "工业纪元";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 快照版本号，单调递增。前端据此判断"是否需要重绘"。
    pub rev: u64,
    /// 生成快照时的现实时间（Unix 毫秒）。前端负责本地化格式。
    pub real_time_ms: u64,
    /// 引擎节拍计数。
    pub tick: u64,
    /// 游戏时间（游戏秒）。
    pub game_seconds: f64,
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// 当前纪元名称。
    pub era: String,
    pub paused: bool,
    /// 引擎已运行秒数。
    pub uptime_sec: f64,
    /// 当前节拍间隔（毫秒）：前台 250，后台 1000。
    pub tick_interval_ms: u64,
    /// 引擎线程名，用于在 UI 上证明"引擎独立于 UI 运行"。
    pub engine_thread: String,
}

impl Snapshot {
    /// 引擎启动时发布的初始快照（rev = 0）。
    pub fn initial() -> Self {
        Self {
            rev: 0,
            real_time_ms: 0,
            tick: 0,
            game_seconds: 0.0,
            year: 1,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            era: ERA_PLACEHOLDER.to_string(),
            paused: false,
            uptime_sec: 0.0,
            tick_interval_ms: 0,
            engine_thread: String::from("if-engine"),
        }
    }

    pub fn build(
        rev: u64,
        state: &GameState,
        uptime_sec: f64,
        tick_interval_ms: u64,
        real_time_ms: u64,
        engine_thread: &str,
    ) -> Self {
        let date = state.date();
        Self {
            rev,
            real_time_ms,
            tick: state.tick,
            game_seconds: state.game_seconds,
            year: date.year,
            month: date.month,
            day: date.day,
            hour: date.hour,
            minute: date.minute,
            era: ERA_PLACEHOLDER.to_string(),
            paused: state.paused,
            uptime_sec,
            tick_interval_ms,
            engine_thread: engine_thread.to_string(),
        }
    }
}
