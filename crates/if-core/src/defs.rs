//! 玩法定义：资源、建筑、配方（`assets/config/*.json` 的 Rust 投影）。
//!
//! 这一层只做三件事：
//! 1. **解析**：三份 JSON 各自的结构；
//! 2. **校验**：id 唯一、引用存在、数值合法、配方图无环；
//! 3. **预计算**：配方拓扑序（生产求解器按这个顺序逐级计算，保证上游先于下游）。
//!
//! 不在这里做的事：任何与玩家状态相关的计算（产量、成本、升级）。那些在
//! `production` 里，且必须能被单测直接调用。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{config::ConfigError, num::Dec};

/// 资源定义。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceDef {
    pub id: String,
    pub name: String,
    /// `raw` / `intermediate` / `product`。
    pub category: String,
    #[serde(default)]
    pub unit: String,
    /// 基础价值（用于市场与统计，P4 起生效）。
    #[serde(default)]
    pub base_value: Dec,
    /// 单资源仓储上限。
    pub capacity: Dec,
    /// 市场价格衰减尺度：累计卖出该数量后价格减半。缺省取容量的 10%。
    #[serde(default)]
    pub market_scale: Option<Dec>,
}

/// 配方的一项输入/输出。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Amount {
    pub res: String,
    pub amount: Dec,
}

/// 建造/升级的资源成本项。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CostItem {
    pub res: String,
    pub amount: Dec,
}

/// 建筑定义。P2 一座建筑绑定一条配方（多配方槽位在 P3 扩展）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildingDef {
    pub id: String,
    pub name: String,
    pub tier: u32,
    pub recipe: String,
    /// 建造第一座所需的资金。
    #[serde(default)]
    pub money_cost: Dec,
    /// 建造第一座所需的材料。
    #[serde(default)]
    pub resource_costs: Vec<CostItem>,
    /// 每升一级的成本倍率（> 1）。
    pub upgrade_ratio: f64,
    pub max_count: u32,
    pub max_level: u32,
}

/// 配方定义。`cycleSec` 是「一台 1 级建筑完成一次配方」所需的游戏秒。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecipeDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub inputs: Vec<Amount>,
    pub outputs: Vec<Amount>,
    pub cycle_sec: f64,
    pub building: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceFile {
    pub version: u32,
    pub resources: Vec<ResourceDef>,
}

/// 开局赠送的建筑。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartingBuilding {
    pub building: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildingFile {
    pub version: u32,
    pub buildings: Vec<BuildingDef>,
    /// 新游戏开局自带的生产建筑。
    #[serde(default)]
    pub starting: Vec<StartingBuilding>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecipeFile {
    pub version: u32,
    pub recipes: Vec<RecipeDef>,
}

/// 校验并预计算后的玩法定义集合。
#[derive(Debug, Clone, PartialEq)]
pub struct GameDefs {
    resources: Vec<ResourceDef>,
    buildings: Vec<BuildingDef>,
    recipes: Vec<RecipeDef>,
    /// 配方拓扑序：上游配方在前。
    order: Vec<usize>,
    capacity: BTreeMap<String, Dec>,
    starting: Vec<StartingBuilding>,
}

impl GameDefs {
    /// 空定义（只测时间/存档的用例用）。
    pub fn empty() -> Self {
        Self {
            resources: Vec::new(),
            buildings: Vec::new(),
            recipes: Vec::new(),
            order: Vec::new(),
            capacity: BTreeMap::new(),
            starting: Vec::new(),
        }
    }

    /// 校验三份配置并建立索引。返回全部错误而不是第一个。
    pub fn new(
        resources: ResourceFile,
        buildings: BuildingFile,
        recipes: RecipeFile,
    ) -> Result<Self, Vec<ConfigError>> {
        let mut errors = Vec::new();
        check_version("resources.json", resources.version, &mut errors);
        check_version("buildings.json", buildings.version, &mut errors);
        check_version("recipes.json", recipes.version, &mut errors);

        let resource_ids = check_resources(&resources.resources, &mut errors);
        check_buildings(&buildings.buildings, &resource_ids, &mut errors);
        check_recipes(&recipes.recipes, &resource_ids, &mut errors);
        check_coverage(&buildings.buildings, &recipes.recipes, &mut errors);
        check_starting(&buildings.starting, &buildings.buildings, &mut errors);

        let order = match compute_order(&recipes.recipes) {
            Ok(order) => order,
            Err(cycle) => {
                let names: Vec<&str> = cycle
                    .iter()
                    .map(|index| recipes.recipes[*index].id.as_str())
                    .collect();
                errors.push(ConfigError::new(
                    "recipes.json",
                    "recipes",
                    format!("配方依赖成环：{}", names.join(" → ")),
                ));
                Vec::new()
            }
        };

        if !errors.is_empty() {
            return Err(errors);
        }

        let mut capacity = BTreeMap::new();
        for resource in &resources.resources {
            capacity.insert(resource.id.clone(), resource.capacity);
        }

        Ok(Self {
            resources: resources.resources,
            buildings: buildings.buildings,
            recipes: recipes.recipes,
            order,
            capacity,
            starting: buildings.starting,
        })
    }

    pub fn resources(&self) -> &[ResourceDef] {
        &self.resources
    }

    pub fn buildings(&self) -> &[BuildingDef] {
        &self.buildings
    }

    pub fn recipes(&self) -> &[RecipeDef] {
        &self.recipes
    }

    /// 配方拓扑序（上游在前）。
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    pub fn resource(&self, id: &str) -> Option<&ResourceDef> {
        self.resources.iter().find(|resource| resource.id == id)
    }

    pub fn building(&self, id: &str) -> Option<&BuildingDef> {
        self.buildings.iter().find(|building| building.id == id)
    }

    pub fn recipe(&self, id: &str) -> Option<&RecipeDef> {
        self.recipes.iter().find(|recipe| recipe.id == id)
    }

    /// 某资源的仓储上限；未定义资源返回 0（调用方应先校验资源存在）。
    pub fn capacity(&self, id: &str) -> Dec {
        self.capacity.get(id).copied().unwrap_or(Dec::ZERO)
    }

    /// 配方所属建筑。
    pub fn recipe_building(&self, recipe: &RecipeDef) -> Option<&BuildingDef> {
        self.building(&recipe.building)
    }

    /// 开局赠送的建筑。
    pub fn starting(&self) -> &[StartingBuilding] {
        &self.starting
    }
}

fn check_version(file: &'static str, version: u32, errors: &mut Vec<ConfigError>) {
    if version != crate::config::CONFIG_VERSION {
        errors.push(ConfigError::new(
            file,
            "version",
            format!(
                "配置版本为 {version}，本程序只支持 {}",
                crate::config::CONFIG_VERSION
            ),
        ));
    }
}

fn check_resources(resources: &[ResourceDef], errors: &mut Vec<ConfigError>) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for (index, resource) in resources.iter().enumerate() {
        let base = format!("resources[{index}]");
        if resource.id.trim().is_empty() {
            errors.push(ConfigError::new(
                "resources.json",
                format!("{base}.id"),
                "不能为空",
            ));
        } else if !ids.insert(resource.id.clone()) {
            errors.push(ConfigError::new(
                "resources.json",
                format!("{base}.id"),
                format!("资源 id 重复：{}", resource.id),
            ));
        }
        if resource.name.trim().is_empty() {
            errors.push(ConfigError::new(
                "resources.json",
                format!("{base}.name"),
                "不能为空",
            ));
        }
        if resource.capacity <= Dec::ZERO {
            errors.push(ConfigError::new(
                "resources.json",
                format!("{base}.capacity"),
                "仓储上限必须大于 0",
            ));
        }
        if resource.base_value < Dec::ZERO {
            errors.push(ConfigError::new(
                "resources.json",
                format!("{base}.baseValue"),
                "基础价值不能为负",
            ));
        }
    }
    ids
}

fn check_amounts(
    file: &'static str,
    path: &str,
    amounts: &[Amount],
    resource_ids: &BTreeSet<String>,
    errors: &mut Vec<ConfigError>,
) {
    for (index, item) in amounts.iter().enumerate() {
        let item_path = format!("{path}[{index}]");
        if item.amount <= Dec::ZERO {
            errors.push(ConfigError::new(
                file,
                format!("{item_path}.amount"),
                "数量必须大于 0",
            ));
        }
        if !resource_ids.contains(&item.res) {
            errors.push(ConfigError::new(
                file,
                format!("{item_path}.res"),
                format!("引用了不存在的资源：{}", item.res),
            ));
        }
    }
}

fn check_recipes(
    recipes: &[RecipeDef],
    resource_ids: &BTreeSet<String>,
    errors: &mut Vec<ConfigError>,
) {
    let mut ids = BTreeSet::new();
    for (index, recipe) in recipes.iter().enumerate() {
        let base = format!("recipes[{index}]");
        if recipe.id.trim().is_empty() {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("{base}.id"),
                "不能为空",
            ));
        } else if !ids.insert(recipe.id.clone()) {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("{base}.id"),
                format!("配方 id 重复：{}", recipe.id),
            ));
        }
        if !recipe.cycle_sec.is_finite() || recipe.cycle_sec <= 0.0 {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("{base}.cycleSec"),
                "周期必须是大于 0 的有限秒数",
            ));
        }
        if recipe.outputs.is_empty() {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("{base}.outputs"),
                "至少需要一项产出",
            ));
        }
        check_amounts(
            "recipes.json",
            &format!("{base}.inputs"),
            &recipe.inputs,
            resource_ids,
            errors,
        );
        check_amounts(
            "recipes.json",
            &format!("{base}.outputs"),
            &recipe.outputs,
            resource_ids,
            errors,
        );
        if recipe.building.trim().is_empty() {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("{base}.building"),
                "必须指定所属建筑",
            ));
        }
    }
}

fn check_buildings(
    buildings: &[BuildingDef],
    resource_ids: &BTreeSet<String>,
    errors: &mut Vec<ConfigError>,
) {
    let mut ids = BTreeSet::new();
    for (index, building) in buildings.iter().enumerate() {
        let base = format!("buildings[{index}]");
        if building.id.trim().is_empty() {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.id"),
                "不能为空",
            ));
        } else if !ids.insert(building.id.clone()) {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.id"),
                format!("建筑 id 重复：{}", building.id),
            ));
        }
        if building.money_cost < Dec::ZERO {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.moneyCost"),
                "资金成本不能为负",
            ));
        }
        for (cost_index, cost) in building.resource_costs.iter().enumerate() {
            if cost.amount < Dec::ZERO {
                errors.push(ConfigError::new(
                    "buildings.json",
                    format!("{base}.resourceCosts[{cost_index}].amount"),
                    "资源成本不能为负",
                ));
            }
            if !resource_ids.contains(&cost.res) {
                errors.push(ConfigError::new(
                    "buildings.json",
                    format!("{base}.resourceCosts[{cost_index}].res"),
                    format!("引用了不存在的资源：{}", cost.res),
                ));
            }
        }
        if !building.upgrade_ratio.is_finite() || building.upgrade_ratio < 1.0 {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.upgradeRatio"),
                "升级倍率必须 ≥ 1 且有限",
            ));
        }
        if building.max_count == 0 {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.maxCount"),
                "至少允许建造 1 座",
            ));
        }
        if building.max_level == 0 {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("{base}.maxLevel"),
                "等级上限至少为 1",
            ));
        }
    }
}

fn check_coverage(
    buildings: &[BuildingDef],
    recipes: &[RecipeDef],
    errors: &mut Vec<ConfigError>,
) {
    let recipe_ids: BTreeSet<&str> = recipes.iter().map(|recipe| recipe.id.as_str()).collect();
    let mut used: BTreeSet<&str> = BTreeSet::new();

    for (index, building) in buildings.iter().enumerate() {
        if !recipe_ids.contains(building.recipe.as_str()) {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("buildings[{index}].recipe"),
                format!("引用了不存在的配方：{}", building.recipe),
            ));
        } else {
            used.insert(building.recipe.as_str());
        }
    }

    for (index, recipe) in recipes.iter().enumerate() {
        if !used.contains(recipe.id.as_str()) {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("recipes[{index}].id"),
                format!("配方 {} 没有任何建筑能执行，永远不会产出", recipe.id),
            ));
        }
    }

    let building_ids: BTreeSet<&str> = buildings
        .iter()
        .map(|building| building.id.as_str())
        .collect();
    for (index, recipe) in recipes.iter().enumerate() {
        if !recipe.building.is_empty() && !building_ids.contains(recipe.building.as_str()) {
            errors.push(ConfigError::new(
                "recipes.json",
                format!("recipes[{index}].building"),
                format!("引用了不存在的建筑：{}", recipe.building),
            ));
        }
    }
}

fn check_starting(
    starting: &[StartingBuilding],
    buildings: &[BuildingDef],
    errors: &mut Vec<ConfigError>,
) {
    let ids: BTreeSet<&str> = buildings
        .iter()
        .map(|building| building.id.as_str())
        .collect();
    for (index, start) in starting.iter().enumerate() {
        if start.count == 0 {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("starting[{index}].count"),
                "数量必须大于 0",
            ));
        }
        if !ids.contains(start.building.as_str()) {
            errors.push(ConfigError::new(
                "buildings.json",
                format!("starting[{index}].building"),
                format!("引用了不存在的建筑：{}", start.building),
            ));
        }
    }
}

/// Kahn 拓扑排序。返回 `Err(仍有余量的配方下标)` 表示成环。
fn compute_order(recipes: &[RecipeDef]) -> Result<Vec<usize>, Vec<usize>> {
    let count = recipes.len();
    let mut adjacency: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); count];
    let mut indegree = vec![0usize; count];

    for (consumer, recipe) in recipes.iter().enumerate() {
        for input in &recipe.inputs {
            for (producer, other) in recipes.iter().enumerate() {
                let produces = other
                    .outputs
                    .iter()
                    .any(|output| output.res == input.res);
                if produces && adjacency[producer].insert(consumer) {
                    indegree[consumer] += 1;
                }
            }
        }
    }

    let mut ready: BTreeSet<usize> = indegree
        .iter()
        .enumerate()
        .filter(|(_, degree)| **degree == 0)
        .map(|(index, _)| index)
        .collect();
    let mut order = Vec::with_capacity(count);

    while let Some(&index) = ready.iter().next() {
        ready.remove(&index);
        order.push(index);
        for &next in &adjacency[index] {
            indegree[next] -= 1;
            if indegree[next] == 0 {
                ready.insert(next);
            }
        }
    }

    if order.len() == count {
        Ok(order)
    } else {
        Err((0..count)
            .filter(|index| indegree[*index] > 0)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn embedded_defs_are_valid() {
        let config = Config::embedded().expect("embedded config");
        let defs = config.defs();
        assert_eq!(defs.resources().len(), 7);
        assert_eq!(defs.buildings().len(), 8);
        assert_eq!(defs.recipes().len(), 8);
        assert_eq!(defs.order().len(), 8);
        assert_eq!(defs.starting().len(), 4);
    }

    #[test]
    fn topological_order_places_producers_first() {
        let config = Config::embedded().expect("embedded config");
        let defs = config.defs();
        let position = |recipe_id: &str| {
            defs.order()
                .iter()
                .position(|index| defs.recipes()[*index].id == recipe_id)
                .expect("recipe in order")
        };
        assert!(position("mine_iron") < position("smelt_iron"));
        assert!(position("smelt_iron") < position("make_steel"));
        assert!(position("mine_coal") < position("smelt_iron"));
    }

    fn resource(id: &str) -> ResourceDef {
        ResourceDef {
            id: id.to_string(),
            name: id.to_string(),
            category: "raw".to_string(),
            unit: "吨".to_string(),
            base_value: Dec::ONE,
            capacity: Dec::from_u64(1000),
            market_scale: None,
        }
    }

    fn recipe(id: &str, inputs: Vec<Amount>, outputs: Vec<Amount>) -> RecipeDef {
        RecipeDef {
            id: id.to_string(),
            name: id.to_string(),
            inputs,
            outputs,
            cycle_sec: 1.0,
            building: format!("{id}_building"),
        }
    }

    fn building(id: &str, recipe: &str) -> BuildingDef {
        BuildingDef {
            id: id.to_string(),
            name: id.to_string(),
            tier: 1,
            recipe: recipe.to_string(),
            money_cost: Dec::from_u64(10),
            resource_costs: Vec::new(),
            upgrade_ratio: 1.1,
            max_count: 10,
            max_level: 10,
        }
    }

    #[test]
    fn detects_recipe_cycle() {
        let result = GameDefs::new(
            ResourceFile {
                version: 1,
                resources: vec![resource("a"), resource("b")],
            },
            BuildingFile {
                version: 1,
                starting: Vec::new(),
                buildings: vec![
                    building("r1_building", "r1"),
                    building("r2_building", "r2"),
                ],
            },
            RecipeFile {
                version: 1,
                recipes: vec![
                    recipe(
                        "r1",
                        vec![Amount {
                            res: "b".into(),
                            amount: Dec::ONE,
                        }],
                        vec![Amount {
                            res: "a".into(),
                            amount: Dec::ONE,
                        }],
                    ),
                    recipe(
                        "r2",
                        vec![Amount {
                            res: "a".into(),
                            amount: Dec::ONE,
                        }],
                        vec![Amount {
                            res: "b".into(),
                            amount: Dec::ONE,
                        }],
                    ),
                ],
            },
        );
        let errors = result.unwrap_err();
        assert!(
            errors.iter().any(|error| error.message.contains("成环")),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_dangling_resource_reference() {
        let result = GameDefs::new(
            ResourceFile {
                version: 1,
                resources: vec![resource("a")],
            },
            BuildingFile {
                version: 1,
                starting: Vec::new(),
                buildings: vec![building("r_building", "r")],
            },
            RecipeFile {
                version: 1,
                recipes: vec![recipe(
                    "r",
                    Vec::new(),
                    vec![Amount {
                        res: "missing".into(),
                        amount: Dec::ONE,
                    }],
                )],
            },
        );
        let errors = result.unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("不存在的资源")),
            "{errors:?}"
        );
    }

    #[test]
    fn rejects_recipe_without_building() {
        let result = GameDefs::new(
            ResourceFile {
                version: 1,
                resources: vec![resource("a")],
            },
            BuildingFile {
                version: 1,
                starting: Vec::new(),
                buildings: vec![building("other_building", "other")],
            },
            RecipeFile {
                version: 1,
                recipes: vec![recipe(
                    "r",
                    Vec::new(),
                    vec![Amount {
                        res: "a".into(),
                        amount: Dec::ONE,
                    }],
                )],
            },
        );
        let errors = result.unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.message.contains("永远不会产出")),
            "{errors:?}"
        );
    }

    #[test]
    fn simple_chain_orders_correctly() {
        let defs = GameDefs::new(
            ResourceFile {
                version: 1,
                resources: vec![resource("a"), resource("b")],
            },
            BuildingFile {
                version: 1,
                starting: Vec::new(),
                buildings: vec![
                    building("harvest_building", "harvest"),
                    building("refine_building", "refine"),
                ],
            },
            RecipeFile {
                version: 1,
                recipes: vec![
                    recipe(
                        "harvest",
                        Vec::new(),
                        vec![Amount {
                            res: "a".into(),
                            amount: Dec::ONE,
                        }],
                    ),
                    recipe(
                        "refine",
                        vec![Amount {
                            res: "a".into(),
                            amount: Dec::ONE,
                        }],
                        vec![Amount {
                            res: "b".into(),
                            amount: Dec::ONE,
                        }],
                    ),
                ],
            },
        )
        .expect("valid defs");
        assert_eq!(defs.order().len(), 2);
        assert_eq!(defs.recipes()[defs.order()[0]].id, "harvest");
        assert_eq!(defs.recipes()[defs.order()[1]].id, "refine");
    }
}
