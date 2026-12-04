//! 命令契约：UI → 引擎的唯一入口。
//!
//! P0 只有暂停与退出；后续每个玩家操作都会是一个 `EngineCommand` 变体，
//! 由引擎在 tick 边界按队列顺序执行，保证 `GameState` 全程单线程独占。

use crossbeam_channel::Sender;
use serde::Serialize;

/// 命令回执。`rev` 是执行命令时的快照版本，前端据此对齐刷新。
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ack {
    pub ok: bool,
    pub rev: u64,
}

impl Ack {
    pub fn ok(rev: u64) -> Self {
        Self { ok: true, rev }
    }

    pub fn rejected(rev: u64) -> Self {
        Self { ok: false, rev }
    }
}

#[derive(Debug)]
pub enum EngineCommand {
    /// 暂停 / 恢复。`reply` 为可选回执通道。
    SetPaused {
        paused: bool,
        reply: Option<Sender<Ack>>,
    },
    /// 退出引擎主循环（由托盘或应用退出触发）。
    Quit,
}
