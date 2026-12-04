//! 日历换算（P0 占位实现）。
//!
//! P0 采用固定常量：1 游戏年 = 600 游戏秒，12 月 × 30 日 × 24 小时。
//! P1 会替换为 `assets/config/eras.json` 驱动的分段日历（每段年长不同），
//! 但对外接口 `from_game_seconds` 保持不变，调用方无需改动。

/// 每个游戏年的游戏秒数（P0 占位值）。
pub const SECONDS_PER_YEAR: f64 = 600.0;
pub const MONTHS_PER_YEAR: u32 = 12;
pub const DAYS_PER_MONTH: u32 = 30;
pub const HOURS_PER_DAY: u32 = 24;

/// 由游戏秒换算出的日历位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDate {
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl CalendarDate {
    /// 形如 `第 3 年 5 月 12 日 08:30` 的展示文本。
    pub fn display(&self) -> String {
        format!(
            "第 {} 年 {} 月 {} 日 {:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute
        )
    }
}

/// 游戏秒 → 日历。负数与 NaN 一律按 0 处理，保证单调且不 panic。
pub fn from_game_seconds(game_seconds: f64) -> CalendarDate {
    let total = if game_seconds.is_finite() && game_seconds > 0.0 {
        game_seconds
    } else {
        0.0
    };

    let days_per_year = (MONTHS_PER_YEAR * DAYS_PER_MONTH) as f64;
    let seconds_per_day = SECONDS_PER_YEAR / days_per_year;
    let seconds_per_hour = seconds_per_day / HOURS_PER_DAY as f64;

    let year_index = (total / SECONDS_PER_YEAR).floor();
    let in_year = total - year_index * SECONDS_PER_YEAR;
    let day_index = (in_year / seconds_per_day).floor();

    // 浮点边界保护：天数可能因舍入等于 days_per_year。
    let day_index = if day_index >= days_per_year {
        days_per_year - 1.0
    } else {
        day_index
    };
    let in_day = in_year - day_index * seconds_per_day;

    let hour = ((in_day / seconds_per_hour).floor()).clamp(0.0, (HOURS_PER_DAY - 1) as f64);
    let in_hour = in_day - hour * seconds_per_hour;
    let minute = ((in_hour / (seconds_per_hour / 60.0)).floor()).clamp(0.0, 59.0);

    CalendarDate {
        year: year_index as u32 + 1,
        month: day_index as u32 / DAYS_PER_MONTH + 1,
        day: day_index as u32 % DAYS_PER_MONTH + 1,
        hour: hour as u32,
        minute: minute as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_year_one() {
        let d = from_game_seconds(0.0);
        assert_eq!(
            d,
            CalendarDate {
                year: 1,
                month: 1,
                day: 1,
                hour: 0,
                minute: 0
            }
        );
    }

    #[test]
    fn advances_to_next_year_exactly_at_boundary() {
        let before = from_game_seconds(SECONDS_PER_YEAR - 0.01);
        let after = from_game_seconds(SECONDS_PER_YEAR);
        assert_eq!(before.year, 1);
        assert_eq!(after.year, 2);
        assert_eq!(after.month, 1);
        assert_eq!(after.day, 1);
    }

    #[test]
    fn handles_negative_and_nan() {
        assert_eq!(from_game_seconds(-5.0).year, 1);
        assert_eq!(from_game_seconds(f64::NAN).year, 1);
    }

    #[test]
    fn month_and_day_are_in_range() {
        for step in 0..6000 {
            let d = from_game_seconds(step as f64 * 0.37);
            assert!(
                (1..=MONTHS_PER_YEAR).contains(&d.month),
                "month out of range: {d:?}"
            );
            assert!(
                (1..=DAYS_PER_MONTH).contains(&d.day),
                "day out of range: {d:?}"
            );
            assert!(d.hour < HOURS_PER_DAY, "hour out of range: {d:?}");
            assert!(d.minute < 60, "minute out of range: {d:?}");
        }
    }
}
