//! 存档编解码：版本化信封 + 校验和 + 迁移链（纯逻辑，不碰文件系统）。
//!
//! 落盘由 `if-store` 负责；这里只做「内存状态 ↔ 字节」的确定性转换，
//! 因此可以被单元测试、基准测试与未来的导出/导入工具直接复用。
//!
//! ## 信封格式（小端）
//!
//! ```text
//! 偏移  长度  字段
//! 0     8     magic = "IFSAVE01"
//! 8     2     format_version（u16）
//! 10    2     保留（0）
//! 12    4     schema_version（u32，游戏状态结构版本）
//! 16    4     config_version（u32，配置版本）
//! 20    8     saved_at_ms（u64，现实墙钟）
//! 28    4     payload_len（u32）
//! 32    8     checksum（u64，FNV-1a of payload）
//! 40    n     payload（UTF-8 JSON，即 serde_json 的 GameState）
//! ```
//!
//! 为什么不用 postcard/bincode：当前构建环境完全离线，本地 crate 缓存里只有
//! `serde_json`；JSON 还带来「出问题能手改、能 diff、能人眼查」的好处。
//! 体积不是瓶颈（P1 存档 < 2 KB），P6 设备破万时再评估二进制格式。
//!
//! 为什么校验和用 FNV-1a 而不是 blake3：同样受离线依赖限制，而这里的威胁模型
//! 只是「文件被截断/手改/坏扇区」，FNV-1a 足够发现，且零依赖、几十行可审计。

use std::fmt;

use serde::Serialize;

use crate::state::GameState;

/// 游戏状态结构版本。**任何字段增删都必须 +1 并补迁移**。
///
/// v1：时间/倍率/暂停（P0–P1）。
/// v2：资金、资源库存、生产建筑（P2）。
/// v3：科技研究、市场累计卖出、自动化规则、乘区缓存（P4）。
/// v4：文明等级、转生货币、永久科技、遗产与转生历史（P5）。
/// v5：工业 AI 状态与审计日志（P6）。
/// v6：区域解锁与物流容量（P6）。
/// v7：文明档案（事件/年报/纪念碑）（P7）。
/// v8：市场限时订单（P4 剩余）。
/// v9：建筑按区域归属（P6 剩余）。
pub const STATE_SCHEMA_VERSION: u32 = 9;

/// 信封格式版本（外层容器，与游戏状态无关）。
pub const FORMAT_VERSION: u16 = 1;

/// 文件魔数（含版本，便于十六进制查看时一眼认出）。
pub const MAGIC: [u8; 8] = *b"IFSAVE01";

/// 信封头固定长度。
pub const HEADER_LEN: usize = 40;

/// 载荷上限。防止损坏的头部让解码器分配几个 GB。
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;

/// 迁移函数：把「从版本 N」的 JSON 原地改成「版本 N+1」。
type MigrationFn = fn(&mut serde_json::Value) -> Result<(), String>;

/// 迁移表：`(起始版本, 迁移函数)`。按版本顺序逐个执行。
const MIGRATIONS: &[(u32, MigrationFn)] = &[
    (1, migrate_v1_to_v2),
    (2, migrate_v2_to_v3),
    (3, migrate_v3_to_v4),
    (4, migrate_v4_to_v5),
    (5, migrate_v5_to_v6),
    (6, migrate_v6_to_v7),
    (7, migrate_v7_to_v8),
    (8, migrate_v8_to_v9),
];

/// v1 → v2：补齐资金、库存、建筑字段。
///
/// v1 是 P1 的「只有时间」存档；它从未公开发布，但迁移必须存在——
/// 否则用户（和测试）无法验证「旧档能升级」这条承诺。
fn migrate_v1_to_v2(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object
        .entry("money")
        .or_insert_with(|| serde_json::json!("2000"));
    object
        .entry("inventory")
        .or_insert_with(|| serde_json::json!({}));
    object
        .entry("buildings")
        .or_insert_with(|| serde_json::json!([]));
    object
        .entry("nextBuildingId")
        .or_insert_with(|| serde_json::json!(1));
    Ok(())
}

/// v2 → v3：补齐科技研究、市场、自动化与乘区缓存。
fn migrate_v2_to_v3(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object.entry("research").or_insert_with(|| {
        serde_json::json!({
            "researched": [],
            "queue": [],
            "progressSec": 0.0
        })
    });
    object
        .entry("market")
        .or_insert_with(|| serde_json::json!({ "sold": {} }));
    object.entry("automation").or_insert_with(|| {
        serde_json::json!({
            "enabled": true,
            "rules": [],
            "lastRun": {},
            "log": []
        })
    });
    object.entry("modifiers").or_insert_with(|| {
        serde_json::json!({
            "production": 0.0,
            "energy": 0.0,
            "market": 0.0,
            "cost": 0.0
        })
    });
    Ok(())
}

/// v4 → v5：补齐工业 AI 状态。
fn migrate_v4_to_v5(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object.entry("ai").or_insert_with(|| {
        serde_json::json!({
            "enabled": false,
            "objective": "growth",
            "nextDecisionSec": 0.0,
            "log": []
        })
    });
    Ok(())
}

/// v5 → v6：补齐区域与物流容量。
fn migrate_v5_to_v6(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object.entry("regions").or_insert_with(|| {
        serde_json::json!({
            "unlocked": [],
            "capacity": 0.0
        })
    });
    Ok(())
}

/// v6 → v7：补齐文明档案。
fn migrate_v6_to_v7(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object.entry("archive").or_insert_with(|| {
        serde_json::json!({
            "events": [],
            "reports": [],
            "monuments": [],
            "lastReportYear": 1,
            "yearProduced": {},
            "yearRevenueStart": "0"
        })
    });
    Ok(())
}

/// v7 → v8：补齐市场订单字段。
fn migrate_v7_to_v8(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    let market = object
        .entry("market")
        .or_insert_with(|| serde_json::json!({ "sold": {} }));
    if let Some(map) = market.as_object_mut() {
        map.entry("orders").or_insert_with(|| serde_json::json!([]));
        map.entry("nextOrderId")
            .or_insert_with(|| serde_json::json!(1));
        map.entry("nextGenerationSec")
            .or_insert_with(|| serde_json::json!(0.0));
    }
    Ok(())
}

/// v8 → v9：建筑补 `regionId`，区域补加成缓存。
fn migrate_v8_to_v9(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    if let Some(buildings) = object
        .get_mut("buildings")
        .and_then(|buildings| buildings.as_array_mut())
    {
        for building in buildings {
            if let Some(map) = building.as_object_mut() {
                map.entry("regionId")
                    .or_insert_with(|| serde_json::json!("factory"));
            }
        }
    }
    let regions = object
        .entry("regions")
        .or_insert_with(|| serde_json::json!({ "unlocked": [], "capacity": 0.0 }));
    if let Some(map) = regions.as_object_mut() {
        map.entry("bonuses")
            .or_insert_with(|| serde_json::json!({}));
    }
    Ok(())
}

/// v3 → v4：补齐文明/转生状态。
fn migrate_v3_to_v4(value: &mut serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| "存档载荷不是 JSON 对象".to_string())?;
    object.entry("civilization").or_insert_with(|| {
        serde_json::json!({
            "lifetimeRevenue": "0",
            "level": 1,
            "peakEra": 0,
            "shards": "0",
            "civPoints": "0",
            "cosmicPoints": "0",
            "prestigeCount": 0,
            "permanent": {},
            "heritage": [],
            "history": []
        })
    });
    Ok(())
}

/// 存档编解码错误。每一种都能直接展示给玩家或写进日志。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveError {
    /// 文件比信封头还短。
    TooShort { len: usize },
    /// 魔数不匹配：不是本游戏的存档，或文件已损坏。
    BadMagic,
    /// 信封格式版本不认识。
    UnsupportedFormat { found: u16, supported: u16 },
    /// 头部声明的长度与实际字节数不一致。
    LengthMismatch { declared: usize, actual: usize },
    /// 载荷超过上限。
    PayloadTooLarge { len: usize },
    /// 校验和不匹配：载荷被截断或篡改。
    ChecksumMismatch { expected: u64, actual: u64 },
    /// 存档比程序新：应提示玩家升级游戏，而不是强行读。
    SchemaTooNew { found: u32, supported: u32 },
    /// 缺少从该版本升级的迁移函数。
    MissingMigration { from: u32 },
    /// 迁移函数执行失败。
    MigrationFailed { from: u32, message: String },
    /// 载荷不是合法的状态 JSON。
    Corrupt { message: String },
    /// 状态通过了解析但没通过校验。
    InvalidState(&'static str),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { len } => write!(f, "存档过短（{len} 字节），可能只写了一半"),
            Self::BadMagic => write!(f, "存档魔数不匹配，不是 Infinite Factory 存档"),
            Self::UnsupportedFormat { found, supported } => {
                write!(f, "信封格式 v{found} 不受支持（本程序支持 v{supported}）")
            }
            Self::LengthMismatch { declared, actual } => {
                write!(
                    f,
                    "存档长度不一致：头部声明 {declared} 字节，实际 {actual} 字节"
                )
            }
            Self::PayloadTooLarge { len } => {
                write!(f, "存档载荷异常大（{len} 字节），拒绝加载")
            }
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "校验和不匹配（期望 {expected:016x}，实际 {actual:016x}）"
                )
            }
            Self::SchemaTooNew { found, supported } => write!(
                f,
                "存档结构版本 v{found} 高于程序支持的 v{supported}，请升级游戏"
            ),
            Self::MissingMigration { from } => {
                write!(f, "缺少从 v{from} 升级的迁移函数")
            }
            Self::MigrationFailed { from, message } => {
                write!(f, "从 v{from} 迁移失败：{message}")
            }
            Self::Corrupt { message } => write!(f, "存档内容损坏：{message}"),
            Self::InvalidState(reason) => write!(f, "存档状态非法：{reason}"),
        }
    }
}

impl std::error::Error for SaveError {}

/// 写档时由调用方提供的元信息。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeOptions {
    pub schema_version: u32,
    pub config_version: u32,
    pub saved_at_ms: u64,
}

impl EncodeOptions {
    pub fn current(config_version: u32, saved_at_ms: u64) -> Self {
        Self {
            schema_version: STATE_SCHEMA_VERSION,
            config_version,
            saved_at_ms,
        }
    }
}

/// 读出来的信封头（不含状态），用于展示"上次保存于何时/哪个版本"。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveHeader {
    pub format_version: u16,
    pub schema_version: u32,
    pub config_version: u32,
    pub saved_at_ms: u64,
    pub payload_len: u32,
    pub checksum: u64,
}

/// 成功读取的存档。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedSave {
    pub header: SaveHeader,
    pub state: GameState,
}

/// 把状态编码成完整文件字节。
pub fn encode(state: &GameState, options: EncodeOptions) -> Result<Vec<u8>, SaveError> {
    let payload = serde_json::to_vec(state).map_err(|error| SaveError::Corrupt {
        message: error.to_string(),
    })?;

    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(SaveError::PayloadTooLarge { len: payload.len() });
    }

    let payload_len = u32::try_from(payload.len())
        .map_err(|_| SaveError::PayloadTooLarge { len: payload.len() })?;
    let checksum = fnv1a64(&payload);

    let mut bytes = Vec::with_capacity(HEADER_LEN + payload.len());
    bytes.extend_from_slice(&MAGIC);
    bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&options.schema_version.to_le_bytes());
    bytes.extend_from_slice(&options.config_version.to_le_bytes());
    bytes.extend_from_slice(&options.saved_at_ms.to_le_bytes());
    bytes.extend_from_slice(&payload_len.to_le_bytes());
    bytes.extend_from_slice(&checksum.to_le_bytes());
    bytes.extend_from_slice(&payload);

    debug_assert_eq!(bytes.len(), HEADER_LEN + payload.len());
    Ok(bytes)
}

/// 解码完整文件字节，并按需迁移到当前结构版本。
pub fn decode(bytes: &[u8]) -> Result<LoadedSave, SaveError> {
    let header = decode_header(bytes)?;
    let payload = &bytes[HEADER_LEN..];

    let actual = fnv1a64(payload);
    if actual != header.checksum {
        return Err(SaveError::ChecksumMismatch {
            expected: header.checksum,
            actual,
        });
    }

    let state = if header.schema_version == STATE_SCHEMA_VERSION {
        parse_state(payload)?
    } else if header.schema_version > STATE_SCHEMA_VERSION {
        return Err(SaveError::SchemaTooNew {
            found: header.schema_version,
            supported: STATE_SCHEMA_VERSION,
        });
    } else {
        migrate_and_parse(payload, header.schema_version, MIGRATIONS)?
    };

    Ok(LoadedSave { header, state })
}

/// 导出为十六进制文本（用于剪贴板/文件分享）。
pub fn export_hex(
    state: &GameState,
    config_version: u32,
    saved_at_ms: u64,
) -> Result<String, SaveError> {
    let bytes = encode(state, EncodeOptions::current(config_version, saved_at_ms))?;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    Ok(text)
}

/// 从十六进制文本导入（自动走迁移链）。
pub fn import_hex(hex: &str) -> Result<LoadedSave, SaveError> {
    let trimmed = hex.trim();
    if trimmed.is_empty() {
        return Err(SaveError::Corrupt {
            message: "导入内容为空".to_string(),
        });
    }
    if trimmed.len() % 2 != 0 {
        return Err(SaveError::Corrupt {
            message: "十六进制长度必须为偶数".to_string(),
        });
    }
    let mut bytes = Vec::with_capacity(trimmed.len() / 2);
    for pair in trimmed.as_bytes().chunks(2) {
        let text = std::str::from_utf8(pair).map_err(|_| SaveError::Corrupt {
            message: "不是合法的十六进制文本".to_string(),
        })?;
        let byte = u8::from_str_radix(text, 16).map_err(|_| SaveError::Corrupt {
            message: format!("非法十六进制片段：{text}"),
        })?;
        bytes.push(byte);
    }
    decode(&bytes)
}

/// 只读信封头（用来在不加载状态的情况下扫描存档列表）。
pub fn decode_header(bytes: &[u8]) -> Result<SaveHeader, SaveError> {
    if bytes.len() < HEADER_LEN {
        return Err(SaveError::TooShort { len: bytes.len() });
    }
    if bytes[0..8] != MAGIC {
        return Err(SaveError::BadMagic);
    }

    let format_version = u16::from_le_bytes([bytes[8], bytes[9]]);
    if format_version != FORMAT_VERSION {
        return Err(SaveError::UnsupportedFormat {
            found: format_version,
            supported: FORMAT_VERSION,
        });
    }

    let schema_version = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let config_version = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let saved_at_ms = u64::from_le_bytes([
        bytes[20], bytes[21], bytes[22], bytes[23], bytes[24], bytes[25], bytes[26], bytes[27],
    ]);
    let payload_len = u32::from_le_bytes([bytes[28], bytes[29], bytes[30], bytes[31]]);
    let checksum = u64::from_le_bytes([
        bytes[32], bytes[33], bytes[34], bytes[35], bytes[36], bytes[37], bytes[38], bytes[39],
    ]);

    if payload_len as usize > MAX_PAYLOAD_BYTES {
        return Err(SaveError::PayloadTooLarge {
            len: payload_len as usize,
        });
    }

    let actual = bytes.len() - HEADER_LEN;
    if payload_len as usize != actual {
        return Err(SaveError::LengthMismatch {
            declared: payload_len as usize,
            actual,
        });
    }

    Ok(SaveHeader {
        format_version,
        schema_version,
        config_version,
        saved_at_ms,
        payload_len,
        checksum,
    })
}

fn parse_state(payload: &[u8]) -> Result<GameState, SaveError> {
    let mut state: GameState =
        serde_json::from_slice(payload).map_err(|error| SaveError::Corrupt {
            message: error.to_string(),
        })?;
    state.sanitize();
    state.validate().map_err(SaveError::InvalidState)?;
    Ok(state)
}

/// 依次执行迁移函数，直到当前版本。
///
/// 迁移表被显式传入，便于单测构造「旧版本」而不必真的保留历史结构体。
fn migrate_and_parse(
    payload: &[u8],
    from: u32,
    migrations: &[(u32, MigrationFn)],
) -> Result<GameState, SaveError> {
    let mut value: serde_json::Value =
        serde_json::from_slice(payload).map_err(|error| SaveError::Corrupt {
            message: error.to_string(),
        })?;

    let mut version = from;
    while version < STATE_SCHEMA_VERSION {
        let migration = migrations
            .iter()
            .find(|(source, _)| *source == version)
            .map(|(_, function)| *function)
            .ok_or(SaveError::MissingMigration { from: version })?;

        (migration)(&mut value).map_err(|message| SaveError::MigrationFailed {
            from: version,
            message,
        })?;
        version += 1;
    }

    let mut state: GameState =
        serde_json::from_value(value).map_err(|error| SaveError::Corrupt {
            message: error.to_string(),
        })?;
    state.sanitize();
    state.validate().map_err(SaveError::InvalidState)?;
    Ok(state)
}

/// FNV-1a 64 位校验和。
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// 校验和的十六进制展示（日志用）。
pub fn checksum_hex(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a64(bytes))
}

// ---------------------------------------------------------------------------
// 存档回执与状态：引擎不碰 IO，通过 `SaveSink` 把写档请求投递给存储线程。
// ---------------------------------------------------------------------------

/// 存档触发原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveReason {
    /// 定时自动存档。
    Auto,
    /// 玩家手动点击"立即保存"。
    Manual,
    /// 退出流程中的最终存档。
    Shutdown,
    /// 启动时把加载结果回写（例如离线补算后立即落盘）。
    Startup,
}

impl fmt::Display for SaveReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Auto => "定时",
            Self::Manual => "手动",
            Self::Shutdown => "退出",
            Self::Startup => "启动",
        };
        f.write_str(text)
    }
}

/// 一次写档的结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveOutcome {
    pub ok: bool,
    pub reason: SaveReason,
    pub saved_at_ms: u64,
    pub bytes: u64,
    pub duration_ms: u64,
    pub error: Option<String>,
}

impl SaveOutcome {
    /// 明确未执行（例如存储未启用）时的回执。
    pub fn skipped(reason: SaveReason, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            reason,
            saved_at_ms: 0,
            bytes: 0,
            duration_ms: 0,
            error: Some(message.into()),
        }
    }
}

/// 存储线程对外的状态投影，随快照下发给 UI。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    /// 是否启用了持久化（测试/无盘模式为 false）。
    pub enabled: bool,
    /// 当前是否正在写盘。
    pub saving: bool,
    /// 成功写盘次数。
    pub writes: u64,
    /// 最近一次成功写盘的现实时间（Unix 毫秒）。
    pub last_ok_ms: u64,
    /// 最近一次写盘耗时（毫秒）。
    pub last_duration_ms: u64,
    /// 最近一次写盘的字节数。
    pub last_bytes: u64,
    /// 最近一次失败原因（成功后清空）。
    pub last_error: Option<String>,
}

impl SaveStatus {
    /// 未启用持久化时的状态。
    pub fn disabled() -> Self {
        Self::default()
    }
}

/// 引擎 → 存储线程的写档接口。
///
/// 放在 `if-core` 里、由 `if-store` 实现，是为了让引擎**不依赖文件系统**：
/// 引擎只知道"把这份状态交给谁"，不知道它写 JSON 还是 SQLite。
pub trait SaveSink: Send + Sync {
    /// 投递一次写档请求。
    ///
    /// - `wait = false`：投递后立即返回（定时存档走这条，绝不阻塞引擎）。
    /// - `wait = true`：等待落盘完成（退出流程走这条，有超时保护）。
    fn enqueue(&self, state: GameState, reason: SaveReason, wait: bool) -> SaveOutcome;

    /// 读取当前存储状态（快照/UI 用）。
    fn status(&self) -> SaveStatus;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::Dec;

    fn sample_state() -> GameState {
        let mut state = GameState::new(1_700_000_000_000, 0xDEAD_BEEF);
        state.game_seconds = 1234.5;
        state.play_seconds = 678.9;
        state.set_speed(5.0);
        state.paused = true;
        state.tick = 42;
        state.last_seen_wall_ms = 1_700_000_120_000;
        state
    }

    fn options() -> EncodeOptions {
        EncodeOptions::current(1, 1_700_000_123_456)
    }

    #[test]
    fn export_import_hex_roundtrip() {
        let state = sample_state();
        let hex = export_hex(&state, 1, 1_700_000_123_456).expect("export");
        assert!(hex.chars().all(|ch| ch.is_ascii_hexdigit()));
        let loaded = import_hex(&hex).expect("import");
        assert_eq!(loaded.state, state);
    }

    #[test]
    fn every_schema_version_migrates_to_current() {
        for version in 1..=STATE_SCHEMA_VERSION {
            let payload =
                serde_json::to_vec(&serde_json::json!({"speed": 1.0, "seed": 1})).unwrap();
            let state = migrate_and_parse(&payload, version, MIGRATIONS)
                .unwrap_or_else(|error| panic!("v{version} 迁移失败：{error}"));
            state
                .validate()
                .unwrap_or_else(|error| panic!("v{version} 校验失败：{error}"));
        }
    }

    #[test]
    fn roundtrip_preserves_state() {
        let state = sample_state();
        let bytes = encode(&state, options()).expect("encode");
        let loaded = decode(&bytes).expect("decode");
        assert_eq!(loaded.state, state);
        assert_eq!(loaded.header.schema_version, STATE_SCHEMA_VERSION);
        assert_eq!(loaded.header.config_version, 1);
        assert_eq!(loaded.header.saved_at_ms, 1_700_000_123_456);
        assert_eq!(loaded.header.payload_len as usize, bytes.len() - HEADER_LEN);
    }

    #[test]
    fn accepts_single_byte_flip_detection() {
        let bytes = encode(&sample_state(), options()).expect("encode");
        for index in [HEADER_LEN, HEADER_LEN + 5, bytes.len() - 1] {
            let mut corrupted = bytes.clone();
            corrupted[index] ^= 0xFF;
            let result = decode(&corrupted);
            assert!(
                matches!(
                    result,
                    Err(SaveError::ChecksumMismatch { .. }) | Err(SaveError::Corrupt { .. })
                ),
                "byte {index} corruption not detected: {result:?}"
            );
        }
    }

    #[test]
    fn rejects_short_buffer() {
        assert_eq!(decode(&[0u8; 10]), Err(SaveError::TooShort { len: 10 }));
    }

    #[test]
    fn rejects_bad_magic() {
        let mut bytes = encode(&sample_state(), options()).expect("encode");
        bytes[0] = b'X';
        assert_eq!(decode(&bytes), Err(SaveError::BadMagic));
    }

    #[test]
    fn rejects_length_mismatch() {
        let mut bytes = encode(&sample_state(), options()).expect("encode");
        bytes.push(0);
        match decode(&bytes) {
            Err(SaveError::LengthMismatch { declared, actual }) => {
                assert_eq!(actual, declared + 1);
            }
            other => panic!("expected LengthMismatch, got {other:?}"),
        }
    }

    #[test]
    fn rejects_newer_schema() {
        let state = sample_state();
        let mut options = options();
        options.schema_version = STATE_SCHEMA_VERSION + 7;
        let bytes = encode(&state, options).expect("encode");
        // 信封格式仍是当前格式，所以能过头部，最终在 schema 检查处失败。
        match decode(&bytes) {
            Err(SaveError::SchemaTooNew { found, supported }) => {
                assert_eq!(found, STATE_SCHEMA_VERSION + 7);
                assert_eq!(supported, STATE_SCHEMA_VERSION);
            }
            other => panic!("expected SchemaTooNew, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_envelope_format() {
        let mut bytes = encode(&sample_state(), options()).expect("encode");
        bytes[8] = 9;
        assert_eq!(
            decode(&bytes),
            Err(SaveError::UnsupportedFormat {
                found: 9,
                supported: FORMAT_VERSION
            })
        );
    }

    #[test]
    fn rejects_corrupt_json() {
        // 手工构造一个头部合法但载荷不是 JSON 的文件。
        let payload = b"{ this is not json";
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        bytes.extend_from_slice(&STATE_SCHEMA_VERSION.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&fnv1a64(payload).to_le_bytes());
        bytes.extend_from_slice(payload);

        assert!(matches!(decode(&bytes), Err(SaveError::Corrupt { .. })));
    }

    #[test]
    fn rejects_hostile_state_after_sanitize_failure() {
        // sanitize 会把负数修成 0，所以这里构造一个 sanitize 修不了的情况：
        // speed 为 NaN 会被规整，gameSeconds 为 NaN 会被修；真正无法修的是
        // 时间戳越界（i64::MAX 以上）。
        let mut state = sample_state();
        state.created_at_ms = u64::MAX;
        let bytes = encode(&state, options()).expect("encode");
        assert_eq!(
            decode(&bytes),
            Err(SaveError::InvalidState("时间戳超出范围"))
        );
    }

    #[test]
    fn migrates_v1_payload_to_current_schema() {
        // 只含 P1 字段的 v1 载荷。
        let old = serde_json::json!({
            "createdAtMs": 1,
            "seed": 7,
            "gameSeconds": 100.0,
            "playSeconds": 50.0,
            "paused": false,
            "lastSeenWallMs": 0,
            "tick": 3,
            "speed": 1.0
        });
        let payload = serde_json::to_vec(&old).unwrap();
        let state = migrate_and_parse(&payload, 1, MIGRATIONS).expect("migrate v1");
        assert_eq!(state.money, Dec::from_u64(2000));
        assert!(state.buildings.is_empty());
        assert!(state.inventory.is_empty());
        assert!((state.game_seconds - 100.0).abs() < 1e-9);
        assert_eq!(state.next_building_id, 1);
    }

    #[test]
    fn migrates_old_payload_through_table() {
        // 用「v0 → v1 → v2」合成迁移验证迁移链本身：v0 没有 speed 字段。
        fn v0_to_v1(value: &mut serde_json::Value) -> Result<(), String> {
            let object = value.as_object_mut().ok_or("not an object")?;
            object.insert("speed".into(), serde_json::json!(2.0));
            Ok(())
        }
        fn v1_to_v2_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v2_to_v3_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v3_to_v4_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v4_to_v5_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v5_to_v6_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v6_to_v7_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v7_to_v8_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        fn v8_to_v9_noop(_: &mut serde_json::Value) -> Result<(), String> {
            Ok(())
        }
        let old = serde_json::json!({
            "createdAtMs": 1,
            "seed": 7,
            "gameSeconds": 100.0,
            "playSeconds": 50.0,
            "paused": false,
            "lastSeenWallMs": 0,
            "tick": 3
        });
        let payload = serde_json::to_vec(&old).unwrap();
        let state = migrate_and_parse(
            &payload,
            0,
            &[
                (0, v0_to_v1),
                (1, v1_to_v2_noop),
                (2, v2_to_v3_noop),
                (3, v3_to_v4_noop),
                (4, v4_to_v5_noop),
                (5, v5_to_v6_noop),
                (6, v6_to_v7_noop),
                (7, v7_to_v8_noop),
                (8, v8_to_v9_noop),
            ],
        )
        .expect("migrate");
        assert!((state.speed - 2.0).abs() < 1e-9);
        assert!((state.game_seconds - 100.0).abs() < 1e-9);
    }

    #[test]
    fn missing_migration_is_reported() {
        let payload = serde_json::to_vec(&sample_state()).unwrap();
        assert_eq!(
            migrate_and_parse(&payload, 0, &[]),
            Err(SaveError::MissingMigration { from: 0 })
        );
    }

    #[test]
    fn checksum_is_stable() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(checksum_hex(b"a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn state_with_extra_fields_loads() {
        // 向前兼容：未来版本多出来的字段应被忽略而不是报错。
        let mut value = serde_json::to_value(sample_state()).unwrap();
        value["futureField"] = serde_json::json!({ "x": 1 });
        let payload = serde_json::to_vec(&value).unwrap();
        let state = parse_state(&payload).expect("unknown field tolerated");
        assert_eq!(state.seed, 0xDEAD_BEEF);
    }
}
