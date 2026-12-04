//! 文件日志：滚动切分、保留最近 5 份、同时输出到 stderr。
//!
//! 为什么不用 `tracing`：当前构建环境完全离线，本地 crate 缓存里没有
//! `tracing-subscriber`；P1 先用手写的极简实现（同步写、按大小切分），
//! 接口保持 `log(...)` 不变，P8 换 tracing 时调用方无需改动。
//!
//! 日志位置：`<数据目录>/logs/app.log`（数据目录见 `lib.rs::resolve_data_dir`）。

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

/// 单个日志文件上限：4 MB。
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// 保留的归档份数（app.1.log … app.5.log）。
const KEEP: u32 = 5;

#[derive(Debug)]
struct Sink {
    dir: PathBuf,
    file: File,
    bytes: u64,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// 初始化日志。失败不致命：调用方继续用 stderr 输出。
pub fn init(data_dir: &Path) -> io::Result<()> {
    let dir = data_dir.join("logs");
    fs::create_dir_all(&dir)?;
    let path = dir.join("app.log");
    rotate_if_needed(&dir, &path)?;

    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    let bytes = file.metadata().map(|meta| meta.len()).unwrap_or(0);

    let _ = LOG_PATH.set(path);
    let _ = SINK.set(Mutex::new(Sink { dir, file, bytes }));
    Ok(())
}

/// 当前日志文件路径（诊断面板展示用）。
pub fn log_file() -> Option<&'static Path> {
    LOG_PATH.get().map(|path| path.as_path())
}

/// 写一行日志：stderr 永远有，文件在初始化之后才有。
pub fn log(message: impl std::fmt::Display) {
    let line = format!("[{}] {message}", timestamp());
    eprintln!("[infinite-factory] {line}");

    let Some(sink) = SINK.get() else {
        return;
    };
    let Ok(mut sink) = sink.lock() else {
        return;
    };

    if writeln!(sink.file, "{line}").is_err() {
        return;
    }
    sink.bytes = sink.bytes.saturating_add(line.len() as u64 + 2);

    if sink.bytes > MAX_BYTES {
        let _ = sink.file.flush();
        if let Some(path) = LOG_PATH.get() {
            if rotate(&sink.dir, path).is_ok() {
                if let Ok(file) = OpenOptions::new().create(true).append(true).open(path) {
                    sink.file = file;
                    sink.bytes = 0;
                }
            }
        }
    }
}

/// 当前文件超限时先切分，保证本次会话从空文件开始写。
fn rotate_if_needed(dir: &Path, path: &Path) -> io::Result<()> {
    let size = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    if size > MAX_BYTES {
        rotate(dir, path)?;
    }
    Ok(())
}

/// `app.log` → `app.1.log`，旧的依次后移，超出 `KEEP` 的删除。
fn rotate(dir: &Path, path: &Path) -> io::Result<()> {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("app")
        .to_string();
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("log")
        .to_string();

    let numbered = |index: u32| dir.join(format!("{stem}.{index}.{extension}"));

    // 最老的一份直接删掉。
    let oldest = numbered(KEEP);
    if oldest.is_file() {
        fs::remove_file(&oldest)?;
    }
    // 其余依次后移。
    for index in (1..KEEP).rev() {
        let from = numbered(index);
        if from.is_file() {
            fs::rename(&from, numbered(index + 1))?;
        }
    }
    // 当前文件变成 1 号归档。
    fs::rename(path, numbered(1))
}

/// UTC 时间戳（`HH:MM:SS.mmm UTC`）。P1 不引入时区库，日志统一 UTC。
fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs();
    let millis = now.subsec_millis();
    let hours = (seconds / 3600) % 24;
    let minutes = (seconds / 60) % 60;
    let secs = seconds % 60;
    format!("{hours:02}:{minutes:02}:{secs:02}.{millis:03} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_is_well_formed() {
        let text = timestamp();
        assert!(text.ends_with(" UTC"), "{text}");
        assert_eq!(text.len(), "12:34:56.789 UTC".len());
    }
}
