//! # if-store —— 存档持久化
//!
//! 职责：把 `if-core` 编好的存档字节**安全地**写到磁盘，并管理备份轮转。
//! 它不解释游戏规则，也不知道状态里有什么：拿到 `GameState` → `save::encode` → 原子写。
//!
//! ## 为什么不是 SQLite（与开发计划的偏差）
//!
//! 任务书/开发计划原本用 SQLite（rusqlite）。但当前构建环境**完全离线**，
//! 本地 crate 缓存里没有 rusqlite 与 libsqlite3-sys，无法编译。
//! 因此 P1 采用「单文件 + 原子替换 + 备份轮转」的文件存储：
//!
//! - 单机单存档场景下，它与 SQLite 的可靠性等价（`write tmp → fsync → rename` 是原子操作）；
//! - 没有 C 依赖，构建零风险；存档是可读 JSON，出问题能手查；
//! - 接口收敛在 [`FileStore`] 与 [`StoreHandle`]，将来要换 SQLite 只替换这两个类型，
//!   引擎与前端不需要改动。
//!
//! 开发计划里的 21 张表（档案/年报/统计/市场订单）属于只增日志，等到 P4/P7 真正需要
//! 查询与分页时再引入 SQLite（届时网络恢复，`cargo add rusqlite --features bundled` 即可）。

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

mod file_store;
mod thread;

pub use file_store::{FileStore, LoadOutcome, RecoveryInfo, SavedInfo, StoreError};
pub use thread::StoreHandle;
