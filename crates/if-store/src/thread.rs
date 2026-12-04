//! 存储线程：独占 `FileStore`，串行处理写档请求，并把状态投影给引擎快照。
//!
//! 为什么单独开线程：`sync_all` 在机械盘/杀毒软件环境下可能几十毫秒，
//! 引擎线程每一毫秒都用来推进模拟，绝不能被磁盘卡住（开发计划 §3.2）。

use std::{
    fmt,
    sync::{Arc, Mutex, RwLock},
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crossbeam_channel::{bounded, Receiver, Sender};
use if_core::{
    save::{SaveOutcome, SaveReason, SaveSink, SaveStatus},
    GameState,
};

use crate::file_store::{FileStore, StoreError};

/// 同步等待落盘的上限。超过就返回失败，让退出流程继续走，不能把进程卡死。
const WAIT_TIMEOUT: Duration = Duration::from_secs(5);

/// 异步投递的排队上限。队列满说明磁盘明显跟不上，丢弃一次自动存档比阻塞引擎好。
const QUEUE_TIMEOUT: Duration = Duration::from_millis(200);

#[allow(clippy::large_enum_variant)] // 自动存档需要整局状态；Box 会为每次存档增加一次堆分配。
enum StoreRequest {
    Save {
        state: GameState,
        reason: SaveReason,
        reply: Option<Sender<SaveOutcome>>,
    },
    Stop,
}

/// 存储线程句柄。可克隆进 `Arc` 后当作 `SaveSink` 交给引擎。
pub struct StoreHandle {
    tx: Sender<StoreRequest>,
    status: Arc<RwLock<SaveStatus>>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for StoreHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreHandle")
            .field("status", &self.status())
            .field("running", &self.is_running())
            .finish()
    }
}

impl StoreHandle {
    /// 启动存储线程。调用方负责在此之前打开 [`FileStore`]（并完成加载）。
    pub fn spawn(store: FileStore) -> Self {
        let (tx, rx) = bounded(8);
        let status = Arc::new(RwLock::new(SaveStatus {
            enabled: true,
            ..SaveStatus::default()
        }));
        let thread_status = Arc::clone(&status);

        let join = thread::Builder::new()
            .name("if-store".to_string())
            .spawn(move || run(store, rx, thread_status))
            .expect("无法创建存储线程");

        eprintln!("[if-store] 存储线程已启动");

        Self {
            tx,
            status,
            join: Mutex::new(Some(join)),
        }
    }

    pub fn is_running(&self) -> bool {
        match self.join.lock() {
            Ok(guard) => guard.is_some(),
            Err(_) => false,
        }
    }

    /// 停止存储线程：已排队的写档会先完成，然后退出。可重复调用。
    pub fn shutdown(&self) {
        let _ = self.tx.send(StoreRequest::Stop);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for StoreHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl SaveSink for StoreHandle {
    fn enqueue(&self, state: GameState, reason: SaveReason, wait: bool) -> SaveOutcome {
        if wait {
            let (reply_tx, reply_rx) = bounded(1);
            if self
                .tx
                .send(StoreRequest::Save {
                    state,
                    reason,
                    reply: Some(reply_tx),
                })
                .is_err()
            {
                return failed(reason, "存储线程已停止");
            }
            return match reply_rx.recv_timeout(WAIT_TIMEOUT) {
                Ok(outcome) => outcome,
                Err(_) => failed(reason, "等待落盘超时"),
            };
        }

        // 异步：只保证"请求已投递"，真实结果通过 `status()` 反映。
        match self.tx.send_timeout(
            StoreRequest::Save {
                state,
                reason,
                reply: None,
            },
            QUEUE_TIMEOUT,
        ) {
            Ok(()) => SaveOutcome {
                ok: true,
                reason,
                saved_at_ms: 0,
                bytes: 0,
                duration_ms: 0,
                error: None,
            },
            Err(crossbeam_channel::SendTimeoutError::Timeout(_)) => failed(reason, "存储队列已满"),
            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                failed(reason, "存储线程已停止")
            }
        }
    }

    fn status(&self) -> SaveStatus {
        match self.status.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }
}

fn failed(reason: SaveReason, message: impl Into<String>) -> SaveOutcome {
    SaveOutcome {
        ok: false,
        reason,
        saved_at_ms: 0,
        bytes: 0,
        duration_ms: 0,
        error: Some(message.into()),
    }
}

fn run(store: FileStore, rx: Receiver<StoreRequest>, status: Arc<RwLock<SaveStatus>>) {
    while let Ok(request) = rx.recv() {
        match request {
            StoreRequest::Stop => break,
            StoreRequest::Save {
                state,
                reason,
                reply,
            } => {
                set_saving(&status, true);
                let now = now_ms();
                let outcome = match store.save(&state, now) {
                    Ok(info) => {
                        set_success(&status, &info);
                        eprintln!(
                            "[if-store] 已存档（{}）：{} 字节 / {} ms",
                            reason, info.bytes, info.duration_ms
                        );
                        SaveOutcome {
                            ok: true,
                            reason,
                            saved_at_ms: info.saved_at_ms,
                            bytes: info.bytes,
                            duration_ms: info.duration_ms,
                            error: None,
                        }
                    }
                    Err(error) => {
                        set_failure(&status, &error);
                        eprintln!("[if-store] 存档失败（{}）：{error}", reason);
                        failed(reason, error.to_string())
                    }
                };
                set_saving(&status, false);
                if let Some(reply) = reply {
                    let _ = reply.send(outcome);
                }
            }
        }
    }
    eprintln!("[if-store] 存储线程已退出");
}

fn set_saving(status: &Arc<RwLock<SaveStatus>>, saving: bool) {
    match status.write() {
        Ok(mut guard) => guard.saving = saving,
        Err(poisoned) => poisoned.into_inner().saving = saving,
    }
}

fn set_success(status: &Arc<RwLock<SaveStatus>>, info: &crate::file_store::SavedInfo) {
    match status.write() {
        Ok(mut guard) => {
            guard.writes = guard.writes.saturating_add(1);
            guard.last_ok_ms = info.saved_at_ms;
            guard.last_duration_ms = info.duration_ms;
            guard.last_bytes = info.bytes;
            guard.last_error = None;
        }
        Err(poisoned) => {
            let guard = &mut *poisoned.into_inner();
            guard.writes = guard.writes.saturating_add(1);
            guard.last_ok_ms = info.saved_at_ms;
            guard.last_duration_ms = info.duration_ms;
            guard.last_bytes = info.bytes;
            guard.last_error = None;
        }
    }
}

fn set_failure(status: &Arc<RwLock<SaveStatus>>, error: &StoreError) {
    match status.write() {
        Ok(mut guard) => guard.last_error = Some(error.to_string()),
        Err(poisoned) => poisoned.into_inner().last_error = Some(error.to_string()),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(1)
        .max(1)
}
