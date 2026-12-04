//! 系统托盘：窗口关闭后玩家的唯一入口。
//!
//! 任务书 §2.1 要求托盘支持：打开主窗口、查看状态、暂停、完全退出。
//! 双击托盘图标 = 打开主界面；右键菜单提供其余动作。
//!
//! P1 起托盘状态条会显示「运行中 / 已暂停 · 第 N 年 · 时代 · 存档异常」，
//! 由看门狗线程每 5 秒刷新一次（`refresh`）。
//!
//! 未实现：开机自启。`tauri-plugin-autostart` 不在本地 crate 缓存里，
//! 离线环境无法编译；等 P8 打包前接入（走注册表 Run 键或插件均可）。

use std::thread;

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Wry,
};

use if_core::{SaveReason, Snapshot};

use crate::{log, shutdown_services, SharedEngine};

pub const TRAY_ID: &str = "main-tray";

/// 需要跨线程持有的菜单项（状态文本与暂停文案要动态切换）。
pub struct TrayState {
    status_item: MenuItem<Wry>,
    pause_item: MenuItem<Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开主界面", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "状态：启动中…", false, None::<&str>)?;
    let save = MenuItem::with_id(app, "save", "立即保存", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pause", "暂停", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "完全退出", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;

    let menu = Menu::with_items(
        app,
        &[
            &open,
            &status,
            &separator,
            &save,
            &pause,
            &separator2,
            &quit,
        ],
    )?;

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
    app.manage(TrayState {
        status_item: status,
        pause_item: pause,
    });

    log("系统托盘已创建");
    Ok(())
}

/// 看门狗每次心跳调用：刷新托盘状态文本与 tooltip。
pub fn refresh(app: &AppHandle, snapshot: &Snapshot) {
    let state_label = if snapshot.paused {
        "已暂停"
    } else {
        "运行中"
    };
    let mut status = format!(
        "{} · 第 {} 年 · {}",
        state_label, snapshot.year, snapshot.era_name
    );
    if snapshot.save.last_error.is_some() {
        status.push_str(" · 存档异常");
    }

    if let Some(tray) = app.try_state::<TrayState>() {
        let _ = tray.status_item.set_text(status);
        let _ = tray
            .pause_item
            .set_text(if snapshot.paused { "恢复" } else { "暂停" });
    }

    if let Some(icon) = app.tray_by_id(TRAY_ID) {
        let _ = icon.set_tooltip(Some(format!(
            "无限工厂 · 第 {} 年 · {state_label}",
            snapshot.year
        )));
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        "status" => {
            show_main(app);
            let _ = app.emit("tray://status", ());
        }
        "save" => request_save(app),
        "pause" => toggle_pause(app),
        "quit" => quit(app),
        other => log(format!("未知的托盘菜单项：{other}")),
    }
}

/// 唤出主窗口。单实例回调与托盘双击都走这里。
pub(crate) fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        if let Some(engine) = app.try_state::<SharedEngine>() {
            engine.0.set_background(false);
        }
    }
}

/// 手动存档放到后台线程：落盘可能几十毫秒，不能卡住菜单。
fn request_save(app: &AppHandle) {
    let Some(engine) = app.try_state::<SharedEngine>() else {
        return;
    };
    let ack = engine.0.save_now(SaveReason::Manual, false);
    if ack.ok {
        log("托盘：已请求手动存档");
        let _ = app.emit("save://requested", ack.rev);
    } else {
        log("托盘：手动存档请求被拒绝");
    }
}

/// 暂停/恢复放到后台线程：命令回执最多等 800ms，不能卡住主线程。
fn toggle_pause(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let Some(engine) = app.try_state::<SharedEngine>() else {
            return;
        };
        let was_paused = engine.0.snapshot().paused;
        let ack = engine.0.set_paused(!was_paused);
        if ack.ok {
            log(format!(
                "托盘：{}",
                if was_paused { "恢复运行" } else { "暂停" }
            ));
            let _ = app.emit("engine://paused", !was_paused);
        } else {
            log("托盘：暂停命令未被引擎接受");
        }
    });
}

/// 完全退出放到后台线程：引擎最终存档 + 存储 flush 可能需要几百毫秒。
fn quit(app: &AppHandle) {
    log("托盘请求完全退出");
    let app = app.clone();
    thread::spawn(move || {
        shutdown_services(&app);
        app.exit(0);
    });
}
