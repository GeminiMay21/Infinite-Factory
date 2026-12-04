//! `Dec`：十进制大数（f64 尾数 + i32 指数）。
//!
//! 为什么不用 f64：增量游戏的有效数字会到 `1e30` 以上，f64 在 `1e300` 处已无法精确
//! 展示；而 `BigDecimal` 堆分配、编译麻烦。`Dec` 用「尾数 ∈ [1,10) 的 f64 + i32 指数」
//! 覆盖到 1e±10 亿，精度 15–16 位有效数字，且全部是值类型、零分配。
//!
//! 约定（开发计划 §3.4）：
//! - 规范化不变量：`m == 0` 时 `e == 0`；否则 `1 <= |m| < 10`，且 `m` 有限。
//! - 禁止 NaN/Inf 进入状态：构造与运算都做饱和处理（溢出 → [`Dec::MAX`]，下溢 → 0）。
//! - 存档与 IPC 用字符串（`"1.234e18"`），前端不做权威运算。
//! - 守恒判定用相对误差（[`Dec::approx_eq`]），不是精确相等。

use std::{
    cmp::Ordering,
    fmt,
    ops::{Add, Div, Mul, Neg, Sub},
    str::FromStr,
};

use serde::{de::Error as DeError, Deserialize, Deserializer, Serialize, Serializer};

/// 指数上限：1e±10 亿。超出即饱和。
pub const EXP_LIMIT: i32 = 1_000_000_000;

/// 参与加法对齐的最大指数差：更小的项直接忽略（相对误差 < 1e-30）。
const ALIGN_LIMIT: i32 = 30;

/// 十进制大数。
#[derive(Debug, Clone, Copy)]
pub struct Dec {
    m: f64,
    e: i32,
}

impl Dec {
    /// 零。
    pub const ZERO: Self = Self { m: 0.0, e: 0 };
    /// 一。
    pub const ONE: Self = Self { m: 1.0, e: 0 };
    /// 可表示的最大值（饱和点）。
    pub const MAX: Self = Self {
        m: 9.999_999_999_999_999,
        e: EXP_LIMIT,
    };

    /// 由尾数与指数构造并规范化。
    pub fn new(mantissa: f64, exponent: i32) -> Self {
        Self::normalized(mantissa, i64::from(exponent))
    }

    fn normalized(mut mantissa: f64, mut exponent: i64) -> Self {
        if mantissa.is_nan() {
            return Self::ZERO;
        }
        if mantissa.is_infinite() {
            return if mantissa.is_sign_negative() {
                Self::MAX.neg()
            } else {
                Self::MAX
            };
        }
        if mantissa == 0.0 {
            return Self::ZERO;
        }

        while mantissa.abs() >= 10.0 {
            mantissa /= 10.0;
            exponent += 1;
            if exponent > i64::from(EXP_LIMIT) {
                return if mantissa.is_sign_negative() {
                    Self::MAX.neg()
                } else {
                    Self::MAX
                };
            }
        }
        while mantissa.abs() < 1.0 {
            mantissa *= 10.0;
            exponent -= 1;
            if exponent < -i64::from(EXP_LIMIT) {
                return Self::ZERO;
            }
        }

        Self {
            m: mantissa,
            e: exponent as i32,
        }
    }

    /// 由 f64 构造。NaN/Inf 会被饱和。
    pub fn from_f64(value: f64) -> Self {
        Self::normalized(value, 0)
    }

    /// 由 i64 构造。
    pub fn from_i64(value: i64) -> Self {
        Self::normalized(value as f64, 0)
    }

    /// 由 u64 构造。
    pub fn from_u64(value: u64) -> Self {
        Self::normalized(value as f64, 0)
    }

    /// 是否为 0。
    pub fn is_zero(self) -> bool {
        self.m == 0.0
    }

    /// 是否为负。
    pub fn is_negative(self) -> bool {
        self.m < 0.0
    }

    /// 绝对值。
    pub fn abs(self) -> Self {
        Self {
            m: self.m.abs(),
            e: self.e,
        }
    }

    /// 取负。
    pub fn negated(self) -> Self {
        Self {
            m: -self.m,
            e: self.e,
        }
    }

    /// 转 f64（仅用于求解器内部的速率计算，不用于累计）。
    pub fn to_f64(self) -> f64 {
        if self.is_zero() {
            return 0.0;
        }
        self.m * 10f64.powi(self.e)
    }

    /// 尾数。
    pub fn mantissa(self) -> f64 {
        self.m
    }

    /// 指数。
    pub fn exponent(self) -> i32 {
        self.e
    }

    /// 相对误差比较：`|a-b| <= tol * max(|a|,|b|)`。
    pub fn approx_eq(self, other: Self, tolerance: f64) -> bool {
        if self == other {
            return true;
        }
        let scale = self.abs().max(other.abs());
        if scale.is_zero() {
            return true;
        }
        (self - other).abs() <= scale * Self::from_f64(tolerance)
    }

    /// 两数中的较小者。
    pub fn min(self, other: Self) -> Self {
        if self <= other {
            self
        } else {
            other
        }
    }

    /// 两数中的较大者。
    pub fn max(self, other: Self) -> Self {
        if self >= other {
            self
        } else {
            other
        }
    }

    /// 乘以 `10^exponent`（要求 `exponent` 有限且不越界）。
    pub fn scale_pow10(self, exponent: i32) -> Self {
        if self.is_zero() {
            return self;
        }
        Self::normalized(self.m, i64::from(self.e) + i64::from(exponent))
    }

    /// 幂运算（整数次幂），避免 `f64::powi` 在极端指数下丢精度。
    pub fn powi(self, exponent: i32) -> Self {
        if exponent == 0 {
            return Self::ONE;
        }
        if self.is_zero() {
            return if exponent > 0 { Self::ZERO } else { Self::MAX };
        }
        let negative = exponent < 0;
        let steps = exponent.unsigned_abs();
        // 指数过大时退回 f64 近似：这条路径只可能来自配置写错，不该拖死引擎线程。
        if steps > 64 {
            return Self::from_f64(self.to_f64().powi(exponent));
        }
        let mut mantissa = 1.0;
        let mut power = 0i64;
        for _ in 0..steps {
            mantissa *= self.m;
            power += i64::from(self.e);
            while mantissa.abs() >= 10.0 {
                mantissa /= 10.0;
                power += 1;
            }
            while mantissa.abs() < 1.0 {
                mantissa *= 10.0;
                power -= 1;
            }
            if power > i64::from(EXP_LIMIT) {
                return if negative {
                    Self::ZERO
                } else if mantissa.is_sign_negative() {
                    Self::MAX.neg()
                } else {
                    Self::MAX
                };
            }
        }
        let result = Self::normalized(mantissa, power);
        if negative {
            if result.is_zero() {
                return Self::MAX;
            }
            Self::ONE / result
        } else {
            result
        }
    }

    /// 存档/IPC 的规范字符串：`"{尾数}e{指数}"`，零为 `"0"`。
    ///
    /// 尾数用 Rust 的最短往返表示，保证 `parse(to_wire()) == self`。
    pub fn to_wire(self) -> String {
        if self.is_zero() {
            "0".to_string()
        } else {
            format!("{}e{}", self.m, self.e)
        }
    }

    /// 面向玩家的格式化：`< 1e4` 用小数、`1e4 ~ 1e33` 用 K/M/B/…、更大用科学计数法。
    pub fn format(self) -> String {
        if self.is_zero() {
            return "0".to_string();
        }
        let sign = if self.m < 0.0 { "-" } else { "" };
        let abs = self.m.abs();
        let e = self.e;

        // 小数：最多保留 4 位有效小数，去掉尾随 0；过小则用科学计数法。
        if e < 0 {
            if e < -4 {
                return format!("{sign}{abs:.3}e{e}");
            }
            let value = abs * 10f64.powi(e);
            return format!("{sign}{}", trim_zeros(format!("{value:.4}")));
        }

        // < 1e4：普通数字，最多 2 位小数。
        if e < 4 {
            let value = abs * 10f64.powi(e);
            return format!("{sign}{}", trim_zeros(format!("{value:.2}")));
        }

        // 1e4 ~ 1e33：带数量级后缀。
        const SUFFIXES: [&str; 10] = ["K", "M", "B", "T", "Qa", "Qi", "Sx", "Sp", "Oc", "No"];
        if e < 33 {
            let index = ((e / 3) - 1).clamp(0, SUFFIXES.len() as i32 - 1) as usize;
            let scaled = abs * 10f64.powi(e - 3 * (index as i32 + 1));
            return format!("{sign}{scaled:.2}{}", SUFFIXES[index]);
        }

        // >= 1e33：科学计数法。
        format!("{sign}{abs:.3}e{e}")
    }
}

impl Default for Dec {
    fn default() -> Self {
        Self::ZERO
    }
}

/// 去掉小数末尾的 0 与孤立的小数点。
fn trim_zeros(text: String) -> String {
    if !text.contains('.') {
        return text;
    }
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

impl PartialEq for Dec {
    fn eq(&self, other: &Self) -> bool {
        if self.is_zero() && other.is_zero() {
            return true;
        }
        self.m == other.m && self.e == other.e
    }
}

impl Eq for Dec {}

impl PartialOrd for Dec {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Dec {
    fn cmp(&self, other: &Self) -> Ordering {
        let left_sign = self.m.signum();
        let right_sign = other.m.signum();
        if left_sign != right_sign {
            return left_sign
                .partial_cmp(&right_sign)
                .unwrap_or(Ordering::Equal);
        }
        if left_sign == 0.0 {
            return Ordering::Equal;
        }
        let (left, right, _) = align(*self, *other);
        left.partial_cmp(&right).unwrap_or(Ordering::Equal)
    }
}

/// 把两个数对齐到同一指数，返回 (尾数1, 尾数2, 指数)。
fn align(left: Dec, right: Dec) -> (f64, f64, i32) {
    let exponent = left.e.max(right.e);
    let left_delta = left.e - exponent;
    let right_delta = right.e - exponent;
    let left_value = if left.is_zero() {
        0.0
    } else if left_delta < -ALIGN_LIMIT {
        0.0
    } else {
        left.m * 10f64.powi(left_delta)
    };
    let right_value = if right.is_zero() {
        0.0
    } else if right_delta < -ALIGN_LIMIT {
        0.0
    } else {
        right.m * 10f64.powi(right_delta)
    };
    (left_value, right_value, exponent)
}

impl Add for Dec {
    type Output = Dec;

    fn add(self, other: Self) -> Self {
        if self.is_zero() {
            return other;
        }
        if other.is_zero() {
            return self;
        }
        // 巨大指数差时直接返回较大者，避免对齐后小数被 f64 吃掉。
        if (self.e - other.e).abs() > ALIGN_LIMIT {
            return self.max(other);
        }
        let (left, right, exponent) = align(self, other);
        Self::normalized(left + right, i64::from(exponent))
    }
}

impl Sub for Dec {
    type Output = Dec;

    fn sub(self, other: Self) -> Self {
        self + other.negated()
    }
}

impl Mul for Dec {
    type Output = Dec;

    fn mul(self, other: Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::ZERO;
        }
        Self::normalized(self.m * other.m, i64::from(self.e) + i64::from(other.e))
    }
}

impl Div for Dec {
    type Output = Dec;

    /// 除零返回 0 并触发 `debug_assert`：生产代码里的除数都由配置保证大于 0，
    /// 真出现 0 说明逻辑错误，测试期就该炸出来。
    fn div(self, other: Self) -> Self {
        if other.is_zero() {
            debug_assert!(false, "Dec 除零");
            return Self::ZERO;
        }
        if self.is_zero() {
            return Self::ZERO;
        }
        Self::normalized(self.m / other.m, i64::from(self.e) - i64::from(other.e))
    }
}

impl Neg for Dec {
    type Output = Dec;

    fn neg(self) -> Self {
        self.negated()
    }
}

impl fmt::Display for Dec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.format())
    }
}

impl Serialize for Dec {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_wire())
    }
}

impl<'de> Deserialize<'de> for Dec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // 同时接受字符串与数字：数字是给手写配置文件的便利，字符串才是规范形式。
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Number(f64),
        }

        match Raw::deserialize(deserializer)? {
            Raw::Text(text) => Dec::from_str(&text).map_err(D::Error::custom),
            Raw::Number(value) => Ok(Dec::from_f64(value)),
        }
    }
}

impl FromStr for Dec {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err("空字符串不是合法数值".to_string());
        }
        if text == "0" {
            return Ok(Self::ZERO);
        }

        let (mantissa_text, exponent_text) = match text.find(['e', 'E']) {
            Some(index) => (&text[..index], Some(&text[index + 1..])),
            None => (text, None),
        };
        let mantissa: f64 = mantissa_text
            .parse()
            .map_err(|_| format!("无法解析尾数：{mantissa_text}"))?;
        let exponent: i64 = match exponent_text {
            Some(value) => value
                .parse()
                .map_err(|_| format!("无法解析指数：{value}"))?,
            None => 0,
        };
        if exponent.abs() > i64::from(EXP_LIMIT) {
            return Err(format!("指数超出范围：{exponent}"));
        }
        Ok(Self::normalized(mantissa, exponent))
    }
}

impl From<f64> for Dec {
    fn from(value: f64) -> Self {
        Self::from_f64(value)
    }
}

impl From<u64> for Dec {
    fn from(value: u64) -> Self {
        Self::from_u64(value)
    }
}

impl From<i64> for Dec {
    fn from(value: i64) -> Self {
        Self::from_i64(value)
    }
}

impl From<u32> for Dec {
    fn from(value: u32) -> Self {
        Self::from_u64(u64::from(value))
    }
}

impl From<i32> for Dec {
    fn from(value: i32) -> Self {
        Self::from_i64(i64::from(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(value: f64) -> Dec {
        Dec::from_f64(value)
    }

    #[test]
    fn normalization_keeps_mantissa_in_range() {
        for value in [
            1.0,
            9.99,
            10.0,
            1234.5,
            0.1,
            0.000_123,
            -42.0,
            1e300,
            1e-300,
        ] {
            let number = dec(value);
            if number.is_zero() {
                continue;
            }
            assert!(
                number.m.abs() >= 1.0 && number.m.abs() < 10.0,
                "尾数越界：{number:?}"
            );
            assert!((number.to_f64() - value).abs() <= value.abs() * 1e-14);
        }
    }

    #[test]
    fn zero_has_canonical_form() {
        assert_eq!(Dec::from_f64(0.0), Dec::ZERO);
        assert_eq!(Dec::new(0.0, 123), Dec::ZERO);
        assert_eq!(Dec::ZERO.to_wire(), "0");
    }

    #[test]
    fn addition_is_exact_for_same_exponent() {
        assert_eq!(dec(1.0) + dec(2.0), dec(3.0));
        assert_eq!(dec(0.5) + dec(0.25), dec(0.75));
    }

    #[test]
    fn addition_ignores_negligible_term() {
        let big = Dec::new(1.0, 20);
        let tiny = Dec::new(1.0, -20);
        assert_eq!(big + tiny, big);
    }

    #[test]
    fn subtraction_round_trip() {
        let a = dec(1234.5);
        let b = dec(234.5);
        // f64 尾数在跨指数对齐时会有一位舍入，用相对误差断言（Dec 的精度契约是 1e-14）。
        assert!((a - b).approx_eq(dec(1000.0), 1e-12));
        assert!(((a - b) + b).approx_eq(a, 1e-12));
    }

    #[test]
    fn multiplication_and_division() {
        assert_eq!(dec(2.0) * dec(3.0), dec(6.0));
        assert_eq!(dec(1e10) * dec(1e10), dec(1e20));
        assert_eq!(dec(1e20) / dec(1e10), dec(1e10));
        assert_eq!(dec(6.0) / dec(3.0), dec(2.0));
    }

    #[test]
    fn division_by_zero_is_guarded() {
        // debug 构建会触发断言，这里只验证 release 语义不在数学上产生 Inf。
        let result = std::panic::catch_unwind(|| dec(1.0) / Dec::ZERO);
        if let Ok(value) = result {
            assert!(value.is_zero());
        }
    }

    #[test]
    fn comparison_handles_scale() {
        assert!(dec(1e10) > dec(1e9));
        assert!(dec(1e-10) < dec(1e-9));
        assert!(dec(-1e10) < dec(1.0));
        assert_eq!(dec(1.0).cmp(&dec(1.0)), Ordering::Equal);
        assert_eq!(Dec::ZERO.cmp(&Dec::ZERO), Ordering::Equal);
    }

    #[test]
    fn powi_handles_negative_exponents() {
        assert_eq!(dec(2.0).powi(10), dec(1024.0));
        assert_eq!(dec(2.0).powi(0), Dec::ONE);
        assert_eq!(dec(10.0).powi(3), dec(1000.0));
        assert!((dec(2.0).powi(-2) - dec(0.25)).abs() < dec(1e-12));
    }

    #[test]
    fn wire_round_trip() {
        for value in [0.0, 1.0, -1.0, 1234.5, 1e-9, 1e30, -1e300] {
            let number = dec(value);
            let wire = number.to_wire();
            let parsed: Dec = wire.parse().expect("parse");
            assert_eq!(parsed, number, "wire={wire}");
        }
    }

    #[test]
    fn serde_uses_strings_and_accepts_numbers() {
        let number = Dec::new(1.2345, 12);
        let json = serde_json::to_string(&number).unwrap();
        assert_eq!(json, format!("\"{}\"", number.to_wire()));

        let back: Dec = serde_json::from_str(&json).unwrap();
        assert_eq!(back, number);

        let from_number: Dec = serde_json::from_str("42.5").unwrap();
        assert_eq!(from_number, dec(42.5));
    }

    #[test]
    fn parse_rejects_garbage() {
        assert!("".parse::<Dec>().is_err());
        assert!("abc".parse::<Dec>().is_err());
        assert!("1e9999999999".parse::<Dec>().is_err());
    }

    #[test]
    fn format_thresholds() {
        assert_eq!(dec(0.0).format(), "0");
        assert_eq!(dec(5.0).format(), "5");
        assert_eq!(dec(1234.0).format(), "1234");
        assert_eq!(dec(0.5).format(), "0.5");
        assert_eq!(dec(15_000.0).format(), "15.00K");
        assert_eq!(dec(2_500_000.0).format(), "2.50M");
        assert_eq!(dec(1e33).format(), "1.000e33");
        assert_eq!(dec(1e-9).format(), "1.000e-9");
        assert_eq!(dec(-1234.0).format(), "-1234");
    }

    #[test]
    fn approx_eq_uses_relative_error() {
        assert!(dec(1000.0).approx_eq(dec(1000.000_000_1), 1e-9));
        assert!(!dec(1000.0).approx_eq(dec(1001.0), 1e-9));
        assert!(Dec::ZERO.approx_eq(Dec::ZERO, 1e-9));
    }

    #[test]
    fn saturation_never_produces_infinity() {
        let huge = Dec::new(9.0, EXP_LIMIT);
        let product = huge * huge;
        assert!(product.mantissa().is_finite());
        assert_eq!(product.exponent(), EXP_LIMIT);
    }

    #[test]
    fn negative_values_normalize_correctly() {
        let value = dec(-1234.0);
        assert_eq!(value.mantissa(), -1.234);
        assert_eq!(value.exponent(), 3);
        assert_eq!(value.abs(), dec(1234.0));
    }
}
