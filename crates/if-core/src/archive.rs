//! 文明档案（P7）：事件流、年度报告、纪念碑。
//!
//! 原则（任务书 §9）：
//! - **只增不删**：事件、报告、纪念碑一旦写入就不可修改；报告按年份唯一。
//! - **离线也要逐年出报告**：离线补算按年份边界切块推进，每跨一年就落一份报告。
//! - **可查询**：报告按年份分页读取，不依赖前端缓存。

use crate::{
    calendar::Calendar,
    num::Dec,
    production::StepReport,
    state::{AnnualReport, ArchiveEvent, GameState, Monument},
};

/// 事件上限（防止极端长跑把内存撑爆；超出后丢弃最旧事件，报告与纪念碑不受影响）。
pub const MAX_EVENTS: usize = 2_000;
/// 报告上限（1000 年目标用不到；超过后仍保留最近的）。
pub const MAX_REPORTS: usize = 10_000;

/// 记录一条事件。
pub fn record_event(
    state: &mut GameState,
    calendar: &Calendar,
    kind: &str,
    message: impl Into<String>,
) {
    let year = calendar.year_at(state.game_seconds);
    state.archive.events.push(ArchiveEvent {
        at_sec: state.game_seconds,
        year,
        kind: kind.to_string(),
        message: message.into(),
    });
    if state.archive.events.len() > MAX_EVENTS {
        let overflow = state.archive.events.len() - MAX_EVENTS;
        state.archive.events.drain(0..overflow);
    }
}

/// 累计一次生产账本到本年度。
pub fn accumulate(state: &mut GameState, report: &StepReport) {
    for (resource, amount) in &report.produced {
        let entry = state
            .archive
            .year_produced
            .entry(resource.clone())
            .or_insert(Dec::ZERO);
        *entry = *entry + *amount;
    }
}

/// 补齐所有已结束年份的报告。返回本次生成的报告。
///
/// 正常在线推进时每跨一年生成一份；如果一次跳跃了多年（读旧档/改时间），
/// 缺失年份按空年补记，保证"报告不漏年"。
pub fn close_year_if_needed(state: &mut GameState, calendar: &Calendar) -> Vec<AnnualReport> {
    let current_year = calendar.year_at(state.game_seconds);
    let mut closed = Vec::new();
    while state.archive.last_report_year.saturating_add(1) < current_year {
        let year = state.archive.last_report_year + 1;
        let era = calendar.era_index_at(calendar.year_start_seconds(year));
        let revenue = state.civilization.lifetime_revenue - state.archive.year_revenue_start;
        let produced = std::mem::take(&mut state.archive.year_produced);
        let report = AnnualReport {
            year,
            era,
            money: state.money,
            revenue,
            produced,
            prestiges: state.civilization.prestige_count,
        };
        state.archive.year_revenue_start = state.civilization.lifetime_revenue;
        state.archive.last_report_year = year;
        state.archive.reports.push(report.clone());
        if state.archive.reports.len() > MAX_REPORTS {
            let overflow = state.archive.reports.len() - MAX_REPORTS;
            state.archive.reports.drain(0..overflow);
        }
        if let Some((name, description)) = milestone(year) {
            add_monument(state, year, name, description);
        }
        closed.push(report);
    }
    closed
}

/// 分页读取报告（从旧到新）。
pub fn report_page(state: &GameState, offset: usize, limit: usize) -> Vec<AnnualReport> {
    state
        .archive
        .reports
        .iter()
        .skip(offset)
        .take(limit.clamp(1, 500))
        .cloned()
        .collect()
}

/// 写入纪念碑（只增、不可删）。
pub fn add_monument(state: &mut GameState, year: u32, name: &str, description: &str) {
    let id = format!("m{year}-{}", state.archive.monuments.len());
    if state.archive.monuments.iter().any(|item| item.id == id) {
        return;
    }
    state.archive.monuments.push(Monument {
        id,
        year,
        name: name.to_string(),
        description: description.to_string(),
    });
}

fn milestone(year: u32) -> Option<(&'static str, &'static str)> {
    match year {
        100 => Some(("百年工厂", "第一座工厂走过一百年，烟囱仍在冒烟。")),
        500 => Some(("五百年基业", "工业的火种跨越了五个世纪。")),
        1000 => Some(("千年工业", "一千年后，工厂已经成为文明本身。")),
        2000 => Some(("两千年不灭", "时间的尺度已经失去意义。")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, state::GameState};

    fn setup() -> (GameState, Config, Calendar) {
        let config = Config::embedded().expect("config");
        let calendar = Calendar::from_config(config.eras());
        let state = GameState::starter(config.defs(), 1_000, 1);
        (state, config, calendar)
    }

    #[test]
    fn accumulates_production_into_year() {
        let (mut state, _config, _calendar) = setup();
        let mut report = StepReport::default();
        report
            .produced
            .insert("steel".to_string(), Dec::from_u64(10));
        accumulate(&mut state, &report);
        assert_eq!(state.archive.year_produced["steel"], Dec::from_u64(10));
    }

    #[test]
    fn closes_reports_when_year_ends() {
        let (mut state, _config, calendar) = setup();
        state.civilization.lifetime_revenue = Dec::from_u64(500);
        let mut report = StepReport::default();
        report
            .produced
            .insert("steel".to_string(), Dec::from_u64(7));
        accumulate(&mut state, &report);
        // 第 2 年起始 = 600 游戏秒；进入第 3 年时应生成第 2 年报告。
        state.game_seconds = calendar.year_start_seconds(3) + 1.0;
        let closed = close_year_if_needed(&mut state, &calendar);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].year, 2);
        assert_eq!(closed[0].produced["steel"], Dec::from_u64(7));
        assert!(closed[0].revenue > Dec::ZERO);
    }

    #[test]
    fn backfills_missing_years() {
        let (mut state, _config, calendar) = setup();
        state.game_seconds = calendar.year_start_seconds(6) + 1.0;
        let closed = close_year_if_needed(&mut state, &calendar);
        assert_eq!(closed.len(), 4, "应补齐第 2–5 年");
        let years: Vec<u32> = closed.iter().map(|report| report.year).collect();
        assert_eq!(years, vec![2, 3, 4, 5]);
    }

    #[test]
    fn century_creates_monument() {
        let (mut state, _config, calendar) = setup();
        state.game_seconds = calendar.year_start_seconds(102) + 1.0;
        close_year_if_needed(&mut state, &calendar);
        assert!(state.archive.monuments.iter().any(|m| m.year == 100));
    }

    #[test]
    fn reports_are_pageable() {
        let (mut state, _config, calendar) = setup();
        state.game_seconds = calendar.year_start_seconds(10) + 1.0;
        close_year_if_needed(&mut state, &calendar);
        let page = report_page(&state, 2, 3);
        assert_eq!(page.len(), 3);
        assert_eq!(page[0].year, 4);
    }

    #[test]
    fn events_are_capped() {
        let (mut state, _config, calendar) = setup();
        for index in 0..(MAX_EVENTS + 10) {
            record_event(&mut state, &calendar, "test", format!("e{index}"));
        }
        assert_eq!(state.archive.events.len(), MAX_EVENTS);
    }
}
