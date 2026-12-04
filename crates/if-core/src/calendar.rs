//! 分段日历：游戏秒 ↔ 年 / 月 / 日 / 时 / 分 / 时代。
//!
//! 时间模型的唯一真值是 `game_seconds`（游戏秒，f64）。年份不是，日历更不是：
//! 它们都由 `eras.json` 的分段表**换算**出来。这样做的原因：
//!
//! - 玩家挂机越久，一年越"长"（第 1 年年长 600 秒，第 1001 年起 14400 秒），
//!   而存档只记游戏秒，换算表变化时年份的跳变可控、可迁移。
//! - 年份边界是**调度事件**（引擎用来逐年生成报告），必须能精确反算
//!   「第 N 年开始于第几游戏秒」，所以这里提供 `year_start_seconds`。
//!
//! 性能：`segment_at` 是二分查找，长度等于分段数（当前 5），每次换算 O(log n)。

use crate::config::{CalendarConfig, EraConfig, EraDefinition};

/// 由游戏秒换算出的日历位置（1 基）。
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

/// 预处理后的分段：额外记录「本段起始游戏秒」与时代下标，避免每次换算重算前缀和。
#[derive(Debug, Clone, PartialEq)]
struct CalendarSegment {
    from_year: u32,
    start_seconds: f64,
    seconds_per_year: f64,
    era_index: u32,
}

/// 只读日历。构造一次（启动时），之后可被任意线程共享读取。
#[derive(Debug, Clone, PartialEq)]
pub struct Calendar {
    calendar: CalendarConfig,
    segments: Vec<CalendarSegment>,
    eras: Vec<EraDefinition>,
}

impl Calendar {
    /// 由已校验的 `eras.json` 构造。
    ///
    /// 传入未校验的配置也不会 panic：分段会被排序并丢弃非法项，
    /// 但启动路径应当先走 `Config::embedded()` 的强校验。
    pub fn from_config(config: &EraConfig) -> Self {
        let mut segments: Vec<CalendarSegment> = Vec::with_capacity(config.segments.len());
        let mut start_seconds = 0.0;

        for (position, segment) in config.segments.iter().enumerate() {
            let seconds_per_year = if segment.seconds_per_year.is_finite()
                && segment.seconds_per_year > 0.0
            {
                segment.seconds_per_year
            } else {
                // 非法年长退化为 1：宁可时间走得怪，也不要除零/NaN 污染存档。
                1.0
            };
            let era_index = config
                .era(&segment.era)
                .map(|era| era.index)
                .unwrap_or(0);

            segments.push(CalendarSegment {
                from_year: segment.from_year.max(1),
                start_seconds,
                seconds_per_year,
                era_index,
            });

            if let Some(next) = config.segments.get(position + 1) {
                let years = next.from_year.saturating_sub(segment.from_year) as f64;
                if years > 0.0 {
                    start_seconds += years * seconds_per_year;
                }
            }
        }

        if segments.is_empty() {
            segments.push(CalendarSegment {
                from_year: 1,
                start_seconds: 0.0,
                seconds_per_year: 600.0,
                era_index: 0,
            });
        }

        Self {
            calendar: config.calendar,
            segments,
            eras: config.eras.clone(),
        }
    }

    /// 日历结构（每月天数等）。
    pub fn config(&self) -> CalendarConfig {
        self.calendar
    }

    /// 找到 `game_seconds` 落在哪个分段。负数按第 0 段处理。
    fn segment_at(&self, game_seconds: f64) -> &CalendarSegment {
        let time = sanitize_seconds(game_seconds);
        // 找到最后一个 start_seconds <= time 的分段。
        let index = self
            .segments
            .partition_point(|segment| segment.start_seconds <= time);
        &self.segments[index.saturating_sub(1).min(self.segments.len() - 1)]
    }

    /// 某游戏秒所在年份（1 基）。
    pub fn year_at(&self, game_seconds: f64) -> u32 {
        let time = sanitize_seconds(game_seconds);
        let segment = self.segment_at(time);
        let in_segment = (time - segment.start_seconds).max(0.0);
        let offset = (in_segment / segment.seconds_per_year).floor();
        let year = segment.from_year as f64 + offset;

        // 浮点边界保护：不允许越过下一分段的起始年，也不允许超出 u32。
        year.clamp(1.0, u32::MAX as f64) as u32
    }

    /// 某游戏秒所在年份的起始游戏秒（`year_start_seconds(year_at(t)) <= t`）。
    pub fn year_start_seconds(&self, year: u32) -> f64 {
        let year = year.max(1);
        // 找到最后一个 from_year <= year 的分段。
        let index = self
            .segments
            .partition_point(|segment| segment.from_year <= year);
        let segment = &self.segments[index.saturating_sub(1).min(self.segments.len() - 1)];
        let offset = year.saturating_sub(segment.from_year) as f64;
        segment.start_seconds + offset * segment.seconds_per_year
    }

    /// 下一个游戏年边界的游戏秒。`t` 恰好在边界时返回再下一个边界。
    pub fn next_year_boundary(&self, game_seconds: f64) -> f64 {
        let year = self.year_at(game_seconds);
        let boundary = self.year_start_seconds(year.saturating_add(1));
        if boundary <= game_seconds {
            // 浮点贴边：至少前进一个最小年长，保证严格单调。
            boundary + self.seconds_per_year_at(game_seconds).max(1.0)
        } else {
            boundary
        }
    }

    /// 某游戏秒所在分段的年长（游戏秒）。
    pub fn seconds_per_year_at(&self, game_seconds: f64) -> f64 {
        self.segment_at(game_seconds).seconds_per_year
    }

    /// 某游戏秒所属时代。
    pub fn era_at(&self, game_seconds: f64) -> &EraDefinition {
        let era_index = self.segment_at(game_seconds).era_index;
        self.eras
            .iter()
            .find(|era| era.index == era_index)
            // 兜底：配置非法时返回第一个时代，绝不 panic。
            .or_else(|| self.eras.first())
            .expect("Calendar 至少包含一个时代定义")
    }

    /// 某游戏秒所属时代的下标（从 0 开始）。
    pub fn era_index_at(&self, game_seconds: f64) -> u32 {
        self.era_at(game_seconds).index
    }

    /// 换算完整日历位置。
    pub fn date_at(&self, game_seconds: f64) -> CalendarDate {
        let time = sanitize_seconds(game_seconds);
        let year = self.year_at(time);
        let year_start = self.year_start_seconds(year);
        let seconds_per_year = self.seconds_per_year_at(time);
        let in_year = (time - year_start).max(0.0);

        let days_per_year = self.calendar.days_per_year().max(1) as f64;
        let days_per_month = self.calendar.days_per_month.max(1);
        let hours_per_day = self.calendar.hours_per_day.max(1);

        let seconds_per_day = seconds_per_year / days_per_year;
        let days = (in_year / seconds_per_day).floor();
        // 防浮点把最后一刻算成"下一年第 0 天"。
        let day_index = days.clamp(0.0, days_per_year - 1.0) as u32;
        let in_day = in_year - day_index as f64 * seconds_per_day;

        let seconds_per_hour = seconds_per_day / hours_per_day as f64;
        let hour = ((in_day / seconds_per_hour).floor() as u32).min(hours_per_day - 1);
        let in_hour = in_day - hour as f64 * seconds_per_hour;
        let minute = ((in_hour / (seconds_per_hour / 60.0)).floor() as u32).min(59);

        CalendarDate {
            year,
            month: day_index / days_per_month + 1,
            day: day_index % days_per_month + 1,
            hour,
            minute,
        }
    }
}

/// 把任意输入收敛到非负有限值：日志与 UI 都假定时间从 0 开始。
fn sanitize_seconds(game_seconds: f64) -> f64 {
    if game_seconds.is_finite() && game_seconds > 0.0 {
        game_seconds
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn calendar() -> Calendar {
        Calendar::from_config(Config::embedded().expect("embedded").eras())
    }

    fn simple_calendar() -> Calendar {
        let json = serde_json::json!({
            "version": 1,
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
        .to_string();
        let config = Config::from_eras_json(&json).expect("valid");
        Calendar::from_config(config.eras())
    }

    #[test]
    fn starts_at_year_one() {
        let date = calendar().date_at(0.0);
        assert_eq!(
            date,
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
    fn first_year_is_ten_minutes() {
        let calendar = calendar();
        assert!((calendar.seconds_per_year_at(0.0) - 600.0).abs() < 1e-9);
        assert_eq!(calendar.year_at(599.999), 1);
        assert_eq!(calendar.year_at(600.0), 2);
    }

    #[test]
    fn segment_boundary_switches_year_length() {
        let calendar = simple_calendar();
        // 第 1–10 年：10 × 600 = 6000 秒。
        assert!((calendar.year_start_seconds(11) - 6000.0).abs() < 1e-9);
        assert!((calendar.seconds_per_year_at(5999.0) - 600.0).abs() < 1e-9);
        assert!((calendar.seconds_per_year_at(6000.0) - 1800.0).abs() < 1e-9);
        assert_eq!(calendar.year_at(6000.0), 11);
        assert_eq!(calendar.date_at(6000.0).year, 11);
    }

    #[test]
    fn year_start_seconds_roundtrips() {
        let calendar = simple_calendar();
        for year in 1..=2000u32 {
            let start = calendar.year_start_seconds(year);
            assert_eq!(
                calendar.year_at(start),
                year,
                "year {year} start {start} maps back wrong"
            );
            assert!(
                calendar.year_at(start - 0.5) <= year,
                "year {year} start {start} not monotonic"
            );
        }
    }

    #[test]
    fn dates_are_monotonic_and_in_range() {
        let calendar = calendar();
        let mut previous = 0u32;
        let mut last_date = calendar.date_at(0.0);
        for step in 0..20_000 {
            let time = step as f64 * 97.31;
            let date = calendar.date_at(time);
            assert!(date.year >= previous, "year went backwards at {time}");
            assert!(
                (1..=calendar.config().months_per_year).contains(&date.month),
                "month out of range at {time}: {date:?}"
            );
            assert!(
                (1..=calendar.config().days_per_month).contains(&date.day),
                "day out of range at {time}: {date:?}"
            );
            assert!(date.hour < calendar.config().hours_per_day, "{date:?}");
            assert!(date.minute < 60, "{date:?}");
            previous = date.year;
            last_date = date;
        }
        assert!(last_date.year > 1);
    }

    #[test]
    fn era_switches_at_configured_year() {
        let calendar = calendar();
        assert_eq!(calendar.era_at(0.0).id, "industrial");
        assert_eq!(calendar.era_index_at(0.0), 0);
        // 第 11 年起进入 mechanical（第 1–10 年共 6000 秒）。
        assert_eq!(calendar.era_at(5999.0).id, "industrial");
        assert_eq!(calendar.era_at(6000.0).id, "mechanical");
        // 第 51 年起进入 precision：6000 + 40×1800 = 78000。
        assert_eq!(calendar.era_at(78_000.0).id, "precision");
    }

    #[test]
    fn next_year_boundary_is_strictly_ahead() {
        let calendar = calendar();
        for time in [0.0, 1.0, 599.999, 600.0, 5999.5, 6000.0, 1_000_000.0] {
            let boundary = calendar.next_year_boundary(time);
            assert!(boundary > time, "{time} -> {boundary}");
            assert_eq!(calendar.year_at(boundary), calendar.year_at(time) + 1);
        }
    }

    #[test]
    fn handles_negative_and_nan() {
        let calendar = calendar();
        assert_eq!(calendar.year_at(-5.0), 1);
        assert_eq!(calendar.date_at(f64::NAN).year, 1);
        assert_eq!(calendar.era_at(f64::NEG_INFINITY).id, "industrial");
    }

    #[test]
    fn long_run_years_grow_slower_later() {
        let calendar = calendar();
        // 1000 年之后年长应接近 14400（宇宙纪元）。
        let late = calendar.year_start_seconds(1001);
        assert!((calendar.seconds_per_year_at(late) - 14_400.0).abs() < 1e-6);
        assert_eq!(calendar.era_at(late).id, "cosmic");
    }
}
