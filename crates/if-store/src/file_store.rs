//! 文件存储：原子落盘 + 备份轮转 + 损坏回退。
//!
//! 目录结构（`root` 由外壳决定，通常是 `%APPDATA%/com.infinitefactory.desktop/saves`）：
//!
//! ```text
//! <root>/
//!   slot1.ifsave                  ← 当前存档（唯一权威）
//!   slot1.ifsave.tmp              ← 写入过程中，崩溃后可安全丢弃
//!   backups/
//!     slot1_1700000000000.ifsave  ← 上一版存档，最多保留 N 份
//! ```
//!
//! 写入顺序（崩溃安全）：
//! 1. 把现有存档复制到 `backups/`；
//! 2. 新内容写 `*.tmp` 并 `sync_all`；
//! 3. `rename(tmp → slot1.ifsave)`（Windows 上是原子替换）；
//! 4. 备份数量超过 `keep_backups` 时删最旧的。
//!
//! 任何一步崩溃，磁盘上都至少有一份完整存档（旧的或新的），不会出现半截文件。

use std::{
    fmt,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use if_core::{
    save::{self, EncodeOptions, LoadedSave, SaveError},
    GameState,
};

/// 存档文件名前缀。槽位号跟在后面（P1 固定 1，P8 起多槽位）。
const SLOT_FILE_PREFIX: &str = "slot";
const BACKUP_DIR: &str = "backups";
const SAVE_EXTENSION: &str = "ifsave";
const TEMP_EXTENSION: &str = "ifsave.tmp";

/// 默认保留备份数量。
pub const DEFAULT_KEEP_BACKUPS: usize = 5;

/// 存储层错误。
#[derive(Debug, Clone)]
pub enum StoreError {
    /// 文件系统错误（含路径与原因）。
    Io { path: String, message: String },
    /// 存档内容错误（转发 `if-core::save`）。
    Codec(SaveError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "文件操作失败 {path}：{message}"),
            Self::Codec(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<SaveError> for StoreError {
    fn from(error: SaveError) -> Self {
        Self::Codec(error)
    }
}

fn io_error(path: &Path, error: io::Error) -> StoreError {
    StoreError::Io {
        path: path.display().to_string(),
        message: error.to_string(),
    }
}

/// 一次成功写档的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedInfo {
    pub path: PathBuf,
    pub bytes: u64,
    pub duration_ms: u64,
    pub saved_at_ms: u64,
    /// 写入前是否生成了备份。
    pub backed_up: bool,
}

/// 从备份回退时的说明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryInfo {
    /// 主存档失败原因。
    pub reason: String,
    /// 实际使用的备份文件。
    pub backup: PathBuf,
    /// 尝试过的备份数量（含成功的那一份）。
    pub tried: usize,
}

/// 一次加载的完整结果。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadOutcome {
    /// 加载到的存档；`None` 表示还没有存档（新游戏）。
    pub save: Option<LoadedSave>,
    /// 是否从备份回退。
    pub recovery: Option<RecoveryInfo>,
}

/// 单槽位文件存储。
#[derive(Debug, Clone)]
pub struct FileStore {
    root: PathBuf,
    slot: u32,
    keep_backups: usize,
    config_version: u32,
}

impl FileStore {
    /// 打开（必要时创建）存档目录。
    pub fn open(
        root: impl Into<PathBuf>,
        slot: u32,
        config_version: u32,
    ) -> Result<Self, StoreError> {
        let root = root.into();
        let store = Self {
            root,
            slot: slot.max(1),
            keep_backups: DEFAULT_KEEP_BACKUPS,
            config_version,
        };
        store.ensure_dirs()?;
        Ok(store)
    }

    /// 调整备份保留数量（测试与设置页用）。
    pub fn with_keep_backups(mut self, keep: usize) -> Self {
        self.keep_backups = keep;
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn slot(&self) -> u32 {
        self.slot
    }

    /// 当前存档路径。
    pub fn save_path(&self) -> PathBuf {
        self.root.join(format!(
            "{SLOT_FILE_PREFIX}{}.{SAVE_EXTENSION}",
            self.slot
        ))
    }

    fn temp_path(&self) -> PathBuf {
        self.root.join(format!(
            "{SLOT_FILE_PREFIX}{}.{TEMP_EXTENSION}",
            self.slot
        ))
    }

    fn backup_dir(&self) -> PathBuf {
        self.root.join(BACKUP_DIR)
    }

    fn ensure_dirs(&self) -> Result<(), StoreError> {
        fs::create_dir_all(&self.root).map_err(|error| io_error(&self.root, error))?;
        let backup_dir = self.backup_dir();
        fs::create_dir_all(&backup_dir).map_err(|error| io_error(&backup_dir, error))?;
        Ok(())
    }

    /// 主存档是否存在。
    pub fn exists(&self) -> bool {
        self.save_path().is_file()
    }

    /// 读取主存档。文件不存在返回 `Ok(None)`。
    pub fn load(&self) -> Result<Option<LoadedSave>, StoreError> {
        let path = self.save_path();
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = read_bytes(&path)?;
        Ok(Some(save::decode(&bytes)?))
    }

    /// 读取存档；主文件损坏时自动回退到最近的可用备份。
    ///
    /// 这是启动路径应该调用的方法：玩家不该因为一次坏扇区丢掉整局。
    pub fn load_with_recovery(&self) -> Result<LoadOutcome, StoreError> {
        match self.load() {
            Ok(save) => Ok(LoadOutcome {
                save,
                recovery: None,
            }),
            Err(primary_error) => {
                let mut tried = 0usize;
                for backup in self.backups_newest_first()? {
                    tried += 1;
                    let Ok(bytes) = read_bytes(&backup) else {
                        continue;
                    };
                    if let Ok(loaded) = save::decode(&bytes) {
                        return Ok(LoadOutcome {
                            save: Some(loaded),
                            recovery: Some(RecoveryInfo {
                                reason: primary_error.to_string(),
                                backup,
                                tried,
                            }),
                        });
                    }
                }
                Err(primary_error)
            }
        }
    }

    /// 现有备份，按时间从新到旧。
    ///
    /// 排序以**文件名里的毫秒时间戳**为准：连续存档可能落在同一秒内，
    /// 文件系统 mtime 的精度不足以区分先后（Windows 上还会遇到时间戳相同）。
    pub fn backups_newest_first(&self) -> Result<Vec<PathBuf>, StoreError> {
        let dir = self.backup_dir();
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut entries: Vec<(u64, SystemTime, PathBuf)> = Vec::new();
        let read_dir = fs::read_dir(&dir).map_err(|error| io_error(&dir, error))?;
        for entry in read_dir {
            let entry = entry.map_err(|error| io_error(&dir, error))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(UNIX_EPOCH);
            entries.push((backup_timestamp(&path), modified, path));
        }
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Ok(entries.into_iter().map(|(_, _, path)| path).collect())
    }

    /// 编码并原子落盘。
    pub fn save(&self, state: &GameState, now_ms: u64) -> Result<SavedInfo, StoreError> {
        let started = Instant::now();
        let now_ms = if now_ms == 0 { 1 } else { now_ms };
        let options = EncodeOptions::current(self.config_version, now_ms);
        let bytes = save::encode(state, options)?;

        self.ensure_dirs()?;
        let target = self.save_path();
        let temp = self.temp_path();

        // 1. 备份旧存档。备份失败不阻塞主流程：主存档仍然会被新的替换，
        //    最坏情况只是少一份历史版本。
        let backed_up = if target.is_file() {
            match self.backup_current(now_ms) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("[if-store] 备份失败（继续写入）：{error}");
                    false
                }
            }
        } else {
            false
        };

        // 2. 写临时文件并刷盘。
        write_and_sync(&temp, &bytes)?;

        // 3. 原子替换。rename 失败时清理临时文件，保证不留垃圾。
        if let Err(error) = fs::rename(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(io_error(&target, error));
        }

        // 4. 轮转备份。
        if let Err(error) = self.prune_backups() {
            eprintln!("[if-store] 备份轮转失败（不影响本次存档）：{error}");
        }

        Ok(SavedInfo {
            path: target,
            bytes: bytes.len() as u64,
            duration_ms: started.elapsed().as_millis() as u64,
            saved_at_ms: now_ms,
            backed_up,
        })
    }

    fn backup_current(&self, now_ms: u64) -> Result<(), StoreError> {
        let source = self.save_path();
        let backup = self.backup_dir().join(format!(
            "{SLOT_FILE_PREFIX}{}_{}.{SAVE_EXTENSION}",
            self.slot, now_ms
        ));
        fs::copy(&source, &backup).map_err(|error| io_error(&backup, error))?;
        Ok(())
    }

    fn prune_backups(&self) -> Result<(), StoreError> {
        let backups = self.backups_newest_first()?;
        for path in backups.into_iter().skip(self.keep_backups) {
            let _ = fs::remove_file(&path);
        }
        Ok(())
    }

    /// 删除存档与全部备份（设置页的"清除存档"用）。
    pub fn delete_all(&self) -> Result<(), StoreError> {
        let target = self.save_path();
        if target.is_file() {
            fs::remove_file(&target).map_err(|error| io_error(&target, error))?;
        }
        let temp = self.temp_path();
        if temp.is_file() {
            let _ = fs::remove_file(&temp);
        }
        for backup in self.backups_newest_first()? {
            let _ = fs::remove_file(backup);
        }
        Ok(())
    }
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, StoreError> {
    let mut file = File::open(path).map_err(|error| io_error(path, error))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| io_error(path, error))?;
    Ok(bytes)
}

/// 从备份文件名（`slot1_1700000000000.ifsave`）里取出毫秒时间戳。
fn backup_timestamp(path: &Path) -> u64 {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(|stem| stem.rsplit('_').next())
        .and_then(|stamp| stamp.parse::<u64>().ok())
        .unwrap_or(0)
}

fn write_and_sync(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = File::create(path).map_err(|error| io_error(path, error))?;
    file.write_all(bytes).map_err(|error| io_error(path, error))?;
    // 不 fsync 的话，"rename 成功但数据还在页缓存"时断电会得到空文件。
    file.sync_all().map_err(|error| io_error(path, error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_paths_are_stable() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/if-store-unit-tests/slot-paths");
        let _ = fs::remove_dir_all(&root);
        let store = FileStore::open(&root, 2, 1).expect("open");
        assert!(store.save_path().ends_with("slot2.ifsave"));
        assert!(store.backup_dir().ends_with("backups"));
        let _ = fs::remove_dir_all(&root);
    }
}
