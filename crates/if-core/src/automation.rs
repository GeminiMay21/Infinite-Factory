//! 自动化规则引擎（P4）。
//!
//! 规则模型刻意保持小：**资源超过阈值 → 卖掉超出部分**，带冷却与审计日志。
//! 这就是挂机循环需要的最后一块：产线持续生产，规则把溢出卖掉换钱；
//! 后续要加"自动建造/自动研究"时，只需扩展动作类型，触发与冷却框架不变。

use crate::{
    defs::GameDefs,
    market,
    num::Dec,
    state::{AutomationAction, AutomationRule, GameState},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for AutomationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for AutomationError {}

fn error(code: &'static str, message: impl Into<String>) -> AutomationError {
    AutomationError {
        code,
        message: message.into(),
    }
}

/// 新增或更新规则（按 id 覆盖）。
pub fn upsert(
    state: &mut GameState,
    defs: &GameDefs,
    rule: AutomationRule,
) -> Result<(), AutomationError> {
    if rule.id.trim().is_empty() {
        return Err(error("E_INVALID", "规则 id 不能为空"));
    }
    if defs.resource(&rule.resource).is_none() {
        return Err(error(
            "E_INVALID",
            format!("规则引用了未知资源：{}", rule.resource),
        ));
    }
    if rule.threshold < Dec::ZERO || !rule.threshold.mantissa().is_finite() {
        return Err(error("E_INVALID", "阈值必须是非负有限数"));
    }
    if !rule.cooldown_sec.is_finite() || rule.cooldown_sec < 0.0 {
        return Err(error("E_INVALID", "冷却时间必须是非负有限数"));
    }

    match state
        .automation
        .rules
        .iter_mut()
        .find(|existing| existing.id == rule.id)
    {
        Some(existing) => *existing = rule,
        None => state.automation.rules.push(rule),
    }
    Ok(())
}

/// 删除规则。
pub fn delete(state: &mut GameState, id: &str) -> bool {
    let before = state.automation.rules.len();
    state.automation.rules.retain(|rule| rule.id != id);
    state.automation.last_run.remove(id);
    state.automation.rules.len() != before
}

/// 总开关。
pub fn set_enabled(state: &mut GameState, enabled: bool) {
    state.automation.enabled = enabled;
}

/// 每个引擎节拍调用：执行满足条件的规则，返回本次动作（同时写入审计日志）。
pub fn tick(state: &mut GameState, defs: &GameDefs) -> Vec<AutomationAction> {
    let mut actions = Vec::new();
    if !state.automation.enabled || defs.recipes().is_empty() {
        return actions;
    }

    let now = state.game_seconds;
    let rules = state.automation.rules.clone();
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        let last_run = state
            .automation
            .last_run
            .get(&rule.id)
            .copied()
            .unwrap_or(f64::NEG_INFINITY);
        if now - last_run < rule.cooldown_sec {
            continue;
        }

        let amount = state.amount(&rule.resource);
        if amount <= rule.threshold {
            continue;
        }
        let excess = amount - rule.threshold;
        if excess <= Dec::ZERO {
            continue;
        }

        let price = match market::unit_price(defs, state, &rule.resource) {
            Ok(price) => price,
            Err(_) => continue,
        };
        let total = price * excess;
        if market::sell(state, defs, &rule.resource, Some(excess)).is_err() {
            continue;
        }
        // 卖完后把库存钉在阈值上，避免 Dec 跨指数相减留下 1e-16 级误差。
        state.set_amount(&rule.resource, rule.threshold);

        state.automation.last_run.insert(rule.id.clone(), now);
        let action = AutomationAction {
            at_sec: now,
            rule_id: rule.id.clone(),
            resource: rule.resource.clone(),
            amount: excess,
            total,
        };
        state.automation.record(action.clone());
        actions.push(action);
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.set_amount("steel", Dec::from_u64(100));
        (state, config)
    }

    fn rule(threshold: u64) -> AutomationRule {
        AutomationRule {
            id: "sell_steel".to_string(),
            resource: "steel".to_string(),
            threshold: Dec::from_u64(threshold),
            cooldown_sec: 5.0,
            enabled: true,
        }
    }

    #[test]
    fn sells_only_excess_above_threshold() {
        let (mut state, config) = setup();
        upsert(&mut state, config.defs(), rule(40)).expect("upsert");
        state.game_seconds = 100.0;
        let actions = tick(&mut state, config.defs());
        assert_eq!(actions.len(), 1);
        assert_eq!(state.amount("steel"), Dec::from_u64(40));
        assert_eq!(actions[0].amount, Dec::from_u64(60));
        assert_eq!(state.automation.log.len(), 1);
    }

    #[test]
    fn cooldown_blocks_immediate_retrigger() {
        let (mut state, config) = setup();
        upsert(&mut state, config.defs(), rule(40)).expect("upsert");
        state.game_seconds = 100.0;
        assert_eq!(tick(&mut state, config.defs()).len(), 1);

        state.set_amount("steel", Dec::from_u64(100));
        assert_eq!(tick(&mut state, config.defs()).len(), 0);

        state.game_seconds = 106.0;
        assert_eq!(tick(&mut state, config.defs()).len(), 1);
    }

    #[test]
    fn disabled_automation_does_nothing() {
        let (mut state, config) = setup();
        upsert(&mut state, config.defs(), rule(40)).expect("upsert");
        set_enabled(&mut state, false);
        state.game_seconds = 100.0;
        assert!(tick(&mut state, config.defs()).is_empty());
        assert_eq!(state.amount("steel"), Dec::from_u64(100));
    }

    #[test]
    fn delete_removes_rule_and_last_run() {
        let (mut state, config) = setup();
        upsert(&mut state, config.defs(), rule(40)).expect("upsert");
        state.game_seconds = 100.0;
        tick(&mut state, config.defs());
        assert!(delete(&mut state, "sell_steel"));
        assert!(state.automation.rules.is_empty());
        assert!(state.automation.last_run.is_empty());
    }

    #[test]
    fn rejects_unknown_resource() {
        let (mut state, config) = setup();
        let mut bad = rule(10);
        bad.resource = "unobtanium".to_string();
        assert_eq!(
            upsert(&mut state, config.defs(), bad).unwrap_err().code,
            "E_INVALID"
        );
    }

    #[test]
    fn log_is_capped() {
        let (mut state, config) = setup();
        upsert(&mut state, config.defs(), rule(0)).expect("upsert");
        for step in 0..40 {
            state.game_seconds = 100.0 + f64::from(step) * 10.0;
            state.set_amount("steel", Dec::from_u64(10));
            tick(&mut state, config.defs());
        }
        assert!(state.automation.log.len() <= 30);
    }
}
