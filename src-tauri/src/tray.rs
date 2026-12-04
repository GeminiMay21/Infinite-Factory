//! 系统托盘：窗口关闭后玩家的唯一入口。
//!
//! 任务书 §2.1 要求托盘支持：打开主窗口、查看状态、暂停、完全退出。
//! 双击托盘图标 = 打开主界面；右键菜单提供其余动作。

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Wry,
};

use crate::SharedEngine;

pub const TRAY_ID: &str = "main-tray";

/// 需要跨事件持有的托盘句柄（目前只有「暂停 / 恢复」的文案要切换）。
pub struct TrayState {
    pause_item: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开主界面", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "运行状态", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "暂停", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "完全退出", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(app, &[&open, &status, &separator, &pause, &quit])?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Infinite Factory ｜ 无限工厂")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    app.manage(TrayState { pause_item: pause });

    crate::log("系统托盘已创建");
    Ok(())
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "status" => {
            show_main(app);
            let _ = app.emit("tray://status", ());
        }
        "pause" => toggle_pause(app),
        "quit" => quit(app),
        other => crate::log(format!("未知的托盘菜单项：{other}")),
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle_pause(app: &AppHandle) {
    let Some(engine) = app.try_state::<SharedEngine>() else {
        return;
    };
    let was_paused = engine.0.snapshot().paused;
    let ack = engine.0.set_paused(!was_paused);
    if !ack.ok {
        crate::log("暂停命令未被引擎接受");
        return;
    }

    if let Some(tray) = app.try_state::<TrayState>() {
        let _ = tray
            .pause_item
            .set_text(if was_paused { "暂停" } else { "恢复" });
    }
    let _ = app.emit("engine://paused", !was_paused);
}

fn quit(app: &AppHandle) {
    crate::log("托盘请求完全退出");
    if let Some(engine) = app.try_state::<SharedEngine>() {
        engine.0.shutdown();
    }
    app.exit(0);
}
