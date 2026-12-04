//! # if-core —— Infinite Factory 游戏核心
//!
//! 纯逻辑 crate：不依赖 Tauri、不碰文件系统、不做 IO。
//! - 状态在 `GameState`，玩家操作是 `EngineCommand`，时间换算是 `Calendar`；
//! - 引擎在独立线程按固定节拍推进，并通过不可变 `Snapshot` 对外发布；
//! - 存档的编解码（含版本与校验和）在 `save`，落盘由 `if-store` 实现 `SaveSink`。
//!
//! ```no_run
//! use std::sync::Arc;
//! use std::time::Duration;
//!
//! use if_core::{Config, Engine, EngineConfig, EngineSession, GameState};
//!
//! let config = Arc::new(Config::embedded().expect("配置必须通过校验"));
//! let now = if_core::engine::real_time_ms();
//! let session = EngineSession::new(config, GameState::new(now, 42));
//! let handle = Engine::start(EngineConfig::default(), session);
//!
//! std::thread::sleep(Duration::from_millis(300));
//! let snapshot = handle.snapshot();
//! println!("第 {} 年，节拍 {}", snapshot.year, snapshot.tick);
//! handle.shutdown();
//! ```

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod calendar;
pub mod civilization;
pub mod ai;
pub mod analysis;
pub mod archive;
pub mod automation;
pub mod command;
pub mod config;
pub mod defs;
pub mod engine;
pub mod market;
pub mod num;
pub mod offline;
pub mod production;
pub mod region;
pub mod save;
pub mod snapshot;
pub mod state;
pub mod technology;

pub use calendar::{Calendar, CalendarDate};
pub use command::{Ack, EngineCommand};
pub use config::{Config, ConfigError};
pub use defs::{Amount, BuildingDef, CostItem, GameDefs, RecipeDef, ResourceDef};
pub use engine::{Engine, EngineConfig, EngineHandle, EngineSession, MAX_DT_SECONDS};
pub use automation::AutomationError;
pub use civilization::{CivConfig, PrestigePreview, PrestigeReceipt};
pub use state::{AutomationRule, AiState, Objective};
pub use num::Dec;
pub use offline::{
    catch_up, catch_up_factory, OfflineOutcome, OfflineReport, DEFAULT_OFFLINE_CAP_SECONDS,
};
pub use production::{
    advance as advance_production, build_cost, capacity_rate, level_factor, solve_rates,
    try_build, try_toggle, try_upgrade, Cost, ProductionError, StepReport,
};
pub use region::RegionConfig;
pub use save::{
    SaveError, SaveOutcome, SaveReason, SaveSink, SaveStatus, STATE_SCHEMA_VERSION,
};
pub use snapshot::Snapshot;
pub use state::{GameState, SPEEDS};
pub use technology::{progress_ratio, Modifiers, TechTree};
