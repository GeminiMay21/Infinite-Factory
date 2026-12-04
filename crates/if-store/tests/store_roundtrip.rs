//! 文件存储的集成测试：往返、原子性、备份轮转、损坏回退、存储线程。
//!
//! 每个用例使用独立临时目录，跑完清理；不依赖系统时间，时间戳由用例给定。

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use if_core::{
    num::Dec,
    save::{SaveReason, SaveSink},
    GameState,
};
use if_store::{FileStore, StoreError};

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// 每个用例一个干净目录。
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        // 注意：不使用 `std::env::temp_dir()`。本仓库的测试可能跑在文件沙箱里，
        // 子进程只有工作区可写；`target/` 已进 .gitignore，是安全的测试根目录。
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/if-store-tests")
            .join(format!("{label}-{}-{unique}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sample_state(seconds: f64) -> GameState {
    let mut state = GameState::new(1_700_000_000_000, 99);
    state.game_seconds = seconds;
    state.play_seconds = seconds * 0.5;
    state.set_speed(5.0);
    state.tick = 12;
    state.last_seen_wall_ms = 1_700_000_000_000;
    // v2 字段也要参与往返：库存、建筑、资金。
    state.set_amount("iron_ore", Dec::from_u64(42));
    state.add_building("iron_mine", 2);
    state
}

#[test]
fn save_then_load_roundtrip() {
    let temp = TempDir::new("roundtrip");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");

    assert!(!store.exists());
    assert!(store.load().expect("load empty").is_none());

    let state = sample_state(3600.0);
    let info = store.save(&state, 1_700_000_123_456).expect("save");
    assert!(info.bytes > 40);
    assert_eq!(info.saved_at_ms, 1_700_000_123_456);
    assert!(!info.backed_up, "首次写入没有旧存档可备份");

    let loaded = store.load().expect("load").expect("some");
    assert_eq!(loaded.state, state);
    assert_eq!(loaded.header.saved_at_ms, 1_700_000_123_456);
}

#[test]
fn save_leaves_no_temp_file_and_creates_backup() {
    let temp = TempDir::new("atomic");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");

    store.save(&sample_state(10.0), 1_000).expect("save 1");
    let info = store.save(&sample_state(20.0), 2_000).expect("save 2");
    assert!(info.backed_up, "第二次写入应备份旧存档");

    let names: Vec<String> = fs::read_dir(temp.path())
        .expect("read_dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().any(|name| name == "slot1.ifsave"));
    assert!(
        !names.iter().any(|name| name.ends_with(".tmp")),
        "不应残留临时文件：{names:?}"
    );

    let backups = store.backups_newest_first().expect("backups");
    assert_eq!(backups.len(), 1);
    let loaded = store.load().expect("load").expect("some");
    assert!((loaded.state.game_seconds - 20.0).abs() < 1e-9);
}

#[test]
fn backup_rotation_keeps_newest() {
    let temp = TempDir::new("rotation");
    let store = FileStore::open(temp.path(), 1, 1)
        .expect("open")
        .with_keep_backups(3);

    for index in 0..10 {
        store
            .save(&sample_state(index as f64), 1_000 + index)
            .expect("save");
    }

    let backups = store.backups_newest_first().expect("backups");
    assert_eq!(backups.len(), 3, "应只保留最新 3 份备份");
    assert!(
        backups[0]
            .file_name()
            .map(|name| name.to_string_lossy().contains("1009"))
            .unwrap_or(false),
        "最新备份应是最后一次之前的版本：{backups:?}"
    );
}

#[test]
fn corrupt_main_falls_back_to_backup() {
    let temp = TempDir::new("recovery");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");

    store.save(&sample_state(100.0), 1_000).expect("save 1");
    store.save(&sample_state(200.0), 2_000).expect("save 2");

    // 主存档被截断（模拟断电/磁盘满）。
    let path = store.save_path();
    let bytes = fs::read(&path).expect("read");
    fs::write(&path, &bytes[..bytes.len() / 2]).expect("truncate");

    assert!(
        store.load().is_err(),
        "损坏的主存档必须报错，不能静默返回空状态"
    );

    let outcome = store.load_with_recovery().expect("recovery");
    let save = outcome.save.expect("backup loaded");
    assert!((save.state.game_seconds - 100.0).abs() < 1e-9);
    let recovery = outcome.recovery.expect("recovery info");
    assert!(recovery.tried >= 1);
    assert!(recovery.backup.exists());
}

#[test]
fn missing_file_is_not_an_error() {
    let temp = TempDir::new("missing");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");
    let outcome = store.load_with_recovery().expect("no save is fine");
    assert!(outcome.save.is_none());
    assert!(outcome.recovery.is_none());
}

#[test]
fn delete_all_removes_save_and_backups() {
    let temp = TempDir::new("delete");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");
    store.save(&sample_state(1.0), 1_000).expect("save 1");
    store.save(&sample_state(2.0), 2_000).expect("save 2");
    assert!(!store.backups_newest_first().expect("backups").is_empty());

    store.delete_all().expect("delete");
    assert!(!store.exists());
    assert!(store.backups_newest_first().expect("backups").is_empty());
}

#[test]
fn restart_continuity_with_offline_catch_up() {
    // 端到端模拟「关掉游戏 → 两小时后重开」：
    // 存档 → 读档 → 离线补算 → 再存档 → 再读档，游戏时间必须连续。
    let temp = TempDir::new("restart");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");

    let start_wall = 1_700_000_000_000u64;
    let mut state = GameState::new(start_wall, 123);
    state.game_seconds = 600.0; // 第 2 年
    state.last_seen_wall_ms = start_wall;
    store.save(&state, start_wall).expect("save on exit");

    // 重新打开：读档 + 补算 2 小时。
    let mut loaded = store
        .load_with_recovery()
        .expect("load")
        .save
        .expect("save exists")
        .state;
    let away = 2 * 3_600_000u64;
    let report = if_core::catch_up(
        &mut loaded,
        start_wall + away,
        if_core::DEFAULT_OFFLINE_CAP_SECONDS,
    );
    assert!((report.away_seconds - 7200.0).abs() < 1e-6);
    assert!((loaded.game_seconds - (600.0 + 7200.0)).abs() < 1e-6);

    // 再退出、再启动：时间不回退、不重复补算。
    let second_exit = start_wall + away;
    store.save(&loaded, second_exit).expect("save again");
    let reloaded = store
        .load_with_recovery()
        .expect("reload")
        .save
        .expect("save exists")
        .state;
    assert!((reloaded.game_seconds - loaded.game_seconds).abs() < 1e-9);
    assert_eq!(reloaded.last_seen_wall_ms, second_exit);

    // 立刻重开（无离线间隔）不应增加时间。
    let baseline = reloaded.game_seconds;
    let mut immediate = reloaded;
    let no_gap = if_core::catch_up(
        &mut immediate,
        second_exit,
        if_core::DEFAULT_OFFLINE_CAP_SECONDS,
    );
    assert!(no_gap.is_empty());
    assert!((immediate.game_seconds - baseline).abs() < 1e-9);
}

#[test]
fn error_display_includes_path_and_reason() {
    let error = StoreError::Io {
        path: "X:\\saves\\slot1.ifsave".to_string(),
        message: "拒绝访问".to_string(),
    };
    let text = error.to_string();
    assert!(text.contains("slot1.ifsave"), "{text}");
    assert!(text.contains("拒绝访问"), "{text}");
}

#[test]
fn store_thread_writes_synchronously_when_waiting() {
    let temp = TempDir::new("thread");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");
    let handle = if_store::StoreHandle::spawn(store);

    let outcome = handle.enqueue(sample_state(42.0), SaveReason::Manual, true);
    assert!(outcome.ok, "{outcome:?}");
    assert!(outcome.bytes > 0);
    assert!(outcome.duration_ms <= 5_000);

    let status = handle.status();
    assert!(status.enabled);
    assert!(!status.saving);
    assert_eq!(status.writes, 1);
    assert!(status.last_error.is_none());
    assert!(status.last_bytes > 0);

    handle.shutdown();
    assert!(!handle.is_running());
}

#[test]
fn store_thread_processes_async_saves_before_shutdown() {
    let temp = TempDir::new("async");
    let store = FileStore::open(temp.path(), 1, 1).expect("open");
    let handle = if_store::StoreHandle::spawn(store);

    for index in 0..5 {
        let outcome = handle.enqueue(
            sample_state(index as f64),
            SaveReason::Auto,
            false,
        );
        assert!(outcome.ok, "异步投递应成功：{outcome:?}");
    }

    // 等异步写完成（轮询状态，最多 2 秒）。
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while handle.status().writes < 5 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(handle.status().writes, 5);

    // 最后一次是同步的，确保退出前一定落盘。
    let outcome = handle.enqueue(sample_state(99.0), SaveReason::Shutdown, true);
    assert!(outcome.ok);
    handle.shutdown();

    let store = FileStore::open(temp.path(), 1, 1).expect("reopen");
    let loaded = store.load().expect("load").expect("some");
    assert!((loaded.state.game_seconds - 99.0).abs() < 1e-9);
}
