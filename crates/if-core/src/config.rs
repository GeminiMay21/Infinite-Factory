//! 配置加载与校验（P1 起：`assets/config/*.json` 编译期嵌入）。
//!
//! 三条原则：
//! 1. **配置是数据，不是代码**。策划改数值只动 JSON，不动 Rust。
//! 2. **校验失败拒绝启动**，并在错误里指明文件、字段与原因，而不是运行时才炸。
//! 3. **嵌入构建产物**：用 `include_str!` 而不是运行时读文件，避免玩家误删/篡改配置，
//!    也避免「开发机能跑、发布版找不到配置」这类事故。
//!
//! P1 只接入 `eras.json`（日历分段 + 时代定义）。其余配置随对应系统落地：
//! resources/buildings/recipes（P2）、upgrades（P2）、energy（P3）、
//! technologies（P4）、market/automation（P4）、regions（P6）、
//! evolution/prestige/heritage（P5）、events/achievements（P7/P8）。

use std::{collections::BTreeSet, error::Error, fmt};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{
    civilization::{CivConfig, CivFile},
    defs::{BuildingFile, GameDefs, RecipeFile, ResourceFile},
    region::{RegionConfig, RegionFile},
    technology::{TechFile, TechTree},
};

/// 当前支持的配置结构版本。结构变更必须 +1，并保证旧存档可迁移或可读。
pub const CONFIG_VERSION: u32 = 1;

/// 编译期嵌入的配置文本。构建产物自带配置，不依赖外部文件（防篡改/防丢失）。
const ERAS_JSON: &str = include_str!("../../../assets/config/eras.json");
const RESOURCES_JSON: &str = include_str!("../../../assets/config/resources.json");
const BUILDINGS_JSON: &str = include_str!("../../../assets/config/buildings.json");
const RECIPES_JSON: &str = include_str!("../../../assets/config/recipes.json");
const TECHNOLOGIES_JSON: &str = include_str!("../../../assets/config/technologies.json");
const CIVILIZATION_JSON: &str = include_str!("../../../assets/config/civilization.json");
const REGIONS_JSON: &str = include_str!("../../../assets/config/regions.json");
const EMPTY_TECH_JSON: &str = r#"{"version":1,"branches":[],"nodes":[]}"#;
const EMPTY_CIV_JSON: &str =
    r#"{"version":1,"levels":[{"level":1,"name":"起点","threshold":"0"}],"layers":[]}"#;
const EMPTY_REGIONS_JSON: &str = r#"{"version":1,"regions":[]}"#;

/// 一条配置错误：文件 + 字段路径 + 可读原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// 配置文件名，例如 `eras.json`。
    pub file: &'static str,
    /// 字段路径，例如 `segments[2].secondsPerYear`。
    pub path: String,
    /// 人话原因。
    pub message: String,
}

impl ConfigError {
    pub fn new(file: &'static str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            file,
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}：{}", self.file, self.path, self.message)
    }
}

impl Error for ConfigError {}

/// 日历结构：一年分几个月、一月分几天、一天分几小时。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CalendarConfig {
    pub months_per_year: u32,
    pub days_per_month: u32,
    pub hours_per_day: u32,
}

impl CalendarConfig {
    /// 一年的天数。
    pub fn days_per_year(self) -> u32 {
        self.months_per_year.saturating_mul(self.days_per_month)
    }
}

/// 一个时间分段：从 `from_year` 年起，每年占多少个游戏秒。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SegmentConfig {
    pub from_year: u32,
    pub seconds_per_year: f64,
    /// 该分段所属时代 id，必须能在 `eras` 里找到。
    pub era: String,
}

/// 时代定义。`index` 用于乘区与展示排序，必须从 0 连续。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EraDefinition {
    pub id: String,
    pub name: String,
    pub index: u32,
    #[serde(default)]
    pub unlocks: Vec<String>,
}

/// `eras.json` 的完整结构。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EraConfig {
    pub version: u32,
    pub calendar: CalendarConfig,
    pub segments: Vec<SegmentConfig>,
    pub eras: Vec<EraDefinition>,
}

impl EraConfig {
    /// 全量结构校验。返回空 `Vec` 表示通过；否则一次列出全部问题（不让玩家改一个跑一次）。
    pub fn validate(&self) -> Vec<ConfigError> {
        let mut errors = Vec::new();
        self.check_version(&mut errors);
        self.check_calendar(&mut errors);
        self.check_segments(&mut errors);
        self.check_eras(&mut errors);
        errors
    }

    fn check_version(&self, errors: &mut Vec<ConfigError>) {
        if self.version != CONFIG_VERSION {
            errors.push(ConfigError::new(
                "eras.json",
                "version",
                format!("配置版本为 {}，本程序只支持 {CONFIG_VERSION}", self.version),
            ));
        }
    }

    fn check_calendar(&self, errors: &mut Vec<ConfigError>) {
        let calendar = self.calendar;
        if !(1..=100).contains(&calendar.months_per_year) {
            errors.push(ConfigError::new(
                "eras.json",
                "calendar.monthsPerYear",
                format!("应为 1..=100，实际 {}", calendar.months_per_year),
            ));
        }
        if !(1..=100).contains(&calendar.days_per_month) {
            errors.push(ConfigError::new(
                "eras.json",
                "calendar.daysPerMonth",
                format!("应为 1..=100，实际 {}", calendar.days_per_month),
            ));
        }
        if !(1..=100).contains(&calendar.hours_per_day) {
            errors.push(ConfigError::new(
                "eras.json",
                "calendar.hoursPerDay",
                format!("应为 1..=100，实际 {}", calendar.hours_per_day),
            ));
        }
    }

    fn check_segments(&self, errors: &mut Vec<ConfigError>) {
        if self.segments.is_empty() {
            errors.push(ConfigError::new(
                "eras.json",
                "segments",
                "至少需要一个时间分段",
            ));
            return;
        }

        if self.segments[0].from_year != 1 {
            errors.push(ConfigError::new(
                "eras.json",
                "segments[0].fromYear",
                format!(
                    "第一个分段必须从第 1 年开始，实际 {}",
                    self.segments[0].from_year
                ),
            ));
        }

        for (index, segment) in self.segments.iter().enumerate() {
            let path = format!("segments[{index}].secondsPerYear");
            if !segment.seconds_per_year.is_finite() {
                errors.push(ConfigError::new("eras.json", path, "必须是有限数值"));
            } else if segment.seconds_per_year <= 0.0 {
                errors.push(ConfigError::new(
                    "eras.json",
                    path,
                    format!("必须大于 0，实际 {}", segment.seconds_per_year),
                ));
            } else if segment.seconds_per_year > 1.0e9 {
                errors.push(ConfigError::new(
                    "eras.json",
                    path,
                    "过大：单个游戏年超过 1e9 秒会让时间曲线失去意义",
                ));
            }

            if let Some(next) = self.segments.get(index + 1) {
                if next.from_year <= segment.from_year {
                    errors.push(ConfigError::new(
                        "eras.json",
                        format!("segments[{}].fromYear", index + 1),
                        format!(
                            "必须严格大于上一段的 {}，实际 {}",
                            segment.from_year, next.from_year
                        ),
                    ));
                }
            }
        }
    }

    fn check_eras(&self, errors: &mut Vec<ConfigError>) {
        if self.eras.is_empty() {
            errors.push(ConfigError::new(
                "eras.json",
                "eras",
                "至少需要一个时代定义",
            ));
            return;
        }

        let mut ids = BTreeSet::new();
        let mut indexes = BTreeSet::new();
        for (index, era) in self.eras.iter().enumerate() {
            let base = format!("eras[{index}]");
            if era.id.trim().is_empty() {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("{base}.id"),
                    "不能为空",
                ));
            } else if !ids.insert(era.id.clone()) {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("{base}.id"),
                    format!("时代 id 重复：{}", era.id),
                ));
            }
            if era.name.trim().is_empty() {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("{base}.name"),
                    "不能为空",
                ));
            }
            if !indexes.insert(era.index) {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("{base}.index"),
                    format!("时代序号重复：{}", era.index),
                ));
            }
        }

        // 序号必须从 0 连续：后续乘区按序号取 2.5^n，缺号会静默改变强度。
        for index in 0..self.eras.len() as u32 {
            if !indexes.contains(&index) {
                errors.push(ConfigError::new(
                    "eras.json",
                    "eras[].index",
                    format!("时代序号必须从 0 连续排列，缺少 {index}"),
                ));
            }
        }

        for (index, segment) in self.segments.iter().enumerate() {
            if !ids.contains(&segment.era) {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("segments[{index}].era"),
                    format!("引用了不存在的时代：{}", segment.era),
                ));
            }
        }

        // 每个时代都至少被一个分段使用，否则它永远不会出现。
        let used: BTreeSet<&str> = self.segments.iter().map(|s| s.era.as_str()).collect();
        for (index, era) in self.eras.iter().enumerate() {
            if !used.contains(era.id.as_str()) {
                errors.push(ConfigError::new(
                    "eras.json",
                    format!("eras[{index}].id"),
                    format!("时代 {} 没有被任何分段使用，永远不会进入", era.id),
                ));
            }
        }
    }

    /// 按 id 查时代定义。
    pub fn era(&self, id: &str) -> Option<&EraDefinition> {
        self.eras.iter().find(|era| era.id == id)
    }
}

/// 全局配置：时间轴的 `eras` + 玩法的 `defs` + 科技的 `techs`。
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    eras: EraConfig,
    defs: GameDefs,
    techs: TechTree,
    civilization: CivConfig,
    regions: RegionConfig,
}

impl Config {
    /// 加载编译期嵌入的全部配置。启动时调用一次；失败即为致命错误（拒绝启动）。
    pub fn embedded() -> Result<Self, Vec<ConfigError>> {
        Self::from_all_parts(
            ERAS_JSON,
            RESOURCES_JSON,
            BUILDINGS_JSON,
            RECIPES_JSON,
            TECHNOLOGIES_JSON,
            CIVILIZATION_JSON,
            REGIONS_JSON,
        )
    }

    /// 四份玩法配置（科技/文明/区域为空），保留给只关心时间/生产的用例。
    pub fn from_parts(
        eras_json: &str,
        resources_json: &str,
        buildings_json: &str,
        recipes_json: &str,
    ) -> Result<Self, Vec<ConfigError>> {
        Self::from_all_parts(
            eras_json,
            resources_json,
            buildings_json,
            recipes_json,
            EMPTY_TECH_JSON,
            EMPTY_CIV_JSON,
            EMPTY_REGIONS_JSON,
        )
    }

    /// 从七份 JSON 文本加载（测试与热重载共用同一条校验路径）。
    pub fn from_all_parts(
        eras_json: &str,
        resources_json: &str,
        buildings_json: &str,
        recipes_json: &str,
        technologies_json: &str,
        civilization_json: &str,
        regions_json: &str,
    ) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();

        let eras: Option<EraConfig> = parse_json("eras.json", eras_json, &mut errors);
        if let Some(eras) = &eras {
            errors.extend(eras.validate());
        }

        let resources: Option<ResourceFile> =
            parse_json("resources.json", resources_json, &mut errors);
        let buildings: Option<BuildingFile> =
            parse_json("buildings.json", buildings_json, &mut errors);
        let recipes: Option<RecipeFile> = parse_json("recipes.json", recipes_json, &mut errors);
        let technologies: Option<TechFile> =
            parse_json("technologies.json", technologies_json, &mut errors);
        let civilization: Option<CivFile> =
            parse_json("civilization.json", civilization_json, &mut errors);
        let regions: Option<RegionFile> = parse_json("regions.json", regions_json, &mut errors);

        let defs = match (resources, buildings, recipes) {
            (Some(resources), Some(buildings), Some(recipes)) => {
                match GameDefs::new(resources, buildings, recipes) {
                    Ok(defs) => Some(defs),
                    Err(mut def_errors) => {
                        errors.append(&mut def_errors);
                        None
                    }
                }
            }
            _ => None,
        };

        let techs = match technologies {
            Some(file) => match TechTree::new(file) {
                Ok(tree) => Some(tree),
                Err(mut tech_errors) => {
                    errors.append(&mut tech_errors);
                    None
                }
            },
            None => None,
        };

        let civilization = match civilization {
            Some(file) => match CivConfig::new(file) {
                Ok(config) => Some(config),
                Err(mut civ_errors) => {
                    errors.append(&mut civ_errors);
                    None
                }
            },
            None => None,
        };

        let regions = match regions {
            Some(file) => match RegionConfig::new(file) {
                Ok(config) => Some(config),
                Err(mut region_errors) => {
                    errors.append(&mut region_errors);
                    None
                }
            },
            None => None,
        };

        match (eras, defs, techs, civilization, regions) {
            (Some(eras), Some(defs), Some(techs), Some(civilization), Some(regions))
                if errors.is_empty() =>
            {
                Ok(Self {
                    eras,
                    defs,
                    techs,
                    civilization,
                    regions,
                })
            }
            _ => Err(errors),
        }
    }

    /// 只加载 `eras.json`（时间/存档相关的测试与迁移场景使用）。
    pub fn from_eras_json(text: &str) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();
        let eras: Option<EraConfig> = parse_json("eras.json", text, &mut errors);
        let Some(eras) = eras else {
            return Err(errors);
        };
        errors.extend(eras.validate());
        if errors.is_empty() {
            Ok(Self {
                eras,
                defs: GameDefs::empty(),
                techs: TechTree::empty(),
                civilization: CivConfig::empty(),
                regions: RegionConfig::empty(),
            })
        } else {
            Err(errors)
        }
    }

    /// 配置整体版本。
    pub fn version(&self) -> u32 {
        self.eras.version
    }

    pub fn eras(&self) -> &EraConfig {
        &self.eras
    }

    pub fn defs(&self) -> &GameDefs {
        &self.defs
    }

    pub fn techs(&self) -> &TechTree {
        &self.techs
    }

    pub fn civilization(&self) -> &CivConfig {
        &self.civilization
    }

    pub fn regions(&self) -> &RegionConfig {
        &self.regions
    }
}

/// 解析一份配置；失败时记录文件名、行列与原因，并返回 `None`。
fn parse_json<T: DeserializeOwned>(
    file: &'static str,
    text: &str,
    errors: &mut Vec<ConfigError>,
) -> Option<T> {
    match serde_json::from_str(text) {
        Ok(value) => Some(value),
        Err(error) => {
            errors.push(ConfigError::new(
                file,
                format!("$（第 {} 行第 {} 列）", error.line(), error.column()),
                error.to_string(),
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_config_is_valid() {
        let config = Config::embedded().expect("仓库内 eras.json 必须通过校验");
        assert_eq!(config.version(), CONFIG_VERSION);
        assert!(!config.eras().segments.is_empty());
        assert!(!config.eras().eras.is_empty());
    }

    #[test]
    fn embedded_segments_start_at_year_one() {
        let config = Config::embedded().expect("embedded config");
        assert_eq!(config.eras().segments[0].from_year, 1);
        assert_eq!(config.eras().segments[0].era, "industrial");
    }

    fn valid_json() -> String {
        serde_json::json!({
            "version": CONFIG_VERSION,
            "calendar": { "monthsPerYear": 12, "daysPerMonth": 30, "hoursPerDay": 24 },
            "segments": [
                { "fromYear": 1, "secondsPerYear": 600.0, "era": "a" },
                { "fromYear": 11, "secondsPerYear": 1800.0, "era": "b" }
            ],
            "eras": [
                { "id": "a", "name": "甲", "index": 0 },
                { "id": "b", "name": "乙", "index": 1 }
            ]
        })
        .to_string()
    }

    #[test]
    fn accepts_valid_config() {
        assert!(Config::from_eras_json(&valid_json()).is_ok());
    }

    #[test]
    fn rejects_unknown_field() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["calendar"]["secondsPerYear"] = serde_json::json!(1);
        let error = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(error[0].message.contains("unknown field"), "{error:?}");
    }

    #[test]
    fn rejects_non_monotonic_years() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["segments"][1]["fromYear"] = serde_json::json!(1);
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.path == "segments[1].fromYear"),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_negative_seconds_per_year() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["segments"][0]["secondsPerYear"] = serde_json::json!(-1.0);
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.path == "segments[0].secondsPerYear"),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_dangling_era_reference() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["segments"][0]["era"] = serde_json::json!("missing");
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("不存在的时代")),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_duplicate_era_index() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["eras"][1]["index"] = serde_json::json!(0);
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("序号重复")),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_unused_era() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["eras"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "c", "name": "丙", "index": 2
            }));
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("永远不会进入")),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_bad_json_with_location() {
        let errors = Config::from_eras_json("{ not json }").unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].path.contains("第"), "{errors:?}");
    }

    #[test]
    fn reports_multiple_errors_at_once() {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["calendar"]["monthsPerYear"] = serde_json::json!(0);
        value["segments"][0]["secondsPerYear"] = serde_json::json!(0.0);
        let errors = Config::from_eras_json(&value.to_string()).unwrap_err();
        assert!(errors.len() >= 2, "{errors:?}");
    }
}
