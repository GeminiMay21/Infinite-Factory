//! Tauri 外壳：窗口、托盘、IPC。
//!
//! 职责边界（任务书 §2.2 / §14.1）：
//! - 这里只做「系统集成」，不放任何游戏规则。
//! - 游戏逻辑全部在 `if-core` 的引擎线程里，关掉窗口也不影响它。
//! - 前端只通过自定义命令读写，不直接触碰引擎内部。

mod commands;
mod tray;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use if_core::{Engine, EngineConfig, EngineHandle};
use tauri::{Manager, WindowEvent};

/// 全局共享的引擎句柄。由 `setup` 注入，命令层与托盘层共同读取。
pub struct SharedEngine(pub EngineHandle);

pub fn run() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let engine = Engine::start(EngineConfig::default());
            app.manage(SharedEngine(engine));
            tray::create(app.handle())?;
            spawn_watchdog(app.handle());
            log("应用已启动：引擎线程独立于窗口运行");
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // 关闭按钮不退出程序，只隐藏到托盘（任务书 §2.1）。
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
                log("窗口已隐藏到托盘，后台生产继续");
            }
            // 失焦即降频：降低不必要的 UI 刷新与引擎节拍。
            WindowEvent::Focused(focused) => {
                if let Some(state) = window.app_handle().try_state::<SharedEngine>() {
                    state.0.set_background(!focused);
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::engine_status,
            commands::state_snapshot,
            commands::engine_pause,
            commands::window_hide,
            commands::app_quit,
        ])
        .build(tauri::generate_context!())
        .expect("构建 Tauri 应用失败");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            if let Some(state) = app_handle.try_state::<SharedEngine>() {
                state.0.shutdown();
            }
        }
    });
}

/// 每 5 秒打印一次引擎心跳。
///
/// 存在的意义：窗口隐藏/最小化后没有 UI 可看，日志是证明
/// 「引擎仍在推进」的唯一现场证据（P0 验收项）。
fn spawn_watchdog(app: &tauri::AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("if-watchdog".to_string())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            if let Some(state) = app.try_state::<SharedEngine>() {
                let snapshot = state.0.snapshot();
                log(format!(
                    "心跳 rev={} tick={} 游戏时间={:.1}s 年份={} 暂停={}",
                    snapshot.rev,
                    snapshot.tick,
                    snapshot.game_seconds,
                    snapshot.year,
                    snapshot.paused
                ));
            }
        });

    if let Err(error) = spawned {
        log(format!("看门狗线程创建失败：{error}"));
    }
}

/// P0 简易日志：输出到 stderr，带 UTC 时间戳。
/// P1 引入 tracing-subscriber 后替换为结构化日志（含文件轮转）。
pub(crate) fn log(message: impl std::fmt::Display) {
    eprintln!("[{}][infinite-factory] {}", timestamp(), message);
}

fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let hours = (seconds / 3600) % 24;
    let minutes = (seconds / 60) % 60;
    let secs = seconds % 60;
    format!("{hours:02}:{minutes:02}:{secs:02} UTC")
}
