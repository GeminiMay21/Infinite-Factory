//! 瓶颈分析与生产链图（P3）。
//!
//! 分析结论只来自求解器的真实结果（`Solution.rates` / `limited_by`），
//! 不猜测、不硬编码：玩家看到的每一条告警都能对应到"哪条产线被哪项资源限速"。

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    defs::GameDefs,
    num::Dec,
    production::{self, Limit, Solution},
    state::GameState,
};

/// 一条告警。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    /// 稳定 id（前端据此去重/收起）。
    pub id: String,
    /// `power` / `material` / `storage` / `idle` / `build`。
    pub kind: String,
    /// `error` / `warn` / `info`。
    pub severity: String,
    pub message: String,
}

impl Alert {
    fn error(id: impl Into<String>, kind: &str, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.to_string(),
            severity: "error".to_string(),
            message: message.into(),
        }
    }

    fn warn(id: impl Into<String>, kind: &str, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.to_string(),
            severity: "warn".to_string(),
            message: message.into(),
        }
    }

    fn info(id: impl Into<String>, kind: &str, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.to_string(),
            severity: "info".to_string(),
            message: message.into(),
        }
    }
}

/// 分析当前瓶颈。
pub fn analyze(state: &GameState, defs: &GameDefs) -> Vec<Alert> {
    let solution = production::solve(state, defs);
    analyze_with(state, defs, &solution)
}

/// 复用已求出的解做分析（快照里避免重复求解）。
pub fn analyze_with(state: &GameState, defs: &GameDefs, solution: &Solution) -> Vec<Alert> {
    let mut alerts = Vec::new();

    // 1. 被资源限速的产线，按资源聚合。
    let mut constrained: BTreeMap<&str, usize> = BTreeMap::new();
    for limit in solution.limited_by.iter().flatten() {
        if let Limit::Resource(resource) = limit {
            *constrained.entry(resource.as_str()).or_insert(0) += 1;
        }
    }
    for (resource, count) in constrained {
        let name = defs
            .resource(resource)
            .map(|def| def.name.as_str())
            .unwrap_or(resource);
        if resource == "power" {
            alerts.push(Alert::error(
                "shortage:power",
                "power",
                format!("电力不足：{count} 条产线被限速，建议增建发电能力"),
            ));
        } else {
            alerts.push(Alert::warn(
                format!("shortage:{resource}"),
                "material",
                format!("{name}不足：{count} 条产线被限速"),
            ));
        }
    }

    // 2. 物流容量。
    if solution.logistics_limited {
        alerts.push(Alert::warn(
            "logistics",
            "logistics",
            "物流容量不足：产出已被整体降载，考虑扩张区域",
        ));
    }

    // 3. 仓储满载。
    for resource in defs.resources() {
        let capacity = defs.capacity(&resource.id);
        if capacity.is_zero() {
            continue;
        }
        if state.amount(&resource.id) >= capacity {
            alerts.push(Alert::warn(
                format!("storage:{}", resource.id),
                "storage",
                format!(
                    "{}已满（上限 {}），上游已停产",
                    resource.name,
                    capacity.format()
                ),
            ));
        }
    }

    // 3. 有产能但完全停摆、且不是资源/仓储原因的产线。
    for (index, recipe) in defs.recipes().iter().enumerate() {
        if solution.capacities[index] <= 0.0 {
            continue;
        }
        if solution.rates[index] <= 1e-9 && solution.limited_by[index].is_none() {
            alerts.push(Alert::warn(
                format!("idle:{}", recipe.id),
                "idle",
                format!("{} 没有运行（检查启用状态）", recipe.name),
            ));
        }
    }

    // 4. 还没有建筑能执行的配方。
    for (index, recipe) in defs.recipes().iter().enumerate() {
        if solution.capacities[index] > 0.0 {
            continue;
        }
        let building = defs
            .building(&recipe.building)
            .map(|def| def.name.as_str())
            .unwrap_or(recipe.building.as_str());
        alerts.push(Alert::info(
            format!("build:{}", recipe.id),
            "build",
            format!("尚未建造：{building}（{}）", recipe.name),
        ));
    }

    alerts
}

/// 生产链图的一个节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainNode {
    pub id: String,
    pub label: String,
    /// `resource` / `recipe`。
    pub kind: String,
    /// 资源当前库存或配方速率（已格式化）。
    pub amount: String,
    /// 单位/游戏秒（已格式化）。
    pub rate: String,
    /// 建筑层级（资源节点为 0）。
    pub tier: u32,
}

/// 生产链图的一条边。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainEdge {
    pub from: String,
    pub to: String,
    /// 流量（单位/游戏秒，已格式化）。
    pub rate: String,
}

/// 生产链图。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainGraph {
    pub nodes: Vec<ChainNode>,
    pub edges: Vec<ChainEdge>,
}

/// 由当前状态与求解结果构建链图。
pub fn chain_graph(state: &GameState, defs: &GameDefs, solution: &Solution) -> ChainGraph {
    let net = production::net_rates(defs, &solution.rates);
    let mut nodes = Vec::new();
    let mut edges = Vec::new();

    for resource in defs.resources() {
        let rate = net.get(&resource.id).copied().unwrap_or(0.0);
        nodes.push(ChainNode {
            id: format!("res:{}", resource.id),
            label: resource.name.clone(),
            kind: "resource".to_string(),
            amount: state.amount(&resource.id).format(),
            rate: Dec::from_f64(rate).format(),
            tier: 0,
        });
    }

    for (index, recipe) in defs.recipes().iter().enumerate() {
        let rate = solution.rates.get(index).copied().unwrap_or(0.0);
        let tier = defs
            .building(&recipe.building)
            .map(|def| def.tier)
            .unwrap_or(1);
        let recipe_node = format!("recipe:{}", recipe.id);
        nodes.push(ChainNode {
            id: recipe_node.clone(),
            label: recipe.name.clone(),
            kind: "recipe".to_string(),
            amount: String::new(),
            rate: Dec::from_f64(rate).format(),
            tier,
        });

        for input in &recipe.inputs {
            edges.push(ChainEdge {
                from: format!("res:{}", input.res),
                to: recipe_node.clone(),
                rate: Dec::from_f64(rate * input.amount.to_f64()).format(),
            });
        }
        for output in &recipe.outputs {
            edges.push(ChainEdge {
                from: recipe_node.clone(),
                to: format!("res:{}", output.res),
                rate: Dec::from_f64(rate * output.amount.to_f64()).format(),
            });
        }
    }

    ChainGraph { nodes, edges }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let state = GameState::starter(config.defs(), 1_000, 1);
        (state, config)
    }

    #[test]
    fn reports_unbuilt_buildings_as_info() {
        let (state, config) = setup();
        let alerts = analyze(&state, config.defs());
        let ids: Vec<&str> = alerts.iter().map(|alert| alert.id.as_str()).collect();
        assert!(ids.contains(&"build:make_steel"), "{ids:?}");
        assert!(ids.contains(&"build:make_part"), "{ids:?}");
        assert!(ids.contains(&"build:make_component"), "{ids:?}");
        // 已建成的不应出现。
        assert!(!ids.contains(&"build:smelt_iron"), "{ids:?}");
    }

    #[test]
    fn reports_power_shortage_when_wind_disabled() {
        let (mut state, config) = setup();
        let recipe = config.defs().recipe("wind_power").expect("wind");
        assert!(production::try_toggle(&mut state, "wind_turbine", false));
        let _ = recipe;

        let alerts = analyze(&state, config.defs());
        let power = alerts
            .iter()
            .find(|alert| alert.id == "shortage:power")
            .expect("power shortage");
        assert_eq!(power.severity, "error");
        assert!(power.message.contains("电力不足"));
    }

    #[test]
    fn reports_storage_full() {
        let (mut state, config) = setup();
        let cap = config.defs().capacity("iron_ore");
        state.set_amount("iron_ore", cap);
        let alerts = analyze(&state, config.defs());
        assert!(
            alerts.iter().any(|alert| alert.id == "storage:iron_ore"),
            "{alerts:?}"
        );
    }

    #[test]
    fn chain_graph_has_nodes_and_edges() {
        let (state, config) = setup();
        let solution = production::solve(&state, config.defs());
        let graph = chain_graph(&state, config.defs(), &solution);

        assert_eq!(graph.nodes.len(), 7 + 8);
        assert!(graph
            .nodes
            .iter()
            .any(|node| node.id == "res:iron_ingot" && node.kind == "resource"));
        assert!(graph
            .nodes
            .iter()
            .any(|node| node.id == "recipe:smelt_iron" && node.kind == "recipe"));

        let edge = graph
            .edges
            .iter()
            .find(|edge| edge.from == "res:iron_ore" && edge.to == "recipe:smelt_iron")
            .expect("ore -> smelt edge");
        assert_ne!(edge.rate, "0", "冶炼在跑，边流量不应为 0");
    }

    #[test]
    fn shortages_name_the_resource() {
        let (mut state, config) = setup();
        // 煤矿停产 → 冶炼缺煤。
        assert!(production::try_toggle(&mut state, "coal_mine", false));
        let alerts = analyze(&state, config.defs());
        let coal = alerts
            .iter()
            .find(|alert| alert.id == "shortage:coal")
            .expect("coal shortage");
        assert!(coal.message.contains("煤炭"), "{}", coal.message);
    }
}
