//! Tauri 外壳：窗口、托盘、生命周期、IPC。
//!
//! 职责边界（任务书 §2.2 / §14.1）：
//! - 这里只做「系统集成」：窗口、托盘、数据目录、进程生命周期；
//! - 游戏逻辑全部在 `if-core` 的引擎线程；存档 IO 全部在 `if-store` 的存储线程；
//! - 启动顺序：读配置 → 开存档 → 读档/补算离线 → 启动存储线程 → 启动引擎 → 托盘；
//! - 退出顺序：引擎最终存档 → 停存储线程 → 退进程。任何一步都不允许把半截存档留在盘上。

mod commands;
mod logging;
mod tray;

use std::{
    error::Error,
    path::PathBuf,
    sync::Arc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use if_core::{
    catch_up_factory, Config, Engine, EngineConfig, EngineHandle, EngineSession, GameState,
    OfflineReport, SaveReason, SaveSink, DEFAULT_OFFLINE_CAP_SECONDS,
};
use if_store::{FileStore, LoadOutcome, StoreHandle};
use serde::Serialize;
use tauri::{Manager, WindowEvent};

/// 全局共享的引擎句柄。
pub struct SharedEngine(pub EngineHandle);

/// 全局共享的存储线程句柄（退出时显式停止；其余场景挂在引擎的 `SaveSink` 上）。
pub struct SharedStore(pub Arc<StoreHandle>);

/// 启动报告：告诉 UI「这次是从哪来的状态」。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootReport {
    pub data_dir: String,
    pub save_loaded: bool,
    pub recovered_from_backup: bool,
    pub recovery_reason: Option<String>,
    pub offline: Option<OfflineReport>,
    /// 离线补算期间的产出摘要（资源 id → 已格式化数量）。
    pub offline_produced: Vec<(String, String)>,
    pub schema_version: u32,
    pub log_file: Option<String>,
    pub started_at_ms: u64,
}

pub fn run() {
    let mut builder = tauri::Builder::default();

    // 单实例在部分受限环境（CI、沙箱、没有交互式窗口站）里无法创建命名互斥量，
    // 会以 "拒绝访问" 让整个应用启动失败。用环境变量可以关掉它做诊断：
    //   $env:IF_DISABLE_SINGLE_INSTANCE = "1"
    if std::env::var_os("IF_DISABLE_SINGLE_INSTANCE").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            log("检测到第二个实例：激活已有窗口");
            tray::show_main(app);
        }));
    } else {
        log("已按环境变量禁用单实例检查");
    }

    let app = builder
        .setup(|app| {
            // 先建窗口、再启动引擎与托盘：WebView2 初始化必须在引擎线程/托盘之前完成。
            match tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("Infinite Factory ｜ 无限工厂")
            .inner_size(1440.0, 900.0)
            .min_inner_size(1100.0, 700.0)
            .center()
            .build()
            {
                Ok(_) => log("主窗口已创建"),
                Err(error) => log(format!("主窗口创建失败：{error}")),
            }

            let report = boot(app.handle())?;
            app.manage(report);
            log("应用已启动：引擎线程独立于窗口运行");

            // 托盘与看门狗放在窗口之后启动，避免 Shell_NotifyIcon 影响 WebView2 初始化。
            if let Err(error) = tray::create(app.handle()) {
                log(format!("系统托盘创建失败：{error}"));
            }
            spawn_watchdog(app.handle());

            Ok(())
        })
        .on_window_event(|window, event| match event {
            // 关闭按钮不退出程序，只隐藏到托盘（任务书 §2.1）。
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
                log("窗口已隐藏到托盘，后台生产继续");
            }
            // 失焦/最小化降频：降低不必要的 UI 刷新与引擎节拍。
            WindowEvent::Focused(_) | WindowEvent::Resized(_) => {
                set_background_for(window);
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::engine_status,
            commands::state_snapshot,
            commands::engine_pause,
            commands::engine_speed,
            commands::save_now,
            commands::building_build,
            commands::building_upgrade,
            commands::building_toggle,
            commands::market_sell,
            commands::market_order_accept,
            commands::research_enqueue,
            commands::research_cancel,
            commands::automation_upsert,
            commands::automation_delete,
            commands::automation_toggle,
            commands::prestige_preview,
            commands::prestige_execute,
            commands::permanent_buy,
            commands::ai_toggle,
            commands::ai_objective,
            commands::region_unlock,
            commands::archive_page,
            commands::save_export,
            commands::save_import,
            commands::boot_report,
            commands::window_hide,
            commands::app_quit,
        ])
        .build(tauri::generate_context!())
        .expect("构建 Tauri 应用失败");

    app.run(|app_handle, event| {
        // 无论是标题栏退出、托盘退出还是 app_quit，都保证先落盘再退进程。
        if let tauri::RunEvent::ExitRequested { .. } = event {
            shutdown_services(app_handle);
        }
    });
}

/// 启动流程：配置 → 存档 → 离线补算 → 存储线程 → 引擎 → 托盘。
fn boot(app: &tauri::AppHandle) -> Result<BootReport, Box<dyn Error>> {
    let data_dir = resolve_data_dir(app)?;
    if let Err(error) = logging::init(&data_dir) {
        eprintln!("[infinite-factory] 日志文件初始化失败（继续用 stderr）：{error}");
    }
    log(format!("数据目录：{}", data_dir.display()));

    // 1. 配置：校验失败必须拒绝启动，并把全部错误打印出来。
    let config = match Config::embedded() {
        Ok(config) => Arc::new(config),
        Err(errors) => {
            for error in &errors {
                eprintln!("[infinite-factory] 配置错误：{error}");
            }
            return Err(format!("配置校验失败（{} 项）", errors.len()).into());
        }
    };
    log(format!("配置已加载：版本 v{}", config.version()));

    // 2. 存档：读档 + 损坏回退。读不出来也不能拒绝启动，用新局兜底。
    let saves_dir = data_dir.join("saves");
    let store = FileStore::open(&saves_dir, 1, config.version())
        .map_err(|error| format!("无法创建存档目录 {}：{error}", saves_dir.display()))?;

    let now = now_ms();
    let mut state;
    let mut save_loaded = false;
    let mut recovery = None;
    let mut offline = None;
    let mut offline_produced: Vec<(String, String)> = Vec::new();

    match store.load_with_recovery() {
        Ok(LoadOutcome {
            save: Some(loaded),
            recovery: recovered,
        }) => {
            state = loaded.state;
            save_loaded = true;
            log(format!(
                "已加载存档：游戏时间 {:.1}s / 结构 v{} / 配置 v{} / 保存于 {}",
                state.game_seconds,
                loaded.header.schema_version,
                loaded.header.config_version,
                loaded.header.saved_at_ms
            ));
            if loaded.header.config_version != config.version() {
                log(format!(
                    "配置版本变化（存档 v{} → 当前 v{}）：年份换算可能跳变，P5 起走迁移与提示",
                    loaded.header.config_version,
                    config.version()
                ));
            }
            if let Some(info) = recovered {
                log(format!(
                    "主存档损坏（{}），已从备份 {} 恢复",
                    info.reason,
                    info.backup.display()
                ));
                recovery = Some(info);
            }
            let offline_calendar = if_core::Calendar::from_config(config.eras());
            let offline_outcome = catch_up_factory(
                &mut state,
                config.defs(),
                &offline_calendar,
                now,
                DEFAULT_OFFLINE_CAP_SECONDS,
            );
            let report = offline_outcome.report;
            if report.is_empty() {
                log("离线补算：无间隔或处于暂停，未推进");
            } else {
                log(format!(
                    "离线补算：离开 {:.0}s，折算 {:.0} 游戏秒{}",
                    report.away_seconds,
                    report.simulated_seconds,
                    if report.capped { "（已截断）" } else { "" }
                ));
                if offline_outcome.has_production() {
                    let summary: Vec<String> = offline_outcome
                        .production
                        .produced
                        .iter()
                        .map(|(res, amount)| format!("{res} {}", amount.format()))
                        .collect();
                    offline_produced = offline_outcome
                        .production
                        .produced
                        .iter()
                        .map(|(res, amount)| (res.clone(), amount.format()))
                        .collect();
                    log(format!("离线产出：{}", summary.join("、")));
                }
                offline = Some(report);
            }
        }
        Ok(LoadOutcome { save: None, .. }) => {
            let seed = seed_from_now(now);
            state = GameState::starter(config.defs(), now, seed);
            log(format!(
                "没有存档，开始新游戏：种子 {seed}，开局建筑 {} 座",
                state.buildings.len()
            ));
        }
        Err(error) => {
            let seed = seed_from_now(now);
            state = GameState::starter(config.defs(), now, seed);
            log(format!("存档加载失败（{error}），以新游戏启动"));
        }
    }

    // 3. 存储线程：先落一次盘，把离线补算后的墙钟锚点固化，
    //    避免"补算后立刻崩溃 → 下次重复补算"。
    let store_thread = Arc::new(StoreHandle::spawn(store));
    let startup = store_thread.enqueue(state.clone(), SaveReason::Startup, true);
    if startup.ok {
        log(format!("启动存档已写入：{} 字节", startup.bytes));
    } else {
        log(format!(
            "启动存档写入失败：{}",
            startup.error.as_deref().unwrap_or("未知原因")
        ));
    }

    // 4. 引擎。
    let sink: Arc<dyn SaveSink> = store_thread.clone();
    let session = EngineSession::new(Arc::clone(&config), state).with_save(sink);
    let session = match offline {
        Some(report) => session.with_offline(report),
        None => session,
    };
    let engine = Engine::start(EngineConfig::default(), session);
    app.manage(SharedEngine(engine));
    app.manage(SharedStore(store_thread));

    // 5. 托盘与看门狗在窗口创建之后启动（见 setup）：先建 WebView2 再挂托盘，
    // 避免托盘消息窗口影响 WebView2 初始化。
    let _ = app;

    Ok(BootReport {
        data_dir: data_dir.display().to_string(),
        save_loaded,
        recovered_from_backup: recovery.is_some(),
        recovery_reason: recovery.map(|info| info.reason),
        offline,
        offline_produced,
        schema_version: if_core::STATE_SCHEMA_VERSION,
        log_file: logging::log_file().map(|path| path.display().to_string()),
        started_at_ms: now,
    })
}

/// 数据目录：默认 `%APPDATA%\com.infinitefactory.desktop`，
/// 可用 `IF_DATA_DIR` 覆盖（开发、测试与沙箱环境）。
fn resolve_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, Box<dyn Error>> {
    if let Some(dir) = std::env::var_os("IF_DATA_DIR") {
        let dir = PathBuf::from(dir);
        log(format!("使用 IF_DATA_DIR 覆盖数据目录：{}", dir.display()));
        return Ok(dir);
    }
    let dir = app.path().app_data_dir()?;
    Ok(dir)
}

/// 根据窗口状态切换前台/后台节拍。
fn set_background_for(window: &tauri::Window) {
    let Some(state) = window.app_handle().try_state::<SharedEngine>() else {
        return;
    };
    let minimized = window.is_minimized().unwrap_or(false);
    let focused = window.is_focused().unwrap_or(true);
    state.0.set_background(minimized || !focused);
}

/// 退出流程：引擎最终存档 → 停存储线程。可重复调用。
pub(crate) fn shutdown_services(app: &tauri::AppHandle) {
    if let Some(engine) = app.try_state::<SharedEngine>() {
        log("退出流程：停止引擎（会先做最终存档）");
        engine.0.shutdown();
    }
    if let Some(store) = app.try_state::<SharedStore>() {
        log("退出流程：停止存储线程");
        store.0.shutdown();
    }
}

/// 每 5 秒打印心跳并刷新托盘状态。
///
/// 存在的意义：窗口隐藏/最小化后没有 UI 可看，日志与托盘是证明
/// 「引擎仍在推进」的现场证据（P1 验收项）。
fn spawn_watchdog(app: &tauri::AppHandle) {
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("if-watchdog".to_string())
        .spawn(move || loop {
            thread::sleep(Duration::from_secs(5));
            let Some(engine) = app.try_state::<SharedEngine>() else {
                break;
            };
            let snapshot = engine.0.snapshot();
            log(format!(
                "心跳 rev={} tick={} 年份={} 时代={} 倍率={} 暂停={} 存档={} 次",
                snapshot.rev,
                snapshot.tick,
                snapshot.year,
                snapshot.era_name,
                snapshot.speed,
                snapshot.paused,
                snapshot.save.writes
            ));
            tray::refresh(&app, &snapshot);
        });

    if let Err(error) = spawned {
        log(format!("看门狗线程创建失败：{error}"));
    }
}

/// 统一的日志入口（交给 `logging` 模块，同时写 stderr 与文件）。
pub(crate) fn log(message: impl std::fmt::Display) {
    logging::log(message);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(1)
        .max(1)
}

fn seed_from_now(now_ms: u64) -> u64 {
    let pid = std::process::id() as u64;
    now_ms ^ (pid << 32)
}
