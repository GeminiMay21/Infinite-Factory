//! IPC 命令层：前端可见的全部入口。
//!
//! 约定：
//! - 读接口（`engine_status` / `state_snapshot`）必须是 O(1)，同步执行。
//! - 写接口可能等待引擎回执，一律 `async`，避免阻塞主线程。

use serde::Serialize;
use tauri::{AppHandle, State, WebviewWindow};

use if_core::Snapshot;

use crate::SharedEngine;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub running: bool,
    pub paused: bool,
    pub rev: u64,
    pub tick: u64,
    pub uptime_sec: f64,
    pub background: bool,
    pub tick_interval_ms: u64,
    pub engine_thread: String,
}

/// 引擎运行状态（顶部状态条、托盘共用）。
#[tauri::command]
pub fn engine_status(state: State<'_, SharedEngine>) -> EngineStatus {
    let snapshot = state.0.snapshot();
    EngineStatus {
        running: true,
        paused: snapshot.paused,
        rev: snapshot.rev,
        tick: snapshot.tick,
        uptime_sec: snapshot.uptime_sec,
        background: state.0.is_background(),
        tick_interval_ms: snapshot.tick_interval_ms,
        engine_thread: snapshot.engine_thread.clone(),
    }
}

/// 拉取快照。版本未变时返回 `None`，前端可跳过本次重绘。
#[tauri::command]
pub fn state_snapshot(state: State<'_, SharedEngine>, since_rev: Option<u64>) -> Option<Snapshot> {
    let snapshot = state.0.snapshot();
    if matches!(since_rev, Some(rev) if rev == snapshot.rev) {
        return None;
    }
    Some((*snapshot).clone())
}

/// 暂停 / 恢复引擎（会影响游戏时间，但不停止引擎线程）。
#[tauri::command]
pub async fn engine_pause(state: State<'_, SharedEngine>, paused: bool) -> Result<bool, String> {
    Ok(state.0.set_paused(paused).ok)
}

/// 隐藏到托盘（不结束进程）。
#[tauri::command]
pub fn window_hide(window: WebviewWindow) {
    let _ = window.hide();
}

/// 保存并完全退出。P1 接入存档后，这里会先落盘再退出。
#[tauri::command]
pub async fn app_quit(app: AppHandle, state: State<'_, SharedEngine>) -> Result<(), String> {
    crate::log("收到退出请求：停止引擎");
    state.0.shutdown();
    app.exit(0);
    Ok(())
}
