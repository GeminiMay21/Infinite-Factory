//! 市场（P4 最小切片）：按资源基础价值卖出，换取资金。
//!
//! 完整市场（价格曲线、订单、自动销售）在 P4 后续实现；这里先提供**手动卖出**，
//! 目的只有一个：让「生产 → 卖钱 → 扩建」的循环闭合，游戏可以从沙盒变成可玩。
//!
//! 设计约束：
//! - 价格来自 `resources.json` 的 `baseValue`，前端不参与定价；
//! - 卖出数量支持"全部"，但必须 > 0 且不超过库存；
//! - 成交后立即改资金/库存，失败不改任何状态。

use serde::Serialize;

use crate::{defs::GameDefs, num::Dec, state::GameState};

/// 市场操作错误（错误码与生产命令共用一套语义）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarketError {
    pub code: &'static str,
    pub message: String,
}

impl MarketError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for MarketError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}：{}", self.code, self.message)
    }
}

impl std::error::Error for MarketError {}

/// 一笔成交回执。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaleReceipt {
    pub res: String,
    pub amount: String,
    pub unit_price: String,
    pub total: String,
}

/// 某资源的单价（基础价值）。
pub fn unit_price(defs: &GameDefs, res: &str) -> Result<Dec, MarketError> {
    let def = defs
        .resource(res)
        .ok_or_else(|| MarketError::new("E_INVALID", format!("未知资源：{res}")))?;
    if def.base_value <= Dec::ZERO {
        return Err(MarketError::new(
            "E_LOCKED",
            format!("{} 暂不可出售", def.name),
        ));
    }
    Ok(def.base_value)
}

/// 卖出资源。`amount` 为 `None` 表示"全部库存"。
pub fn sell(
    state: &mut GameState,
    defs: &GameDefs,
    res: &str,
    amount: Option<Dec>,
) -> Result<SaleReceipt, MarketError> {
    let price = unit_price(defs, res)?;
    let available = state.amount(res);
    let amount = match amount {
        Some(amount) => amount,
        None => available,
    };

    if amount <= Dec::ZERO {
        return Err(MarketError::new("E_INVALID", "卖出数量必须大于 0"));
    }
    if amount > available {
        return Err(MarketError::new(
            "E_MATERIAL",
            format!(
                "库存不足：想卖 {}，现有 {}",
                amount.format(),
                available.format()
            ),
        ));
    }

    let total = price * amount;
    state.set_amount(res, (available - amount).max(Dec::ZERO));
    state.money = state.money + total;

    Ok(SaleReceipt {
        res: res.to_string(),
        amount: amount.format(),
        unit_price: price.format(),
        total: total.format(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn setup() -> (GameState, Config) {
        let config = Config::embedded().expect("config");
        let mut state = GameState::starter(config.defs(), 1_000, 1);
        state.set_amount("steel", Dec::from_u64(10));
        (state, config)
    }

    #[test]
    fn sells_at_base_value() {
        let (mut state, config) = setup();
        let before = state.money;
        let receipt = sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(4)))
            .expect("sell");

        // 钢材 baseValue = 24。
        assert_eq!(receipt.total, "96");
        assert_eq!(state.amount("steel"), Dec::from_u64(6));
        assert_eq!(state.money, before + Dec::from_u64(96));
    }

    #[test]
    fn sells_everything_by_default() {
        let (mut state, config) = setup();
        sell(&mut state, config.defs(), "steel", None).expect("sell all");
        assert_eq!(state.amount("steel"), Dec::ZERO);
    }

    #[test]
    fn rejects_oversell_without_changing_state() {
        let (mut state, config) = setup();
        let money = state.money;
        let error = sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(11)))
            .unwrap_err();
        assert_eq!(error.code, "E_MATERIAL");
        assert_eq!(state.amount("steel"), Dec::from_u64(10));
        assert_eq!(state.money, money);
    }

    #[test]
    fn rejects_zero_and_unknown() {
        let (mut state, config) = setup();
        assert_eq!(
            sell(&mut state, config.defs(), "steel", Some(Dec::ZERO))
                .unwrap_err()
                .code,
            "E_INVALID"
        );
        assert_eq!(
            sell(&mut state, config.defs(), "unobtanium", None)
                .unwrap_err()
                .code,
            "E_INVALID"
        );
    }

    #[test]
    fn empty_stock_rejects_sell_all() {
        let (mut state, config) = setup();
        assert_eq!(
            sell(&mut state, config.defs(), "iron_ore", None)
                .unwrap_err()
                .code,
            "E_INVALID"
        );
    }

    #[test]
    fn every_resource_has_a_price() {
        let config = Config::embedded().expect("config");
        for resource in config.defs().resources() {
            assert!(
                unit_price(config.defs(), &resource.id).is_ok(),
                "{} 缺少售价",
                resource.id
            );
        }
    }
}
