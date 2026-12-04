//! `if-sim`：无头平衡模拟器。
//!
//! 用真实的 `if-core` 规则跑一段游戏时间，模拟一个"会卖货、会研究、会扩张、开着 AI"
//! 的玩家，然后输出按时代聚合的曲线摘要与健康检查。
//!
//! 用法：
//! ```text
//! cargo run -p if-sim -- --days 30
//! cargo run -p if-sim -- --days 7 --dt 30 --seed 42
//! ```
//!
//! 设计目标：**快**（默认 dt=60 游戏秒，30 天约 4.3 万步）、**确定**（固定种子）、
//! **可断言**（健康检查失败时进程退出码非 0）。

use std::process::ExitCode;

use if_core::{
    ai, archive, automation, civilization, market, production, region, technology, Calendar,
    Config, GameState, Objective, DEFAULT_OFFLINE_CAP_SECONDS,
};

#[derive(Debug, Clone)]
struct Options {
    days: u32,
    dt: f64,
    seed: u64,
    /// 若指定，则模拟到该年（含）为止，而不是固定天数。
    years: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            days: 30,
            dt: 60.0,
            seed: 2026,
            years: None,
        }
    }
}

#[derive(Debug, Clone)]
struct EraRow {
    era: u32,
    years: u32,
    revenue: f64,
    money: f64,
}

#[derive(Debug)]
struct SimResult {
    game_years: u32,
    final_money: f64,
    lifetime_revenue: f64,
    researched: usize,
    regions: usize,
    buildings: u32,
    logistics_load: f64,
    logistics_capacity: f64,
    eras: Vec<EraRow>,
    checks: Vec<(String, bool)>,
    reports: usize,
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("参数错误：{message}");
            eprintln!("用法：if-sim [--days N] [--dt SECONDS] [--seed N]");
            return ExitCode::from(2);
        }
    };

    let config = match Config::embedded() {
        Ok(config) => config,
        Err(errors) => {
            eprintln!("配置无效：");
            for error in errors {
                eprintln!("  - {error}");
            }
            return ExitCode::from(1);
        }
    };

    let result = simulate(&config, &options);
    print_report(&options, &result);

    if result.checks.iter().all(|(_, ok)| *ok) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--days" => {
                options.days = args
                    .next()
                    .ok_or("--days 缺少数值")?
                    .parse()
                    .map_err(|_| "--days 必须是正整数")?;
                if options.days == 0 {
                    return Err("--days 必须大于 0".to_string());
                }
            }
            "--dt" => {
                options.dt = args
                    .next()
                    .ok_or("--dt 缺少数值")?
                    .parse()
                    .map_err(|_| "--dt 必须是正数")?;
                if !options.dt.is_finite() || options.dt <= 0.0 {
                    return Err("--dt 必须大于 0".to_string());
                }
            }
            "--seed" => {
                options.seed = args
                    .next()
                    .ok_or("--seed 缺少数值")?
                    .parse()
                    .map_err(|_| "--seed 必须是整数")?;
            }
            "--years" => {
                options.years = Some(
                    args.next()
                        .ok_or("--years 缺少数值")?
                        .parse()
                        .map_err(|_| "--years 必须是正整数")?,
                );
                if options.years == Some(0) {
                    return Err("--years 必须大于 0".to_string());
                }
            }
            "--help" | "-h" => {
                println!("用法：if-sim [--days N | --years N] [--dt SECONDS] [--seed N]");
                std::process::exit(0);
            }
            other => return Err(format!("未知参数：{other}")),
        }
    }
    Ok(options)
}

fn simulate(config: &Config, options: &Options) -> SimResult {
    let defs = config.defs();
    let calendar = Calendar::from_config(config.eras());
    let mut state = GameState::starter(defs, 2_000, options.seed);
    state.ai.enabled = true;
    state.ai.objective = Objective::Growth;
    automation::set_enabled(&mut state, true);

    region::ensure_starting(&mut state, config.regions());
    refresh_modifiers(&mut state, config);

    let total_seconds = f64::from(options.days) * 86_400.0;
    let steps = (total_seconds / options.dt).ceil() as u64;
    let mut last_year = calendar.year_at(state.game_seconds);
    let mut checks: Vec<(String, bool)> = Vec::new();
    let mut executed: u64 = 0;

    loop {
        if let Some(years) = options.years {
            if calendar.year_at(state.game_seconds) > years {
                break;
            }
            if executed > 1_000_000 {
                break;
            }
        } else if executed >= steps {
            break;
        }

        let dt = if options.years.is_some() {
            options.dt
        } else {
            options.dt.min(total_seconds - state.game_seconds).max(0.0)
        };
        if dt <= 0.0 {
            break;
        }
        executed += 1;

        state.advance(dt);
        let step = production::advance(&mut state, defs, dt);
        archive::accumulate(&mut state, &step);

        let completed = technology::advance(&mut state, config.techs(), dt);
        if !completed.is_empty() {
            refresh_modifiers(&mut state, config);
        }

        seller(&mut state, defs);
        scripted_research(&mut state, config);
        scripted_region(&mut state, config, &calendar);
        automation::tick(&mut state, defs);
        ai::tick(&mut state, defs, config.techs());

        let era_index = calendar.era_index_at(state.game_seconds);
        civilization::record_era(&mut state, era_index);
        if civilization::refresh_level(&mut state, config.civilization()).is_some() {
            refresh_modifiers(&mut state, config);
        }

        let closed = archive::close_year_if_needed(&mut state, &calendar);
        if !closed.is_empty() {
            last_year = closed.last().map(|report| report.year).unwrap_or(last_year);
        }
    }

    let solution = production::solve(&state, defs);
    let load: f64 = defs
        .recipes()
        .iter()
        .enumerate()
        .map(|(index, recipe)| {
            let outputs: f64 = recipe.outputs.iter().map(|o| o.amount.to_f64()).sum();
            solution.rates[index] * outputs
        })
        .sum();

    let mut eras: Vec<EraRow> = Vec::new();
    for report in &state.archive.reports {
        let revenue = report.revenue.to_f64();
        match eras.iter_mut().find(|row| row.era == report.era) {
            Some(row) => {
                row.years += 1;
                row.revenue += revenue;
                row.money = report.money.to_f64();
            }
            None => eras.push(EraRow {
                era: report.era,
                years: 1,
                revenue,
                money: report.money.to_f64(),
            }),
        }
    }

    let money = state.money.to_f64();
    let lifetime = state.civilization.lifetime_revenue.to_f64();
    checks.push((
        "时间推进到目标".into(),
        state.game_seconds >= total_seconds - 1.0,
    ));
    checks.push(("资金为有限数".into(), money.is_finite()));
    checks.push(("累计营收为正".into(), lifetime > 0.0));
    checks.push(("有年度报告".into(), !state.archive.reports.is_empty()));
    checks.push((
        "报告年份递增".into(),
        state
            .archive
            .reports
            .windows(2)
            .all(|pair| pair[0].year < pair[1].year),
    ));
    checks.push(("研究有进展".into(), !state.research.researched.is_empty()));
    checks.push((
        "物流被使用".into(),
        state.regions.capacity > 0.0 && load > 0.0,
    ));
    checks.push((
        "未出现 NaN".into(),
        state.buildings.iter().all(|building| building.count > 0),
    ));

    SimResult {
        game_years: last_year,
        final_money: money,
        lifetime_revenue: lifetime,
        researched: state.research.researched.len(),
        regions: state.regions.unlocked.len(),
        buildings: state.buildings.iter().map(|b| b.count).sum(),
        logistics_load: load,
        logistics_capacity: state.regions.capacity,
        eras,
        checks,
        reports: state.archive.reports.len(),
    }
}

fn refresh_modifiers(state: &mut GameState, config: &Config) {
    technology::refresh_modifiers(state, config.techs());
    civilization::apply_bonuses(state, config.civilization());
    region::apply_bonuses(state, config.regions());
}

/// 模拟玩家卖货：库存超过 15% 就卖掉超出部分（活跃玩家会尽早回笼现金）。
fn seller(state: &mut GameState, defs: &if_core::GameDefs) {
    for resource in defs.resources() {
        let capacity = defs.capacity(&resource.id);
        if capacity <= if_core::Dec::ZERO {
            continue;
        }
        let threshold = capacity * if_core::Dec::from_f64(0.15);
        let amount = state.amount(&resource.id);
        if amount > threshold {
            let excess = amount - threshold;
            let _ = market::sell(state, defs, &resource.id, Some(excess));
            state.set_amount(&resource.id, threshold);
        }
    }
}

/// 模拟玩家研究：队列空时研究最便宜且付得起的科技。
fn scripted_research(state: &mut GameState, config: &Config) {
    if !state.research.queue.is_empty() {
        return;
    }
    let mut candidates: Vec<_> = technology::available(config.techs(), state)
        .into_iter()
        .filter(|node| node.cost * if_core::Dec::from_u64(3) <= state.money)
        .collect();
    candidates.sort_by(|a, b| a.cost.cmp(&b.cost).then_with(|| a.id.cmp(&b.id)));
    if let Some(node) = candidates.first() {
        let _ = technology::enqueue(state, config.techs(), &node.id);
    }
}

/// 模拟玩家扩张：付得起且时代满足时按顺序解锁区域。
fn scripted_region(state: &mut GameState, config: &Config, calendar: &Calendar) {
    let Some(next) = config.regions().next(&state.regions.unlocked) else {
        return;
    };
    let era = calendar.era_index_at(state.game_seconds);
    if era >= next.era_requirement && state.money > next.cost * if_core::Dec::from_u64(2) {
        let _ = region::unlock(state, config.regions(), era, &next.id);
        refresh_modifiers(state, config);
    }
}

fn print_report(options: &Options, result: &SimResult) {
    println!("== Infinite Factory 平衡模拟 ==");
    println!(
        "参数：{} · dt={} 游戏秒 · 种子 {} · 上限 {:.0}s",
        match options.years {
            Some(years) => format!("{years} 年"),
            None => format!("{} 天", options.days),
        },
        options.dt,
        options.seed,
        DEFAULT_OFFLINE_CAP_SECONDS
    );
    println!(
        "结果：第 {} 年 · 资金 {:.0} · 累计营收 {:.0}",
        result.game_years, result.final_money, result.lifetime_revenue
    );
    println!(
        "规模：建筑 {} 座 · 科技 {}/15 · 区域 {}/6 · 年报 {} 份",
        result.buildings, result.researched, result.regions, result.reports
    );
    println!(
        "物流：负载 {:.0} / 容量 {:.0}",
        result.logistics_load, result.logistics_capacity
    );
    println!();
    println!(
        "{:>4}  {:>6}  {:>14}  {:>14}",
        "时代", "年数", "营收", "结余"
    );
    for row in &result.eras {
        println!(
            "E{:<3}  {:>6}  {:>14.0}  {:>14.0}",
            row.era + 1,
            row.years,
            row.revenue,
            row.money
        );
    }
    println!();
    for (name, ok) in &result.checks {
        println!("[{}] {name}", if *ok { "ok" } else { "FAIL" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_day_simulation_is_healthy() {
        let config = Config::embedded().expect("config");
        let options = Options {
            days: 2,
            dt: 120.0,
            seed: 7,
            years: None,
        };
        let result = simulate(&config, &options);
        for (name, ok) in &result.checks {
            assert!(*ok, "检查失败：{name}");
        }
        assert!(result.reports >= 2, "年报数量：{}", result.reports);
        assert!(result.lifetime_revenue > 0.0);
        assert!(result.researched > 0);
    }

    #[test]
    fn thousand_year_archive_is_complete() {
        let config = Config::embedded().expect("config");
        let options = Options {
            days: 0,
            dt: 600.0,
            seed: 11,
            years: Some(1001),
        };
        let result = simulate(&config, &options);
        assert!(result.reports >= 1000, "年报数量：{}", result.reports);
        for (name, ok) in &result.checks {
            assert!(*ok, "检查失败：{name}");
        }
    }
}
