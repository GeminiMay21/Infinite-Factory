//! 不可变快照：引擎线程与 UI / 托盘之间唯一的数据契约。
//!
//! 引擎线程独占 `GameState`，每拍构建一份 `Snapshot` 发布；
//! 读侧（IPC / 托盘 / 看门狗）只读快照，不加锁、不阻塞引擎。
//!
//! 快照是**投影**，不是权威状态：它包含 UI 需要的展示字段与存储状态，
//! 但不包含任何可写句柄。缺字段时 UI 显示 "——"，绝不自己算。

use serde::Serialize;

use crate::calendar::Calendar;
use crate::offline::OfflineReport;
use crate::save::{SaveStatus, STATE_SCHEMA_VERSION};
use crate::state::GameState;

/// 引擎启动、尚未发布第一帧时用的占位快照（rev = 0）。
pub const INITIAL_ERA: &str = "工业纪元";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 快照版本号，单调递增。前端据此判断"是否需要重绘"。
    pub rev: u64,
    /// 生成快照时的现实时间（Unix 毫秒）。前端负责本地化格式。
    pub real_time_ms: u64,
    /// 引擎节拍计数（跨存档累计）。
    pub tick: u64,
    /// 游戏时间（游戏秒）。
    pub game_seconds: f64,
    pub year: u32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    /// 当前时代 id / 名称 / 下标。
    pub era_id: String,
    pub era_name: String,
    pub era_index: u32,
    pub paused: bool,
    /// 当前时间倍率。
    pub speed: f64,
    /// 累计游玩时长（现实秒）。
    pub play_seconds: f64,
    /// 引擎已运行秒数（本次会话）。
    pub uptime_sec: f64,
    /// 当前节拍间隔（毫秒）：前台 250，后台 1000。
    pub tick_interval_ms: u64,
    /// 引擎线程名，用于在 UI 上证明"引擎独立于 UI 运行"。
    pub engine_thread: String,
    /// 存档状态（存储线程投影）。
    pub save: SaveStatus,
    /// 本次启动的离线补算报告（没有补算过则为 None）。
    pub offline: Option<OfflineReport>,
    /// 游戏状态结构版本，UI 用来提示"存档来自旧版本"。
    pub schema_version: u32,
}

/// 构建快照时由引擎提供、不属于 `GameState` 的运行时信息。
#[derive(Debug, Clone)]
pub struct SnapshotMeta<'a> {
    pub rev: u64,
    pub uptime_sec: f64,
    pub tick_interval_ms: u64,
    pub real_time_ms: u64,
    pub engine_thread: &'a str,
    pub save: SaveStatus,
    pub offline: Option<OfflineReport>,
}

impl Snapshot {
    /// 引擎启动前发布的占位快照。
    pub fn initial() -> Self {
        Self {
            rev: 0,
            real_time_ms: 0,
            tick: 0,
            game_seconds: 0.0,
            year: 1,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            era_id: String::from("industrial"),
            era_name: INITIAL_ERA.to_string(),
            era_index: 0,
            paused: false,
            speed: 1.0,
            play_seconds: 0.0,
            uptime_sec: 0.0,
            tick_interval_ms: 0,
            engine_thread: String::from("if-engine"),
            save: SaveStatus::disabled(),
            offline: None,
            schema_version: STATE_SCHEMA_VERSION,
        }
    }

    /// 由当前状态构建快照。
    pub fn build(state: &GameState, calendar: &Calendar, meta: SnapshotMeta<'_>) -> Self {
        let date = calendar.date_at(state.game_seconds);
        let era = calendar.era_at(state.game_seconds);

        Self {
            rev: meta.rev,
            real_time_ms: meta.real_time_ms,
            tick: state.tick,
            game_seconds: state.game_seconds,
            year: date.year,
            month: date.month,
            day: date.day,
            hour: date.hour,
            minute: date.minute,
            era_id: era.id.clone(),
            era_name: era.name.clone(),
            era_index: era.index,
            paused: state.paused,
            speed: state.speed,
            play_seconds: state.play_seconds,
            uptime_sec: meta.uptime_sec,
            tick_interval_ms: meta.tick_interval_ms,
            engine_thread: meta.engine_thread.to_string(),
            save: meta.save,
            offline: meta.offline,
            schema_version: STATE_SCHEMA_VERSION,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn build_projects_calendar_and_save_state() {
        let config = Config::embedded().expect("config");
        let calendar = Calendar::from_config(config.eras());
        let mut state = GameState::new(1_000, 1);
        state.game_seconds = 600.0; // 第 2 年
        state.set_speed(2.0);

        let snapshot = Snapshot::build(
            &state,
            &calendar,
            SnapshotMeta {
                rev: 7,
                uptime_sec: 1.5,
                tick_interval_ms: 250,
                real_time_ms: 42,
                engine_thread: "if-engine-test",
                save: SaveStatus {
                    enabled: true,
                    writes: 3,
                    ..SaveStatus::default()
                },
                offline: None,
            },
        );

        assert_eq!(snapshot.rev, 7);
        assert_eq!(snapshot.year, 2);
        assert_eq!(snapshot.era_id, "industrial");
        assert_eq!(snapshot.era_name, "蒸汽工业");
        assert_eq!(snapshot.speed, 2.0);
        assert_eq!(snapshot.save.writes, 3);
        assert_eq!(snapshot.engine_thread, "if-engine-test");
    }
}
