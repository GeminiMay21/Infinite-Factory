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

use crate::{civilization, defs::GameDefs, num::Dec, state::GameState, state::MarketOrder};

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

/// 某资源的当前单价。
///
/// 价格 = 基础价值 × 科技市场乘区 ÷ (1 + 累计卖出 / 价格衰减尺度)。
/// 卖得越多价格越低，鼓励卖出更高阶的产品；转生（P5）会重置累计量。
pub fn unit_price(defs: &GameDefs, state: &GameState, res: &str) -> Result<Dec, MarketError> {
    let def = defs
        .resource(res)
        .ok_or_else(|| MarketError::new("E_INVALID", format!("未知资源：{res}")))?;
    if def.base_value <= Dec::ZERO {
        return Err(MarketError::new(
            "E_LOCKED",
            format!("{} 暂不可出售", def.name),
        ));
    }

    let sold = state
        .market
        .sold
        .get(res)
        .copied()
        .unwrap_or(Dec::ZERO)
        .to_f64()
        .max(0.0);
    let scale = def
        .market_scale
        .map(|value| value.to_f64())
        .filter(|value| *value > 0.0)
        .unwrap_or_else(|| (def.capacity.to_f64() * 0.1).max(1.0));

    let decay = 1.0 / (1.0 + sold / scale);
    let price =
        def.base_value * Dec::from_f64(decay) * Dec::from_f64(state.modifiers.market_multiplier());
    Ok(price)
}

/// 订单生成间隔（游戏秒）。
pub const ORDER_INTERVAL_SEC: f64 = 120.0;
/// 订单有效期（游戏秒）。
pub const ORDER_TTL_SEC: f64 = 300.0;
/// 同时存在的订单上限。
pub const MAX_ORDERS: usize = 3;

/// 确定性 RNG（xorshift64）：同一种子/时刻/序号必须得到同一订单。
fn xorshift(mut state: u64) -> u64 {
    if state == 0 {
        state = 0x9E37_79B9_7F4A_7C15;
    }
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    state
}

/// 清理过期订单，并按间隔生成新订单（每拍调用）。
pub fn refresh_orders(state: &mut GameState, defs: &GameDefs) {
    let now = state.game_seconds;
    state
        .market
        .orders
        .retain(|order| order.expires_at_sec > now);

    if now + 1e-9 < state.market.next_generation_sec {
        return;
    }
    state.market.next_generation_sec = now + ORDER_INTERVAL_SEC;
    if state.market.orders.len() >= MAX_ORDERS {
        return;
    }
    generate_order(state, defs, now);
}

fn generate_order(state: &mut GameState, defs: &GameDefs, now: f64) {
    let sellable: Vec<&crate::defs::ResourceDef> = defs
        .resources()
        .iter()
        .filter(|resource| resource.base_value > Dec::ZERO && resource.capacity > Dec::ZERO)
        .collect();
    if sellable.is_empty() {
        return;
    }

    let seed = state
        .seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((now.max(0.0) as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add(state.market.next_order_id);
    let first = xorshift(seed);
    let second = xorshift(first);
    let third = xorshift(second);

    let resource = sellable[(first as usize) % sellable.len()];
    // 2% – 6.5% 的仓储量，保证单笔订单可交付。
    let amount = resource.capacity * Dec::from_f64(0.02 + f64::from((second % 10) as u32) * 0.005);
    let Some(base) = unit_price(defs, state, &resource.id).ok() else {
        return;
    };
    // 溢价 5% – 24%。
    let multiplier = 1.05 + f64::from((third % 20) as u32) * 0.01;
    let unit_price = base * Dec::from_f64(multiplier);

    state.market.orders.push(MarketOrder {
        id: state.market.next_order_id,
        res: resource.id.clone(),
        amount,
        unit_price,
        expires_at_sec: now + ORDER_TTL_SEC,
    });
    state.market.next_order_id = state.market.next_order_id.saturating_add(1);
}

/// 接受订单：交付库存、按订单单价结算、移除订单。
pub fn accept_order(
    state: &mut GameState,
    _defs: &GameDefs,
    order_id: u64,
) -> Result<SaleReceipt, MarketError> {
    let position = state
        .market
        .orders
        .iter()
        .position(|order| order.id == order_id)
        .ok_or_else(|| MarketError::new("E_INVALID", "订单不存在或已被接受"))?;

    let order = state.market.orders[position].clone();
    if order.expires_at_sec <= state.game_seconds {
        state.market.orders.remove(position);
        return Err(MarketError::new("E_EXPIRED", "订单已过期"));
    }

    let available = state.amount(&order.res);
    if available < order.amount {
        return Err(MarketError::new(
            "E_MATERIAL",
            format!(
                "交付不足：需要 {}，现有 {}",
                order.amount.format(),
                available.format()
            ),
        ));
    }

    let total = order.unit_price * order.amount;
    state.set_amount(&order.res, available - order.amount);
    state.money = state.money + total;
    civilization::record_revenue(state, total);

    // 订单只按一半量计入价格衰减，避免溢价订单立刻把价格打崩。
    let half = order.amount.scale_pow10(-1);
    let sold = state
        .market
        .sold
        .get(&order.res)
        .copied()
        .unwrap_or(Dec::ZERO)
        + half;
    state.market.sold.insert(order.res.clone(), sold);
    state.market.orders.remove(position);

    Ok(SaleReceipt {
        res: order.res.clone(),
        amount: order.amount.format(),
        unit_price: order.unit_price.format(),
        total: total.format(),
    })
}

/// 卖出资源。`amount` 为 `None` 表示"全部库存"。
pub fn sell(
    state: &mut GameState,
    defs: &GameDefs,
    res: &str,
    amount: Option<Dec>,
) -> Result<SaleReceipt, MarketError> {
    let price = unit_price(defs, state, res)?;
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
    // 销售额进入文明累计，驱动文明等级与转生公式。
    civilization::record_revenue(state, total);

    let sold = state.market.sold.get(res).copied().unwrap_or(Dec::ZERO) + amount;
    state.market.sold.insert(res.to_string(), sold);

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
        let receipt =
            sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(4))).expect("sell");

        // 钢材 baseValue = 24；首次卖出没有衰减。
        assert_eq!(receipt.total, "96");
        assert_eq!(state.amount("steel"), Dec::from_u64(6));
        assert_eq!(state.money, before + Dec::from_u64(96));
        assert_eq!(state.market.sold["steel"], Dec::from_u64(4));
    }

    #[test]
    fn price_decays_after_selling() {
        let (mut state, config) = setup();
        state.set_amount("steel", Dec::from_u64(10_000));
        let first =
            sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(100))).expect("first");
        let second =
            sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(100))).expect("second");
        let first_price: f64 = first.unit_price.replace(',', "").parse().unwrap();
        let second_price: f64 = second.unit_price.replace(',', "").parse().unwrap();
        assert!(
            second_price < first_price,
            "{first_price} -> {second_price}"
        );
    }

    #[test]
    fn market_modifier_raises_price() {
        let (mut state, config) = setup();
        let base = unit_price(config.defs(), &state, "steel").expect("price");
        state.modifiers.market = 0.5;
        let boosted = unit_price(config.defs(), &state, "steel").expect("price");
        assert!((boosted.to_f64() / base.to_f64() - 1.5).abs() < 1e-6);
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
        let error = sell(&mut state, config.defs(), "steel", Some(Dec::from_u64(11))).unwrap_err();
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
    fn orders_are_deterministic() {
        let (mut first, config) = setup();
        let (mut second, _) = setup();
        for state in [&mut first, &mut second] {
            state.game_seconds = 100.0;
            state.market.next_generation_sec = 0.0;
        }
        refresh_orders(&mut first, config.defs());
        refresh_orders(&mut second, config.defs());
        assert_eq!(first.market.orders, second.market.orders);
        assert_eq!(first.market.orders.len(), 1);
    }

    #[test]
    fn orders_expire_and_stay_capped() {
        let (mut state, config) = setup();
        for step in 0..10u32 {
            state.game_seconds = f64::from(step) * (ORDER_INTERVAL_SEC + 1.0);
            refresh_orders(&mut state, config.defs());
        }
        assert!(state.market.orders.len() <= MAX_ORDERS);

        state.game_seconds += ORDER_TTL_SEC + 1.0;
        refresh_orders(&mut state, config.defs());
        assert!(
            state
                .market
                .orders
                .iter()
                .all(|order| order.expires_at_sec > state.game_seconds),
            "过期订单应被清掉"
        );
    }

    #[test]
    fn accepting_order_pays_and_removes() {
        let (mut state, config) = setup();
        state.game_seconds = 50.0;
        refresh_orders(&mut state, config.defs());
        let order = state.market.orders[0].clone();
        state.set_amount(&order.res, order.amount * Dec::from_u64(2));

        let before = state.money;
        let receipt = accept_order(&mut state, config.defs(), order.id).expect("accept");
        let expected = before.to_f64() + (order.unit_price * order.amount).to_f64();
        assert!((state.money.to_f64() - expected).abs() < 1.0);
        assert_eq!(receipt.amount, order.amount.format());
        assert!(state.market.orders.is_empty());
        assert_eq!(state.amount(&order.res), order.amount);
    }

    #[test]
    fn accepting_order_requires_stock() {
        let (mut state, config) = setup();
        state.game_seconds = 50.0;
        refresh_orders(&mut state, config.defs());
        let order = state.market.orders[0].clone();
        state.set_amount(&order.res, Dec::ZERO);
        let error = accept_order(&mut state, config.defs(), order.id).unwrap_err();
        assert_eq!(error.code, "E_MATERIAL");
        assert_eq!(state.market.orders.len(), 1, "失败不应移除订单");
    }

    #[test]
    fn accepting_unknown_order_fails() {
        let (mut state, config) = setup();
        let error = accept_order(&mut state, config.defs(), 999).unwrap_err();
        assert_eq!(error.code, "E_INVALID");
    }

    #[test]
    fn every_resource_has_a_price() {
        let config = Config::embedded().expect("config");
        let state = GameState::starter(config.defs(), 1_000, 1);
        for resource in config.defs().resources() {
            assert!(
                unit_price(config.defs(), &state, &resource.id).is_ok(),
                "{} 缺少售价",
                resource.id
            );
        }
    }
}
