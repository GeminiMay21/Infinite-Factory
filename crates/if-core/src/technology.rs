//! 科技树（P4）。
//!
//! 职责：
//! - 解析/校验 `technologies.json`（分支、前置 DAG、成本、时长、效果）；
//! - 研究队列推进（游戏时间驱动，离线同样生效）；
//! - 汇总已研究科技的效果为 [`Modifiers`]，供生产/市场/成本使用。
//!
//! 设计约束：
//! - 研究进度只存"已研究集合 + 队列 + 当前进度"，不存派生乘区；
//!   乘区在每次完成研究时重算并缓存到 `GameState.modifiers`，读档后引擎启动时再算一次。
//! - 前置必须已研究才能入队；队列按顺序推进，取消只影响未完成项。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{config::ConfigError, num::Dec, state::GameState};

/// 科技效果类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EffectKind {
    /// 全产线产能乘区（加算百分比）。
    Production,
    /// 电力产出额外乘区。
    Energy,
    /// 市场售价乘区。
    Market,
    /// 建造/升级成本折扣。
    Cost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TechEffect {
    pub kind: EffectKind,
    /// 百分比小数：0.08 表示 +8%。
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TechBranch {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TechNode {
    pub id: String,
    pub name: String,
    pub branch: String,
    pub tier: u32,
    /// 研究花费（资金）。
    pub cost: Dec,
    /// 研究时长（游戏秒）。
    pub time_sec: f64,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub effects: Vec<TechEffect>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TechFile {
    pub version: u32,
    pub branches: Vec<TechBranch>,
    pub nodes: Vec<TechNode>,
}

/// 已研究科技汇总出的乘区。
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Modifiers {
    pub production: f64,
    pub energy: f64,
    pub market: f64,
    /// 成本折扣（正数表示降价）。
    pub cost: f64,
}

impl Modifiers {
    pub fn production_multiplier(self) -> f64 {
        (1.0 + self.production).max(0.0)
    }

    pub fn energy_multiplier(self) -> f64 {
        (1.0 + self.energy).max(0.0)
    }

    pub fn market_multiplier(self) -> f64 {
        (1.0 + self.market).max(0.0)
    }

    pub fn cost_multiplier(self) -> f64 {
        (1.0 - self.cost).clamp(0.05, 1.0)
    }
}

/// 校验并索引后的科技树。
#[derive(Debug, Clone, PartialEq)]
pub struct TechTree {
    branches: Vec<TechBranch>,
    nodes: Vec<TechNode>,
    index: BTreeMap<String, usize>,
}

impl TechTree {
    pub fn empty() -> Self {
        Self {
            branches: Vec::new(),
            nodes: Vec::new(),
            index: BTreeMap::new(),
        }
    }

    pub fn new(file: TechFile) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();
        if file.version != crate::config::CONFIG_VERSION {
            errors.push(ConfigError::new(
                "technologies.json",
                "version",
                format!(
                    "配置版本为 {}，本程序只支持 {}",
                    file.version,
                    crate::config::CONFIG_VERSION
                ),
            ));
        }

        let mut branch_ids = BTreeSet::new();
        for (index, branch) in file.branches.iter().enumerate() {
            if branch.id.trim().is_empty() || !branch_ids.insert(branch.id.clone()) {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("branches[{index}].id"),
                    "分支 id 为空或重复",
                ));
            }
        }

        let mut index = BTreeMap::new();
        for (position, node) in file.nodes.iter().enumerate() {
            let base = format!("nodes[{position}]");
            if node.id.trim().is_empty() {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("{base}.id"),
                    "不能为空",
                ));
            } else if index.insert(node.id.clone(), position).is_some() {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("{base}.id"),
                    format!("科技 id 重复：{}", node.id),
                ));
            }
            if !branch_ids.contains(&node.branch) {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("{base}.branch"),
                    format!("引用了不存在的分支：{}", node.branch),
                ));
            }
            if node.cost < Dec::ZERO {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("{base}.cost"),
                    "研究成本不能为负",
                ));
            }
            if !node.time_sec.is_finite() || node.time_sec <= 0.0 {
                errors.push(ConfigError::new(
                    "technologies.json",
                    format!("{base}.timeSec"),
                    "研究时长必须大于 0",
                ));
            }
            for (require_index, require) in node.requires.iter().enumerate() {
                if require == &node.id {
                    errors.push(ConfigError::new(
                        "technologies.json",
                        format!("{base}.requires[{require_index}]"),
                        "不能依赖自己",
                    ));
                }
            }
            for (effect_index, effect) in node.effects.iter().enumerate() {
                if !effect.value.is_finite() || effect.value.abs() > 10.0 {
                    errors.push(ConfigError::new(
                        "technologies.json",
                        format!("{base}.effects[{effect_index}].value"),
                        "效果值必须是 [-10, 10] 内的有限数",
                    ));
                }
            }
        }

        // 前置必须存在 + 无环。
        for (position, node) in file.nodes.iter().enumerate() {
            for (require_index, require) in node.requires.iter().enumerate() {
                if !index.contains_key(require) {
                    errors.push(ConfigError::new(
                        "technologies.json",
                        format!("nodes[{position}].requires[{require_index}]"),
                        format!("引用了不存在的科技：{require}"),
                    ));
                }
            }
        }
        if errors.is_empty() {
            if let Err(cycle) = check_acyclic(&file.nodes, &index) {
                let names: Vec<&str> = cycle.iter().map(|i| file.nodes[*i].id.as_str()).collect();
                errors.push(ConfigError::new(
                    "technologies.json",
                    "nodes",
                    format!("科技前置成环：{}", names.join(" → ")),
                ));
            }
        }

        if errors.is_empty() {
            Ok(Self {
                branches: file.branches,
                nodes: file.nodes,
                index,
            })
        } else {
            Err(errors)
        }
    }

    pub fn branches(&self) -> &[TechBranch] {
        &self.branches
    }

    pub fn nodes(&self) -> &[TechNode] {
        &self.nodes
    }

    pub fn node(&self, id: &str) -> Option<&TechNode> {
        self.index.get(id).map(|position| &self.nodes[*position])
    }

    /// 前置是否全部已研究。
    pub fn prerequisites_met(&self, researched: &BTreeSet<String>, id: &str) -> bool {
        self.node(id)
            .map(|node| {
                node.requires
                    .iter()
                    .all(|require| researched.contains(require))
            })
            .unwrap_or(false)
    }

    /// 汇总已研究科技的效果。
    pub fn modifiers(&self, researched: &BTreeSet<String>) -> Modifiers {
        let mut modifiers = Modifiers::default();
        for node in &self.nodes {
            if !researched.contains(&node.id) {
                continue;
            }
            for effect in &node.effects {
                match effect.kind {
                    EffectKind::Production => modifiers.production += effect.value,
                    EffectKind::Energy => modifiers.energy += effect.value,
                    EffectKind::Market => modifiers.market += effect.value,
                    EffectKind::Cost => modifiers.cost += effect.value,
                }
            }
        }
        modifiers
    }
}

/// Kahn 拓扑检查，返回成环节点下标。
fn check_acyclic(nodes: &[TechNode], index: &BTreeMap<String, usize>) -> Result<(), Vec<usize>> {
    let count = nodes.len();
    let mut indegree = vec![0usize; count];
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (position, node) in nodes.iter().enumerate() {
        for require in &node.requires {
            if let Some(require_position) = index.get(require) {
                adjacency[*require_position].push(position);
                indegree[position] += 1;
            }
        }
    }
    let mut ready: Vec<usize> = (0..count).filter(|i| indegree[*i] == 0).collect();
    let mut visited = 0usize;
    while let Some(current) = ready.pop() {
        visited += 1;
        for next in &adjacency[current] {
            indegree[*next] -= 1;
            if indegree[*next] == 0 {
                ready.push(*next);
            }
        }
    }
    if visited == count {
        Ok(())
    } else {
        Err((0..count).filter(|i| indegree[*i] > 0).collect())
    }
}

/// 科技操作错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TechError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for TechError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for TechError {}

fn error(code: &'static str, message: impl Into<String>) -> TechError {
    TechError {
        code,
        message: message.into(),
    }
}

/// 研究入队。校验：存在、未研究、未入队、前置已研究、资金足够。
pub fn enqueue(state: &mut GameState, tree: &TechTree, id: &str) -> Result<(), TechError> {
    let node = tree
        .node(id)
        .ok_or_else(|| error("E_INVALID", format!("未知科技：{id}")))?;
    if state.research.researched.contains(id) {
        return Err(error("E_INVALID", format!("{} 已研究", node.name)));
    }
    if state.research.queue.iter().any(|queued| queued == id) {
        return Err(error("E_INVALID", format!("{} 已在队列中", node.name)));
    }
    if !tree.prerequisites_met(&state.research.researched, id) {
        return Err(error(
            "E_LOCKED",
            format!("{} 的前置科技尚未完成", node.name),
        ));
    }
    if state.money < node.cost {
        return Err(error(
            "E_FUNDS",
            format!(
                "研究 {} 需要 {} 资金，现有 {}",
                node.name,
                node.cost.format(),
                state.money.format()
            ),
        ));
    }

    state.money = state.money - node.cost;
    state.research.queue.push(id.to_string());
    Ok(())
}

/// 取消队列中的研究（退还成本）。
pub fn cancel(state: &mut GameState, tree: &TechTree, id: &str) -> Result<(), TechError> {
    let Some(position) = state.research.queue.iter().position(|queued| queued == id) else {
        return Err(error("E_INVALID", "该科技不在研究队列中"));
    };
    state.research.queue.remove(position);
    if let Some(node) = tree.node(id) {
        state.money = state.money + node.cost;
    }
    if position == 0 {
        state.research.progress_sec = 0.0;
    }
    Ok(())
}

/// 推进研究。返回本次完成的科技 id。
pub fn advance(state: &mut GameState, tree: &TechTree, game_dt: f64) -> Vec<String> {
    let mut completed = Vec::new();
    if tree.nodes().is_empty() || !game_dt.is_finite() || game_dt <= 0.0 {
        return completed;
    }

    let mut remaining = game_dt;
    let guard = tree.nodes().len() + 1;
    for _ in 0..guard {
        let Some(active) = state.research.queue.first().cloned() else {
            break;
        };
        let Some(node) = tree.node(&active) else {
            state.research.queue.remove(0);
            state.research.progress_sec = 0.0;
            continue;
        };

        let needed = (node.time_sec - state.research.progress_sec).max(0.0);
        if remaining < needed {
            state.research.progress_sec += remaining;
            break;
        }

        remaining -= needed;
        state.research.progress_sec = 0.0;
        state.research.queue.remove(0);
        state.research.researched.insert(active.clone());
        completed.push(active);
    }

    if !completed.is_empty() {
        refresh_modifiers(state, tree);
    }
    completed
}

/// 用已研究集合重算乘区缓存。
pub fn refresh_modifiers(state: &mut GameState, tree: &TechTree) {
    state.modifiers = tree.modifiers(&state.research.researched);
}

/// 当前研究项的进度（0..1）。
pub fn progress_ratio(state: &GameState, tree: &TechTree) -> Option<f64> {
    let active = state.research.queue.first()?;
    let node = tree.node(active)?;
    if node.time_sec <= 0.0 {
        return Some(1.0);
    }
    Some((state.research.progress_sec / node.time_sec).clamp(0.0, 1.0))
}

/// 可研究的科技（前置满足、未研究、未入队）。
pub fn available<'a>(tree: &'a TechTree, state: &GameState) -> Vec<&'a TechNode> {
    tree.nodes()
        .iter()
        .filter(|node| {
            !state.research.researched.contains(&node.id)
                && !state.research.queue.iter().any(|queued| queued == &node.id)
                && tree.prerequisites_met(&state.research.researched, &node.id)
        })
        .collect()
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
    fn embedded_tree_is_valid() {
        let config = Config::embedded().expect("config");
        let tree = config.techs();
        assert_eq!(tree.branches().len(), 5);
        assert_eq!(tree.nodes().len(), 15);
    }

    #[test]
    fn enqueue_requires_prerequisites() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(10_000);
        let err = enqueue(&mut state, config.techs(), "assembly_line").unwrap_err();
        assert_eq!(err.code, "E_LOCKED");
        assert!(enqueue(&mut state, config.techs(), "std_jigs").is_ok());
    }

    #[test]
    fn enqueue_deducts_money_once() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000);
        let before = state.money;
        enqueue(&mut state, config.techs(), "std_jigs").expect("enqueue");
        assert!(state.money < before);
        assert_eq!(
            enqueue(&mut state, config.techs(), "std_jigs")
                .unwrap_err()
                .code,
            "E_INVALID"
        );
    }

    #[test]
    fn research_completes_with_game_time() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000);
        enqueue(&mut state, config.techs(), "std_jigs").expect("enqueue");

        let completed = advance(&mut state, config.techs(), 10.0);
        assert!(completed.is_empty());
        let completed = advance(&mut state, config.techs(), 15.0);
        assert_eq!(completed, vec!["std_jigs".to_string()]);
        assert!(state.research.researched.contains("std_jigs"));
        // 8% 产能加成已写入缓存。
        assert!((state.modifiers.production - 0.08).abs() < 1e-9);
    }

    #[test]
    fn queue_advances_to_next_tech() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(10_000);
        enqueue(&mut state, config.techs(), "std_jigs").expect("t1");
        let first = advance(&mut state, config.techs(), 20.0);
        assert_eq!(first, vec!["std_jigs".to_string()]);

        // 前置完成后才能把第二项入队。
        enqueue(&mut state, config.techs(), "assembly_line").expect("t2");
        let second = advance(&mut state, config.techs(), 45.0);
        assert_eq!(second, vec!["assembly_line".to_string()]);
        assert!(state.research.queue.is_empty());
        assert!((state.modifiers.production - 0.18).abs() < 1e-9);
    }

    #[test]
    fn cancel_refunds_and_resets_progress() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000);
        enqueue(&mut state, config.techs(), "std_jigs").expect("enqueue");
        advance(&mut state, config.techs(), 5.0);
        let money_before = state.money;
        cancel(&mut state, config.techs(), "std_jigs").expect("cancel");
        assert_eq!(state.research.queue.len(), 0);
        assert_eq!(state.research.progress_sec, 0.0);
        assert!(state.money > money_before);
    }

    #[test]
    fn modifiers_aggregate_by_kind() {
        let config = Config::embedded().expect("config");
        let mut researched = BTreeSet::new();
        researched.insert("std_jigs".to_string());
        researched.insert("warehouse_planning".to_string());
        let modifiers = config.techs().modifiers(&researched);
        assert!((modifiers.production - 0.08).abs() < 1e-9);
        assert!((modifiers.cost - 0.05).abs() < 1e-9);
    }

    #[test]
    fn available_excludes_locked_and_queued() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(10_000);
        let names: Vec<&str> = available(config.techs(), &state)
            .iter()
            .map(|node| node.id.as_str())
            .collect();
        assert!(names.contains(&"std_jigs"));
        assert!(!names.contains(&"assembly_line"));

        enqueue(&mut state, config.techs(), "std_jigs").expect("enqueue");
        let names: Vec<&str> = available(config.techs(), &state)
            .iter()
            .map(|node| node.id.as_str())
            .collect();
        assert!(!names.contains(&"std_jigs"));
    }
}
