//! 文明进化与转生（P5）。
//!
//! 三个概念：
//! - **文明等级**：由累计销售额（`lifetime_revenue`）决定，提供全局产能加成；
//! - **三层转生**：工业重组 / 文明跃迁 / 宇宙重构，各自有重置范围与货币公式；
//! - **永久成长**：永久科技（货币购买）与遗产（转生时选择），跨周目保留。
//!
//! 铁律（任务书 §8）：转生必须玩家主动触发、必须能预览"重置什么/保留什么/得到什么"，
//! 执行后写入不可回滚的转生历史。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    config::ConfigError,
    num::Dec,
    state::{GameState, PrestigeRecord, STARTING_MONEY},
    technology::Modifiers,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CivLevel {
    pub level: u32,
    pub name: String,
    pub threshold: Dec,
    #[serde(default)]
    pub production_bonus: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrestigeLayer {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub divisor: Dec,
    pub era_weight: f64,
    #[serde(default)]
    pub resets: Vec<String>,
    #[serde(default)]
    pub keeps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermanentUpgrade {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub base_cost: Dec,
    pub ratio: f64,
    pub max_level: u32,
    #[serde(default)]
    pub production_bonus: f64,
    #[serde(default)]
    pub cost_bonus: f64,
    #[serde(default)]
    pub market_bonus: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeritageItem {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub production_bonus: f64,
    #[serde(default)]
    pub energy_bonus: f64,
    #[serde(default)]
    pub market_bonus: f64,
    #[serde(default)]
    pub cost_bonus: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CivFile {
    pub version: u32,
    pub levels: Vec<CivLevel>,
    pub layers: Vec<PrestigeLayer>,
    #[serde(default)]
    pub permanent: Vec<PermanentUpgrade>,
    #[serde(default)]
    pub heritage: Vec<HeritageItem>,
    #[serde(default = "default_picks")]
    pub heritage_picks: u32,
}

fn default_picks() -> u32 {
    2
}

/// 校验并索引后的文明配置。
#[derive(Debug, Clone, PartialEq)]
pub struct CivConfig {
    levels: Vec<CivLevel>,
    layers: Vec<PrestigeLayer>,
    permanent: Vec<PermanentUpgrade>,
    heritage: Vec<HeritageItem>,
    heritage_picks: u32,
}

impl CivConfig {
    pub fn empty() -> Self {
        Self {
            levels: vec![CivLevel {
                level: 1,
                name: "起点".to_string(),
                threshold: Dec::ZERO,
                production_bonus: 0.0,
            }],
            layers: Vec::new(),
            permanent: Vec::new(),
            heritage: Vec::new(),
            heritage_picks: 0,
        }
    }

    pub fn new(file: CivFile) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();
        if file.version != crate::config::CONFIG_VERSION {
            errors.push(ConfigError::new(
                "civilization.json",
                "version",
                "配置版本不匹配",
            ));
        }
        if file.levels.is_empty() {
            errors.push(ConfigError::new(
                "civilization.json",
                "levels",
                "至少需要一个文明等级",
            ));
        }
        if !file.levels.is_empty() && file.levels[0].threshold != Dec::ZERO {
            errors.push(ConfigError::new(
                "civilization.json",
                "levels[0].threshold",
                "第一级阈值必须为 0",
            ));
        }
        for pair in file.levels.windows(2) {
            if pair[1].threshold <= pair[0].threshold {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "levels",
                    "等级阈值必须严格递增",
                ));
            }
        }

        let mut layer_ids = BTreeSet::new();
        for layer in &file.layers {
            if !layer_ids.insert(layer.id.clone()) {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "layers[].id",
                    format!("转生层 id 重复：{}", layer.id),
                ));
            }
            if layer.divisor <= Dec::ZERO || layer.divisor.to_f64() <= 0.0 {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "layers[].divisor",
                    "除数必须大于 0",
                ));
            }
            if !layer.era_weight.is_finite() || layer.era_weight < 0.0 {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "layers[].eraWeight",
                    "时代权重必须是非负有限数",
                ));
            }
            if !matches!(
                layer.currency.as_str(),
                "shards" | "civPoints" | "cosmicPoints"
            ) {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "layers[].currency",
                    format!("未知货币：{}", layer.currency),
                ));
            }
        }

        let mut permanent_ids = BTreeSet::new();
        for upgrade in &file.permanent {
            if !permanent_ids.insert(upgrade.id.clone()) {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "permanent[].id",
                    format!("永久科技 id 重复：{}", upgrade.id),
                ));
            }
            if upgrade.base_cost < Dec::ZERO || !upgrade.ratio.is_finite() || upgrade.ratio < 1.0 {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "permanent[]",
                    "成本/倍率非法",
                ));
            }
            if upgrade.max_level == 0 {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "permanent[].maxLevel",
                    "等级上限至少为 1",
                ));
            }
            if !matches!(
                upgrade.currency.as_str(),
                "shards" | "civPoints" | "cosmicPoints"
            ) {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "permanent[].currency",
                    format!("未知货币：{}", upgrade.currency),
                ));
            }
        }

        let mut heritage_ids = BTreeSet::new();
        for item in &file.heritage {
            if !heritage_ids.insert(item.id.clone()) {
                errors.push(ConfigError::new(
                    "civilization.json",
                    "heritage[].id",
                    format!("遗产 id 重复：{}", item.id),
                ));
            }
        }
        if file.heritage_picks as usize > file.heritage.len() {
            errors.push(ConfigError::new(
                "civilization.json",
                "heritagePicks",
                "可选遗产数量不能超过遗产池大小",
            ));
        }

        if errors.is_empty() {
            let mut levels = file.levels;
            levels.sort_by_key(|level| level.level);
            Ok(Self {
                levels,
                layers: file.layers,
                permanent: file.permanent,
                heritage: file.heritage,
                heritage_picks: file.heritage_picks,
            })
        } else {
            Err(errors)
        }
    }

    pub fn levels(&self) -> &[CivLevel] {
        &self.levels
    }

    pub fn layers(&self) -> &[PrestigeLayer] {
        &self.layers
    }

    pub fn permanent(&self) -> &[PermanentUpgrade] {
        &self.permanent
    }

    pub fn heritage(&self) -> &[HeritageItem] {
        &self.heritage
    }

    pub fn heritage_picks(&self) -> u32 {
        self.heritage_picks
    }

    pub fn layer(&self, id: &str) -> Option<&PrestigeLayer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    pub fn permanent_upgrade(&self, id: &str) -> Option<&PermanentUpgrade> {
        self.permanent.iter().find(|upgrade| upgrade.id == id)
    }

    pub fn heritage_item(&self, id: &str) -> Option<&HeritageItem> {
        self.heritage.iter().find(|item| item.id == id)
    }

    /// 当前销售额对应的文明等级。
    pub fn level_for(&self, revenue: Dec) -> &CivLevel {
        let mut current = &self.levels[0];
        for level in &self.levels {
            if revenue >= level.threshold {
                current = level;
            }
        }
        current
    }

    /// 永久科技升到下一级的成本。
    pub fn permanent_cost(&self, upgrade: &PermanentUpgrade, current_level: u32) -> Dec {
        upgrade.base_cost * Dec::from_f64(upgrade.ratio.powi(current_level as i32))
    }

    /// 汇总"文明等级 + 永久科技 + 遗产"带来的加成。
    pub fn bonuses(&self, state: &GameState) -> Modifiers {
        let mut modifiers = Modifiers::default();
        let level = self.level_for(state.civilization.lifetime_revenue);
        modifiers.production += level.production_bonus;

        for upgrade in &self.permanent {
            let owned = state
                .civilization
                .permanent
                .get(&upgrade.id)
                .copied()
                .unwrap_or(0);
            if owned == 0 {
                continue;
            }
            let factor = f64::from(owned);
            modifiers.production += upgrade.production_bonus * factor;
            modifiers.cost += upgrade.cost_bonus * factor;
            modifiers.market += upgrade.market_bonus * factor;
        }

        for id in &state.civilization.heritage {
            if let Some(item) = self.heritage_item(id) {
                modifiers.production += item.production_bonus;
                modifiers.energy += item.energy_bonus;
                modifiers.market += item.market_bonus;
                modifiers.cost += item.cost_bonus;
            }
        }
        modifiers
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CivError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for CivError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for CivError {}

fn error(code: &'static str, message: impl Into<String>) -> CivError {
    CivError {
        code,
        message: message.into(),
    }
}

/// 转生预览。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrestigePreview {
    pub layer: String,
    pub name: String,
    pub currency: String,
    pub reward: Dec,
    pub resets: Vec<String>,
    pub keeps: Vec<String>,
    pub peak_era: u32,
    pub heritage_picks: u32,
}

/// 转生回执。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrestigeReceipt {
    pub layer: String,
    pub currency: String,
    pub reward: Dec,
    pub count: u32,
    pub year: u32,
}

fn reward_for(state: &GameState, layer: &PrestigeLayer) -> Dec {
    let revenue = state.civilization.lifetime_revenue.to_f64().max(0.0);
    let divisor = layer.divisor.to_f64().max(1.0);
    let base = (revenue / divisor).sqrt();
    let multiplier = 1.0 + f64::from(state.civilization.peak_era) * layer.era_weight;
    let reward = (base * multiplier).floor();
    if reward.is_finite() && reward > 0.0 {
        Dec::from_f64(reward)
    } else {
        Dec::ZERO
    }
}

/// 预览某层转生。
pub fn preview(
    state: &GameState,
    config: &CivConfig,
    layer_id: &str,
) -> Result<PrestigePreview, CivError> {
    let layer = config
        .layer(layer_id)
        .ok_or_else(|| error("E_INVALID", format!("未知转生层：{layer_id}")))?;
    Ok(PrestigePreview {
        layer: layer.id.clone(),
        name: layer.name.clone(),
        currency: layer.currency.clone(),
        reward: reward_for(state, layer),
        resets: layer.resets.clone(),
        keeps: layer.keeps.clone(),
        peak_era: state.civilization.peak_era,
        heritage_picks: config.heritage_picks,
    })
}

fn add_currency(state: &mut GameState, currency: &str, amount: Dec) -> Result<(), CivError> {
    match currency {
        "shards" => state.civilization.shards = state.civilization.shards + amount,
        "civPoints" => state.civilization.civ_points = state.civilization.civ_points + amount,
        "cosmicPoints" => {
            state.civilization.cosmic_points = state.civilization.cosmic_points + amount
        }
        other => return Err(error("E_INVALID", format!("未知货币：{other}"))),
    }
    Ok(())
}

/// 执行转生。`heritage` 是可选的遗产选择（不超过配置上限）。
pub fn execute(
    state: &mut GameState,
    config: &CivConfig,
    calendar: &crate::calendar::Calendar,
    layer_id: &str,
    heritage: &[String],
) -> Result<PrestigeReceipt, CivError> {
    let layer = config
        .layer(layer_id)
        .ok_or_else(|| error("E_INVALID", format!("未知转生层：{layer_id}")))?;
    if state.civilization.lifetime_revenue <= Dec::ZERO {
        return Err(error("E_LOCKED", "累计销售额为 0，暂时无法转生"));
    }
    if heritage.len() as u32 > config.heritage_picks {
        return Err(error(
            "E_INVALID",
            format!("最多选择 {} 项遗产", config.heritage_picks),
        ));
    }
    for id in heritage {
        if config.heritage_item(id).is_none() {
            return Err(error("E_INVALID", format!("未知遗产：{id}")));
        }
    }

    let reward = reward_for(state, layer);
    let year = calendar.year_at(state.game_seconds);

    // 1. 发奖与记录（不可回滚）。
    add_currency(state, &layer.currency, reward)?;
    state.civilization.prestige_count = state.civilization.prestige_count.saturating_add(1);
    state.civilization.history.push(PrestigeRecord {
        layer: layer.id.clone(),
        at_game_seconds: state.game_seconds,
        reward,
        year,
    });
    if !heritage.is_empty() {
        state.civilization.heritage = heritage.to_vec();
    }

    // 2. 重置范围。
    state.inventory.clear();
    state.buildings.clear();
    state.next_building_id = 1;
    state.money = Dec::from_u64(STARTING_MONEY);
    state.research = Default::default();
    state.market.sold.clear();

    match layer.id.as_str() {
        "leap" => {
            state.game_seconds = 0.0;
        }
        "cosmos" => {
            state.game_seconds = 0.0;
            state.civilization.lifetime_revenue = Dec::ZERO;
            state.civilization.level = 1;
        }
        _ => {}
    }

    Ok(PrestigeReceipt {
        layer: layer.id.clone(),
        currency: layer.currency.clone(),
        reward,
        count: state.civilization.prestige_count,
        year,
    })
}

/// 购买一级永久科技。
pub fn buy_permanent(state: &mut GameState, config: &CivConfig, id: &str) -> Result<u32, CivError> {
    let upgrade = config
        .permanent_upgrade(id)
        .ok_or_else(|| error("E_INVALID", format!("未知永久科技：{id}")))?;
    let current = state.civilization.permanent.get(id).copied().unwrap_or(0);
    if current >= upgrade.max_level {
        return Err(error("E_CAPACITY", "已达等级上限"));
    }
    let cost = config.permanent_cost(upgrade, current);

    let wallet = match upgrade.currency.as_str() {
        "shards" => &mut state.civilization.shards,
        "civPoints" => &mut state.civilization.civ_points,
        "cosmicPoints" => &mut state.civilization.cosmic_points,
        other => return Err(error("E_INVALID", format!("未知货币：{other}"))),
    };
    if *wallet < cost {
        return Err(error(
            "E_FUNDS",
            format!(
                "需要 {} {}，现有 {}",
                cost.format(),
                upgrade.currency,
                wallet.format()
            ),
        ));
    }
    *wallet = *wallet - cost;
    let next = current + 1;
    state.civilization.permanent.insert(id.to_string(), next);
    Ok(next)
}

/// 每拍刷新文明等级；等级变化时返回新等级。
pub fn refresh_level(state: &mut GameState, config: &CivConfig) -> Option<u32> {
    let level = config.level_for(state.civilization.lifetime_revenue).level;
    if level != state.civilization.level {
        state.civilization.level = level;
        Some(level)
    } else {
        None
    }
}

/// 把文明加成叠加到 `state.modifiers`（必须先做科技刷新）。
pub fn apply_bonuses(state: &mut GameState, config: &CivConfig) {
    let bonuses = config.bonuses(state);
    state.modifiers.production += bonuses.production;
    state.modifiers.energy += bonuses.energy;
    state.modifiers.market += bonuses.market;
    state.modifiers.cost += bonuses.cost;
}

/// 永久科技下一级成本（快照用）。
pub fn permanent_next_cost(config: &CivConfig, state: &GameState, id: &str) -> Dec {
    let Some(upgrade) = config.permanent_upgrade(id) else {
        return Dec::ZERO;
    };
    let level = state.civilization.permanent.get(id).copied().unwrap_or(0);
    config.permanent_cost(upgrade, level)
}

/// 记录一次销售额（用于文明等级与转生公式）。
pub fn record_revenue(state: &mut GameState, amount: Dec) {
    if amount > Dec::ZERO {
        state.civilization.lifetime_revenue = state.civilization.lifetime_revenue + amount;
    }
}

/// 更新历史峰值时代。
pub fn record_era(state: &mut GameState, era_index: u32) {
    if era_index > state.civilization.peak_era {
        state.civilization.peak_era = era_index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn calendar(config: &Config) -> crate::calendar::Calendar {
        crate::calendar::Calendar::from_config(config.eras())
    }

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let state = GameState::starter(config.defs(), 1_000, 1);
        (state, config)
    }

    #[test]
    fn embedded_config_is_valid() {
        let config = Config::embedded().expect("config");
        assert_eq!(config.civilization().levels().len(), 5);
        assert_eq!(config.civilization().layers().len(), 3);
        assert_eq!(config.civilization().permanent().len(), 3);
        assert_eq!(config.civilization().heritage_picks(), 2);
    }

    #[test]
    fn level_rises_with_revenue() {
        let (mut state, config) = setup();
        let civ = config.civilization();
        assert_eq!(civ.level_for(Dec::ZERO).level, 1);
        state.civilization.lifetime_revenue = Dec::from_u64(2_500);
        assert_eq!(civ.level_for(state.civilization.lifetime_revenue).level, 2);
        assert_eq!(refresh_level(&mut state, civ), Some(2), "等级变化应被报告");
    }

    #[test]
    fn preview_reports_reward_and_scope() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(10_000);
        state.civilization.peak_era = 2;
        let preview = preview(&state, config.civilization(), "reorg").expect("preview");
        assert!(preview.reward > Dec::ZERO);
        assert!(preview.resets.iter().any(|item| item.contains("资源")));
    }

    #[test]
    fn execute_resets_industry_and_pays_currency() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(50_000);
        state.set_amount("steel", Dec::from_u64(100));
        state.money = Dec::from_u64(9_999);

        let receipt = execute(
            &mut state,
            config.civilization(),
            &calendar(&config),
            "reorg",
            &[],
        )
        .expect("execute");
        assert!(receipt.reward > Dec::ZERO);
        assert_eq!(state.money, Dec::from_u64(STARTING_MONEY));
        assert_eq!(state.amount("steel"), Dec::ZERO);
        assert_eq!(state.civilization.prestige_count, 1);
        assert_eq!(state.civilization.history.len(), 1);
        assert_eq!(state.civilization.shards, receipt.reward);
    }

    #[test]
    fn leap_resets_time_but_keeps_heritage() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(50_000);
        state.game_seconds = 5_000.0;
        execute(
            &mut state,
            config.civilization(),
            &calendar(&config),
            "leap",
            &["steam_core".to_string()],
        )
        .expect("execute");
        assert_eq!(state.game_seconds, 0.0);
        assert_eq!(state.civilization.heritage, vec!["steam_core".to_string()]);
    }

    #[test]
    fn cosmos_resets_lifetime_revenue() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(100_000);
        state.civilization.peak_era = 3;
        execute(
            &mut state,
            config.civilization(),
            &calendar(&config),
            "cosmos",
            &[],
        )
        .expect("execute");
        assert_eq!(state.civilization.lifetime_revenue, Dec::ZERO);
        assert_eq!(state.civilization.peak_era, 3, "峰值时代应保留");
    }

    #[test]
    fn heritage_selection_is_limited() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(10_000);
        let err = execute(
            &mut state,
            config.civilization(),
            &calendar(&config),
            "reorg",
            &[
                "steam_core".into(),
                "grid_master".into(),
                "trade_route".into(),
            ],
        )
        .unwrap_err();
        assert_eq!(err.code, "E_INVALID");
    }

    #[test]
    fn buy_permanent_deducts_currency_and_raises_bonus() {
        let (mut state, config) = setup();
        state.civilization.shards = Dec::from_u64(1_000);
        let level = buy_permanent(&mut state, config.civilization(), "tooling").expect("buy");
        assert_eq!(level, 1);
        assert!(state.civilization.shards < Dec::from_u64(1_000));
        let bonuses = config.civilization().bonuses(&state);
        assert!((bonuses.production - 0.03).abs() < 1e-9);
    }

    #[test]
    fn bonuses_include_level_and_heritage() {
        let (mut state, config) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(20_000);
        state.civilization.heritage = vec!["steam_core".to_string()];
        let bonuses = config.civilization().bonuses(&state);
        // 3 级文明 10% + 遗产 5%
        assert!((bonuses.production - 0.15).abs() < 1e-9);
    }
}
