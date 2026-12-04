//! 生产求解与推进（P2 版）。
//!
//! ## 模型
//!
//! 每个配方以「循环/游戏秒」为速率。求解按 `defs.order()`（拓扑序）从上游到下游：
//!
//! ```text
//! 速率(配方) = min(产能速率, 每项输入的可持续供给 / 输入量, 仓储余量约束)
//! 供给(资源) = Σ 上游已解出速率 × 产出量
//! ```
//!
//! 然后按「事件边界」积分：
//!
//! - 计算每种资源的净速率（产出 − 消耗）；
//! - 求出最近的「某资源触底/触顶」时刻；
//! - 推进到该时刻，重新求解，直到走完 `dt`。
//!
//! 这样离线推进与在线逐拍推进走的是**同一段代码、同一组速率**，
//! 只要没有事件穿过拍边界，两者结果完全一致（测试断言 1e-9 相对误差）。
//!
//! ## P2 的已知简化
//!
//! - 一个资源只允许一个消耗方（配方图是树而不是网），多消耗方的比例分配留给 P3；
//! - 库存是「缓冲展示」，P3 接入仓储约束与瓶颈分析；
//! - 没有电网，缺电降载留给 P3。

use std::{collections::BTreeMap, fmt};

use serde::Serialize;

use crate::{
    defs::{BuildingDef, GameDefs, RecipeDef},
    num::Dec,
    state::GameState,
};

/// 速率/事件的数值下限。
const EPSILON: f64 = 1e-9;
/// 比例分配的最大迭代轮数（浅 DAG，12 轮足够收敛）。
const MAX_SOLVE_ITERATIONS: usize = 12;
/// 单次 `advance` 允许的最大事件分段数，超出后退化为一次大步并标记。
pub const MAX_SEGMENTS: u32 = 4096;
/// 单段最小前进量，防止浮点贴边导致空转。
const MIN_STEP: f64 = 1e-6;

impl StepReport {
    /// 把另一份账本并入（离线按年切块时用）。
    pub fn merge(&mut self, other: StepReport) {
        for (resource, amount) in other.produced {
            let entry = self.produced.entry(resource).or_insert(Dec::ZERO);
            *entry = *entry + amount;
        }
        for (resource, amount) in other.consumed {
            let entry = self.consumed.entry(resource).or_insert(Dec::ZERO);
            *entry = *entry + amount;
        }
        for (resource, amount) in other.wasted {
            let entry = self.wasted.entry(resource).or_insert(Dec::ZERO);
            *entry = *entry + amount;
        }
        self.segments = self.segments.saturating_add(other.segments);
        self.capped |= other.capped;
    }
}

/// 一次推进的守恒账本。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepReport {
    /// 资源 id → 产出量。
    pub produced: BTreeMap<String, Dec>,
    /// 资源 id → 消耗量。
    pub consumed: BTreeMap<String, Dec>,
    /// 资源 id → 因仓储满载被丢弃的量。
    pub wasted: BTreeMap<String, Dec>,
    /// 实际使用的事件分段数。
    pub segments: u32,
    /// 段数超限，已退化为一次大步积分（宁可慢，不可错）。
    pub capped: bool,
}

/// 生产/经济操作的错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductionError {
    /// 对应开发计划 §4.5 的错误码。
    pub code: &'static str,
    pub message: String,
}

impl ProductionError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ProductionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for ProductionError {}

/// 建造/升级成本。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cost {
    pub money: Dec,
    pub resources: Vec<(String, Dec)>,
}

/// 等级系数：`1 + 0.08·(level-1)`，50 级时约 4.92 倍。
pub fn level_factor(level: u32) -> f64 {
    1.0 + 0.08 * f64::from(level.saturating_sub(1))
}

/// 建造第 `existing + 1` 座的成本（座数越多越贵）。
pub fn build_cost(def: &BuildingDef, existing: u32, cost_multiplier: f64) -> Cost {
    let factor = def.upgrade_ratio.powi(existing as i32) * cost_multiplier;
    scale_cost(def, factor)
}

/// 从 `level` 升到 `level + 1` 的成本。
pub fn upgrade_cost(def: &BuildingDef, level: u32, cost_multiplier: f64) -> Cost {
    // 升级比造新楼更贵：1.5 × ratio^(level-1)。
    let factor = 1.5 * def.upgrade_ratio.powi(level.saturating_sub(1) as i32) * cost_multiplier;
    scale_cost(def, factor)
}

fn scale_cost(def: &BuildingDef, factor: f64) -> Cost {
    let factor = Dec::from_f64(factor);
    Cost {
        money: def.money_cost * factor,
        resources: def
            .resource_costs
            .iter()
            .map(|cost| (cost.res.clone(), cost.amount * factor))
            .collect(),
    }
}

/// 建造建筑。成功返回实例 id。
pub fn try_build(
    state: &mut GameState,
    defs: &GameDefs,
    def_id: &str,
    count: u32,
) -> Result<u64, ProductionError> {
    try_build_in(state, defs, def_id, count, None)
}

/// 在指定区域建造（`region_id = None` 表示默认区域）。
pub fn try_build_in(
    state: &mut GameState,
    defs: &GameDefs,
    def_id: &str,
    count: u32,
    region_id: Option<&str>,
) -> Result<u64, ProductionError> {
    let def = defs
        .building(def_id)
        .ok_or_else(|| ProductionError::new("E_INVALID", format!("未知建筑：{def_id}")))?;
    if count == 0 {
        return Err(ProductionError::new("E_INVALID", "建造数量必须大于 0"));
    }

    let existing = state.building_total(def_id);
    if existing.saturating_add(count) > def.max_count {
        return Err(ProductionError::new(
            "E_CAPACITY",
            format!(
                "{} 最多建造 {} 座（当前 {}）",
                def.name, def.max_count, existing
            ),
        ));
    }

    let mut total = Cost::default();
    for index in 0..count {
        let cost = build_cost(def, existing + index, state.modifiers.cost_multiplier());
        total.money = total.money + cost.money;
        for (res, amount) in cost.resources {
            add_cost(&mut total.resources, &res, amount);
        }
    }

    charge(state, &total)?;
    let region = region_id
        .map(|region| region.to_string())
        .unwrap_or_else(|| crate::state::DEFAULT_REGION_ID.to_string());
    Ok(state.add_building_in(def_id, count, &region))
}

/// 升级建筑（同一座建筑的所有副本共享等级）。
pub fn try_upgrade(
    state: &mut GameState,
    defs: &GameDefs,
    def_id: &str,
) -> Result<u32, ProductionError> {
    let def = defs
        .building(def_id)
        .ok_or_else(|| ProductionError::new("E_INVALID", format!("未知建筑：{def_id}")))?;
    let level = state
        .building(def_id)
        .ok_or_else(|| ProductionError::new("E_INVALID", format!("尚未建造：{def_id}")))?
        .level;
    if level >= def.max_level {
        return Err(ProductionError::new(
            "E_CAPACITY",
            format!("{} 已达等级上限 {}", def.name, def.max_level),
        ));
    }

    let cost = upgrade_cost(def, level, state.modifiers.cost_multiplier());
    charge(state, &cost)?;

    let next_level = level + 1;
    for building in state
        .buildings
        .iter_mut()
        .filter(|building| building.def_id == def_id)
    {
        building.level = next_level;
    }
    Ok(next_level)
}

/// 启用/停用建筑（同定义的所有区域实例一起切换）。返回是否生效。
pub fn try_toggle(state: &mut GameState, def_id: &str, enabled: bool) -> bool {
    let mut found = false;
    for building in state
        .buildings
        .iter_mut()
        .filter(|building| building.def_id == def_id)
    {
        building.enabled = enabled;
        found = true;
    }
    found
}

fn add_cost(costs: &mut Vec<(String, Dec)>, res: &str, amount: Dec) {
    if let Some(entry) = costs.iter_mut().find(|(id, _)| id == res) {
        entry.1 = entry.1 + amount;
    } else {
        costs.push((res.to_string(), amount));
    }
}

fn charge(state: &mut GameState, cost: &Cost) -> Result<(), ProductionError> {
    if state.money < cost.money {
        return Err(ProductionError::new(
            "E_FUNDS",
            format!(
                "资金不足：需要 {}，现有 {}",
                cost.money.format(),
                state.money.format()
            ),
        ));
    }
    for (res, amount) in &cost.resources {
        let have = state.amount(res);
        if have < *amount {
            return Err(ProductionError::new(
                "E_MATERIAL",
                format!(
                    "{} 不足：需要 {}，现有 {}",
                    res,
                    amount.format(),
                    have.format()
                ),
            ));
        }
    }

    state.money = state.money - cost.money;
    for (res, amount) in &cost.resources {
        let next = state.amount(res) - *amount;
        state.set_amount(res, next.max(Dec::ZERO));
    }
    Ok(())
}

/// 建筑当前产能（循环/游戏秒）。只统计启用中的建筑。
pub fn capacity_rate(state: &GameState, defs: &GameDefs, recipe: &RecipeDef) -> f64 {
    let mut total = 0.0;
    for building in &state.buildings {
        if !building.enabled {
            continue;
        }
        let Some(def) = defs.building(&building.def_id) else {
            continue;
        };
        if def.recipe != recipe.id {
            continue;
        }
        // 区域加成只作用于本区建筑（区域是"在哪里生产"，不是全局科技）。
        let region_bonus = state
            .regions
            .bonuses
            .get(&building.region_id)
            .copied()
            .unwrap_or(0.0)
            .max(-0.95);
        total += f64::from(building.count) * level_factor(building.level) * (1.0 + region_bonus)
            / recipe.cycle_sec;
    }

    // 科技/文明乘区是全局的；发电配方再吃能源加成。
    let mut multiplier = state.modifiers.production_multiplier();
    if recipe.outputs.iter().any(|output| output.res == "power") {
        multiplier *= state.modifiers.energy_multiplier();
    }
    (total * multiplier).max(0.0)
}

/// 速率归因：这条产线被什么卡住了。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Limit {
    /// 被某项输入卡住（原料或电力）。
    Resource(String),
    /// 产出已经满仓。
    Storage,
    /// 没有可执行该配方的建筑。
    NoBuilding,
}

/// 一次求解的完整结果。
#[derive(Debug, Clone, PartialEq)]
pub struct Solution {
    /// 每条配方的速率（循环/游戏秒），下标与 `defs.recipes()` 对齐。
    pub rates: Vec<f64>,
    /// 每条配方的产能上限（不含输入/仓储约束）。
    pub capacities: Vec<f64>,
    /// 每条配方被什么卡住；未受限为 `None`。
    pub limited_by: Vec<Option<Limit>>,
    /// 是否因为物流容量不足被整体降载。
    pub logistics_limited: bool,
}

/// 库存折算成速率的视界：1 秒。
///
/// 库存永远可以直接消耗，但只在"不到 1 秒用量"时才会限制速率。这样：
/// - 满仓导致上游停产时，下游仍能靠库存继续干活（而不是一起停摆）；
/// - 库存见底时，速率自然收敛到上游供给率，事件循环不会来回抖动。
const BUFFER_HORIZON: f64 = 1.0;

/// 求解当前状态下每条配方的速率（循环/游戏秒）。
///
/// 多消耗方按**比例分配**：同一种资源被多条产线争用时，按各自需求等比缩放。
/// 迭代若干轮收敛（配方图是浅 DAG，12 轮足够），结果对同一状态确定。
pub fn solve(state: &GameState, defs: &GameDefs) -> Solution {
    let recipes = defs.recipes();
    let capacities: Vec<f64> = recipes
        .iter()
        .map(|recipe| capacity_rate(state, defs, recipe))
        .collect();
    let mut rates = capacities.clone();

    // 产出满仓的产线直接停产（不把产能算成白扔），下游改吃库存。
    for (index, recipe) in recipes.iter().enumerate() {
        if rates[index] <= 0.0 {
            continue;
        }
        let full = recipe.outputs.iter().any(|output| {
            let capacity = defs.capacity(&output.res);
            !capacity.is_zero() && state.amount(&output.res) >= capacity
        });
        if full {
            rates[index] = 0.0;
        }
    }

    for _ in 0..MAX_SOLVE_ITERATIONS {
        let produced = produced_rates(defs, &rates);
        let mut next = rates.clone();
        let mut changed = false;

        for (index, recipe) in recipes.iter().enumerate() {
            if capacities[index] <= 0.0 || rates[index] <= 0.0 {
                continue;
            }

            let mut scale = 1.0f64;
            for input in &recipe.inputs {
                let quantity = input.amount.to_f64();
                if quantity <= 0.0 {
                    continue;
                }
                let demand = demanded_rate(defs, &rates, &input.res);
                if demand <= EPSILON {
                    continue;
                }
                let supply = produced.get(input.res.as_str()).copied().unwrap_or(0.0)
                    + state.amount(&input.res).to_f64() / BUFFER_HORIZON;
                if supply < demand {
                    scale = scale.min(supply / demand);
                }
            }

            let target = (rates[index] * scale).min(capacities[index]);
            if (target - rates[index]).abs() > EPSILON {
                next[index] = target;
                changed = true;
            }
        }

        rates = next;
        if !changed {
            break;
        }
    }

    let limited_by = attribute_limits(state, defs, &rates, &capacities);

    // 物流容量是全局硬上限：所有产线的总产出速率超过它时，整体按比例降载。
    let total_output: f64 = recipes
        .iter()
        .enumerate()
        .map(|(index, recipe)| {
            let outputs: f64 = recipe.outputs.iter().map(|o| o.amount.to_f64()).sum();
            rates[index] * outputs
        })
        .sum();
    let capacity = state.regions.capacity;
    let logistics_limited = capacity > 0.0 && total_output > capacity + EPSILON;
    if logistics_limited {
        let scale = capacity / total_output;
        for rate in &mut rates {
            *rate *= scale;
        }
    }

    Solution {
        rates,
        capacities,
        limited_by,
        logistics_limited,
    }
}

/// 便捷入口：只要速率。
pub fn solve_rates(state: &GameState, defs: &GameDefs) -> Vec<f64> {
    solve(state, defs).rates
}

/// 所有产线的产出速率（单位/游戏秒）。
fn produced_rates<'a>(defs: &'a GameDefs, rates: &[f64]) -> BTreeMap<&'a str, f64> {
    let mut produced: BTreeMap<&str, f64> = BTreeMap::new();
    for (index, recipe) in defs.recipes().iter().enumerate() {
        let rate = rates.get(index).copied().unwrap_or(0.0);
        for output in &recipe.outputs {
            *produced.entry(output.res.as_str()).or_insert(0.0) += rate * output.amount.to_f64();
        }
    }
    produced
}

/// 某资源的合计需求速率（单位/游戏秒）。
fn demanded_rate(defs: &GameDefs, rates: &[f64], resource: &str) -> f64 {
    let mut demand = 0.0;
    for (index, recipe) in defs.recipes().iter().enumerate() {
        let rate = rates.get(index).copied().unwrap_or(0.0);
        for input in &recipe.inputs {
            if input.res == resource {
                demand += rate * input.amount.to_f64();
            }
        }
    }
    demand
}

/// 事后归因：每条没跑满产能的产线，到底被什么卡住。
///
/// 归因用**产能需求**而不是当前速率：当整条链都停摆时，当前需求也是 0，
/// 只有按"如果满负荷需要多少"才能找出真正短缺的那项资源。
fn attribute_limits<'a>(
    state: &GameState,
    defs: &'a GameDefs,
    rates: &[f64],
    capacities: &[f64],
) -> Vec<Option<Limit>> {
    let produced = produced_rates(defs, rates);
    let mut limits = vec![None; defs.recipes().len()];

    let storage_full: Vec<bool> = defs
        .recipes()
        .iter()
        .map(|recipe| {
            recipe.outputs.iter().any(|output| {
                let capacity = defs.capacity(&output.res);
                !capacity.is_zero() && state.amount(&output.res) >= capacity
            })
        })
        .collect();

    // 满负荷时每种资源的合计需求。
    let potential_demand = |resource: &str| -> f64 {
        let mut total = 0.0;
        for (index, recipe) in defs.recipes().iter().enumerate() {
            if capacities[index] <= 0.0 || storage_full[index] {
                continue;
            }
            for input in &recipe.inputs {
                if input.res == resource {
                    total += capacities[index] * input.amount.to_f64();
                }
            }
        }
        total
    };

    for (index, _recipe) in defs.recipes().iter().enumerate() {
        if capacities[index] <= 0.0 {
            limits[index] = Some(Limit::NoBuilding);
            continue;
        }
        if rates[index] + EPSILON >= capacities[index] {
            continue;
        }
        if storage_full[index] {
            limits[index] = Some(Limit::Storage);
            continue;
        }

        let mut worst: Option<(f64, &'a str)> = None;
        for input in &defs.recipes()[index].inputs {
            let demand = potential_demand(input.res.as_str());
            if demand <= EPSILON {
                continue;
            }
            let supply = produced.get(input.res.as_str()).copied().unwrap_or(0.0)
                + state.amount(&input.res).to_f64() / BUFFER_HORIZON;
            let factor = supply / demand;
            if factor < 0.999 {
                worst = Some(match worst {
                    Some((current, current_res)) if current <= factor => (current, current_res),
                    _ => (factor, input.res.as_str()),
                });
            }
        }
        if let Some((_, resource)) = worst {
            limits[index] = Some(Limit::Resource(resource.to_string()));
        }
    }

    limits
}

/// 各资源的净速率（单位/游戏秒），用于 UI 趋势与事件计算。
pub fn net_rates(defs: &GameDefs, rates: &[f64]) -> BTreeMap<String, f64> {
    let mut net: BTreeMap<String, f64> = BTreeMap::new();
    for (index, recipe) in defs.recipes().iter().enumerate() {
        let rate = rates.get(index).copied().unwrap_or(0.0);
        for input in &recipe.inputs {
            *net.entry(input.res.clone()).or_insert(0.0) -= rate * input.amount.to_f64();
        }
        for output in &recipe.outputs {
            *net.entry(output.res.clone()).or_insert(0.0) += rate * output.amount.to_f64();
        }
    }
    net
}

/// 下一个约束变化（某资源触底或触顶）的时刻，单位：游戏秒。
fn next_event(state: &GameState, defs: &GameDefs, rates: &[f64]) -> Option<f64> {
    let net = net_rates(defs, rates);
    let mut best: Option<f64> = None;

    for (res, rate) in net {
        if rate.abs() <= EPSILON {
            continue;
        }
        let amount = state.amount(&res).to_f64();
        let capacity = defs.capacity(&res).to_f64();
        let candidate = if rate < 0.0 {
            amount / -rate
        } else {
            let room = capacity - amount;
            if room <= 0.0 {
                0.0
            } else {
                room / rate
            }
        };
        if candidate.is_finite() && candidate >= 0.0 {
            best = Some(match best {
                Some(current) => current.min(candidate),
                None => candidate,
            });
        }
    }

    best
}

/// 按固定速率推进 `dt`，并保证不越过 0/容量边界。
fn apply_segment(
    state: &mut GameState,
    defs: &GameDefs,
    rates: &[f64],
    dt: f64,
    report: &mut StepReport,
) {
    if dt <= 0.0 {
        return;
    }
    for (index, recipe) in defs.recipes().iter().enumerate() {
        let rate = rates.get(index).copied().unwrap_or(0.0);
        if rate <= 0.0 {
            continue;
        }
        let mut cycles = rate * dt;

        // 输入限制：不能消耗超过库存。
        for input in &recipe.inputs {
            let quantity = input.amount.to_f64();
            if quantity > 0.0 {
                cycles = cycles.min(state.amount(&input.res).to_f64() / quantity);
            }
        }
        // 输出限制：不能超过仓储上限。
        for output in &recipe.outputs {
            let capacity = defs.capacity(&output.res).to_f64();
            let room = capacity - state.amount(&output.res).to_f64();
            let quantity = output.amount.to_f64();
            if quantity > 0.0 {
                cycles = cycles.min((room.max(0.0)) / quantity);
            }
        }

        if cycles <= EPSILON {
            continue;
        }
        let cycles = Dec::from_f64(cycles);

        for input in &recipe.inputs {
            let amount = input.amount * cycles;
            let next = (state.amount(&input.res) - amount).max(Dec::ZERO);
            state.set_amount(&input.res, next);
            let entry = report
                .consumed
                .entry(input.res.clone())
                .or_insert(Dec::ZERO);
            *entry = *entry + amount;
        }

        for output in &recipe.outputs {
            let amount = output.amount * cycles;
            let capacity = defs.capacity(&output.res);
            let current = state.amount(&output.res);
            let next = current + amount;
            if !capacity.is_zero() && next > capacity {
                let accepted = (capacity - current).max(Dec::ZERO);
                state.set_amount(&output.res, capacity);
                let wasted = amount - accepted;
                let entry = report.wasted.entry(output.res.clone()).or_insert(Dec::ZERO);
                *entry = *entry + wasted;
                let produced = report
                    .produced
                    .entry(output.res.clone())
                    .or_insert(Dec::ZERO);
                *produced = *produced + amount;
            } else {
                state.set_amount(&output.res, next);
                let entry = report
                    .produced
                    .entry(output.res.clone())
                    .or_insert(Dec::ZERO);
                *entry = *entry + amount;
            }
        }
    }
}

/// 推进 `dt` 游戏秒的生产。
///
/// 在线（`dt ≈ 0.25s`）与离线（`dt` 可达数小时）走同一条路径：
/// 求解 → 跳到最近事件 → 重解，直到走完。
pub fn advance(state: &mut GameState, defs: &GameDefs, dt: f64) -> StepReport {
    let mut report = StepReport::default();
    if defs.recipes().is_empty() || !dt.is_finite() || dt <= 0.0 {
        return report;
    }

    let mut remaining = dt;
    while remaining > EPSILON && report.segments < MAX_SEGMENTS {
        let rates = solve_rates(state, defs);
        let event = next_event(state, defs, &rates);
        // 太近的事件（浮点贴边）不平分，直接在整段里用当前速率推进；
        // 下一拍会重新求解，不会累积误差。
        let step = match event {
            Some(seconds) if seconds > MIN_STEP && seconds < remaining => seconds,
            _ => remaining,
        };

        apply_segment(state, defs, &rates, step, &mut report);
        report.segments += 1;
        remaining -= step;
    }

    if remaining > EPSILON {
        // 段数超限：用当前速率一次推进到底，宁可精度差一点也不丢时间。
        let rates = solve_rates(state, defs);
        apply_segment(state, defs, &rates, remaining, &mut report);
        report.capped = true;
        report.segments += 1;
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn config() -> Config {
        Config::embedded().expect("embedded config")
    }

    fn starter_state() -> (GameState, Config) {
        let config = config();
        let state = GameState::starter(config.defs(), 1_000, 1);
        (state, config)
    }

    #[test]
    fn starter_chain_produces_at_expected_rates() {
        let (mut state, config) = starter_state();
        let defs = config.defs();

        // 铁矿场 1 座：1/2s = 0.5 矿/秒
        // 煤矿场 1 座：1/3s ≈ 0.333 煤/秒
        // 冶炼厂 1 座：1/4s = 0.25 循环/秒，需要 0.5 矿 + 0.25 煤/秒
        // 矿全部吃满、煤略有过剩 → 4 秒后：铁锭 = 1，矿 = 0，煤 = 0.333。
        let report = advance(&mut state, defs, 4.0);
        assert_eq!(report.segments, 1, "无事件时一步到位");
        assert!(state.amount("iron_ore").approx_eq(Dec::ZERO, 1e-9));
        assert!(state.amount("iron_ingot").approx_eq(Dec::from_u64(1), 1e-9));
        assert!(state
            .amount("coal")
            .approx_eq(Dec::from_f64(0.333_333_333_333_333_3), 1e-9));
        assert!(report.produced.contains_key("iron_ingot"));
        assert!(report.consumed.contains_key("iron_ore"));
    }

    #[test]
    fn conservation_holds_per_recipe() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        let report = advance(&mut state, defs, 40.0);

        // 冶炼 10 个循环：消耗 20 矿 + 10 煤，产出 10 锭。
        assert!((report.produced["iron_ore"].to_f64() - 20.0).abs() < 1e-6);
        assert!((report.consumed["iron_ore"].to_f64() - 20.0).abs() < 1e-6);
        assert!((report.produced["iron_ingot"].to_f64() - 10.0).abs() < 1e-6);
        assert!((report.consumed["coal"].to_f64() - 10.0).abs() < 1e-6);
    }

    #[test]
    fn offline_equals_online_for_one_hour() {
        let (mut online, config) = starter_state();
        let (mut offline, _) = starter_state();
        let defs = config.defs();

        // 在线：3600 个 1 秒拍。
        for _ in 0..3600 {
            advance(&mut online, defs, 1.0);
        }
        // 离线：一次 3600 秒。
        advance(&mut offline, defs, 3600.0);

        for res in ["iron_ore", "coal", "iron_ingot", "steel"] {
            let a = online.amount(res);
            let b = offline.amount(res);
            assert!(
                a.approx_eq(b, 1e-6),
                "{res} 离线与在线不一致：{} vs {}",
                a.to_wire(),
                b.to_wire()
            );
        }
    }

    #[test]
    fn full_chain_runs_when_steel_mill_built() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.add_building("steel_mill", 1);

        // 冶炼上限 0.25 锭/秒，炼钢需要 2 锭/循环 → 最多 0.125 循环/秒。
        let report = advance(&mut state, defs, 60.0);
        assert!(state.amount("steel") > Dec::ZERO);
        assert!(report.produced.contains_key("steel"));
        // 锭被炼钢吃光，库存接近 0。
        assert!(state.amount("iron_ingot").to_f64() < 0.001);
    }

    #[test]
    fn disabled_buildings_produce_nothing() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        assert!(try_toggle(&mut state, "iron_mine", false));
        advance(&mut state, defs, 10.0);
        assert!(state.amount("iron_ore").approx_eq(Dec::ZERO, 1e-9));
        assert!(state.amount("iron_ingot").approx_eq(Dec::ZERO, 1e-9));
    }

    #[test]
    fn storage_cap_throttles_production_without_waste() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        // 把煤矿上限调到很小，先填满。
        let cap = defs.capacity("coal");
        state.set_amount("coal", cap);
        let report = advance(&mut state, defs, 10.0);
        assert!(state.amount("coal") <= cap);
        assert!(
            report.wasted.get("coal").copied().unwrap_or(Dec::ZERO) <= Dec::from_u64(1),
            "满仓后不应持续浪费"
        );
    }

    #[test]
    fn build_and_upgrade_costs_follow_curve() {
        let config = config();
        let defs = config.defs();
        let def = defs.building("iron_mine").expect("iron_mine");
        let first = build_cost(def, 0, 1.0);
        let second = build_cost(def, 1, 1.0);
        assert!(second.money > first.money);
        assert!((second.money.to_f64() / first.money.to_f64() - def.upgrade_ratio).abs() < 1e-9);

        let upgrade = upgrade_cost(def, 1, 1.0);
        assert!(upgrade.money > first.money);
    }

    #[test]
    fn build_deducts_money_and_materials() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        let def = defs.building("steel_mill").expect("steel_mill");
        let cost = build_cost(def, 0, 1.0);
        state.money = cost.money + Dec::from_u64(10);
        state.set_amount("iron_ingot", cost.resources[0].1 + Dec::from_u64(5));

        let id = try_build(&mut state, defs, "steel_mill", 1).expect("build");
        assert_eq!(state.building("steel_mill").unwrap().id, id);
        assert!(state.money < cost.money + Dec::from_u64(10));
        assert!(state.amount("iron_ingot") < Dec::from_u64(45));
    }

    #[test]
    fn build_rejects_when_broke_or_missing_materials() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.money = Dec::ZERO;
        state.set_amount("iron_ingot", Dec::ZERO);
        let error = try_build(&mut state, defs, "steel_mill", 1).unwrap_err();
        assert_eq!(error.code, "E_FUNDS");

        state.money = Dec::from_u64(10_000);
        let error = try_build(&mut state, defs, "steel_mill", 1).unwrap_err();
        assert_eq!(error.code, "E_MATERIAL");
    }

    #[test]
    fn build_rejects_above_max_count() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        let def = defs.building("iron_mine").expect("iron_mine");
        state.money = Dec::from_u64(1_000_000);
        let error = try_build(&mut state, defs, "iron_mine", def.max_count).unwrap_err();
        assert_eq!(error.code, "E_CAPACITY");
    }

    #[test]
    fn upgrade_increases_level_and_rate() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.money = Dec::from_u64(10_000_000);
        state.set_amount("iron_ore", Dec::from_u64(10_000));

        let level = try_upgrade(&mut state, defs, "iron_mine").expect("upgrade");
        assert_eq!(level, 2);
        let recipe = defs.recipe("mine_iron").expect("recipe");
        assert!(capacity_rate(&state, defs, recipe) > 0.5);
    }

    #[test]
    fn region_bonus_applies_only_to_its_buildings() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.regions.bonuses.insert("factory".to_string(), 0.0);
        state.regions.bonuses.insert("complex".to_string(), 0.2);
        let recipe = defs.recipe("mine_iron").expect("recipe");
        let base = capacity_rate(&state, defs, recipe);

        let mine = state
            .buildings
            .iter_mut()
            .find(|building| building.def_id == "iron_mine")
            .expect("starter mine");
        mine.region_id = "complex".to_string();

        let boosted = capacity_rate(&state, defs, recipe);
        assert!(
            (boosted / base - 1.2).abs() < 1e-9,
            "{base} -> {boosted}，区域加成应只作用于本区建筑"
        );
    }

    #[test]
    fn build_in_assigns_and_merges_per_region() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.money = Dec::from_u64(50_000);

        let complex_id =
            try_build_in(&mut state, defs, "iron_mine", 1, Some("complex")).expect("complex");
        let factory_id =
            try_build_in(&mut state, defs, "iron_mine", 1, Some("factory")).expect("factory");
        assert_ne!(complex_id, factory_id);
        assert_eq!(state.building_total("iron_mine"), 3);

        let complex = state
            .buildings
            .iter()
            .find(|building| building.id == complex_id)
            .expect("complex");
        assert_eq!(complex.region_id, "complex");
        assert_eq!(complex.count, 1);

        let complex_id_again =
            try_build_in(&mut state, defs, "iron_mine", 1, Some("complex")).expect("merge");
        assert_eq!(complex_id, complex_id_again, "同区域应合并座数");
        assert_eq!(state.building_total("iron_mine"), 4);
    }

    #[test]
    fn net_rates_are_signed() {
        let (state, config) = starter_state();
        let defs = config.defs();
        let rates = solve_rates(&state, defs);
        let net = net_rates(defs, &rates);
        assert!(net["iron_ingot"] > 0.0);
        assert!((net["iron_ore"]).abs() < 1e-9);
        assert!(net["coal"] > 0.0);
    }

    #[test]
    fn tech_multipliers_apply_to_capacity() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        let recipe = defs.recipe("mine_iron").expect("recipe");
        let base = capacity_rate(&state, defs, recipe);
        state.modifiers.production = 0.5;
        let boosted = capacity_rate(&state, defs, recipe);
        assert!((boosted / base - 1.5).abs() < 1e-9);

        let power_recipe = defs.recipe("wind_power").expect("wind");
        let base_power = capacity_rate(&state, defs, power_recipe);
        state.modifiers.energy = 0.25;
        let boosted_power = capacity_rate(&state, defs, power_recipe);
        assert!((boosted_power / base_power - 1.25).abs() < 1e-9);
    }

    #[test]
    fn cost_multiplier_scales_costs() {
        let config = config();
        let def = config.defs().building("iron_mine").expect("mine");
        let full = build_cost(def, 0, 1.0);
        let discounted = build_cost(def, 0, 0.8);
        assert!((discounted.money.to_f64() / full.money.to_f64() - 0.8).abs() < 1e-9);
    }

    #[test]
    fn logistics_capacity_caps_total_output() {
        let (state, config) = starter_state();
        let defs = config.defs();
        let mut capped = state.clone();
        capped.regions.capacity = 0.1;

        let solution = solve(&capped, defs);
        assert!(solution.logistics_limited, "应报告物流瓶颈");
        let total: f64 = defs
            .recipes()
            .iter()
            .enumerate()
            .map(|(index, recipe)| {
                let outputs: f64 = recipe.outputs.iter().map(|o| o.amount.to_f64()).sum();
                solution.rates[index] * outputs
            })
            .sum();
        assert!(total <= 0.1 + 1e-9, "总产出应被压到容量以内：{total}");
    }

    #[test]
    fn shared_resource_is_split_proportionally() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.add_building("coal_plant", 1);

        let solution = solve(&state, defs);
        let rate = |recipe_id: &str| {
            solution.rates[defs
                .recipes()
                .iter()
                .position(|recipe| recipe.id == recipe_id)
                .expect("recipe")]
                / 1.0
        };

        // 煤供给 1/3 ≈ 0.3333/s；满负荷需求 = 冶炼 0.25 + 电厂 1.0 = 1.25。
        // 比例 = 0.2667：冶炼 0.0667，燃煤电厂 0.1333。
        let smelt = rate("smelt_iron");
        let coal_power = rate("coal_power");
        assert!(
            (smelt - 0.25 * 0.333_333 / 1.25).abs() < 1e-4,
            "smelt={smelt}"
        );
        assert!(
            (coal_power - 0.5 * 0.333_333 / 1.25).abs() < 1e-4,
            "coal_power={coal_power}"
        );
        // 两条产线都在被煤限速。
        let coal_limited = solution
            .limited_by
            .iter()
            .filter(|limit| **limit == Some(Limit::Resource("coal".to_string())))
            .count();
        assert_eq!(coal_limited, 2);
    }

    #[test]
    fn storage_full_producer_stops_but_consumers_drain_stock() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        let capacity = defs.capacity("power");
        state.set_amount("power", capacity);

        let before = state.amount("iron_ingot");
        advance(&mut state, defs, 40.0);

        assert!(
            state.amount("iron_ingot") > before,
            "风电满仓停产时，冶炼应继续消耗库存电力"
        );
        assert!(state.amount("power") < capacity, "电力库存应被消耗");
    }

    #[test]
    fn multi_level_chain_produces_components() {
        let (mut state, config) = starter_state();
        let defs = config.defs();
        state.money = Dec::from_u64(1_000_000);
        state.add_building("steel_mill", 1);
        state.add_building("machine_shop", 1);
        state.add_building("assembly_plant", 1);
        state.set_amount("steel", Dec::from_u64(100));
        state.set_amount("part", Dec::from_u64(50));
        state.set_amount("iron_ingot", Dec::from_u64(200));

        let report = advance(&mut state, defs, 120.0);
        assert!(state.amount("component") > Dec::ZERO);
        assert!(report.produced.contains_key("component"));
        assert!(report.produced.contains_key("part"));
        assert!(report.produced.contains_key("steel"));
    }

    #[test]
    fn thousand_building_entries_stay_within_budget() {
        use crate::state::BuildingState;

        let (mut state, config) = starter_state();
        let defs = config.defs();
        // 1000 个独立建筑实例（每个 count = 1），覆盖四条基础产线。
        state.buildings.clear();
        let defs_ids = ["iron_mine", "coal_mine", "wind_turbine", "smelter"];
        let mut id = 1u64;
        for round in 0..250 {
            for def_id in defs_ids {
                state.buildings.push(BuildingState {
                    id,
                    def_id: def_id.to_string(),
                    region_id: "factory".to_string(),
                    level: 1 + (round % 5),
                    count: 1,
                    enabled: true,
                });
                id += 1;
            }
        }
        state.next_building_id = id;

        let _ = advance(&mut state, defs, 1.0);
        let start = std::time::Instant::now();
        let rounds = 100;
        for _ in 0..rounds {
            let _ = advance(&mut state, defs, 1.0);
        }
        let per_tick_ms = start.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
        eprintln!(
            "[perf] 1000 建筑单拍：{per_tick_ms:.3} ms（{}）",
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        assert!(
            per_tick_ms < 5.0,
            "1000 建筑单拍 {per_tick_ms:.3} ms 超出预算（debug 下上限 5ms）"
        );
    }
}
