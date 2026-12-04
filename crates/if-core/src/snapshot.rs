//! 不可变快照：引擎线程与 UI / 托盘之间唯一的数据契约。
//!
//! 引擎线程独占 `GameState`，每拍构建一份 `Snapshot` 发布；
//! 读侧（IPC / 托盘 / 看门狗）只读快照，不加锁、不阻塞引擎。
//!
//! 快照是**投影**，不是权威状态：它包含 UI 需要的展示字段与存储状态，
//! 但不包含任何可写句柄。数值一律以格式化字符串下发，前端不做权威运算。

use serde::Serialize;

use crate::{
    analysis::{self, Alert, ChainGraph},
    calendar::Calendar,
    civilization::{self, CivConfig},
    config::Config,
    defs::GameDefs,
    market,
    num::Dec,
    offline::OfflineReport,
    production,
    region::RegionConfig,
    save::{SaveStatus, STATE_SCHEMA_VERSION},
    state::GameState,
    technology::{self, EffectKind, TechTree},
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub era_requirement: u32,
    pub cost: String,
    pub production_bonus: String,
    pub logistics: String,
    pub unlocked: bool,
    pub available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProducedView {
    pub res: String,
    pub name: String,
    pub amount: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualReportView {
    pub year: u32,
    pub era: u32,
    pub money: String,
    pub revenue: String,
    pub prestiges: u32,
    pub produced: Vec<ProducedView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEventView {
    pub at_sec: f64,
    pub year: u32,
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonumentView {
    pub id: String,
    pub year: u32,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveView {
    pub total_reports: u32,
    pub total_events: u32,
    pub recent_reports: Vec<AnnualReportView>,
    pub recent_events: Vec<ArchiveEventView>,
    pub monuments: Vec<MonumentView>,
}

fn report_view(report: &crate::state::AnnualReport, defs: &GameDefs) -> AnnualReportView {
    AnnualReportView {
        year: report.year,
        era: report.era,
        money: report.money.format(),
        revenue: report.revenue.format(),
        prestiges: report.prestiges,
        produced: report
            .produced
            .iter()
            .map(|(res, amount)| ProducedView {
                res: res.clone(),
                name: defs
                    .resource(res)
                    .map(|def| def.name.clone())
                    .unwrap_or_else(|| res.clone()),
                amount: amount.format(),
            })
            .collect(),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionsView {
    pub current_era: u32,
    pub capacity: String,
    pub load: String,
    pub regions: Vec<RegionView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDecisionView {
    pub at_sec: f64,
    pub objective: crate::state::Objective,
    pub action: String,
    pub reason: String,
    pub inputs_hash: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiView {
    pub enabled: bool,
    pub objective: crate::state::Objective,
    pub decisions: Vec<AiDecisionView>,
}

/// 一条可研究科技。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TechOptionView {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub tier: u32,
    pub cost: String,
    pub time_sec: f64,
    pub effects: Vec<String>,
    pub affordable: bool,
}

/// 正在研究的科技。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveResearchView {
    pub id: String,
    pub name: String,
    /// 0..1。
    pub progress: f64,
    pub time_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResearchView {
    pub researched: u32,
    pub total: u32,
    pub active: Option<ActiveResearchView>,
    pub queue: Vec<String>,
    pub available: Vec<TechOptionView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketRowView {
    pub res: String,
    pub name: String,
    pub price: String,
    pub sold: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderView {
    pub id: u64,
    pub res: String,
    pub name: String,
    pub amount: String,
    pub unit_price: String,
    pub total: String,
    pub expires_in_sec: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleView {
    pub id: String,
    pub resource: String,
    pub threshold: String,
    pub cooldown_sec: f64,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionView {
    pub at_sec: f64,
    pub rule_id: String,
    pub resource: String,
    pub amount: String,
    pub total: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationView {
    pub enabled: bool,
    pub rules: Vec<RuleView>,
    pub actions: Vec<ActionView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrestigeLayerView {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub reward: String,
    pub resets: Vec<String>,
    pub keeps: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermanentView {
    pub id: String,
    pub name: String,
    pub level: u32,
    pub max_level: u32,
    pub currency: String,
    pub cost: String,
    pub effect: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeritageView {
    pub id: String,
    pub name: String,
    pub selected: bool,
    pub effect: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub layer: String,
    pub year: u32,
    pub reward: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CivilizationView {
    pub level: u32,
    pub level_name: String,
    pub production_bonus: String,
    pub lifetime_revenue: String,
    pub next_threshold: String,
    pub peak_era: u32,
    pub shards: String,
    pub civ_points: String,
    pub cosmic_points: String,
    pub prestige_count: u32,
    pub heritage_picks: u32,
    pub layers: Vec<PrestigeLayerView>,
    pub permanent: Vec<PermanentView>,
    pub heritage: Vec<HeritageView>,
    pub history: Vec<HistoryView>,
}

/// 引擎启动、尚未发布第一帧时用的占位快照（rev = 0）。
pub const INITIAL_ERA: &str = "工业纪元";

/// 一行资源。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceView {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub amount: String,
    pub capacity: String,
    /// 净速率（单位/游戏秒），已格式化。
    pub rate_per_sec: String,
    /// 单价（基础价值），已格式化。
    pub unit_value: String,
    /// `up` / `down` / `flat`。
    pub trend: String,
}

/// 一行建筑。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionCountView {
    pub region_id: String,
    pub region_name: String,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildingView {
    pub def_id: String,
    pub name: String,
    pub tier: u32,
    pub level: u32,
    pub count: u32,
    pub enabled: bool,
    /// 各区域的分布（跨区合计 = count）。
    pub regions: Vec<RegionCountView>,
    /// 当前产能（主产出/游戏秒），已格式化。
    pub output_per_sec: String,
    /// 建造下一座的成本文案。
    pub build_cost: String,
    /// 升级成本文案；满级时为 `"已满级"`。
    pub upgrade_cost: String,
    pub max_level: u32,
    pub max_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 快照版本号，单调递增。前端据此判断"是否需要重绘"。
    pub rev: u64,
    /// 生成快照时的现实时间（Unix 毫秒）。前端负责本地化格式。
    pub real_time_ms: u64,
    /// 引擎节拍计数（跨存档累计）。
    pub tick: u64,
    /// 游戏时间（游戏秒）。
    pub game_seconds: f64,
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// 当前时代 id / 名称 / 下标。
    pub era_id: String,
    pub era_name: String,
    pub era_index: u32,
    pub paused: bool,
    /// 当前时间倍率。
    pub speed: f64,
    /// 累计游玩时长（现实秒）。
    pub play_seconds: f64,
    /// 资金（已格式化）。
    pub money: String,
    /// 资源列表（按配置顺序）。
    pub resources: Vec<ResourceView>,
    /// 建筑列表（按配置顺序，未建造的也会出现，`count = 0`）。
    pub buildings: Vec<BuildingView>,
    /// 当前瓶颈告警（按资源/仓储/建造聚合）。
    pub alerts: Vec<Alert>,
    /// 生产链图（资源节点 + 配方节点 + 流量边）。
    pub chain: ChainGraph,
    /// 科技研究状态。
    pub research: ResearchView,
    /// 市场单价与累计卖出。
    pub market: Vec<MarketRowView>,
    /// 当前限时订单。
    pub orders: Vec<OrderView>,
    /// 自动化规则与最近动作。
    pub automation: AutomationView,
    /// 文明等级、转生与永久成长。
    pub civilization: CivilizationView,
    /// 工业 AI 状态与最近决策。
    pub ai: AiView,
    /// 区域与物流。
    pub regions: RegionsView,
    /// 文明档案。
    pub archive: ArchiveView,
    /// 引擎已运行秒数（本次会话）。
    pub uptime_sec: f64,
    /// 当前节拍间隔（毫秒）：前台 250，后台 1000。
    pub tick_interval_ms: u64,
    /// 引擎线程名，用于在 UI 上证明"引擎独立于 UI 运行"。
    pub engine_thread: String,
    /// 存档状态（存储线程投影）。
    pub save: SaveStatus,
    /// 本次启动的离线补算报告（没有补算过则为 None）。
    pub offline: Option<OfflineReport>,
    /// 游戏状态结构版本，UI 用来提示"存档来自旧版本"。
    pub schema_version: u32,
}

/// 构建快照时由引擎提供、不属于 `GameState` 的运行时信息。
#[derive(Debug, Clone)]
pub struct SnapshotMeta<'a> {
    pub rev: u64,
    pub uptime_sec: f64,
    pub tick_interval_ms: u64,
    pub real_time_ms: u64,
    pub engine_thread: &'a str,
    pub save: SaveStatus,
    pub offline: Option<OfflineReport>,
}

impl Snapshot {
    /// 引擎启动前发布的占位快照。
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
            era_id: String::from("industrial"),
            era_name: INITIAL_ERA.to_string(),
            era_index: 0,
            paused: false,
            speed: 1.0,
            play_seconds: 0.0,
            money: "0".to_string(),
            resources: Vec::new(),
            buildings: Vec::new(),
            alerts: Vec::new(),
            chain: ChainGraph {
                nodes: Vec::new(),
                edges: Vec::new(),
            },
            research: ResearchView {
                researched: 0,
                total: 0,
                active: None,
                queue: Vec::new(),
                available: Vec::new(),
            },
            market: Vec::new(),
            orders: Vec::new(),
            automation: AutomationView {
                enabled: false,
                rules: Vec::new(),
                actions: Vec::new(),
            },
            civilization: CivilizationView {
                level: 1,
                level_name: String::new(),
                production_bonus: "0".to_string(),
                lifetime_revenue: "0".to_string(),
                next_threshold: "—".to_string(),
                peak_era: 0,
                shards: "0".to_string(),
                civ_points: "0".to_string(),
                cosmic_points: "0".to_string(),
                prestige_count: 0,
                heritage_picks: 0,
                layers: Vec::new(),
                permanent: Vec::new(),
                heritage: Vec::new(),
                history: Vec::new(),
            },
            ai: AiView {
                enabled: false,
                objective: crate::state::Objective::Growth,
                decisions: Vec::new(),
            },
            regions: RegionsView {
                current_era: 0,
                capacity: "0".to_string(),
                load: "0".to_string(),
                regions: Vec::new(),
            },
            archive: ArchiveView {
                total_reports: 0,
                total_events: 0,
                recent_reports: Vec::new(),
                recent_events: Vec::new(),
                monuments: Vec::new(),
            },
            uptime_sec: 0.0,
            tick_interval_ms: 0,
            engine_thread: String::from("if-engine"),
            save: SaveStatus::disabled(),
            offline: None,
            schema_version: STATE_SCHEMA_VERSION,
        }
    }

    /// 由当前状态构建快照。
    pub fn build(
        state: &GameState,
        calendar: &Calendar,
        config: &Config,
        meta: SnapshotMeta<'_>,
    ) -> Self {
        let defs: &GameDefs = config.defs();
        let techs: &TechTree = config.techs();
        let civ: &CivConfig = config.civilization();
        let region_config: &RegionConfig = config.regions();
        let date = calendar.date_at(state.game_seconds);
        let era = calendar.era_at(state.game_seconds);
        let solution = production::solve(state, defs);
        let net = production::net_rates(defs, &solution.rates);
        let alerts = analysis::analyze_with(state, defs, &solution);
        let chain = analysis::chain_graph(state, defs, &solution);

        let active = state.research.queue.first().and_then(|id| {
            techs.node(id).map(|node| ActiveResearchView {
                id: node.id.clone(),
                name: node.name.clone(),
                progress: technology::progress_ratio(state, techs).unwrap_or(0.0),
                time_sec: node.time_sec,
            })
        });
        let available = technology::available(techs, state)
            .into_iter()
            .map(|node| TechOptionView {
                id: node.id.clone(),
                name: node.name.clone(),
                branch: node.branch.clone(),
                tier: node.tier,
                cost: node.cost.format(),
                time_sec: node.time_sec,
                effects: node
                    .effects
                    .iter()
                    .map(|effect| {
                        let label = match effect.kind {
                            EffectKind::Production => "产能",
                            EffectKind::Energy => "发电",
                            EffectKind::Market => "售价",
                            EffectKind::Cost => "成本",
                        };
                        format!("{label} {:+.0}%", effect.value * 100.0)
                    })
                    .collect(),
                affordable: state.money >= node.cost,
            })
            .collect();
        let research = ResearchView {
            researched: state.research.researched.len() as u32,
            total: techs.nodes().len() as u32,
            active,
            queue: state.research.queue.clone(),
            available,
        };

        let market_rows = defs
            .resources()
            .iter()
            .map(|resource| MarketRowView {
                res: resource.id.clone(),
                name: resource.name.clone(),
                price: market::unit_price(defs, state, &resource.id)
                    .map(|price| price.format())
                    .unwrap_or_else(|_| "—".to_string()),
                sold: state
                    .market
                    .sold
                    .get(&resource.id)
                    .copied()
                    .unwrap_or(Dec::ZERO)
                    .format(),
            })
            .collect();

        let orders = state
            .market
            .orders
            .iter()
            .map(|order| OrderView {
                id: order.id,
                res: order.res.clone(),
                name: defs
                    .resource(&order.res)
                    .map(|def| def.name.clone())
                    .unwrap_or_else(|| order.res.clone()),
                amount: order.amount.format(),
                unit_price: order.unit_price.format(),
                total: (order.unit_price * order.amount).format(),
                expires_in_sec: (order.expires_at_sec - state.game_seconds).max(0.0),
            })
            .collect();

        let automation = AutomationView {
            enabled: state.automation.enabled,
            rules: state
                .automation
                .rules
                .iter()
                .map(|rule| RuleView {
                    id: rule.id.clone(),
                    resource: rule.resource.clone(),
                    threshold: rule.threshold.format(),
                    cooldown_sec: rule.cooldown_sec,
                    enabled: rule.enabled,
                })
                .collect(),
            actions: state
                .automation
                .log
                .iter()
                .rev()
                .take(10)
                .map(|action| ActionView {
                    at_sec: action.at_sec,
                    rule_id: action.rule_id.clone(),
                    resource: action.resource.clone(),
                    amount: action.amount.format(),
                    total: action.total.format(),
                })
                .collect(),
        };

        let resources = defs
            .resources()
            .iter()
            .map(|resource| {
                let rate = net.get(&resource.id).copied().unwrap_or(0.0);
                ResourceView {
                    id: resource.id.clone(),
                    name: resource.name.clone(),
                    unit: resource.unit.clone(),
                    amount: state.amount(&resource.id).format(),
                    capacity: defs.capacity(&resource.id).format(),
                    rate_per_sec: Dec::from_f64(rate).format(),
                    unit_value: resource.base_value.format(),
                    trend: if rate > 1e-9 {
                        "up"
                    } else if rate < -1e-9 {
                        "down"
                    } else {
                        "flat"
                    }
                    .to_string(),
                }
            })
            .collect();

        let buildings = defs
            .buildings()
            .iter()
            .map(|def| {
                let current = state
                    .buildings
                    .iter()
                    .find(|building| building.def_id == def.id);
                let count = state.building_total(&def.id);
                let level = current.map(|building| building.level).unwrap_or(1);
                let enabled = current.map(|building| building.enabled).unwrap_or(false);
                let regions: Vec<RegionCountView> = state
                    .buildings
                    .iter()
                    .filter(|building| building.def_id == def.id)
                    .map(|building| RegionCountView {
                        region_id: building.region_id.clone(),
                        region_name: region_config
                            .region(&building.region_id)
                            .map(|region| region.name.clone())
                            .unwrap_or_else(|| building.region_id.clone()),
                        count: building.count,
                    })
                    .collect();

                let output_per_sec = defs
                    .recipe(&def.recipe)
                    .map(|recipe| {
                        let rate = production::capacity_rate(state, defs, recipe);
                        let mut total = Dec::ZERO;
                        for output in &recipe.outputs {
                            total = total + output.amount * Dec::from_f64(rate);
                        }
                        total
                    })
                    .unwrap_or(Dec::ZERO);

                BuildingView {
                    def_id: def.id.clone(),
                    name: def.name.clone(),
                    tier: def.tier,
                    level,
                    count,
                    enabled,
                    regions,
                    output_per_sec: output_per_sec.format(),
                    build_cost: format_cost(
                        defs,
                        &production::build_cost(def, count, state.modifiers.cost_multiplier()),
                    ),
                    upgrade_cost: if current.is_some() && level < def.max_level {
                        format_cost(
                            defs,
                            &production::upgrade_cost(
                                def,
                                level,
                                state.modifiers.cost_multiplier(),
                            ),
                        )
                    } else if current.is_some() {
                        "已满级".to_string()
                    } else {
                        // 未建造时展示"建造后升级"的参考成本。
                        format_cost(
                            defs,
                            &production::upgrade_cost(def, 1, state.modifiers.cost_multiplier()),
                        )
                    },
                    max_level: def.max_level,
                    max_count: def.max_count,
                }
            })
            .collect();

        let civilization = build_civilization_view(state, civ);

        let ai = AiView {
            enabled: state.ai.enabled,
            objective: state.ai.objective,
            decisions: state
                .ai
                .log
                .iter()
                .rev()
                .take(10)
                .map(|decision| AiDecisionView {
                    at_sec: decision.at_sec,
                    objective: decision.objective,
                    action: decision.action.clone(),
                    reason: decision.reason.clone(),
                    inputs_hash: decision.inputs_hash,
                })
                .collect(),
        };

        let current_era = calendar.era_index_at(state.game_seconds);
        let load: f64 = defs
            .recipes()
            .iter()
            .enumerate()
            .map(|(index, recipe)| {
                let outputs: f64 = recipe.outputs.iter().map(|o| o.amount.to_f64()).sum();
                solution.rates.get(index).copied().unwrap_or(0.0) * outputs
            })
            .sum();
        let regions = RegionsView {
            current_era,
            capacity: Dec::from_f64(state.regions.capacity).format(),
            load: Dec::from_f64(load).format(),
            regions: region_config
                .regions()
                .iter()
                .enumerate()
                .map(|(index, region)| {
                    let unlocked = state.regions.unlocked.contains(&region.id);
                    let previous_unlocked = index == 0
                        || state
                            .regions
                            .unlocked
                            .contains(&region_config.regions()[index - 1].id);
                    RegionView {
                        id: region.id.clone(),
                        name: region.name.clone(),
                        description: region.description.clone(),
                        era_requirement: region.era_requirement,
                        cost: region.cost.format(),
                        production_bonus: percent(region.production_bonus),
                        logistics: Dec::from_f64(region.logistics).format(),
                        unlocked,
                        available: !unlocked
                            && previous_unlocked
                            && current_era >= region.era_requirement,
                    }
                })
                .collect(),
        };

        let archive = ArchiveView {
            total_reports: state.archive.reports.len() as u32,
            total_events: state.archive.events.len() as u32,
            recent_reports: state
                .archive
                .reports
                .iter()
                .rev()
                .take(20)
                .map(|report| report_view(report, defs))
                .collect(),
            recent_events: state
                .archive
                .events
                .iter()
                .rev()
                .take(20)
                .map(|event| ArchiveEventView {
                    at_sec: event.at_sec,
                    year: event.year,
                    kind: event.kind.clone(),
                    message: event.message.clone(),
                })
                .collect(),
            monuments: state
                .archive
                .monuments
                .iter()
                .rev()
                .map(|monument| MonumentView {
                    id: monument.id.clone(),
                    year: monument.year,
                    name: monument.name.clone(),
                    description: monument.description.clone(),
                })
                .collect(),
        };

        Self {
            rev: meta.rev,
            real_time_ms: meta.real_time_ms,
            tick: state.tick,
            game_seconds: state.game_seconds,
            year: date.year,
            month: date.month,
            day: date.day,
            hour: date.hour,
            minute: date.minute,
            era_id: era.id.clone(),
            era_name: era.name.clone(),
            era_index: era.index,
            paused: state.paused,
            speed: state.speed,
            play_seconds: state.play_seconds,
            money: state.money.format(),
            resources,
            buildings,
            alerts,
            chain,
            research,
            market: market_rows,
            orders,
            automation,
            civilization,
            ai,
            regions,
            archive,
            uptime_sec: meta.uptime_sec,
            tick_interval_ms: meta.tick_interval_ms,
            engine_thread: meta.engine_thread.to_string(),
            save: meta.save,
            offline: meta.offline,
            schema_version: STATE_SCHEMA_VERSION,
        }
    }
}

/// 成本文案：`620 资金 · 40 铁锭`。
fn format_cost(defs: &GameDefs, cost: &production::Cost) -> String {
    let mut parts = Vec::new();
    if !cost.money.is_zero() {
        parts.push(format!("{} 资金", cost.money.format()));
    }
    for (res, amount) in &cost.resources {
        let name = defs
            .resource(res)
            .map(|resource| resource.name.as_str())
            .unwrap_or(res.as_str());
        parts.push(format!("{} {name}", amount.format()));
    }
    if parts.is_empty() {
        "免费".to_string()
    } else {
        parts.join(" · ")
    }
}

fn percent(value: f64) -> String {
    format!("{:+.0}%", value * 100.0)
}

fn build_civilization_view(state: &GameState, civ: &CivConfig) -> CivilizationView {
    let level = civ.level_for(state.civilization.lifetime_revenue);
    let next_threshold = civ
        .levels()
        .iter()
        .find(|candidate| candidate.level > level.level)
        .map(|candidate| format!("{} 销售额", candidate.threshold.format()))
        .unwrap_or_else(|| "已满级".to_string());

    let layers = civ
        .layers()
        .iter()
        .map(|layer| PrestigeLayerView {
            id: layer.id.clone(),
            name: layer.name.clone(),
            currency: layer.currency.clone(),
            reward: civilization::preview(state, civ, &layer.id)
                .map(|preview| preview.reward.format())
                .unwrap_or_else(|_| "0".to_string()),
            resets: layer.resets.clone(),
            keeps: layer.keeps.clone(),
        })
        .collect();

    let permanent = civ
        .permanent()
        .iter()
        .map(|upgrade| {
            let owned = state
                .civilization
                .permanent
                .get(&upgrade.id)
                .copied()
                .unwrap_or(0);
            let mut effects = Vec::new();
            if upgrade.production_bonus != 0.0 {
                effects.push(format!("产能 {}/级", percent(upgrade.production_bonus)));
            }
            if upgrade.cost_bonus != 0.0 {
                effects.push(format!("成本 {}/级", percent(upgrade.cost_bonus)));
            }
            if upgrade.market_bonus != 0.0 {
                effects.push(format!("售价 {}/级", percent(upgrade.market_bonus)));
            }
            PermanentView {
                id: upgrade.id.clone(),
                name: upgrade.name.clone(),
                level: owned,
                max_level: upgrade.max_level,
                currency: upgrade.currency.clone(),
                cost: civilization::permanent_next_cost(civ, state, &upgrade.id).format(),
                effect: effects.join(" · "),
            }
        })
        .collect();

    let heritage = civ
        .heritage()
        .iter()
        .map(|item| {
            let mut effects = Vec::new();
            if item.production_bonus != 0.0 {
                effects.push(format!("产能 {}", percent(item.production_bonus)));
            }
            if item.energy_bonus != 0.0 {
                effects.push(format!("发电 {}", percent(item.energy_bonus)));
            }
            if item.market_bonus != 0.0 {
                effects.push(format!("售价 {}", percent(item.market_bonus)));
            }
            if item.cost_bonus != 0.0 {
                effects.push(format!("成本 {}", percent(item.cost_bonus)));
            }
            HeritageView {
                id: item.id.clone(),
                name: item.name.clone(),
                selected: state.civilization.heritage.contains(&item.id),
                effect: effects.join(" · "),
            }
        })
        .collect();

    let history = state
        .civilization
        .history
        .iter()
        .rev()
        .take(5)
        .map(|record| HistoryView {
            layer: record.layer.clone(),
            year: record.year,
            reward: record.reward.format(),
        })
        .collect();

    CivilizationView {
        level: level.level,
        level_name: level.name.clone(),
        production_bonus: percent(level.production_bonus),
        lifetime_revenue: state.civilization.lifetime_revenue.format(),
        next_threshold,
        peak_era: state.civilization.peak_era,
        shards: state.civilization.shards.format(),
        civ_points: state.civilization.civ_points.format(),
        cosmic_points: state.civilization.cosmic_points.format(),
        prestige_count: state.civilization.prestige_count,
        heritage_picks: civ.heritage_picks(),
        layers,
        permanent,
        heritage,
        history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn build_projects_calendar_resources_and_buildings() {
        let config = Config::embedded().expect("config");
        let calendar = Calendar::from_config(config.eras());
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.game_seconds = 600.0; // 第 2 年
        state.set_speed(2.0);
        state.set_amount("iron_ore", Dec::from_u64(150));

        let snapshot = Snapshot::build(
            &state,
            &calendar,
            &config,
            SnapshotMeta {
                rev: 7,
                uptime_sec: 1.5,
                tick_interval_ms: 250,
                real_time_ms: 42,
                engine_thread: "if-engine-test",
                save: SaveStatus {
                    enabled: true,
                    writes: 3,
                    ..SaveStatus::default()
                },
                offline: None,
            },
        );

        assert_eq!(snapshot.rev, 7);
        assert_eq!(snapshot.year, 2);
        assert_eq!(snapshot.era_id, "industrial");
        assert_eq!(snapshot.era_name, "蒸汽工业");
        assert_eq!(snapshot.speed, 2.0);
        assert_eq!(snapshot.save.writes, 3);
        assert_eq!(snapshot.engine_thread, "if-engine-test");
        assert_eq!(snapshot.resources.len(), 7);
        assert_eq!(snapshot.buildings.len(), 8);

        let ore = snapshot
            .resources
            .iter()
            .find(|resource| resource.id == "iron_ore")
            .expect("iron ore");
        assert_eq!(ore.amount, "150");
        // 铁矿全部被冶炼厂吃掉，净速率为 0；煤有结余，趋势向上。
        assert_eq!(ore.trend, "flat");
        let coal = snapshot
            .resources
            .iter()
            .find(|resource| resource.id == "coal")
            .expect("coal");
        assert_eq!(coal.trend, "up");

        let smelter = snapshot
            .buildings
            .iter()
            .find(|building| building.def_id == "smelter")
            .expect("smelter");
        assert_eq!(smelter.count, 1);
        assert_eq!(smelter.level, 1);
        assert!(smelter.build_cost.contains("资金"));

        let steel_mill = snapshot
            .buildings
            .iter()
            .find(|building| building.def_id == "steel_mill")
            .expect("steel mill");
        assert_eq!(steel_mill.count, 0);
        assert_eq!(steel_mill.output_per_sec, "0");
    }
}
