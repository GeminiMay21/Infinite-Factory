//! 引擎线程：固定节拍推进游戏时间，按拍发布不可变快照。
//!
//! 线程模型（任务书 §2.2）：
//! - 引擎线程独占 `GameState`，热路径无锁、无 IO、无 await。
//! - UI 通过 `EngineHandle` 读快照（`RwLock<Arc<_>>`，读侧只取一次引用）或投递命令。
//! - 关了窗口、最小化、托盘，引擎照常跑；退出必须显式 `Quit`。

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender};

use crate::{
    command::{Ack, EngineCommand},
    snapshot::Snapshot,
    state::GameState,
};

/// 单拍允许推进的最大现实秒数。休眠唤醒后不会一次跳几十小时；
/// 长离线由 `OfflineSimulator`（P2）按事件边界补算。
pub const MAX_DT_SECONDS: f64 = 5.0;

/// 时间倍率（P0 固定 1×，P5 起可切换 2/5/10）。
pub const SPEED: f64 = 1.0;

/// 引擎运行参数。
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// 前台节拍间隔。
    pub tick_foreground: Duration,
    /// 后台（窗口隐藏/最小化/失焦）节拍间隔。
    pub tick_background: Duration,
    /// 命令队列容量。
    pub channel_capacity: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            tick_foreground: Duration::from_millis(250),
            tick_background: Duration::from_millis(1000),
            channel_capacity: 64,
        }
    }
}

impl EngineConfig {
    /// 测试用快节拍。
    pub fn fast() -> Self {
        Self {
            tick_foreground: Duration::from_millis(40),
            tick_background: Duration::from_millis(200),
            channel_capacity: 16,
        }
    }
}

enum ControlFlow {
    Continue,
    Break,
}

/// 引擎句柄：可跨线程共享，内部持有快照与命令通道。
#[derive(Debug)]
pub struct EngineHandle {
    shared: Arc<RwLock<Arc<Snapshot>>>,
    tx: Sender<EngineCommand>,
    shutdown: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl EngineHandle {
    /// 读取最新快照（只读一次锁，不阻塞引擎的写入）。
    pub fn snapshot(&self) -> Arc<Snapshot> {
        match self.shared.read() {
            Ok(guard) => Arc::clone(&guard),
            // 写锁中毒不应让 UI 崩溃：取回内部值继续用。
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub fn is_background(&self) -> bool {
        self.background.load(Ordering::Relaxed)
    }

    /// 切换前台/后台节拍。UI 失焦、最小化、隐藏时调用。
    pub fn set_background(&self, background: bool) {
        self.background.store(background, Ordering::Relaxed);
    }

    /// 暂停 / 恢复。同步等待引擎回执（最多 800ms）。
    ///
    /// 注意：调用方不要在 Tauri 主线程同步调用，应用 async command。
    pub fn set_paused(&self, paused: bool) -> Ack {
        let (reply_tx, reply_rx) = crossbeam_channel::bounded(1);
        if self
            .tx
            .send(EngineCommand::SetPaused {
                paused,
                reply: Some(reply_tx),
            })
            .is_err()
        {
            return Ack::rejected(self.snapshot().rev);
        }
        match reply_rx.recv_timeout(Duration::from_millis(800)) {
            Ok(ack) => ack,
            Err(_) => Ack::rejected(self.snapshot().rev),
        }
    }

    /// 通知引擎退出并等待线程结束。可重复调用。
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let _ = self.tx.send(EngineCommand::Quit);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let _ = self.tx.send(EngineCommand::Quit);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }
}

/// 引擎主体。只存在于引擎线程内部，不跨线程共享。
#[derive(Debug)]
pub struct Engine {
    state: GameState,
    shared: Arc<RwLock<Arc<Snapshot>>>,
    rx: Receiver<EngineCommand>,
    background: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    config: EngineConfig,
    rev: u64,
    started: Instant,
    tick_interval: Duration,
    engine_thread: String,
}

impl Engine {
    /// 以默认线程名启动引擎。
    pub fn start(config: EngineConfig) -> EngineHandle {
        Self::start_named(config, "if-engine")
    }

    /// 指定线程名的启动入口（测试里用不同名字便于区分）。
    pub fn start_named(config: EngineConfig, thread_name: &str) -> EngineHandle {
        let (tx, rx) = bounded(config.channel_capacity);
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot::initial())));
        let shutdown = Arc::new(AtomicBool::new(false));
        let background = Arc::new(AtomicBool::new(false));

        let engine = Engine {
            state: GameState::default(),
            shared: Arc::clone(&shared),
            rx,
            background: Arc::clone(&background),
            shutdown: Arc::clone(&shutdown),
            tick_interval: config.tick_foreground,
            config,
            rev: 0,
            started: Instant::now(),
            engine_thread: thread_name.to_string(),
        };

        let join = thread::Builder::new()
            .name(thread_name.to_string())
            .spawn(move || engine.run())
            .expect("无法创建引擎线程");

        eprintln!("[if-core] 引擎线程已启动：{thread_name}");

        EngineHandle {
            shared,
            tx,
            shutdown,
            background,
            join: Mutex::new(Some(join)),
        }
    }

    fn run(mut self) {
        self.publish();
        let mut last = Instant::now();

        loop {
            if self.shutdown.load(Ordering::Relaxed) {
                break;
            }

            // 等待命令或节拍超时。用 recv_timeout 而非 sleep：命令到达即刻唤醒，
            // 空闲时线程完全休眠，满足「后台 CPU < 1%」。
            let interval = if self.background.load(Ordering::Relaxed) {
                self.config.tick_background
            } else {
                self.config.tick_foreground
            };
            self.tick_interval = interval;

            match self.rx.recv_timeout(interval) {
                Ok(cmd) => {
                    if matches!(self.handle(cmd), ControlFlow::Break) {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }

            // 命令批处理：本拍内到达的命令一次性消费，避免每条命令各推进一拍。
            loop {
                match self.rx.try_recv() {
                    Ok(cmd) => {
                        if matches!(self.handle(cmd), ControlFlow::Break) {
                            return;
                        }
                    }
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(crossbeam_channel::TryRecvError::Disconnected) => return,
                }
            }

            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64().min(MAX_DT_SECONDS);
            last = now;

            if !self.state.paused {
                self.state.advance(dt, SPEED);
            }
            self.state.tick = self.state.tick.saturating_add(1);
            self.publish();
        }

        eprintln!("[if-core] 引擎线程已退出，最终快照 #{}", self.rev);
    }

    fn handle(&mut self, cmd: EngineCommand) -> ControlFlow {
        match cmd {
            EngineCommand::SetPaused { paused, reply } => {
                self.state.paused = paused;
                // 先发布再回执：回执到达即代表「新状态已对 UI 可见」。
                self.publish();
                if let Some(reply) = reply {
                    let _ = reply.send(Ack::ok(self.rev));
                }
                ControlFlow::Continue
            }
            EngineCommand::Quit => ControlFlow::Break,
        }
    }

    fn publish(&mut self) {
        self.rev = self.rev.saturating_add(1);
        let snapshot = Snapshot::build(
            self.rev,
            &self.state,
            self.started.elapsed().as_secs_f64(),
            self.tick_interval.as_millis() as u64,
            real_time_ms(),
            &self.engine_thread,
        );
        let next = Arc::new(snapshot);
        match self.shared.write() {
            Ok(mut guard) => *guard = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }
}

fn real_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
