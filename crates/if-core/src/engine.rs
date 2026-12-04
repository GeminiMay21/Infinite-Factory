//! 引擎线程：固定节拍推进游戏时间，按拍发布不可变快照，按拍处理命令。
//!
//! 线程模型（任务书 §2.2）：
//! - 引擎线程**独占** `GameState`，热路径无锁、无 IO、无 await；
//! - UI/托盘通过 `EngineHandle` 读快照或投递命令，命令在 tick 边界按序执行；
//! - 关窗口、最小化、进托盘，引擎照常跑；退出必须显式 `Quit`，退出前一定落盘；
//! - 写档不在引擎线程做：通过 `SaveSink` 投递给存储线程，引擎只等"是否完成"的回执。

use std::{
    fmt,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, RwLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender, TryRecvError};

use crate::{
    ai, archive, automation,
    calendar::Calendar,
    civilization,
    command::{Ack, EngineCommand},
    config::Config,
    market,
    offline::OfflineReport,
    production, region,
    save::{SaveOutcome, SaveReason, SaveSink, SaveStatus},
    snapshot::{Snapshot, SnapshotMeta},
    state::GameState,
    technology,
};

/// 单拍允许推进的最大现实秒数。
///
/// 休眠唤醒后不会一次跳几十小时；长离线由 `offline::catch_up` 在启动时补算。
/// P3 起会引入"单调时钟 + 墙钟"双校验来处理运行中的休眠。
pub const MAX_DT_SECONDS: f64 = 5.0;

/// 引擎运行参数。
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// 前台节拍间隔。
    pub tick_foreground: Duration,
    /// 后台（窗口隐藏/最小化/失焦）节拍间隔。
    pub tick_background: Duration,
    /// 前台自动存档间隔。
    pub autosave_foreground: Duration,
    /// 后台自动存档间隔。
    pub autosave_background: Duration,
    /// 命令队列容量。
    pub channel_capacity: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            tick_foreground: Duration::from_millis(250),
            tick_background: Duration::from_millis(1000),
            autosave_foreground: Duration::from_secs(60),
            autosave_background: Duration::from_secs(300),
            channel_capacity: 64,
        }
    }
}

impl EngineConfig {
    /// 测试用快节拍：40ms / 200ms，自动存档 50ms。
    pub fn fast() -> Self {
        Self {
            tick_foreground: Duration::from_millis(40),
            tick_background: Duration::from_millis(200),
            autosave_foreground: Duration::from_millis(50),
            autosave_background: Duration::from_millis(200),
            channel_capacity: 16,
        }
    }

    fn autosave_interval(&self, background: bool) -> Duration {
        if background {
            self.autosave_background
        } else {
            self.autosave_foreground
        }
    }
}

/// 启动参数：状态从哪来、配置是什么、有没有存档后端、离线补算结果。
///
/// 用「会话」而不是让引擎自己读盘，是为了让引擎保持纯逻辑：
/// 加载、补算、崩溃恢复全部由外壳在启动前完成，引擎只接收最终状态。
pub struct EngineSession {
    pub state: GameState,
    pub config: Arc<Config>,
    pub offline: Option<OfflineReport>,
    pub save: Option<Arc<dyn SaveSink>>,
}

impl fmt::Debug for EngineSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EngineSession")
            .field("game_seconds", &self.state.game_seconds)
            .field("offline", &self.offline.is_some())
            .field("save", &self.save.is_some())
            .finish_non_exhaustive()
    }
}

impl EngineSession {
    pub fn new(config: Arc<Config>, state: GameState) -> Self {
        Self {
            state,
            config,
            offline: None,
            save: None,
        }
    }

    pub fn with_offline(mut self, report: OfflineReport) -> Self {
        self.offline = Some(report);
        self
    }

    pub fn with_save(mut self, sink: Arc<dyn SaveSink>) -> Self {
        self.save = Some(sink);
        self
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

    /// 暂停 / 恢复。
    pub fn set_paused(&self, paused: bool) -> Ack {
        self.request(|reply| EngineCommand::SetPaused { paused, reply })
    }

    /// 切换倍率。
    pub fn set_speed(&self, speed: f64) -> Ack {
        self.request(|reply| EngineCommand::SetSpeed { speed, reply })
    }

    /// 请求立即存档。`wait` 为 true 时等落盘完成（退出流程用）。
    pub fn save_now(&self, reason: SaveReason, wait: bool) -> Ack {
        self.request(|reply| EngineCommand::SaveNow {
            reason,
            wait,
            reply,
        })
    }

    /// 建造建筑（默认区域）。
    pub fn build_building(&self, def_id: &str, count: u32) -> Ack {
        self.build_building_in(def_id, count, None)
    }

    /// 在指定区域建造建筑（`region_id = None` 表示默认区域）。
    pub fn build_building_in(&self, def_id: &str, count: u32, region_id: Option<&str>) -> Ack {
        self.request(|reply| EngineCommand::BuildBuilding {
            def_id: def_id.to_string(),
            count,
            region_id: region_id.map(|region| region.to_string()),
            reply,
        })
    }

    /// 升级建筑。
    pub fn upgrade_building(&self, def_id: &str) -> Ack {
        self.request(|reply| EngineCommand::UpgradeBuilding {
            def_id: def_id.to_string(),
            reply,
        })
    }

    /// 启用 / 停用建筑。
    pub fn set_building_enabled(&self, def_id: &str, enabled: bool) -> Ack {
        self.request(|reply| EngineCommand::SetBuildingEnabled {
            def_id: def_id.to_string(),
            enabled,
            reply,
        })
    }

    /// 卖出资源（`amount = None` 表示全部库存）。
    pub fn sell_resource(&self, res: &str, amount: Option<crate::num::Dec>) -> Ack {
        self.request(|reply| EngineCommand::SellResource {
            res: res.to_string(),
            amount,
            reply,
        })
    }

    /// 接受市场订单。
    pub fn accept_market_order(&self, order_id: u64) -> Ack {
        self.request(|reply| EngineCommand::MarketOrderAccept { order_id, reply })
    }

    /// 研究入队。
    pub fn research_enqueue(&self, tech_id: &str) -> Ack {
        self.request(|reply| EngineCommand::ResearchEnqueue {
            tech_id: tech_id.to_string(),
            reply,
        })
    }

    /// 取消研究。
    pub fn research_cancel(&self, tech_id: &str) -> Ack {
        self.request(|reply| EngineCommand::ResearchCancel {
            tech_id: tech_id.to_string(),
            reply,
        })
    }

    /// 新增/更新自动化规则。
    pub fn upsert_automation(&self, rule: crate::state::AutomationRule) -> Ack {
        self.request(|reply| EngineCommand::AutomationUpsert { rule, reply })
    }

    /// 删除自动化规则。
    pub fn delete_automation(&self, rule_id: &str) -> Ack {
        self.request(|reply| EngineCommand::AutomationDelete {
            rule_id: rule_id.to_string(),
            reply,
        })
    }

    /// 自动化总开关。
    pub fn set_automation_enabled(&self, enabled: bool) -> Ack {
        self.request(|reply| EngineCommand::AutomationToggle { enabled, reply })
    }

    /// 转生预览。
    pub fn prestige_preview(&self, layer: &str) -> Result<civilization::PrestigePreview, String> {
        let (reply_tx, reply_rx) = bounded(1);
        if self
            .tx
            .send_timeout(
                EngineCommand::PrestigePreview {
                    layer: layer.to_string(),
                    reply: reply_tx,
                },
                Duration::from_millis(500),
            )
            .is_err()
        {
            return Err("引擎命令队列不可用".to_string());
        }
        reply_rx
            .recv_timeout(Duration::from_millis(800))
            .unwrap_or_else(|_| Err("引擎未响应".to_string()))
    }

    /// 执行转生。
    pub fn prestige_execute(&self, layer: &str, heritage: Vec<String>) -> Ack {
        self.request(|reply| EngineCommand::PrestigeExecute {
            layer: layer.to_string(),
            heritage,
            reply,
        })
    }

    /// 购买一级永久科技。
    pub fn buy_permanent(&self, id: &str) -> Ack {
        self.request(|reply| EngineCommand::PermanentBuy {
            id: id.to_string(),
            reply,
        })
    }

    /// AI 开关。
    pub fn set_ai_enabled(&self, enabled: bool) -> Ack {
        self.request(|reply| EngineCommand::AiToggle { enabled, reply })
    }

    /// AI 目标。
    pub fn set_ai_objective(&self, objective: crate::state::Objective) -> Ack {
        self.request(|reply| EngineCommand::AiObjective { objective, reply })
    }

    /// 解锁区域。
    pub fn unlock_region(&self, id: &str) -> Ack {
        self.request(|reply| EngineCommand::RegionUnlock {
            id: id.to_string(),
            reply,
        })
    }

    /// 分页读取年度报告。
    pub fn archive_page(&self, offset: usize, limit: usize) -> Vec<crate::state::AnnualReport> {
        let (reply_tx, reply_rx) = bounded(1);
        if self
            .tx
            .send_timeout(
                EngineCommand::ArchivePage {
                    offset,
                    limit,
                    reply: reply_tx,
                },
                Duration::from_millis(500),
            )
            .is_err()
        {
            return Vec::new();
        }
        reply_rx
            .recv_timeout(Duration::from_millis(800))
            .unwrap_or_default()
    }

    /// 导出存档为十六进制文本。
    pub fn export_save(&self) -> Result<String, String> {
        let (reply_tx, reply_rx) = bounded(1);
        if self
            .tx
            .send_timeout(
                EngineCommand::ExportSave { reply: reply_tx },
                Duration::from_millis(500),
            )
            .is_err()
        {
            return Err("引擎命令队列不可用".to_string());
        }
        reply_rx
            .recv_timeout(Duration::from_millis(1_500))
            .unwrap_or_else(|_| Err("引擎未响应".to_string()))
    }

    /// 导入存档（覆盖当前局）。
    pub fn import_save(&self, hex: &str) -> Ack {
        self.request(|reply| EngineCommand::ImportSave {
            hex: hex.to_string(),
            reply,
        })
    }

    /// 投递命令并等待回执。超时/通道关闭都返回拒绝，绝不 panic。
    fn request<F>(&self, build: F) -> Ack
    where
        F: FnOnce(Option<Sender<Ack>>) -> EngineCommand,
    {
        let (reply_tx, reply_rx) = bounded(1);
        // 引擎每拍最多等一个 tick；500ms 足够，且不会让 UI 卡死。
        if self
            .tx
            .send_timeout(build(Some(reply_tx)), Duration::from_millis(500))
            .is_err()
        {
            return Ack::rejected(self.snapshot().rev);
        }
        match reply_rx.recv_timeout(Duration::from_millis(800)) {
            Ok(ack) => ack,
            Err(_) => Ack::rejected(self.snapshot().rev),
        }
    }

    /// 通知引擎退出并等待线程结束（退出前引擎会做最终存档）。可重复调用。
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let _ = self.tx.send(EngineCommand::Quit);
        if let Ok(mut guard) = self.join.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }

    /// 引擎线程是否还在跑。
    pub fn is_running(&self) -> bool {
        match self.join.lock() {
            Ok(guard) => guard.is_some(),
            Err(_) => false,
        }
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 引擎主体。只存在于引擎线程内部，不跨线程共享。
pub struct Engine {
    state: GameState,
    calendar: Calendar,
    game_config: Arc<Config>,
    shared: Arc<RwLock<Arc<Snapshot>>>,
    rx: Receiver<EngineCommand>,
    background: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    config: EngineConfig,
    save: Option<Arc<dyn SaveSink>>,
    offline: Option<OfflineReport>,
    rev: u64,
    started: Instant,
    last_save: Instant,
    tick_interval: Duration,
    engine_thread: String,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("rev", &self.rev)
            .field("thread", &self.engine_thread)
            .field("paused", &self.state.paused)
            .field("game_seconds", &self.state.game_seconds)
            .field("save_enabled", &self.save.is_some())
            .finish_non_exhaustive()
    }
}

impl Engine {
    /// 以默认线程名启动引擎。
    pub fn start(config: EngineConfig, session: EngineSession) -> EngineHandle {
        Self::start_named(config, session, "if-engine")
    }

    /// 指定线程名的启动入口（测试里用不同名字便于区分）。
    pub fn start_named(
        config: EngineConfig,
        session: EngineSession,
        thread_name: &str,
    ) -> EngineHandle {
        let channel_capacity = config.channel_capacity.max(1);
        let (tx, rx) = bounded(channel_capacity);
        let shared = Arc::new(RwLock::new(Arc::new(Snapshot::initial())));
        let shutdown = Arc::new(AtomicBool::new(false));
        let background = Arc::new(AtomicBool::new(false));

        let calendar = Calendar::from_config(session.config.eras());
        let game_config = Arc::clone(&session.config);
        // 读档后重算科技、文明与区域乘区，避免存档里的缓存被手改。
        let mut state = session.state;
        region::ensure_starting(&mut state, game_config.regions());
        technology::refresh_modifiers(&mut state, game_config.techs());
        civilization::apply_bonuses(&mut state, game_config.civilization());
        region::apply_bonuses(&mut state, game_config.regions());
        let engine = Engine {
            state,
            calendar,
            game_config,
            shared: Arc::clone(&shared),
            rx,
            background: Arc::clone(&background),
            shutdown: Arc::clone(&shutdown),
            tick_interval: config.tick_foreground,
            config,
            save: session.save,
            offline: session.offline,
            rev: 0,
            started: Instant::now(),
            last_save: Instant::now(),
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
            // shutdown 标志是"尽快停"的快捷方式；无论从哪条路退出，
            // 循环结束后都会走 finish() 做最终存档。
            if self.shutdown.load(Ordering::Relaxed) {
                break;
            }

            // 用 recv_timeout 而非 sleep：命令到达即刻唤醒，空闲时线程完全休眠，
            // 满足「后台 CPU < 1%」。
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
            if self.drain_commands() {
                break;
            }

            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64().min(MAX_DT_SECONDS);
            last = now;

            self.state.advance(dt);
            // 生产推进与时间推进必须用同一个游戏秒增量，否则离线与在线会分叉。
            let game_dt = if self.state.paused {
                0.0
            } else {
                dt * self.state.speed
            };
            if game_dt > 0.0 {
                let step = production::advance(&mut self.state, self.game_config.defs(), game_dt);
                archive::accumulate(&mut self.state, &step);

                // 市场订单：清理过期 + 按间隔生成。
                market::refresh_orders(&mut self.state, self.game_config.defs());

                let completed =
                    technology::advance(&mut self.state, self.game_config.techs(), game_dt);
                for tech_id in completed {
                    eprintln!("[if-core] 研究完成：{tech_id}");
                    archive::record_event(
                        &mut self.state,
                        &self.calendar,
                        "research",
                        format!("完成研究：{tech_id}"),
                    );
                    self.refresh_modifiers();
                }

                let actions = automation::tick(&mut self.state, self.game_config.defs());
                for action in actions {
                    eprintln!(
                        "[if-core] 自动化：{} 卖出 {}（+{}）",
                        action.resource,
                        action.amount.format(),
                        action.total.format()
                    );
                }

                // 文明等级与时代峰值随销售额/时间推进。
                let era_index = self.calendar.era_index_at(self.state.game_seconds);
                civilization::record_era(&mut self.state, era_index);
                if civilization::refresh_level(&mut self.state, self.game_config.civilization())
                    .is_some()
                {
                    eprintln!("[if-core] 文明升级：Lv{}", self.state.civilization.level);
                    self.refresh_modifiers();
                }

                if let Some(decision) = ai::tick(
                    &mut self.state,
                    self.game_config.defs(),
                    self.game_config.techs(),
                ) {
                    eprintln!(
                        "[if-core] AI 决策（{:?}）：{} —— {}",
                        decision.objective, decision.action, decision.reason
                    );
                    self.refresh_modifiers();
                }

                let closed = archive::close_year_if_needed(&mut self.state, &self.calendar);
                for report in closed {
                    eprintln!(
                        "[if-core] 年度报告：第 {} 年，营收 {}，结余 {}",
                        report.year,
                        report.revenue.format(),
                        report.money.format()
                    );
                }
            }
            // 节拍计数与暂停无关：它是"引擎还活着"的证据。游戏时间另由 `advance` 管。
            self.state.tick = self.state.tick.saturating_add(1);
            self.maybe_autosave();
            self.publish();
        }

        self.finish();
    }

    /// 消费队列里剩余命令。返回 true 表示收到退出。
    fn drain_commands(&mut self) -> bool {
        loop {
            match self.rx.try_recv() {
                Ok(cmd) => {
                    if matches!(self.handle(cmd), ControlFlow::Break) {
                        return true;
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => return true,
            }
        }
    }

    fn handle(&mut self, cmd: EngineCommand) -> ControlFlow {
        match cmd {
            EngineCommand::SetPaused { paused, reply } => {
                self.state.paused = paused;
                self.publish();
                Self::reply(reply, Ack::ok(self.rev));
                ControlFlow::Continue
            }
            EngineCommand::SetSpeed { speed, reply } => {
                if self.state.set_speed(speed) {
                    self.publish();
                    Self::reply(reply, Ack::ok(self.rev));
                } else {
                    eprintln!("[if-core] 拒绝非法倍率：{speed}");
                    Self::reply(reply, Ack::rejected_with(self.rev, "E_INVALID"));
                }
                ControlFlow::Continue
            }
            EngineCommand::SaveNow {
                reason,
                wait,
                reply,
            } => {
                let outcome = self.persist(reason, wait);
                self.publish();
                let ack = if outcome.ok {
                    Ack::ok(self.rev)
                } else {
                    eprintln!(
                        "[if-core] 存档失败（{reason}）：{}",
                        outcome.error.as_deref().unwrap_or("未知原因")
                    );
                    Ack::rejected_with(self.rev, "E_SAVE")
                };
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::SellResource { res, amount, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    market::sell(state, config.defs(), &res, amount).map_err(|error| {
                        production::ProductionError {
                            code: error.code,
                            message: error.message,
                        }
                    })
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::MarketOrderAccept { order_id, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    market::accept_order(state, config.defs(), order_id).map_err(|error| {
                        production::ProductionError {
                            code: error.code,
                            message: error.message,
                        }
                    })
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::ResearchEnqueue { tech_id, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    technology::enqueue(state, config.techs(), &tech_id).map_err(|error| {
                        production::ProductionError {
                            code: error.code,
                            message: error.message,
                        }
                    })
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::ResearchCancel { tech_id, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    technology::cancel(state, config.techs(), &tech_id).map_err(|error| {
                        production::ProductionError {
                            code: error.code,
                            message: error.message,
                        }
                    })
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::AutomationUpsert { rule, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    automation::upsert(state, config.defs(), rule).map_err(|error| {
                        production::ProductionError {
                            code: error.code,
                            message: error.message,
                        }
                    })
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::AutomationDelete { rule_id, reply } => {
                let ack = self.mutate(|state| {
                    if automation::delete(state, &rule_id) {
                        Ok(())
                    } else {
                        Err(production::ProductionError {
                            code: "E_INVALID",
                            message: format!("未知自动化规则：{rule_id}"),
                        })
                    }
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::AutomationToggle { enabled, reply } => {
                automation::set_enabled(&mut self.state, enabled);
                self.publish();
                Self::reply(reply, Ack::ok(self.rev));
                ControlFlow::Continue
            }
            EngineCommand::PrestigePreview { layer, reply } => {
                let result =
                    civilization::preview(&self.state, self.game_config.civilization(), &layer)
                        .map_err(|error| error.to_string());
                let _ = reply.send(result);
                ControlFlow::Continue
            }
            EngineCommand::PrestigeExecute {
                layer,
                heritage,
                reply,
            } => {
                let config = Arc::clone(&self.game_config);
                let result = civilization::execute(
                    &mut self.state,
                    config.civilization(),
                    &self.calendar,
                    &layer,
                    &heritage,
                );
                let ack = match result {
                    Ok(receipt) => {
                        eprintln!(
                            "[if-core] 转生完成：{} ← {} {}",
                            receipt.layer,
                            receipt.reward.format(),
                            receipt.currency
                        );
                        archive::record_event(
                            &mut self.state,
                            &self.calendar,
                            "prestige",
                            format!(
                                "转生 {}：+{} {}",
                                receipt.layer,
                                receipt.reward.format(),
                                receipt.currency
                            ),
                        );
                        self.refresh_modifiers();
                        self.publish();
                        Ack::ok(self.rev)
                    }
                    Err(error) => Ack::rejected_with(self.rev, error.code),
                };
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::PermanentBuy { id, reply } => {
                let config = Arc::clone(&self.game_config);
                let result =
                    civilization::buy_permanent(&mut self.state, config.civilization(), &id);
                let ack = match result {
                    Ok(level) => {
                        eprintln!("[if-core] 永久科技 {id} → Lv{level}");
                        self.refresh_modifiers();
                        self.publish();
                        Ack::ok(self.rev)
                    }
                    Err(error) => Ack::rejected_with(self.rev, error.code),
                };
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::AiToggle { enabled, reply } => {
                ai::set_enabled(&mut self.state, enabled);
                self.publish();
                Self::reply(reply, Ack::ok(self.rev));
                ControlFlow::Continue
            }
            EngineCommand::AiObjective { objective, reply } => {
                ai::set_objective(&mut self.state, objective);
                self.publish();
                Self::reply(reply, Ack::ok(self.rev));
                ControlFlow::Continue
            }
            EngineCommand::RegionUnlock { id, reply } => {
                let config = Arc::clone(&self.game_config);
                let current_era = self.calendar.era_index_at(self.state.game_seconds);
                let result = region::unlock(&mut self.state, config.regions(), current_era, &id);
                let ack = match result {
                    Ok(()) => {
                        eprintln!("[if-core] 区域解锁：{id}");
                        archive::record_event(
                            &mut self.state,
                            &self.calendar,
                            "region",
                            format!("解锁区域：{id}"),
                        );
                        self.refresh_modifiers();
                        self.publish();
                        Ack::ok(self.rev)
                    }
                    Err(error) => Ack::rejected_with(self.rev, error.code),
                };
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::ArchivePage {
                offset,
                limit,
                reply,
            } => {
                let page = archive::report_page(&self.state, offset, limit);
                let _ = reply.send(page);
                ControlFlow::Continue
            }
            EngineCommand::ExportSave { reply } => {
                let result = crate::save::export_hex(
                    &self.state,
                    self.game_config.version(),
                    real_time_ms(),
                )
                .map_err(|error| error.to_string());
                let _ = reply.send(result);
                ControlFlow::Continue
            }
            EngineCommand::ImportSave { hex, reply } => {
                let ack = match crate::save::import_hex(&hex) {
                    Ok(loaded) => {
                        self.state = loaded.state;
                        region::ensure_starting(&mut self.state, self.game_config.regions());
                        self.refresh_modifiers();
                        let outcome = self.persist(SaveReason::Manual, true);
                        if !outcome.ok {
                            eprintln!("[if-core] 导入后保存失败");
                        }
                        self.publish();
                        Ack::ok(self.rev)
                    }
                    Err(error) => {
                        eprintln!("[if-core] 导入失败：{error}");
                        Ack::rejected_with(self.rev, "E_CORRUPT")
                    }
                };
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::Quit => ControlFlow::Break,
            EngineCommand::BuildBuilding {
                def_id,
                count,
                region_id,
                reply,
            } => {
                if let Some(region) = &region_id {
                    if !self.state.regions.unlocked.contains(region) {
                        Self::reply(reply, Ack::rejected_with(self.rev, "E_LOCKED"));
                        return ControlFlow::Continue;
                    }
                }
                let config = Arc::clone(&self.game_config);
                let ack = self.mutate(|state| {
                    production::try_build_in(
                        state,
                        config.defs(),
                        &def_id,
                        count,
                        region_id.as_deref(),
                    )
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::UpgradeBuilding { def_id, reply } => {
                let config = Arc::clone(&self.game_config);
                let ack =
                    self.mutate(|state| production::try_upgrade(state, config.defs(), &def_id));
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
            EngineCommand::SetBuildingEnabled {
                def_id,
                enabled,
                reply,
            } => {
                let ack = self.mutate(|state| {
                    if production::try_toggle(state, &def_id, enabled) {
                        Ok(())
                    } else {
                        Err(production::ProductionError {
                            code: "E_INVALID",
                            message: format!("尚未建造：{def_id}"),
                        })
                    }
                });
                Self::reply(reply, ack);
                ControlFlow::Continue
            }
        }
    }

    /// 执行一次会改变玩法状态的操作：成功则发布新快照并返回 `ok`；
    /// 失败返回错误码，**不改变状态**。
    fn mutate<F, T>(&mut self, operation: F) -> Ack
    where
        F: FnOnce(&mut GameState) -> Result<T, production::ProductionError>,
    {
        match operation(&mut self.state) {
            Ok(_) => {
                self.publish();
                Ack::ok(self.rev)
            }
            Err(error) => {
                eprintln!("[if-core] 操作被拒绝：{error}");
                Ack::rejected_with(self.rev, error.code)
            }
        }
    }

    fn reply(reply: Option<Sender<Ack>>, ack: Ack) {
        if let Some(reply) = reply {
            let _ = reply.send(ack);
        }
    }

    /// 重算科技 + 文明乘区（任何影响加成的状态变化后调用）。
    fn refresh_modifiers(&mut self) {
        technology::refresh_modifiers(&mut self.state, self.game_config.techs());
        civilization::apply_bonuses(&mut self.state, self.game_config.civilization());
        region::apply_bonuses(&mut self.state, self.game_config.regions());
    }

    /// 自动存档：按前台/后台间隔节流，投递后立即返回（绝不阻塞引擎）。
    fn maybe_autosave(&mut self) {
        if self.save.is_none() {
            return;
        }
        let interval = self
            .config
            .autosave_interval(self.background.load(Ordering::Relaxed));
        if self.last_save.elapsed() >= interval {
            self.last_save = Instant::now();
            let outcome = self.persist(SaveReason::Auto, false);
            if !outcome.ok {
                eprintln!(
                    "[if-core] 自动存档失败：{}",
                    outcome.error.as_deref().unwrap_or("未知原因")
                );
            }
        }
    }

    /// 把当前状态交给存储层。存档前刷新墙钟锚点，保证离线补算从"最后一刻"算起。
    fn persist(&mut self, reason: SaveReason, wait: bool) -> SaveOutcome {
        let Some(sink) = self.save.as_ref().map(Arc::clone) else {
            return SaveOutcome::skipped(reason, "未启用持久化");
        };
        self.state.last_seen_wall_ms = real_time_ms();
        sink.enqueue(self.state.clone(), reason, wait)
    }

    /// 退出流程：最终存档 → 写一行日志。
    fn finish(&mut self) {
        if self.save.is_some() {
            let outcome = self.persist(SaveReason::Shutdown, true);
            if outcome.ok {
                eprintln!(
                    "[if-core] 退出前存档完成：{} 字节 / {} ms",
                    outcome.bytes, outcome.duration_ms
                );
            } else {
                eprintln!(
                    "[if-core] 退出前存档失败：{}",
                    outcome.error.as_deref().unwrap_or("未知原因")
                );
            }
        }
        self.publish();
        eprintln!(
            "[if-core] 引擎线程已退出：rev={} 游戏时间={:.1}s 节拍={}",
            self.rev, self.state.game_seconds, self.state.tick
        );
    }

    fn publish(&mut self) {
        self.rev = self.rev.saturating_add(1);
        let save = self
            .save
            .as_ref()
            .map(|sink| sink.status())
            .unwrap_or_else(SaveStatus::disabled);
        let snapshot = Snapshot::build(
            &self.state,
            &self.calendar,
            &self.game_config,
            SnapshotMeta {
                rev: self.rev,
                uptime_sec: self.started.elapsed().as_secs_f64(),
                tick_interval_ms: self.tick_interval.as_millis() as u64,
                real_time_ms: real_time_ms(),
                engine_thread: &self.engine_thread,
                save,
                offline: self.offline,
            },
        );
        let next = Arc::new(snapshot);
        match self.shared.write() {
            Ok(mut guard) => *guard = next,
            Err(poisoned) => *poisoned.into_inner() = next,
        }
    }
}

/// 当前现实时间（Unix 毫秒）。
pub fn real_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}
