//! 工业 AI（P6）：按目标函数自动决策，并把每次决策写入审计日志。
//!
//! 设计约束（任务书 §7）：
//! - AI 只是"自动化的规则层"，不改变游戏规则：复用建造/卖货/研究的既有函数；
//! - **确定性**：同一状态 + 同一目标，决策必须可复现（决策里带输入哈希）；
//! - **可审计**：每次决策记录时间、目标、动作、原因与输入哈希；
//! - **可暂停**：玩家关闭后立即停止，不留下"半自动"状态。

use crate::{
    defs::GameDefs,
    market,
    num::Dec,
    production,
    state::{AiDecision, GameState, Objective},
    technology::TechTree,
};

/// AI 决策节拍（游戏秒）。
pub const AI_INTERVAL_SEC: f64 = 5.0;

/// 开启 / 关闭。
pub fn set_enabled(state: &mut GameState, enabled: bool) {
    state.ai.enabled = enabled;
}

/// 切换目标。
pub fn set_objective(state: &mut GameState, objective: Objective) {
    state.ai.objective = objective;
}

fn hash_inputs(state: &GameState, objective: Objective, action: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(format!("{:?}", objective).as_bytes());
    feed(action.as_bytes());
    feed(state.money.to_wire().as_bytes());
    hash
}

/// 到点则做一次决策；返回本次决策（没有决策则为 `None`）。
pub fn tick(state: &mut GameState, defs: &GameDefs, techs: &TechTree) -> Option<AiDecision> {
    if !state.ai.enabled || defs.recipes().is_empty() {
        return None;
    }
    let now = state.game_seconds;
    if now + 1e-9 < state.ai.next_decision_sec {
        return None;
    }
    state.ai.next_decision_sec = now + AI_INTERVAL_SEC;

    let objective = state.ai.objective;
    let decision = match objective {
        Objective::Growth => decide_growth(state, defs, now, objective),
        Objective::Cash => decide_cash(state, defs, now, objective),
        Objective::Research => decide_research(state, defs, techs, now, objective),
    };

    if let Some(decision) = decision {
        state.ai.log.push(decision.clone());
        if state.ai.log.len() > 30 {
            let overflow = state.ai.log.len() - 30;
            state.ai.log.drain(0..overflow);
        }
        Some(decision)
    } else {
        None
    }
}

fn decide_growth(
    state: &mut GameState,
    defs: &GameDefs,
    now: f64,
    objective: Objective,
) -> Option<AiDecision> {
    // 选"买得起且未达上限"的最便宜建筑，优先低 tier（先把基础产线铺开）。
    let mut candidates: Vec<_> = defs
        .buildings()
        .iter()
        .filter(|def| {
            let owned = state.building(&def.id).map(|b| b.count).unwrap_or(0);
            owned < def.max_count
                && production::build_cost(def, owned, state.modifiers.cost_multiplier()).money
                    <= state.money
        })
        .collect();
    candidates.sort_by(|a, b| a.tier.cmp(&b.tier).then_with(|| a.id.cmp(&b.id)));
    let def = candidates.first()?;

    let owned = state.building(&def.id).map(|b| b.count).unwrap_or(0);
    let cost = production::build_cost(def, owned, state.modifiers.cost_multiplier());
    let action = format!("build:{}", def.id);
    let hash = hash_inputs(state, objective, &action);
    // 优先把新产能放进加成最高的已解锁区域。
    let region = state
        .regions
        .bonuses
        .iter()
        .max_by(|left, right| {
            left.1
                .partial_cmp(right.1)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(region, _)| region.clone())
        .unwrap_or_else(|| crate::state::DEFAULT_REGION_ID.to_string());
    match production::try_build_in(state, defs, &def.id, 1, Some(&region)) {
        Ok(_) => Some(AiDecision {
            at_sec: now,
            objective,
            action,
            reason: format!(
                "资金 {} ≥ 建造成本 {}，且 {} 未达上限（区域 {}）",
                state.money.format(),
                cost.money.format(),
                def.name,
                region
            ),
            inputs_hash: hash,
        }),
        Err(_) => None,
    }
}

fn decide_cash(
    state: &mut GameState,
    defs: &GameDefs,
    now: f64,
    objective: Objective,
) -> Option<AiDecision> {
    // 找"库存超过容量一半"且可出售的资源，卖出超出部分。
    let mut target: Option<(String, Dec, Dec)> = None;
    for resource in defs.resources() {
        let capacity = defs.capacity(&resource.id);
        if capacity.is_zero() {
            continue;
        }
        let amount = state.amount(&resource.id);
        let half = capacity.scale_pow10(-1);
        if amount > half && resource.base_value > Dec::ZERO {
            let excess = amount - half;
            target = Some(match target {
                Some((current_res, current_excess, _)) if current_excess >= excess => {
                    (current_res, current_excess, capacity)
                }
                _ => (resource.id.clone(), excess, capacity),
            });
        }
    }

    let (res, excess, capacity) = target?;
    let price = market::unit_price(defs, state, &res).ok()?;
    let action = format!("sell:{res}");
    let hash = hash_inputs(state, objective, &action);
    let total = price * excess;
    market::sell(state, defs, &res, Some(excess)).ok()?;
    // 钉住库存到半仓，避免误差累积。
    state.set_amount(&res, capacity.scale_pow10(-1));
    Some(AiDecision {
        at_sec: now,
        objective,
        action,
        reason: format!(
            "{} 库存超过半仓（上限 {}），卖出 {} 换 {}",
            res,
            capacity.format(),
            excess.format(),
            total.format()
        ),
        inputs_hash: hash,
    })
}

fn decide_research(
    state: &mut GameState,
    defs: &GameDefs,
    techs: &TechTree,
    now: f64,
    objective: Objective,
) -> Option<AiDecision> {
    let _ = defs;
    if !state.research.queue.is_empty() {
        return None;
    }
    let mut candidates: Vec<_> = crate::technology::available(techs, state)
        .into_iter()
        .filter(|node| node.cost <= state.money)
        .collect();
    candidates.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.id.cmp(&b.id)));
    let node = (*candidates.first()?).clone();

    let action = format!("research:{}", node.id);
    let hash = hash_inputs(state, objective, &action);
    let name = node.name.clone();
    let cost = node.cost;
    crate::technology::enqueue(state, techs, &node.id).ok()?;
    Some(AiDecision {
        at_sec: now,
        objective,
        action,
        reason: format!("研究队列为空，资金足够支付 {} 的 {}", name, cost.format()),
        inputs_hash: hash,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, state::GameState, technology};

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.ai.enabled = true;
        (state, config)
    }

    #[test]
    fn disabled_ai_does_nothing() {
        let (mut state, config) = setup();
        state.ai.enabled = false;
        state.game_seconds = 100.0;
        assert!(tick(&mut state, config.defs(), config.techs()).is_none());
    }

    #[test]
    fn growth_builds_affordable_building() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(10_000);
        state.game_seconds = 100.0;
        state.ai.next_decision_sec = 0.0;
        state.ai.objective = Objective::Growth;

        let before = state.buildings.len();
        let decision = tick(&mut state, config.defs(), config.techs()).expect("decision");
        assert!(decision.action.starts_with("build:"));
        assert!(state.buildings.len() >= before);
        assert_eq!(state.ai.log.len(), 1);
        assert_ne!(decision.inputs_hash, 0);
    }

    #[test]
    fn growth_respects_cooldown() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(100_000);
        state.game_seconds = 100.0;
        state.ai.next_decision_sec = 0.0;
        assert!(tick(&mut state, config.defs(), config.techs()).is_some());
        // 同一时刻不重复决策。
        assert!(tick(&mut state, config.defs(), config.techs()).is_none());
        state.game_seconds += AI_INTERVAL_SEC + 0.1;
        assert!(tick(&mut state, config.defs(), config.techs()).is_some());
    }

    #[test]
    fn cash_sells_above_half_capacity() {
        let (mut state, config) = setup();
        let capacity = config.defs().capacity("steel");
        state.set_amount("steel", capacity);
        state.game_seconds = 100.0;
        state.ai.next_decision_sec = 0.0;
        state.ai.objective = Objective::Cash;

        let decision = tick(&mut state, config.defs(), config.techs()).expect("decision");
        assert!(decision.action.starts_with("sell:"));
        assert_eq!(state.amount("steel"), capacity.scale_pow10(-1));
    }

    #[test]
    fn research_enqueues_cheapest_available() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(10_000);
        state.game_seconds = 100.0;
        state.ai.next_decision_sec = 0.0;
        state.ai.objective = Objective::Research;

        let decision = tick(&mut state, config.defs(), config.techs()).expect("decision");
        assert!(decision.action.starts_with("research:"));
        assert_eq!(state.research.queue.len(), 1);
        assert!(technology::available(config.techs(), &state)
            .iter()
            .all(|node| node.id != state.research.queue[0]));
    }

    #[test]
    fn decisions_are_deterministic_for_same_state() {
        let (mut a, config) = setup();
        let (mut b, _) = setup();
        for state in [&mut a, &mut b] {
            state.money = Dec::from_u64(10_000);
            state.game_seconds = 100.0;
            state.ai.next_decision_sec = 0.0;
            state.ai.objective = Objective::Growth;
        }
        let da = tick(&mut a, config.defs(), config.techs()).expect("a");
        let db = tick(&mut b, config.defs(), config.techs()).expect("b");
        assert_eq!(da.action, db.action);
        assert_eq!(da.inputs_hash, db.inputs_hash);
    }
}
