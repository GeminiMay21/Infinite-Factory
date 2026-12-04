//! 游戏状态（纯数据，可整体序列化）。
//!
//! 约束（任务书 §14.2 / 开发计划 §3.2）：
//! - `GameState` 只放数据，不放行为依赖，也不碰文件系统与线程；
//! - 只有一个所有者（引擎线程），其他线程只能读快照；
//! - 存档 = 这个结构 + 版本化信封（见 `save.rs`），字段变更必须升 schema 版本。
//!
//! v2 起加入资金、资源库存与生产建筑；P3 起继续加电网与仓储。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{defs::GameDefs, num::Dec, technology::Modifiers};

/// 允许的时间倍率。锁定集合而不是任意浮点，避免玩家改注册表破坏确定性。
pub const SPEEDS: [f64; 4] = [1.0, 2.0, 5.0, 10.0];

/// 默认倍率。
pub const DEFAULT_SPEED: f64 = 1.0;

/// 新游戏初始资金。
pub const STARTING_MONEY: u64 = 2_000;

/// 判断倍率是否合法。
pub fn is_valid_speed(speed: f64) -> bool {
    SPEEDS.iter().any(|allowed| (*allowed - speed).abs() < 1e-9)
}

/// 把所有倍率收敛到最近的合法值（用于读档容错）。
fn normalize_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        return DEFAULT_SPEED;
    }
    SPEEDS
        .iter()
        .copied()
        .min_by(|a, b| {
            (a - speed)
                .abs()
                .partial_cmp(&(b - speed).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(DEFAULT_SPEED)
}

/// 一座建筑（同一定义的所有副本共享等级，`count` 表示座数）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildingState {
    /// 实例 id（存档内唯一，展示与命令寻址用）。
    pub id: u64,
    pub def_id: String,
    /// 所属区域 id（旧存档默认归入单厂）。
    #[serde(default = "default_region")]
    pub region_id: String,
    #[serde(default = "default_level")]
    pub level: u32,
    #[serde(default = "default_count")]
    pub count: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 默认区域 id（与 `regions.json` 的第一个区域一致）。
pub const DEFAULT_REGION_ID: &str = "factory";

fn default_region() -> String {
    DEFAULT_REGION_ID.to_string()
}

fn default_level() -> u32 {
    1
}

fn default_count() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

/// 研究状态：已研究集合 + 队列 + 当前项进度。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResearchState {
    pub researched: BTreeSet<String>,
    pub queue: Vec<String>,
    /// 当前队首科技已积累的研究时长（游戏秒）。
    pub progress_sec: f64,
}

/// 市场订单：限时、溢价收购指定资源。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketOrder {
    pub id: u64,
    pub res: String,
    pub amount: Dec,
    pub unit_price: Dec,
    pub expires_at_sec: f64,
}

/// 市场状态：每种资源累计卖出量（用于价格衰减）+ 限时订单。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MarketState {
    pub sold: BTreeMap<String, Dec>,
    pub orders: Vec<MarketOrder>,
    pub next_order_id: u64,
    pub next_generation_sec: f64,
}

impl Default for MarketState {
    fn default() -> Self {
        Self {
            sold: BTreeMap::new(),
            orders: Vec::new(),
            next_order_id: 1,
            next_generation_sec: 0.0,
        }
    }
}

fn default_cooldown() -> f64 {
    5.0
}

/// 自动化规则：当资源超过阈值时，把超出部分卖掉。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub id: String,
    pub resource: String,
    pub threshold: Dec,
    #[serde(default = "default_cooldown")]
    pub cooldown_sec: f64,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// 自动化动作审计日志。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationAction {
    pub at_sec: f64,
    pub rule_id: String,
    pub resource: String,
    pub amount: Dec,
    pub total: Dec,
}

const AUTOMATION_LOG_LIMIT: usize = 30;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutomationState {
    pub enabled: bool,
    pub rules: Vec<AutomationRule>,
    /// 规则 id → 上次触发时的游戏秒。
    pub last_run: BTreeMap<String, f64>,
    pub log: Vec<AutomationAction>,
}

impl Default for AutomationState {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: Vec::new(),
            last_run: BTreeMap::new(),
            log: Vec::new(),
        }
    }
}

impl AutomationState {
    /// 追加一条审计日志，只保留最近 N 条。
    pub fn record(&mut self, action: AutomationAction) {
        self.log.push(action);
        if self.log.len() > AUTOMATION_LOG_LIMIT {
            let overflow = self.log.len() - AUTOMATION_LOG_LIMIT;
            self.log.drain(0..overflow);
        }
    }
}

/// 一次转生记录（只增）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrestigeRecord {
    pub layer: String,
    pub at_game_seconds: f64,
    pub reward: Dec,
    pub year: u32,
}

/// 文明状态：累计销售额、等级、转生货币、永久成长与历史。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CivilizationState {
    pub lifetime_revenue: Dec,
    pub level: u32,
    pub peak_era: u32,
    pub shards: Dec,
    pub civ_points: Dec,
    pub cosmic_points: Dec,
    pub prestige_count: u32,
    /// 永久科技 id → 等级。
    pub permanent: BTreeMap<String, u32>,
    /// 已选择的遗产 id。
    pub heritage: Vec<String>,
    pub history: Vec<PrestigeRecord>,
}

impl Default for CivilizationState {
    fn default() -> Self {
        Self {
            lifetime_revenue: Dec::ZERO,
            level: 1,
            peak_era: 0,
            shards: Dec::ZERO,
            civ_points: Dec::ZERO,
            cosmic_points: Dec::ZERO,
            prestige_count: 0,
            permanent: BTreeMap::new(),
            heritage: Vec::new(),
            history: Vec::new(),
        }
    }
}

/// 工业 AI 目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Objective {
    /// 扩张产能：优先建造/升级。
    #[default]
    Growth,
    /// 现金流：卖出超过半仓的资源。
    Cash,
    /// 科研：队列空时研究最便宜的可用科技。
    Research,
}

/// 一次 AI 决策（审计用）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDecision {
    pub at_sec: f64,
    pub objective: Objective,
    pub action: String,
    pub reason: String,
    pub inputs_hash: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AiState {
    pub enabled: bool,
    pub objective: Objective,
    /// 下一次允许决策的游戏秒。
    pub next_decision_sec: f64,
    pub log: Vec<AiDecision>,
}

impl Default for AiState {
    fn default() -> Self {
        Self {
            enabled: false,
            objective: Objective::Growth,
            next_decision_sec: 0.0,
            log: Vec::new(),
        }
    }
}

/// 已解锁区域与物流容量缓存。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RegionState {
    pub unlocked: BTreeSet<String>,
    /// 物流容量（单位/游戏秒），由已解锁区域求和。
    pub capacity: f64,
    /// 区域 id → 产能加成（只作用于本区建筑）。
    pub bonuses: BTreeMap<String, f64>,
}

impl Default for RegionState {
    fn default() -> Self {
        Self {
            unlocked: BTreeSet::new(),
            capacity: 0.0,
            bonuses: BTreeMap::new(),
        }
    }
}

/// 档案事件（只增）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEvent {
    pub at_sec: f64,
    pub year: u32,
    pub kind: String,
    pub message: String,
}

/// 年度报告（只增，一年一份）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualReport {
    pub year: u32,
    pub era: u32,
    pub money: Dec,
    pub revenue: Dec,
    pub produced: BTreeMap<String, Dec>,
    pub prestiges: u32,
}

/// 纪念碑（只增，不可删）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Monument {
    pub id: String,
    pub year: u32,
    pub name: String,
    pub description: String,
}

/// 文明档案：事件流、年度报告、纪念碑与当年累计。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArchiveState {
    pub events: Vec<ArchiveEvent>,
    pub reports: Vec<AnnualReport>,
    pub monuments: Vec<Monument>,
    /// 已生成报告的最后一个年份（1 基）。
    pub last_report_year: u32,
    /// 本年度累计产出。
    pub year_produced: BTreeMap<String, Dec>,
    /// 本年度开始时的累计销售额（用于算年度营收）。
    pub year_revenue_start: Dec,
}

impl Default for ArchiveState {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            reports: Vec::new(),
            monuments: Vec::new(),
            last_report_year: 1,
            year_produced: BTreeMap::new(),
            year_revenue_start: Dec::ZERO,
        }
    }
}

/// 一局游戏的完整状态根。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GameState {
    /// 存档创建时间（Unix 毫秒）。
    pub created_at_ms: u64,

    /// 随机种子。所有随机系统由它派生，保证同种子可复现。
    pub seed: u64,

    /// 游戏时间（游戏秒），唯一时间真值。
    pub game_seconds: f64,

    /// 累计游玩时长（现实秒，含离线补算的时长），用于统计与成就。
    pub play_seconds: f64,

    /// 时间倍率 ∈ `SPEEDS`。
    pub speed: f64,

    /// 暂停：游戏时间不推进，但引擎节拍与快照继续。
    pub paused: bool,

    /// 最后一次心跳/落盘时的现实墙钟（Unix 毫秒）。**只用于离线补算**。
    pub last_seen_wall_ms: u64,

    /// 引擎节拍累计（诊断用，跨存档保留）。
    pub tick: u64,

    /// 资金。
    pub money: Dec,

    /// 资源库存（资源 id → 数量）。负库存不允许存在。
    pub inventory: BTreeMap<String, Dec>,

    /// 生产建筑。
    pub buildings: Vec<BuildingState>,

    /// 下一个建筑实例 id。
    pub next_building_id: u64,

    /// 科技研究状态。
    pub research: ResearchState,

    /// 市场累计卖出量（价格衰减依据）。
    pub market: MarketState,

    /// 自动化规则与审计日志。
    pub automation: AutomationState,

    /// 已研究科技汇总的乘区缓存（读档/研究完成时重算）。
    pub modifiers: Modifiers,

    /// 文明与转生状态。
    pub civilization: CivilizationState,

    /// 工业 AI。
    pub ai: AiState,

    /// 区域与物流。
    pub regions: RegionState,

    /// 文明档案。
    pub archive: ArchiveState,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            created_at_ms: 0,
            seed: 0,
            game_seconds: 0.0,
            play_seconds: 0.0,
            speed: DEFAULT_SPEED,
            paused: false,
            last_seen_wall_ms: 0,
            tick: 0,
            money: Dec::ZERO,
            inventory: BTreeMap::new(),
            buildings: Vec::new(),
            next_building_id: 1,
            research: ResearchState::default(),
            market: MarketState::default(),
            automation: AutomationState::default(),
            modifiers: Modifiers::default(),
            civilization: CivilizationState::default(),
            ai: AiState::default(),
            regions: RegionState::default(),
            archive: ArchiveState::default(),
        }
    }
}

impl GameState {
    /// 新开一局：从第 1 年 1 月 1 日 0 点开始，带初始资金。
    pub fn new(now_wall_ms: u64, seed: u64) -> Self {
        Self {
            created_at_ms: if now_wall_ms == 0 { 1 } else { now_wall_ms },
            seed,
            game_seconds: 0.0,
            play_seconds: 0.0,
            speed: DEFAULT_SPEED,
            paused: false,
            last_seen_wall_ms: now_wall_ms,
            tick: 0,
            money: Dec::from_u64(STARTING_MONEY),
            inventory: BTreeMap::new(),
            buildings: Vec::new(),
            next_building_id: 1,
            research: ResearchState::default(),
            market: MarketState::default(),
            automation: AutomationState::default(),
            modifiers: Modifiers::default(),
            civilization: CivilizationState::default(),
            ai: AiState::default(),
            regions: RegionState::default(),
            archive: ArchiveState::default(),
        }
    }

    /// 新开一局并发放配置里的开局建筑。
    pub fn starter(defs: &GameDefs, now_wall_ms: u64, seed: u64) -> Self {
        let mut state = Self::new(now_wall_ms, seed);
        for start in defs.starting() {
            state.add_building(&start.building, start.count);
        }
        state
    }

    /// 追加建筑（同定义 + 同区域合并座数）。返回实例 id。
    pub fn add_building_in(&mut self, def_id: &str, count: u32, region_id: &str) -> u64 {
        if let Some(existing) = self
            .buildings
            .iter_mut()
            .find(|building| building.def_id == def_id && building.region_id == region_id)
        {
            existing.count = existing.count.saturating_add(count);
            return existing.id;
        }
        let id = self.next_building_id.max(1);
        self.next_building_id = id.saturating_add(1);
        self.buildings.push(BuildingState {
            id,
            def_id: def_id.to_string(),
            region_id: region_id.to_string(),
            level: 1,
            count,
            enabled: true,
        });
        id
    }

    /// 追加建筑到默认区域（兼容旧调用）。
    pub fn add_building(&mut self, def_id: &str, count: u32) -> u64 {
        self.add_building_in(def_id, count, DEFAULT_REGION_ID)
    }

    /// 同一种定义的建筑总座数（可跨区域）。
    pub fn building_total(&self, def_id: &str) -> u32 {
        self.buildings
            .iter()
            .filter(|building| building.def_id == def_id)
            .map(|building| building.count)
            .sum()
    }

    pub fn building(&self, def_id: &str) -> Option<&BuildingState> {
        self.buildings
            .iter()
            .find(|building| building.def_id == def_id)
    }

    pub fn building_mut(&mut self, def_id: &str) -> Option<&mut BuildingState> {
        self.buildings
            .iter_mut()
            .find(|building| building.def_id == def_id)
    }

    /// 资源数量（未记录视为 0）。
    pub fn amount(&self, res: &str) -> Dec {
        self.inventory.get(res).copied().unwrap_or(Dec::ZERO)
    }

    /// 设置资源数量（不做容量/非负检查，调用方负责）。
    pub fn set_amount(&mut self, res: &str, amount: Dec) {
        self.inventory.insert(res.to_string(), amount);
    }

    /// 推进一个节拍。
    ///
    /// - `dt`：现实秒。非有限值或非正数直接忽略，避免污染状态。
    /// - 暂停时游戏时间不推进，`play_seconds` 也不计（暂停不算游玩）。
    pub fn advance(&mut self, dt: f64) {
        if self.paused || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let scaled = dt * self.speed;
        if !scaled.is_finite() || scaled < 0.0 {
            return;
        }
        self.game_seconds += scaled;
        self.play_seconds += dt;
    }

    /// 设置倍率。返回是否被接受（非法值原样拒绝）。
    pub fn set_speed(&mut self, speed: f64) -> bool {
        if is_valid_speed(speed) {
            self.speed = speed;
            true
        } else {
            false
        }
    }

    /// 读取时的容错修正。返回是否发生了修正。
    ///
    /// 存档是外部输入（可能被手改、可能来自旧版本），所以加载后必须清洗：
    /// 时间不能为负/NaN，倍率必须在白名单内，库存不能为负。
    pub fn sanitize(&mut self) -> bool {
        let mut changed = false;
        if !self.game_seconds.is_finite() || self.game_seconds < 0.0 {
            self.game_seconds = 0.0;
            changed = true;
        }
        if !self.play_seconds.is_finite() || self.play_seconds < 0.0 {
            self.play_seconds = 0.0;
            changed = true;
        }
        if !is_valid_speed(self.speed) {
            self.speed = normalize_speed(self.speed);
            changed = true;
        }
        if self.last_seen_wall_ms > i64::MAX as u64 {
            self.last_seen_wall_ms = 0;
            changed = true;
        }
        if !self.money.is_zero() && (self.money < Dec::ZERO || !self.money.mantissa().is_finite()) {
            self.money = Dec::ZERO;
            changed = true;
        }
        for amount in self.inventory.values_mut() {
            if *amount < Dec::ZERO || !amount.mantissa().is_finite() {
                *amount = Dec::ZERO;
                changed = true;
            }
        }
        for building in &mut self.buildings {
            if building.level == 0 {
                building.level = 1;
                changed = true;
            }
            if building.count == 0 {
                building.count = 1;
                changed = true;
            }
        }
        let max_id = self
            .buildings
            .iter()
            .map(|building| building.id)
            .max()
            .unwrap_or(0);
        if self.next_building_id <= max_id {
            self.next_building_id = max_id + 1;
            changed = true;
        }
        if !self.research.progress_sec.is_finite() || self.research.progress_sec < 0.0 {
            self.research.progress_sec = 0.0;
            changed = true;
        }
        for sold in self.market.sold.values_mut() {
            if *sold < Dec::ZERO || !sold.mantissa().is_finite() {
                *sold = Dec::ZERO;
                changed = true;
            }
        }
        let before_orders = self.market.orders.len();
        self.market.orders.retain(|order| {
            order.amount > Dec::ZERO
                && order.unit_price > Dec::ZERO
                && order.expires_at_sec.is_finite()
                && order.expires_at_sec > 0.0
                && !order.res.trim().is_empty()
        });
        if self.market.orders.len() != before_orders {
            changed = true;
        }
        let max_order = self
            .market
            .orders
            .iter()
            .map(|order| order.id)
            .max()
            .unwrap_or(0);
        if self.market.next_order_id <= max_order {
            self.market.next_order_id = max_order + 1;
            changed = true;
        }
        if self.market.next_generation_sec < 0.0 || !self.market.next_generation_sec.is_finite() {
            self.market.next_generation_sec = 0.0;
            changed = true;
        }
        for rule in &mut self.automation.rules {
            if rule.threshold < Dec::ZERO {
                rule.threshold = Dec::ZERO;
                changed = true;
            }
            if !rule.cooldown_sec.is_finite() || rule.cooldown_sec < 0.0 {
                rule.cooldown_sec = default_cooldown();
                changed = true;
            }
        }
        if self.automation.log.len() > AUTOMATION_LOG_LIMIT {
            let overflow = self.automation.log.len() - AUTOMATION_LOG_LIMIT;
            self.automation.log.drain(0..overflow);
            changed = true;
        }
        if self.civilization.level == 0 {
            self.civilization.level = 1;
            changed = true;
        }
        if self.civilization.lifetime_revenue < Dec::ZERO {
            self.civilization.lifetime_revenue = Dec::ZERO;
            changed = true;
        }
        for wallet in [
            &mut self.civilization.shards,
            &mut self.civilization.civ_points,
            &mut self.civilization.cosmic_points,
        ] {
            if *wallet < Dec::ZERO || !wallet.mantissa().is_finite() {
                *wallet = Dec::ZERO;
                changed = true;
            }
        }
        if !self.ai.next_decision_sec.is_finite() || self.ai.next_decision_sec < 0.0 {
            self.ai.next_decision_sec = 0.0;
            changed = true;
        }
        if self.ai.log.len() > 30 {
            let overflow = self.ai.log.len() - 30;
            self.ai.log.drain(0..overflow);
            changed = true;
        }
        if !self.regions.capacity.is_finite() || self.regions.capacity < 0.0 {
            self.regions.capacity = 0.0;
            changed = true;
        }
        if self.archive.last_report_year == 0 {
            self.archive.last_report_year = 1;
            changed = true;
        }
        for report in &mut self.archive.reports {
            if report.year == 0 {
                report.year = 1;
                changed = true;
            }
        }
        changed
    }

    /// 严格校验，用于存档加载的最终闸门。
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.game_seconds.is_finite() || self.game_seconds < 0.0 {
            return Err("gameSeconds 非法");
        }
        if !self.play_seconds.is_finite() || self.play_seconds < 0.0 {
            return Err("playSeconds 非法");
        }
        if !is_valid_speed(self.speed) {
            return Err("speed 不在白名单内");
        }
        if self.created_at_ms > i64::MAX as u64 || self.last_seen_wall_ms > i64::MAX as u64 {
            return Err("时间戳超出范围");
        }
        if !self.money.mantissa().is_finite() || self.money < Dec::ZERO {
            return Err("money 非法");
        }
        for (res, amount) in &self.inventory {
            if res.trim().is_empty() {
                return Err("inventory 中存在空资源 id");
            }
            if !amount.mantissa().is_finite() || *amount < Dec::ZERO {
                return Err("库存数量非法");
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for building in &self.buildings {
            if building.id == 0 || !ids.insert(building.id) {
                return Err("建筑实例 id 重复或为 0");
            }
            if building.def_id.trim().is_empty() {
                return Err("建筑缺少定义 id");
            }
            if building.level == 0 || building.count == 0 {
                return Err("建筑等级或数量为 0");
            }
        }
        if !self.research.progress_sec.is_finite() || self.research.progress_sec < 0.0 {
            return Err("研究进度非法");
        }
        if self
            .research
            .queue
            .iter()
            .chain(self.research.researched.iter())
            .any(|id| id.trim().is_empty())
        {
            return Err("科技 id 为空");
        }
        for (res, sold) in &self.market.sold {
            if res.trim().is_empty() {
                return Err("市场记录存在空资源 id");
            }
            if !sold.mantissa().is_finite() || *sold < Dec::ZERO {
                return Err("累计卖出量非法");
            }
        }
        let mut order_ids = std::collections::BTreeSet::new();
        for order in &self.market.orders {
            if order.id == 0 || !order_ids.insert(order.id) {
                return Err("市场订单 id 重复或为 0");
            }
            if order.res.trim().is_empty()
                || order.amount <= Dec::ZERO
                || order.unit_price <= Dec::ZERO
            {
                return Err("市场订单内容非法");
            }
            if !order.expires_at_sec.is_finite() || order.expires_at_sec <= 0.0 {
                return Err("市场订单过期时间非法");
            }
        }
        if self.market.next_order_id == 0 {
            return Err("市场订单序号非法");
        }
        for rule in &self.automation.rules {
            if rule.id.trim().is_empty() || rule.resource.trim().is_empty() {
                return Err("自动化规则缺少 id 或资源");
            }
            if rule.threshold < Dec::ZERO
                || !rule.cooldown_sec.is_finite()
                || rule.cooldown_sec < 0.0
            {
                return Err("自动化规则阈值/冷却非法");
            }
        }
        if !self.modifiers.production.is_finite()
            || !self.modifiers.energy.is_finite()
            || !self.modifiers.market.is_finite()
            || !self.modifiers.cost.is_finite()
        {
            return Err("乘区缓存非法");
        }
        if self.civilization.level == 0
            || !self.civilization.lifetime_revenue.mantissa().is_finite()
            || self.civilization.lifetime_revenue < Dec::ZERO
        {
            return Err("文明状态非法");
        }
        for record in &self.civilization.history {
            if record.layer.trim().is_empty() {
                return Err("转生记录缺少层 id");
            }
        }
        if !self.ai.next_decision_sec.is_finite() || self.ai.next_decision_sec < 0.0 {
            return Err("AI 决策时间非法");
        }
        if !self.regions.capacity.is_finite() || self.regions.capacity < 0.0 {
            return Err("物流容量非法");
        }
        for report in &self.archive.reports {
            if report.year == 0 {
                return Err("年度报告年份非法");
            }
        }
        for monument in &self.archive.monuments {
            if monument.id.trim().is_empty() || monument.name.trim().is_empty() {
                return Err("纪念碑缺少 id 或名称");
            }
        }
        Ok(())
    }

    /// 按日历算出的当前年份（1 基）。
    pub fn year(&self, calendar: &crate::calendar::Calendar) -> u32 {
        calendar.year_at(self.game_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn advance_accumulates_by_speed() {
        let mut state = GameState::new(1_000, 7);
        state.set_speed(5.0);
        state.advance(2.0);
        assert!((state.game_seconds - 10.0).abs() < 1e-9);
        assert!((state.play_seconds - 2.0).abs() < 1e-9);
    }

    #[test]
    fn pause_freezes_game_time() {
        let mut state = GameState::new(1_000, 7);
        state.paused = true;
        state.advance(1.0);
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.play_seconds, 0.0);
    }

    #[test]
    fn advance_ignores_invalid_input() {
        let mut state = GameState::new(1_000, 7);
        state.advance(-1.0);
        state.advance(f64::NAN);
        state.advance(0.0);
        assert_eq!(state.game_seconds, 0.0);
    }

    #[test]
    fn only_whitelisted_speeds_are_accepted() {
        let mut state = GameState::default();
        assert!(state.set_speed(2.0));
        assert!((state.speed - 2.0).abs() < 1e-9);
        assert!(!state.set_speed(3.0));
        assert!(!state.set_speed(f64::NAN));
        assert!((state.speed - 2.0).abs() < 1e-9);
    }

    #[test]
    fn sanitize_repairs_hostile_values() {
        let mut state = GameState {
            game_seconds: -5.0,
            play_seconds: f64::NAN,
            speed: 3.7,
            money: Dec::from_i64(-1),
            ..GameState::default()
        };
        state.inventory.insert("ore".into(), Dec::from_i64(-3));
        assert!(state.sanitize());
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.play_seconds, 0.0);
        assert!(is_valid_speed(state.speed));
        assert_eq!(state.money, Dec::ZERO);
        assert_eq!(state.amount("ore"), Dec::ZERO);
        assert!(state.validate().is_ok());
    }

    #[test]
    fn new_state_starts_with_money_and_epoch() {
        let state = GameState::new(1234, 42);
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.created_at_ms, 1234);
        assert_eq!(state.seed, 42);
        assert_eq!(state.speed, DEFAULT_SPEED);
        assert!(!state.paused);
        assert_eq!(state.money, Dec::from_u64(STARTING_MONEY));
        assert!(state.buildings.is_empty());
    }

    #[test]
    fn starter_grants_configured_buildings() {
        let config = Config::embedded().expect("config");
        let state = GameState::starter(config.defs(), 1_000, 1);
        assert_eq!(state.buildings.len(), 4);
        assert_eq!(state.building("iron_mine").map(|b| b.count), Some(1));
        assert_eq!(state.building("smelter").map(|b| b.level), Some(1));
        assert!(state.validate().is_ok());
    }

    #[test]
    fn add_building_merges_same_definition() {
        let mut state = GameState::new(1_000, 1);
        let first = state.add_building("iron_mine", 1);
        let second = state.add_building("iron_mine", 2);
        assert_eq!(first, second);
        assert_eq!(state.building("iron_mine").unwrap().count, 3);
        assert_eq!(state.buildings.len(), 1);
    }

    #[test]
    fn negative_money_is_invalid() {
        let mut state = GameState::new(1_000, 1);
        state.money = Dec::from_i64(-5);
        assert!(state.validate().is_err());
    }

    #[test]
    fn duplicate_building_ids_are_invalid() {
        let mut state = GameState::new(1_000, 1);
        state.add_building("a", 1);
        let mut duplicate = state.buildings[0].clone();
        duplicate.def_id = "b".into();
        state.buildings.push(duplicate);
        assert!(state.validate().is_err());
    }
}
