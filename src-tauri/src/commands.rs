//! IPC 命令层：前端可见的全部入口。
//!
//! 约定：
//! - 读接口（`engine_status` / `state_snapshot` / `boot_report`）O(1)，同步执行；
//! - 写接口可能等待引擎回执，一律 `async`，绝不阻塞主线程；
//! - 所有返回结构都带 `rev` 或明确的错误，前端不做规则计算。

use serde::Serialize;
use tauri::{AppHandle, State, WebviewWindow};

use if_core::{Ack, SaveReason, Snapshot};

use crate::{BootReport, SharedEngine};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub running: bool,
    pub paused: bool,
    pub rev: u64,
    pub tick: u64,
    pub year: u32,
    pub era_name: String,
    pub speed: f64,
    pub uptime_sec: f64,
    pub background: bool,
    pub tick_interval_ms: u64,
    pub engine_thread: String,
    /// 成功写盘次数。
    pub save_writes: u64,
    /// 最近一次存档时间（Unix 毫秒，0 表示尚未成功落盘）。
    pub last_save_ms: u64,
    /// 最近一次存档错误。
    pub save_error: Option<String>,
}

/// 引擎运行状态（顶部状态条、托盘共用）。
#[tauri::command]
pub fn engine_status(state: State<'_, SharedEngine>) -> EngineStatus {
    let snapshot = state.0.snapshot();
    EngineStatus {
        running: state.0.is_running(),
        paused: snapshot.paused,
        rev: snapshot.rev,
        tick: snapshot.tick,
        year: snapshot.year,
        era_name: snapshot.era_name.clone(),
        speed: snapshot.speed,
        uptime_sec: snapshot.uptime_sec,
        background: state.0.is_background(),
        tick_interval_ms: snapshot.tick_interval_ms,
        engine_thread: snapshot.engine_thread.clone(),
        save_writes: snapshot.save.writes,
        last_save_ms: snapshot.save.last_ok_ms,
        save_error: snapshot.save.last_error.clone(),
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

/// 暂停 / 恢复引擎（冻结游戏时间，不停止线程）。
#[tauri::command]
pub async fn engine_pause(state: State<'_, SharedEngine>, paused: bool) -> Result<Ack, String> {
    Ok(state.0.set_paused(paused))
}

/// 切换时间倍率（1 / 2 / 5 / 10）。
#[tauri::command]
pub async fn engine_speed(state: State<'_, SharedEngine>, speed: f64) -> Result<Ack, String> {
    Ok(state.0.set_speed(speed))
}

/// 手动存档。立即返回，不阻塞引擎：落盘结果通过快照里的 `save` 状态体现。
#[tauri::command]
pub async fn save_now(state: State<'_, SharedEngine>) -> Result<Ack, String> {
    Ok(state.0.save_now(SaveReason::Manual, false))
}

/// 建造建筑（`count` 座，可指定区域）。失败时返回带错误码的回执（E_FUNDS / E_MATERIAL / E_CAPACITY）。
#[tauri::command]
pub async fn building_build(
    state: State<'_, SharedEngine>,
    def_id: String,
    count: u32,
    region_id: Option<String>,
) -> Result<Ack, String> {
    Ok(state
        .0
        .build_building_in(&def_id, count, region_id.as_deref()))
}

/// 升级建筑。
#[tauri::command]
pub async fn building_upgrade(
    state: State<'_, SharedEngine>,
    def_id: String,
) -> Result<Ack, String> {
    Ok(state.0.upgrade_building(&def_id))
}

/// 启用 / 停用建筑。
#[tauri::command]
pub async fn building_toggle(
    state: State<'_, SharedEngine>,
    def_id: String,
    enabled: bool,
) -> Result<Ack, String> {
    Ok(state.0.set_building_enabled(&def_id, enabled))
}

/// 卖出资源。`amount` 为空表示"全部库存"。
#[tauri::command]
pub async fn market_sell(
    state: State<'_, SharedEngine>,
    res: String,
    amount: Option<if_core::Dec>,
) -> Result<Ack, String> {
    Ok(state.0.sell_resource(&res, amount))
}

/// 接受市场订单。
#[tauri::command]
pub async fn market_order_accept(
    state: State<'_, SharedEngine>,
    order_id: u64,
) -> Result<Ack, String> {
    Ok(state.0.accept_market_order(order_id))
}

/// 科技研究入队。
#[tauri::command]
pub async fn research_enqueue(
    state: State<'_, SharedEngine>,
    tech_id: String,
) -> Result<Ack, String> {
    Ok(state.0.research_enqueue(&tech_id))
}

/// 取消队列中的研究（退还成本）。
#[tauri::command]
pub async fn research_cancel(
    state: State<'_, SharedEngine>,
    tech_id: String,
) -> Result<Ack, String> {
    Ok(state.0.research_cancel(&tech_id))
}

/// 新增/更新自动化规则。
#[tauri::command]
pub async fn automation_upsert(
    state: State<'_, SharedEngine>,
    rule: if_core::AutomationRule,
) -> Result<Ack, String> {
    Ok(state.0.upsert_automation(rule))
}

/// 删除自动化规则。
#[tauri::command]
pub async fn automation_delete(
    state: State<'_, SharedEngine>,
    rule_id: String,
) -> Result<Ack, String> {
    Ok(state.0.delete_automation(&rule_id))
}

/// 自动化总开关。
#[tauri::command]
pub async fn automation_toggle(
    state: State<'_, SharedEngine>,
    enabled: bool,
) -> Result<Ack, String> {
    Ok(state.0.set_automation_enabled(enabled))
}

/// 转生预览。
#[tauri::command]
pub async fn prestige_preview(
    state: State<'_, SharedEngine>,
    layer: String,
) -> Result<if_core::PrestigePreview, String> {
    state.0.prestige_preview(&layer)
}

/// 执行转生（不可逆，前端必须二次确认）。
#[tauri::command]
pub async fn prestige_execute(
    state: State<'_, SharedEngine>,
    layer: String,
    heritage: Vec<String>,
) -> Result<Ack, String> {
    Ok(state.0.prestige_execute(&layer, heritage))
}

/// 购买一级永久科技。
#[tauri::command]
pub async fn permanent_buy(state: State<'_, SharedEngine>, id: String) -> Result<Ack, String> {
    Ok(state.0.buy_permanent(&id))
}

/// AI 开关。
#[tauri::command]
pub async fn ai_toggle(state: State<'_, SharedEngine>, enabled: bool) -> Result<Ack, String> {
    Ok(state.0.set_ai_enabled(enabled))
}

/// AI 目标：growth / cash / research。
#[tauri::command]
pub async fn ai_objective(
    state: State<'_, SharedEngine>,
    objective: if_core::Objective,
) -> Result<Ack, String> {
    Ok(state.0.set_ai_objective(objective))
}

/// 解锁区域。
#[tauri::command]
pub async fn region_unlock(state: State<'_, SharedEngine>, id: String) -> Result<Ack, String> {
    Ok(state.0.unlock_region(&id))
}

/// 分页读取年度报告。
#[tauri::command]
pub async fn archive_page(
    state: State<'_, SharedEngine>,
    offset: usize,
    limit: usize,
) -> Result<Vec<if_core::state::AnnualReport>, String> {
    Ok(state.0.archive_page(offset, limit))
}

/// 导出存档为十六进制文本。
#[tauri::command]
pub async fn save_export(state: State<'_, SharedEngine>) -> Result<String, String> {
    state.0.export_save()
}

/// 从十六进制文本导入存档。
#[tauri::command]
pub async fn save_import(state: State<'_, SharedEngine>, hex: String) -> Result<Ack, String> {
    Ok(state.0.import_save(&hex))
}

/// 启动报告：本次是从存档恢复还是新开、离线补算了多少、数据目录在哪。
#[tauri::command]
pub fn boot_report(report: State<'_, BootReport>) -> BootReport {
    report.inner().clone()
}

/// 隐藏到托盘（不结束进程）。
#[tauri::command]
pub fn window_hide(window: WebviewWindow) {
    let _ = window.hide();
}

/// 保存并完全退出：先让引擎做最终存档、再停存储线程，最后退进程。
///
/// 落盘可能要几百毫秒，所以放到后台线程，命令本身立即返回。
#[tauri::command]
pub fn app_quit(app: AppHandle) {
    crate::log("收到退出请求：开始落盘并停止服务");
    std::thread::spawn(move || {
        crate::shutdown_services(&app);
        app.exit(0);
    });
}
