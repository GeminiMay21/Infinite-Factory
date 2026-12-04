//! 命令契约：UI / 托盘 → 引擎的唯一入口。
//!
//! 规则：
//! - 所有命令都由引擎在 tick 边界按队列顺序执行，`GameState` 全程单线程独占；
//! - 每个命令返回 `Ack`（含执行时的快照版本），前端在下一帧快照里看到结果；
//! - 命令处理必须 < 1ms：写库、导出这类重活一律转投递，不在引擎线程做。

use crossbeam_channel::Sender;
use serde::Serialize;

use crate::save::SaveReason;

/// 命令回执。`rev` 是执行命令时的快照版本，前端据此对齐刷新。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ack {
    pub ok: bool,
    pub rev: u64,
    /// 失败时的机器可读错误码（对应开发计划 §4.5），成功时为 `None`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
}

impl Ack {
    pub fn ok(rev: u64) -> Self {
        Self {
            ok: true,
            rev,
            code: None,
        }
    }

    pub fn rejected(rev: u64) -> Self {
        Self {
            ok: false,
            rev,
            code: Some("E_ENGINE"),
        }
    }

    pub fn rejected_with(rev: u64, code: &'static str) -> Self {
        Self {
            ok: false,
            rev,
            code: Some(code),
        }
    }
}

/// 引擎命令。
#[derive(Debug)]
pub enum EngineCommand {
    /// 暂停 / 恢复。
    SetPaused {
        paused: bool,
        reply: Option<Sender<Ack>>,
    },
    /// 切换时间倍率（必须在 `state::SPEEDS` 白名单内）。
    SetSpeed {
        speed: f64,
        reply: Option<Sender<Ack>>,
    },
    /// 请求立刻落盘。`wait` 为 true 时引擎会等存储线程回执（仅退出流程使用）。
    SaveNow {
        reason: SaveReason,
        wait: bool,
        reply: Option<Sender<Ack>>,
    },
    /// 建造建筑（可指定区域；`region_id = None` 表示默认区域）。
    BuildBuilding {
        def_id: String,
        count: u32,
        region_id: Option<String>,
        reply: Option<Sender<Ack>>,
    },
    /// 升级建筑。
    UpgradeBuilding {
        def_id: String,
        reply: Option<Sender<Ack>>,
    },
    /// 启用 / 停用建筑。
    SetBuildingEnabled {
        def_id: String,
        enabled: bool,
        reply: Option<Sender<Ack>>,
    },
    /// 卖出资源（`amount = None` 表示全部库存）。
    SellResource {
        res: String,
        amount: Option<crate::num::Dec>,
        reply: Option<Sender<Ack>>,
    },
    /// 接受市场订单。
    MarketOrderAccept {
        order_id: u64,
        reply: Option<Sender<Ack>>,
    },
    /// 研究入队。
    ResearchEnqueue {
        tech_id: String,
        reply: Option<Sender<Ack>>,
    },
    /// 取消队列中的研究。
    ResearchCancel {
        tech_id: String,
        reply: Option<Sender<Ack>>,
    },
    /// 新增/更新自动化规则。
    AutomationUpsert {
        rule: crate::state::AutomationRule,
        reply: Option<Sender<Ack>>,
    },
    /// 删除自动化规则。
    AutomationDelete {
        rule_id: String,
        reply: Option<Sender<Ack>>,
    },
    /// 自动化总开关。
    AutomationToggle {
        enabled: bool,
        reply: Option<Sender<Ack>>,
    },
    /// 转生预览。回执直接带预览数据。
    PrestigePreview {
        layer: String,
        reply: Sender<Result<crate::civilization::PrestigePreview, String>>,
    },
    /// 执行转生。
    PrestigeExecute {
        layer: String,
        heritage: Vec<String>,
        reply: Option<Sender<Ack>>,
    },
    /// 购买一级永久科技。
    PermanentBuy {
        id: String,
        reply: Option<Sender<Ack>>,
    },
    /// AI 开关。
    AiToggle {
        enabled: bool,
        reply: Option<Sender<Ack>>,
    },
    /// AI 目标切换。
    AiObjective {
        objective: crate::state::Objective,
        reply: Option<Sender<Ack>>,
    },
    /// 解锁区域。
    RegionUnlock {
        id: String,
        reply: Option<Sender<Ack>>,
    },
    /// 分页读取年度报告（从旧到新）。
    ArchivePage {
        offset: usize,
        limit: usize,
        reply: Sender<Vec<crate::state::AnnualReport>>,
    },
    /// 导出存档为十六进制文本。
    ExportSave {
        reply: Sender<Result<String, String>>,
    },
    /// 从十六进制文本导入存档（覆盖当前局）。
    ImportSave {
        hex: String,
        reply: Option<Sender<Ack>>,
    },
    /// 退出引擎主循环。执行前会自动做一次最终存档。
    Quit,
}
