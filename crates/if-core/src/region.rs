//! 工业区域与物流（P6）。
//!
//! 当前建筑模型是"全局工厂"，没有把设备拆到不同区域；区域在这里承担两件事：
//! 1. **阶段性扩张**：按时代与资金依次解锁六阶段区域，提供全局产能加成；
//! 2. **物流容量**：所有区域的物流能力求和，作为全局产出速率的硬上限。
//!    超出时整体按比例降载 —— 这就是"物流瓶颈"，而不是静默丢产出。
//!
//! 区域是永久投资：转生不会回收（与永久科技/遗产一致），只有宇宙重构后的新周目
//! 也保留已解锁区域，避免玩家重复购买同一段体验。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{config::ConfigError, num::Dec, state::GameState};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegionDef {
    pub id: String,
    pub name: String,
    /// 需要达到的时代下标（0 起，对应 eras.json 的 segments）。
    pub era_requirement: u32,
    /// 解锁资金。
    pub cost: Dec,
    /// 解锁后的全局产能加成（加算百分比）。
    #[serde(default)]
    pub production_bonus: f64,
    /// 物流容量（单位/游戏秒）。
    pub logistics: f64,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegionFile {
    pub version: u32,
    pub regions: Vec<RegionDef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegionConfig {
    regions: Vec<RegionDef>,
}

impl RegionConfig {
    pub fn empty() -> Self {
        Self {
            regions: Vec::new(),
        }
    }

    pub fn new(file: RegionFile) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();
        if file.version != crate::config::CONFIG_VERSION {
            errors.push(ConfigError::new(
                "regions.json",
                "version",
                "配置版本不匹配",
            ));
        }
        if file.regions.is_empty() {
            errors.push(ConfigError::new(
                "regions.json",
                "regions",
                "至少需要一个区域",
            ));
        }
        let mut ids = BTreeSet::new();
        for (index, region) in file.regions.iter().enumerate() {
            let base = format!("regions[{index}]");
            if region.id.trim().is_empty() {
                errors.push(ConfigError::new(
                    "regions.json",
                    format!("{base}.id"),
                    "不能为空",
                ));
            } else if !ids.insert(region.id.clone()) {
                errors.push(ConfigError::new(
                    "regions.json",
                    format!("{base}.id"),
                    format!("区域 id 重复：{}", region.id),
                ));
            }
            if region.cost < Dec::ZERO {
                errors.push(ConfigError::new(
                    "regions.json",
                    format!("{base}.cost"),
                    "解锁成本不能为负",
                ));
            }
            if !region.production_bonus.is_finite() {
                errors.push(ConfigError::new(
                    "regions.json",
                    format!("{base}.productionBonus"),
                    "必须是有限数",
                ));
            }
            if !region.logistics.is_finite() || region.logistics <= 0.0 {
                errors.push(ConfigError::new(
                    "regions.json",
                    format!("{base}.logistics"),
                    "物流容量必须大于 0",
                ));
            }
        }
        for pair in file.regions.windows(2) {
            if pair[1].era_requirement < pair[0].era_requirement {
                errors.push(ConfigError::new(
                    "regions.json",
                    "regions",
                    "时代要求必须单调不减",
                ));
            }
        }

        if errors.is_empty() {
            Ok(Self {
                regions: file.regions,
            })
        } else {
            Err(errors)
        }
    }

    pub fn regions(&self) -> &[RegionDef] {
        &self.regions
    }

    pub fn region(&self, id: &str) -> Option<&RegionDef> {
        self.regions.iter().find(|region| region.id == id)
    }

    pub fn starting(&self) -> Option<&RegionDef> {
        self.regions.first()
    }

    /// 下一个待解锁区域（按配置顺序）。
    pub fn next(&self, unlocked: &BTreeSet<String>) -> Option<&RegionDef> {
        self.regions
            .iter()
            .find(|region| !unlocked.contains(&region.id))
    }

    /// 已解锁区域带来的全局加成。
    pub fn bonuses(&self, unlocked: &BTreeSet<String>) -> (f64, f64) {
        let mut production = 0.0;
        let mut logistics = 0.0;
        for region in &self.regions {
            if unlocked.contains(&region.id) {
                production += region.production_bonus;
                logistics += region.logistics;
            }
        }
        (production, logistics)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for RegionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for RegionError {}

fn error(code: &'static str, message: impl Into<String>) -> RegionError {
    RegionError {
        code,
        message: message.into(),
    }
}

/// 保证首个区域已解锁（新档/旧档启动时调用）。
pub fn ensure_starting(state: &mut GameState, config: &RegionConfig) {
    if state.regions.unlocked.is_empty() {
        if let Some(region) = config.starting() {
            state.regions.unlocked.insert(region.id.clone());
        }
    }
    refresh_capacity(state, config);
}

/// 重算物流容量与区域加成缓存。
pub fn refresh_capacity(state: &mut GameState, config: &RegionConfig) {
    state.regions.bonuses.clear();
    let mut logistics = 0.0;
    for region in config.regions() {
        if state.regions.unlocked.contains(&region.id) {
            logistics += region.logistics;
            state
                .regions
                .bonuses
                .insert(region.id.clone(), region.production_bonus);
        }
    }
    state.regions.capacity = logistics;
}

/// 把区域加成写入缓存（只作用于本区建筑，不再叠加到全局乘区）。
pub fn apply_bonuses(state: &mut GameState, config: &RegionConfig) {
    refresh_capacity(state, config);
}

/// 解锁区域。`current_era` 是当前时代下标。
pub fn unlock(
    state: &mut GameState,
    config: &RegionConfig,
    current_era: u32,
    id: &str,
) -> Result<(), RegionError> {
    let region = config
        .region(id)
        .ok_or_else(|| error("E_INVALID", format!("未知区域：{id}")))?;
    if state.regions.unlocked.contains(id) {
        return Err(error("E_INVALID", format!("{} 已解锁", region.name)));
    }

    // 必须按顺序解锁：前一个区域已解锁。
    let position = config
        .regions()
        .iter()
        .position(|candidate| candidate.id == id)
        .unwrap_or(0);
    if position > 0 {
        let previous = &config.regions()[position - 1];
        if !state.regions.unlocked.contains(&previous.id) {
            return Err(error("E_LOCKED", format!("需要先解锁 {}", previous.name)));
        }
    }

    if current_era < region.era_requirement {
        return Err(error(
            "E_LOCKED",
            format!(
                "{} 需要时代 E{}，当前 E{}",
                region.name,
                region.era_requirement + 1,
                current_era + 1
            ),
        ));
    }
    if state.money < region.cost {
        return Err(error(
            "E_FUNDS",
            format!(
                "解锁 {} 需要 {} 资金，现有 {}",
                region.name,
                region.cost.format(),
                state.money.format()
            ),
        ));
    }

    state.money = state.money - region.cost;
    state.regions.unlocked.insert(region.id.clone());
    refresh_capacity(state, config);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        ensure_starting(&mut state, config.regions());
        (state, config)
    }

    #[test]
    fn embedded_regions_are_valid() {
        let config = Config::embedded().expect("config");
        assert_eq!(config.regions().regions().len(), 6);
        assert_eq!(config.regions().starting().unwrap().id, "factory");
    }

    #[test]
    fn starting_region_is_unlocked() {
        let (state, _config) = setup();
        assert!(state.regions.unlocked.contains("factory"));
        assert!(state.regions.capacity > 0.0);
    }

    #[test]
    fn unlock_is_sequential() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000_000);
        let err = unlock(&mut state, config.regions(), 4, "city").unwrap_err();
        assert_eq!(err.code, "E_LOCKED");
        assert!(unlock(&mut state, config.regions(), 0, "complex").is_ok());
    }

    #[test]
    fn unlock_checks_era_and_money() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000_000);
        // 先解锁前置区域，才能单独验证时代/资金条件。
        unlock(&mut state, config.regions(), 0, "complex").expect("complex");

        assert_eq!(
            unlock(&mut state, config.regions(), 0, "city")
                .unwrap_err()
                .code,
            "E_LOCKED",
            "时代不足"
        );

        state.money = Dec::ZERO;
        let err = unlock(&mut state, config.regions(), 1, "city").unwrap_err();
        assert_eq!(err.code, "E_FUNDS");
    }

    #[test]
    fn bonuses_and_capacity_accumulate() {
        let (mut state, config) = setup();
        state.money = Dec::from_u64(1_000_000);
        let before = state.regions.capacity;
        unlock(&mut state, config.regions(), 0, "complex").expect("unlock");
        assert!(state.regions.capacity > before);
        let (production, _) = config.regions().bonuses(&state.regions.unlocked);
        assert!((production - 0.1).abs() < 1e-9);
    }
}
