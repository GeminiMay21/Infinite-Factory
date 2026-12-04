//! # if-core —— Infinite Factory 游戏核心
//!
//! 纯逻辑 crate：不依赖 Tauri、不碰文件系统、不做 IO。
//! 所有状态在 `GameState`，所有玩家操作是 `EngineCommand`，
//! 引擎在独立线程以固定节拍推进，并通过不可变 `Snapshot` 对外发布。
//!
//! ```no_run
//! use if_core::{Engine, EngineConfig};
//! use std::time::Duration;
//!
//! let handle = Engine::start(EngineConfig::default());
//! std::thread::sleep(Duration::from_millis(300));
//! let snapshot = handle.snapshot();
//! println!("第 {} 年，节拍 {}", snapshot.year, snapshot.tick);
//! handle.shutdown();
//! ```

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod calendar;
pub mod command;
pub mod engine;
pub mod snapshot;
pub mod state;

pub use calendar::CalendarDate;
pub use command::{Ack, EngineCommand};
pub use engine::{Engine, EngineConfig, EngineHandle, MAX_DT_SECONDS, SPEED};
pub use snapshot::Snapshot;
pub use state::GameState;
