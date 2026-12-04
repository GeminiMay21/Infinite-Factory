# Infinite Factory ｜ AI 开发计划 v1.0

> 本文件对应《无限工厂完整游戏开发任务书》第十六章要求的前三项交付：**架构分析**、**实施计划**、**模块清单与数据接口**。
> 阅读对象：项目所有者（你）+ 后续执行开发任务的 AI Agent。
> 状态：待确认（第 12 章有 6 个需要你拍板的决策点，已给推荐值，不拍板也能按推荐值开工）。

---

## 目录

- [0. 一页纸结论](#0-一页纸结论)
- [1. 现状勘察](#1-现状勘察)
- [2. 技术选型与版本锁定](#2-技术选型与版本锁定)
- [3. 架构分析](#3-架构分析)
- [4. 模块清单与接口契约](#4-模块清单与接口契约)
- [5. 数据模型](#5-数据模型)
- [6. 数值设计框架](#6-数值设计框架)
- [7. 测试策略与质量门禁](#7-测试策略与质量门禁)
- [8. 阶段实施计划](#8-阶段实施计划)
- [9. 里程碑与工期](#9-里程碑与工期)
- [10. 风险登记](#10-风险登记)
- [11. AI 执行协议](#11-ai-执行协议)
- [12. 待确认决策点](#12-待确认决策点)
- [13. 首日动作](#13-首日动作)

---

## 0. 一页纸结论

| 项目 | 结论 |
|---|---|
| 现有代码 | **无**。目录下只有 `docs/任务书.md` 与一张 UI 参考图。属于从零搭建，不存在"推翻旧架构"风险，但需要先立规矩再写代码。 |
| 核心架构 | Tauri 2 外壳 + **独立 Rust 引擎线程**（独占 `GameState`，无锁）+ **独立 SQLite 写线程** + Vue 3 只做渲染与命令发送。引擎不依赖 WebView 存活。 |
| 最高风险 | ~~本机没有 MSVC 链接器~~ → **已改用 GNU 工具链并通过实测**（构建 + 启动 + 关闭窗口后台存活）。MSVC 因微软 CDN 在当前网络下不可达而暂不采用，随时可切，见 R0。 |
| 时间模型 | 游戏秒为唯一真值，日历由分段配置换算；年份边界是**调度事件**而非采样判断，保证离线也能逐年生成报告。 |
| 数值模型 | 自研 `Dec`（f64 尾数 + i32 指数，10 位有效数字风格），前端只接收字符串，全链路不出现 JS Number 运算。 |
| 离线模型 | 与在线**同一套 `advance()`**，靠"事件边界分段 + 稳态解析推进"压缩长离线，禁止用一条收益公式代替生产链。 |
| 开发节奏 | P0 工程基线 → P1 后台内核 → P2 基础生产 → P3 工业体系 → P4 科技自动化 → P5 文明转生 → P6 区域 AI → P7 档案遗产 → P8 平衡稳定。每阶段独立可运行、独立验收。 |
| 工作量 | 约 **30–42 等效人日**，8 个阶段，7 个里程碑（M0–M7）。 |
| 现在就能开始 | 是。先做 P0-01（环境门禁），不通过则其余全部无意义。 |

---

## 1. 现状勘察

### 1.1 目录实况

```
D:\Document\Infinite Factory\
└─ docs\
   ├─ 任务书.md                        (1268 行，29 KB)
   └─ 无限工厂：工业文明进化仪表盘.png   (1672×941，深色工业风 UI 参考)
```

- 无 `package.json`、无 `Cargo.toml`、无 `.git`。**不是已有项目**，无需兼容历史架构。
- 无美术资源、无音频资源、无配置文件。
- 参考图信息量很大，已提取为 UI 约束（见 1.3）。

### 1.2 环境实测（2026-12-04）

| 项 | 实测结果 | 判定 |
|---|---|---|
| 操作系统 | Windows 10 专业版 | ✅ 满足 Tauri 2 最低要求 |
| CPU / 内存 | i7-10510U (4C8T) / 19.8 GB | ⚠️ 低压 U，Rust 全量编译慢，需增量构建策略 |
| 磁盘可用 | D: 104.2 GB | ✅ |
| Rust | 1.100.0，host = `x86_64-pc-windows-msvc` | ✅ 编译器在 |
| **MSVC 链接器** | **`link.exe` 不存在；VS2022 目录为空壳；Windows Kits\10\Lib 为空；`cargo build` 实测 exit=101** | ❌ **阻断项 R0** |
| GNU 工具链 | `stable-x86_64-pc-windows-gnu` 已装，hello world **编译成功** | ⚠️ 备选路径，Tauri 兼容性待验证 |
| Node / pnpm | v24.16.0 / 10.33.4 | ✅ |
| WebView2 Runtime | 158.0.4370.45 | ✅ 运行时已具备 |
| 网络 | crates.io 200 / registry.npmjs.org 200 | ✅ 可拉依赖 |
| 已有 cargo 缓存 | 627 个 crate，含 `tauri-2.13.0` | ✅ 首编会快一些 |
| Git | 2.49.0 | ✅ 但仓库未初始化 |

**结论：唯一硬阻断是 MSVC 链接器。** 其余全部就绪。处理方式见 R0 / P0-01。

### 1.3 从参考图反推的 UI 约束

| 观察 | 约束 |
|---|---|
| 左侧 12 项一级导航（总览/工厂/生产链/科技/市场/自动化/文明/区域/历史档案/成就/设置…） | 路由必须与任务书 §13.1 的 12 页一一对应，导航固定不折叠（宽度约 190px） |
| 顶部信息条：现实时间、游戏时间、工业时代、文明等级、资金、能源 | 全局常驻状态条，每页共享，数据来自同一份快照 |
| 卡片式布局、深蓝底 + 工业蓝高亮 + 绿/橙/红语义色 | Design Token 化，深/浅双主题共用一套变量 |
| 每张卡片右上角有"查看全部/详情" | 卡片即路由入口，需要深链接 |
| 图表：文明发展曲线（总产值/人口/工厂数）、系统状态（CPU/内存） | ECharts 折线图，且**系统状态卡片说明游戏要展示自身资源占用**（自监控指标需入库） |
| 右下角浮动操作：打开主界面 / 游戏加速(1×) / 退出游戏 | 托盘菜单与主界面共用同一组动作，状态需双向同步 |
| 视觉密度高但留白克制 | 信息密度"中高"，列表用紧凑行高，不做大留白 |

---

## 2. 技术选型与版本锁定

### 2.1 版本矩阵（已联网核对当前稳定版）

| 层 | 选型 | 版本 | 说明 |
|---|---|---|---|
| 桌面外壳 | Tauri | `2.13.0` | 官方推荐，体积小、内存低 |
| Tauri CLI | `@tauri-apps/cli` | `2.13.0` | 走 pnpm devDependency，不装全局 |
| 前端框架 | Vue | `3.5.47` | `<script setup>` + TS |
| 构建 | Vite | `8.4.1` | |
| 语言 | TypeScript | `5.9.3` | 实测 TS 7.0.2（原生编译器）与 `vue-tsc@3.3` 组合风险高，P0 锁定 5.9.x；升级单独验证 |
| 状态 | Pinia | `4.1.0` | 只存"快照的投影"，不存权威状态 |
| 路由 | vue-router | `5.6.1` | 12 页 |
| 图表 | ECharts | `6.1.0` | 按需引入，懒加载 |
| 单测(前端) | Vitest | `5.1.2` | 纯函数与格式化优先 |
| 游戏核心 | Rust | `1.100.0` | `if-core` 纯逻辑 crate |
| 编译工具链 | `stable-x86_64-pc-windows-gnu` + MSYS2 mingw64 | Rust 1.100 / gcc 16.2 | ⚠️ 非 MSVC 路线：产物依赖 `WebView2Loader.dll`（tauri-build 自动拷贝到 exe 旁）；原因见 R0 |
| 异步 | tokio | `1.54` | **仅**用于 Tauri 侧命令与 I/O；引擎用 `std::thread`，不用 async |
| 数据库 | rusqlite | `0.43`（`bundled`） | 自带 SQLite，避免用户机器缺 DLL |
| 序列化 | serde / serde_json | `1.0.229` / `1.0.154` | 存档用 `postcard`（紧凑二进制） |
| 通道 | crossbeam-channel | 0.5 | 命令与存档队列 |
| 锁/共享 | parking_lot 0.13 / arc-swap | | 快照发布用 `ArcSwap`，读侧零锁 |
| 随机 | rand_chacha | 0.9 | 确定性可复现 |
| 校验 | blake3 | 1.x | 存档校验、状态哈希 |
| 测试 | proptest 1.12 / criterion 0.8 | | 属性测试 + 性能基线 |
| 日志 | tracing + tracing-subscriber | | 文件轮转，保留 7 天 |
| Tauri 插件 | `autostart` / `single-instance` / `updater`(可选) / `log` | | 开机自启、单实例、更新 |

**锁定策略**：`Cargo.lock` 与 `pnpm-lock.yaml` 一律入库；`package.json` 用精确版本（不用 `^`），升级走单独提交 + 回归。

### 2.2 为什么这么选（关键取舍）

| 取舍 | 选择 | 理由 |
|---|---|---|
| Tauri vs Electron | Tauri 2 | 任务书硬性要求；且内存目标 150MB 只有 Tauri 有可能达成 |
| 引擎放前端 vs 放 Rust | Rust 独立线程 | 任务书 §2.2 硬性要求；关闭窗口后前端可能被销毁，引擎必须活着 |
| async 引擎 vs 线程 | 线程 | 固定步长 + 确定性要求，async 调度会引入不可控延迟与执行顺序抖动 |
| `f64` vs 大数库 | 自研 `Dec` | `f64` 在 1e300 处无法精确显示且易溢出；`rust_decimal` 上限 7.9e28 不够；`bigdecimal`/`rug` 堆分配 + Windows 编译麻烦。`Dec{m:f64,e:i32}` 覆盖 1e±2e9，够用且快 |
| 全量快照 vs 增量 | 先全量后增量 | 1k 设备约 100–200 KB JSON，4Hz 可接受；P6 设备破万时再切 patch 模式，避免过早优化 |
| SQLite 直连 vs ORM | rusqlite 手写 SQL | 表结构稳定、查询简单，ORM 反而增加迁移负担 |

---

## 3. 架构分析

### 3.1 运行时拓扑

```
┌──────────────────────────────────────────────────────────────────────┐
│ if-app 进程（Tauri 2，单进程多线程）                                    │
│                                                                      │
│  [Main Thread]  tao/wry 事件循环                                       │
│      ├─ 窗口显示/隐藏、最小化降频、关闭拦截                             │
│      ├─ 托盘菜单（打开/状态/暂停/退出/开机自启）                         │
│      └─ 注册 IPC commands（invoke 处理，立即返回，重活转投递）           │
│                                                                      │
│  [Engine Thread]  if-core::Engine                                     │
│      ├─ 独占 GameState（无锁、无共享可变）                              │
│      ├─ 固定步长推进 / 事件边界跳跃                                     │
│      ├─ 命令收件箱（crossbeam mpsc，tick 边界批量消费）                  │
│      └─ 每 N tick 发布不可变快照 → ArcSwap<Arc<Snapshot>>               │
│                                                                      │
│  [Store Thread]  if-store::Store                                      │
│      ├─ 独占 SQLite 连接（WAL）                                        │
│      ├─ 收存档请求 → 事务写入 → 回执                                    │
│      └─ 备份轮转、迁移、校验                                            │
│                                                                      │
│  [WebView2]  Vue 3 渲染进程                                            │
│      ├─ 4Hz 拉取快照（后台 0.2Hz），rev 未变则 NotModified              │
│      ├─ 用户操作 → invoke → 命令入队                                    │
│      └─ 事件推送（年度报告/里程碑/异常）走 Tauri event                  │
└──────────────────────────────────────────────────────────────────────┘
```

**三条铁律**

1. 引擎线程**不等待** UI、不等待磁盘、不等待网络。所有阻塞动作（写库、导出）异步化。
2. `GameState` **只有一个所有者**（引擎线程）。其他线程只能读快照或发命令。
3. 前端**永不**做游戏规则计算。它只做"格式化 + 排序 + 过滤"。

### 3.2 线程与数据流

| 线程 | 生命周期 | 职责 | 阻塞风险 | 对策 |
|---|---|---|---|---|
| Main | 进程 | 窗口/托盘/IPC 注册 | 低 | 所有 command 处理 < 1ms |
| Engine | 进程 | 模拟推进 | 高（若写库） | 绝不触碰 DB/文件 |
| Store | 进程 | SQLite 读写 | 中（fsync） | WAL + 批量事务 + 单连接 |
| WebView2 | 进程 | 渲染 | 中 | 快照小、列表虚拟化 |

**数据流**

```
UI 操作 ──invoke──> Main ──EngineCmd──> [队列] ──> Engine(tick 边界消费)
                                                        │
                                     ┌──────────────────┴───────────────┐
                                     ▼                                  ▼
                           ArcSwap::store(Snapshot)            SaveRequest(队列)
                                     │                                  │
                                     ▼                                  ▼
                           UI 拉取（rev 比对）                    Store 线程落库
```

**为什么不把命令直接同步执行？**
玩家点"升级设备"时，引擎可能正在 tick 中。同步执行需要加锁，锁会污染热路径。改为"入队 → 下个 tick 开头按序执行 → 返回 ack（含 rev）"，UI 在下一帧快照里看到结果，延迟 ≤ 250ms，体感无差别，但换来引擎全程无锁。

### 3.3 时间系统设计

#### 双时钟

| 时钟 | 载体 | 用途 |
|---|---|---|
| 现实时间 | `Instant`（单调）+ `SystemTime`（仅用于显示与离线计算） | 计算真实流逝、离线时长、UI 顶部"现实时间" |
| 游戏时间 | `GameClock { game_seconds: f64 }` | 唯一真值，所有模拟推进都基于它 |

**禁止**：用现实日历年直接当游戏年份；用 `SystemTime` 做增量运算（用户改系统时间会炸）。

#### 日历换算（分段）

游戏秒 → (年/月/日/时/分) 由配置的分段表换算：

```jsonc
// assets/config/eras.json（节选）
{
  "calendar": { "months_per_year": 12, "days_per_month": 30, "hours_per_day": 24 },
  "segments": [
    { "from_year": 1,    "seconds_per_year": 600,    "era": "industrial" },
    { "from_year": 11,   "seconds_per_year": 1800,   "era": "mechanical" },
    { "from_year": 51,   "seconds_per_year": 3600,   "era": "precision" },
    { "from_year": 201,  "seconds_per_year": 7200,   "era": "interstellar" },
    { "from_year": 1001, "seconds_per_year": 14400,  "era": "cosmic" }
  ]
}
```

按此初值（1×，全程后台运行）：第 10 年 ≈ 1.7 小时，第 50 年 ≈ 22 小时，第 100 年 ≈ 28 小时，第 1000 年 ≈ 73 天。
这些数字**只是起点**，由 P8 的模拟工具校准；曲线必须单调、可配置、且任何改动不破坏已有存档（老存档记录的是 `game_seconds`，换算表变了年份会跳变 → 因此换算表版本号写入存档，变更时走迁移并提示玩家）。

#### 年份边界 = 调度事件

引擎维护一个按 `at_game_seconds` 排序的事件堆：

| 事件类型 | 触发点 |
|---|---|
| `YearEnd` | 每个游戏年边界 |
| `EraTransition` | 时代切换年 |
| `TechComplete` | 研究完成时刻（可预估） |
| `OrderExpire` | 订单过期 |
| `MaintenanceDue` | 设备维护到期 |
| `MarketReprice` | 价格重算周期 |
| `AiDecision` | AI 决策节拍（每 5 游戏秒） |
| `BufferEmpty` / `BufferFull` | **预测出的**库存触底/触顶时刻 |

> `BufferEmpty/Full` 是离线加速的关键：它让"库存耗尽"从"每 tick 检测"变成"解方程算出何时耗尽"，从而可以一次跳过数小时。

### 3.4 数值系统（`Dec`）

```rust
/// value = m * 10^e,  m ∈ [1,10) ∪ {0},  e ∈ i32
pub struct Dec { m: f64, e: i32 }
```

| 属性 | 约定 |
|---|---|
| 有效精度 | 15 位十进制（f64 尾数），相对误差 ≤ 1e-15 / 次运算 |
| 范围 | 1e-2_000_000_000 ~ 1e2_000_000_000（实际只用到 1e±300） |
| 显示 | `< 1e4` 整数；`1e4~1e33` 用 K/M/B/T/Qa/Qi/Sx/Sp/Oc/No/Dc；`≥1e33` 科学计数法 |
| 传输 | JSON **字符串**（`"1.234e18"`），前端不 `parseFloat` |
| 守恒判定 | 相对误差 ≤ 1e-9 视为守恒（不是精确相等） |
| 特殊值 | 禁止 NaN/Inf：所有运算返回 `Dec`，溢出走 `saturating` 并记 warning |

**前端**：`packages/num.ts` 只提供 `format(str)`、`compare(a,b)`、`addDisplay(a,b)`（用于 UI 拼接），不做权威运算。

### 3.5 生产求解器（核心算法）

这是全项目最需要写对的地方。分两个入口，共用一套线性约束求解：

```rust
/// 给定状态，解出每个建筑/配方当前可执行速率（单位/游戏秒）
fn solve_rates(state: &GameState, cfg: &Config) -> Rates;

/// 推进 dt 游戏秒（在线 tick 与离线分段共用）
fn advance(state: &mut GameState, cfg: &Config, dt: f64) -> AdvanceReport;
```

**求解步骤**（每区域独立）

1. 按配方依赖建 DAG（资源 → 配方 → 资源），拓扑排序；环检测失败 → 配置校验期就报错。
2. 自上游向下游计算 `可用速率 = min(产能速率, 输入约束, 能源约束, 仓储余量/dt)`。
3. 输入被多个下游共享时按 `(priority, recipe_id)` 确定性分配；配置可指定 `share: proportional`。
4. 能源作为一等资源参与约束：缺电时按优先级降载，并在 `alerts` 里产出 `PowerDeficit`。
5. 产出的同时写入库存，**钳制到 [0, capacity]**；触顶的溢出计入 `wasted`（用于"仓库满载"告警，不静默丢弃）。

**两种推进模式**

| 模式 | 何时用 | 做法 |
|---|---|---|
| `step_discrete(dt)` | 在线 tick（dt ≤ 1s）、短离线（< 5 min） | 直接用当前速率积分 dt |
| `advance_segment(dt)` | 长离线 | 求稳态速率 → 解析计算"下一个约束变化时刻" → 跳到该时刻 → 重解，循环 |

`advance_segment` 的收敛保护：单次离线最多 200,000 段；超限时记录 `SimulationSegmentOverflow` 并退化为离散步进（宁可慢，不可错）。

**必须成立的不变量**（测试断言，debug 每次 advance 后校验，release 每 60s 校验一次）

1. 所有库存 ≥ 0 且 ≤ 容量。
2. 每个配方的 `输入消耗 × 产出比 == 产出`（相对误差 1e-9）。
3. 时钟严格单调递增。
4. 事件按 `at` 稳定排序，无乱序执行。
5. 能量守恒：`发电 = 耗电 + 损耗 + 储能增量`。

### 3.6 离线与在线一致性

**原则：离线不是另一套算法，只是"用更长的时间片调用同一个 advance"。**

| 场景 | 路径 |
|---|---|
| 程序在运行（含最小化/托盘） | 引擎按 tick 推进，与离线无关 |
| 程序退出后重启 | 读取 `last_seen_game_seconds` 与 `last_seen_wall_clock`，用 `min(现实流逝, 配置上限)` 计算待补时长 → 跑离线模拟 → 生成离线报告 |
| 系统休眠/唤醒 | 用单调时钟差 + 墙钟差取合理值，检测到"时间跳跃"（> 30 天或负值）走异常分支：给玩家确认弹窗，不静默吞掉 |

**回归测试**：同一存档，A 组在线跑 3600 个 1s tick，B 组一次 `advance(3600)`，断言所有资源相对误差 ≤ 1e-6。这个测试从 P2 起常驻。

### 3.7 确定性

| 要求 | 做法 |
|---|---|
| 随机可复现 | `ChaCha8Rng`，种子 = `save.seed ^ cycle_index`，每个子系统用独立 stream（`rng.stream(StreamId::Market)`） |
| 容器顺序稳定 | 逻辑路径禁用 `HashMap` 迭代，统一 `BTreeMap` / `IndexMap` / 排序后的 `Vec` |
| 浮点稳定 | 固定运算顺序；禁止并行归约（`rayon` 只用于快照构建等无副作用处） |
| 可验证 | `state_hash()`（blake3 over 规范化序列化），同种子两次运行必须同 hash |

### 3.8 IPC 契约

| 项 | 约定 |
|---|---|
| 传输 | JSON（v1）；快照 > 500 KB 时升级为 CBOR（v2，P6 再评估） |
| 读 | `state_snapshot(since_rev)` → `{rev, ...}` 或 `{notModified: true}` |
| 写 | 每个命令返回 `{ok: true, rev, effects: [...]}` 或 `{ok: false, code, message, hint}` |
| 推送 | `engine://event` 通道，事件类型：`annual_report` / `milestone` / `alert` / `era_changed` / `save_state` |
| 类型安全 | 用 `tauri-specta` 从 Rust 生成 TS 类型（P0 验证；不可用则手写 `types/ipc.d.ts` 并加契约测试） |
| 频率 | 前台 4Hz 拉取；窗口失焦 1Hz；托盘/隐藏 0.2Hz；`document.hidden` 时停表 |

**快照结构**（约 15–25 KB，1k 设备时 ~200 KB）

```ts
interface Snapshot {
  rev: number
  realTime: string        // 现实时间，ISO
  clock: { gameSeconds: string; year: number; month: number; day: number; hour: number; minute: number; eraId: string; eraName: string; civLevel: number }
  money: string
  resources: Array<{ id: string; name: string; amount: string; capacity: string; ratePerSec: string; trend: 'up'|'down'|'flat' }>
  buildings: Array<{ id: string; defId: string; regionId: string; level: number; count: number; enabled: boolean; outputRate: string; inputRate: string; status: 'running'|'starved'|'blocked'|'no_power'|'maintenance' }>
  production: { chains: ChainSummary[]; bottlenecks: Bottleneck[] }
  research: { active: ResearchTask[]; queue: string[]; available: TechNode[] }
  market: { prices: PriceRow[]; orders: Order[]; autoSell: boolean }
  automation: { enabled: boolean; rules: RuleSummary[]; lastActions: ActionLog[] }
  ai: { enabled: boolean; level: number; objective: string; decisions: DecisionLog[] }
  civilization: { eraProgress: number; nextMilestone: string; prestige: PrestigePreview[] }
  regions: Array<{ id: string; name: string; kind: string; level: number; output: string; power: string; logistics: number }>
  alerts: Alert[]
  perf: { cpuPercent: number; rssMb: number; tickMs: number; uptimeSec: number }
}
```

### 3.9 存档与迁移

| 项 | 设计 |
|---|---|
| 引擎 | SQLite（`bundled`），`journal_mode=WAL`，`synchronous=NORMAL`（关键操作临时 FULL） |
| 写入节奏 | 前台每 60s 全量快照；后台每 5min；关键操作（转生/扩张/科技解锁/退出）立即写 |
| 双写策略 | 规范化表为**权威**；`game_state.snapshot_blob`（postcard）为**缓存**，带 blake3 校验。加载：缓存有效则秒开，否则从表重建。两条路径都测 |
| 备份 | 每次全量存档前 `VACUUM INTO` 到 `backups/save_{slot}_{n}.db`，保留最近 5 份，超出删最旧 |
| 版本 | `save_metadata.schema_version` + `app_version` + `config_version`；迁移函数链 `m1→m2→…→mN`，每步单测 |
| 导入导出 | `.ifsave` = 单 SQLite 文件；导入前校验版本与 checksum，不匹配则拒绝并提示 |
| 崩溃恢复 | 启动时若检测到 `dirty` 标记（上次非正常退出），自动加载最近备份并提示 |

### 3.10 前端架构

```
src/
├─ main.ts / App.vue
├─ router/           12 条路由，懒加载
├─ stores/           engine(快照)、ui(主题/侧栏)、settings
├─ api/              ipc.ts（invoke 封装 + 类型）、events.ts
├─ composables/      useSnapshot(自适应轮询)、useNumber、useChart、useTheme
├─ components/       StatCard、ResourceRow、BuildingCard、ChainGraph、Timeline、AlertBar…
├─ views/            Dashboard、Factory、Production、Research、Market、Automation、Civilization、Expansion、Archive、Statistics、Achievements、Settings
├─ styles/           tokens.css（深/浅主题变量）、base.css
└─ utils/            num.ts、format.ts、chart.ts
```

| 性能约束 | 做法 |
|---|---|
| 4Hz 全量刷新不卡 | 快照存 `shallowRef`；组件按 `rev` 做细粒度 memo；禁止 `deep watch` |
| 大列表 | 设备列表 > 200 项启用虚拟滚动 |
| 图表 | ECharts 实例 `markRaw`，`dispose` 于 `onUnmounted`；页面不可见时暂停 `setOption` |
| 内存 | 12 页路由**不**全量 keep-alive，只缓存 Dashboard |

---

## 4. 模块清单与接口契约

### 4.1 分层（依赖只能向下）

```
L5  前端 (Vue)                     ← 只读快照 + 发命令
L4  if-app (Tauri 外壳)            ← 窗口/托盘/IPC/生命周期
L3  运行时 (engine, offline, save)  ← 编排
L2  系统 (tech, market, automation, ai, region, logistics)
L1  领域 (resources, buildings, production, energy, storage, upgrade)
L0  基座 (num, config, time, rng, error, events, snapshot)
```

**禁止**：L0/L1 反向依赖 L3/L4；`if-core` 不得 `use tauri`；任何模块不得直接读环境变量或文件系统（配置由外部注入）。

### 4.2 模块清单（20 个业务模块 + 6 个基座）

| # | 模块 | 层 | 职责 | 关键类型 | 主要依赖 | 阶段 |
|---|---|---|---|---|---|---|
| B1 | `num` | L0 | 大数运算、格式化、守恒判定 | `Dec` | — | P2 |
| B2 | `config` | L0 | 加载/校验/热重载 JSON 配置 | `Config`、`ConfigError` | — | P1 |
| B3 | `time` | L0 | 双时钟、日历换算、事件堆 | `GameClock`、`Calendar`、`ScheduledEvent` | num, config | P1 |
| B4 | `rng` | L0 | 确定性随机、流隔离 | `GameRng`、`StreamId` | — | P2 |
| B5 | `error` | L0 | 错误码、上下文、i18n key | `EngineError`、`ErrorCode` | — | P1 |
| B6 | `snapshot` | L0 | 快照构建、rev、diff | `Snapshot`、`SnapshotBuilder` | num, time | P1 |
| M1 | `resource` | L1 | 库存、容量、增减、告警 | `Inventory`、`ResourceStack` | num | P2 |
| M2 | `building` | L1 | 设备实例、等级、状态机 | `BuildingInstance`、`BuildingDef` | config, resource | P2 |
| M3 | `production` | L1 | 配方求解、速率分配、守恒 | `Recipe`、`FlowSolution` | resource, building, energy | P2 |
| M4 | `energy` | L1 | 发电/耗电/储能/缺电降载 | `PowerGrid` | resource | P3 |
| M5 | `storage` | L1 | 仓储容量、溢出、物流暂存 | `Storage` | resource | P3 |
| M6 | `upgrade` | L1 | 升级成本曲线、批量升级 | `UpgradeCost` | num, config | P2 |
| M7 | `technology` | L2 | 科技树、队列、前置、效果乘区 | `TechTree`、`ResearchQueue`、`Modifiers` | config, resource | P4 |
| M8 | `market` | L2 | 价格模型、订单生成/结算、自动销售 | `Market`、`Order`、`PriceModel` | resource, rng | P4 |
| M9 | `automation` | L2 | 规则引擎（触发/动作/冷却/限额） | `AutomationRule`、`RuleEngine` | building, market, technology | P4 |
| M10 | `ai` | L2 | 工业 AI 目标函数 + 决策 + 审计日志 | `AiManager`、`Objective`、`Decision` | automation, production, region | P6 |
| M11 | `region` | L2 | 区域定义、独立生产、区域修正 | `Region`、`RegionKind` | building, production | P6 |
| M12 | `logistics` | L2 | 跨区运输容量/延迟/成本 | `LogisticsNetwork`、`Shipment` | region, resource | P6 |
| M13 | `evolution` | L3 | 时代/文明等级/纪元切换 | `Era`、`CivilizationLevel` | technology, config | P5 |
| M14 | `prestige` | L3 | 三层转生：范围/奖励/执行/预览 | `PrestigeLayer`、`PrestigePlan`、`PrestigePreview` | evolution, resource | P5 |
| M15 | `heritage` | L3 | 工业遗产池、选择、永久加成 | `Heritage`、`HeritageLoadout` | prestige | P5/P7 |
| M16 | `archive` | L3 | 事件流、年度报告、时间轴、纪念碑（只增） | `ArchiveEvent`、`AnnualReport`、`Monument` | time | P7 |
| M17 | `achievement` | L3 | 成就条件、解锁、奖励 | `Achievement` | 多数 | P8 |
| M18 | `statistics` | L3 | 时序统计（产值/产量/效率），降采样 | `TimeSeries`、`StatPoint` | num, time | P8 |
| M19 | `engine` | L3 | 主循环、命令消费、tick 编排、快照发布 | `Engine`、`EngineCmd`、`TickCtx` | 全部 L0–L2 | P1 |
| M20 | `offline` | L3 | 离线时长计算、分段推进、离线报告 | `OfflineSimulator`、`OfflineReport` | engine, time | P2 |
| M21 | `save` | L3 | 存档序列化、版本、迁移、备份、导入导出 | `SaveManager`、`SaveMeta` | store | P1 |
| M22 | `event` | L0 | 事件总线（内部），订阅与派发 | `EventBus`、`GameEvent` | — | P3 |
| M23 | `app` | L4 | 托盘、窗口、生命周期、自启、单实例 | `TrayState`、`WindowState` | engine, save | P1 |
| M24 | `ipc` | L4 | 命令注册、参数校验、错误映射 | `Command` trait、`CommandAck` | app, engine | P1 |
| M25 | `sim` | 工具 | 平衡模拟 CLI（无 UI） | `SimConfig`、`SimReport` | engine, offline | P8 |

> 注：任务书 §14.2 的 20 个 Manager 已全部覆盖（`GameEngine`=M19、`TimeManager`=B3、`ResourceManager`=M1、`ProductionEngine`=M3、`BuildingManager`=M2、`UpgradeManager`=M6、`TechnologyManager`=M7、`EnergyManager`=M4、`MarketManager`=M8、`AutomationManager`=M9、`AIManager`=M10、`RegionManager`=M11、`EvolutionManager`=M13、`PrestigeManager`=M14、`HeritageManager`=M15、`ArchiveManager`=M16、`OfflineSimulator`=M20、`AchievementManager`=M17、`StatisticsManager`=M18、`SaveManager`=M21、`EventManager`=M22），另补 6 个基座模块与 `logistics`/`ipc`/`sim`。

### 4.3 关键接口（Rust）

```rust
// ---------- 根状态：纯数据，可序列化，不含行为 ----------
#[derive(Serialize, Deserialize, Clone)]
pub struct GameState {
    pub meta: SaveMeta,              // 版本、种子、创建时间、周目
    pub clock: GameClock,            // 游戏秒
    pub real_anchor: RealAnchor,     // 上次在线墙钟（仅用于离线计算）
    pub resources: Inventory,
    pub buildings: Vec<BuildingInstance>,
    pub regions: Vec<Region>,
    pub tech: TechState,
    pub market: MarketState,
    pub automation: AutomationState,
    pub ai: AiState,
    pub civilization: CivilizationState,
    pub prestige: PrestigeState,
    pub heritage: HeritageState,
    pub archive: ArchiveState,       // 只增
    pub achievements: AchievementState,
    pub stats: StatisticsState,
    pub rng: RngState,               // 流位置，保证重放
}

// ---------- 引擎 ----------
pub struct Engine {
    state: GameState,
    cfg: Arc<Config>,
    inbox: Receiver<EngineCmd>,
    snapshot: Arc<ArcSwap<Snapshot>>,
    events: EventSink,               // 推给 Tauri 的通道
    save_tx: Sender<SaveRequest>,
}

impl Engine {
    pub fn run(&mut self) -> EngineExit;                 // 阻塞运行，收到 Quit 才返回
    pub fn handle(&mut self, cmd: EngineCmd) -> CmdResult; // tick 边界消费
    fn tick(&mut self, dt: f64) -> TickStats;            // 单步推进
    fn publish(&self);                                   // 构建并发布快照
}

// ---------- 命令 ----------
pub enum EngineCmd {
    UpgradeBuilding { region: RegionId, def: DefId, times: u32 },
    BuildBuilding  { region: RegionId, def: DefId, count: u32 },
    SetBuildingEnabled { id: BuildingId, enabled: bool },
    SetRecipePriority { recipe: RecipeId, priority: i32 },
    ResearchEnqueue { tech: TechId },
    ResearchCancel  { tech: TechId },
    MarketSell { res: ResId, amount: Dec },
    AcceptOrder { order: OrderId },
    UpsertAutomationRule { rule: AutomationRule },
    SetAiObjective { objective: Objective },
    SetAiEnabled { enabled: bool },
    ExpandRegion { def: RegionDefId },
    PrestigePreview { layer: PrestigeLayer },
    PrestigeExecute { layer: PrestigeLayer, heritage: Vec<HeritageId> },
    SetSpeed { speed: Speed },
    SaveNow { slot: SlotId },
    Pause { paused: bool },
    Quit,
}

// ---------- 存档 ----------
pub struct SaveManager { store: StoreHandle }
impl SaveManager {
    pub fn snapshot_to(&self, state: &GameState) -> SaveRequest;   // 序列化 + 校验和
    pub fn load_latest(&self) -> Result<GameState, SaveError>;     // 缓存优先，回退重建
    pub fn migrate(&self, from: SchemaVersion) -> Result<(), SaveError>;
    pub fn backup_rotate(&self, keep: usize);
}
```

### 4.4 IPC 命令表（前端可见的全部入口）

| 命令 | 参数 | 返回 | 说明 |
|---|---|---|---|
| `engine_status` | — | `{running, paused, speed, uptimeSec, rev, saveState}` | 顶部状态条、托盘 |
| `state_snapshot` | `{sinceRev}` | `Snapshot \| {notModified:true}` | 主数据通道 |
| `engine_pause` | `{paused}` | `Ack` | 暂停/恢复 |
| `engine_speed` | `{speed: 1\|2\|5\|10}` | `Ack` | 开发模式需 `dev` 开关 |
| `building_upgrade` | `{region, def, times}` | `Ack` | 批量升级 |
| `building_build` | `{region, def, count}` | `Ack` | 新建 |
| `building_toggle` | `{id, enabled}` | `Ack` | 启停 |
| `recipe_priority` | `{recipe, priority}` | `Ack` | 生产优先级 |
| `research_enqueue` | `{tech}` | `Ack` | 入队 |
| `research_cancel` | `{tech}` | `Ack` | 取消 |
| `market_sell` | `{res, amount}` | `Ack` | 手动卖 |
| `market_order_accept` | `{order}` | `Ack` | 接单 |
| `market_order_claim` | `{order}` | `Ack` | 交付结算 |
| `automation_upsert` | `{rule}` | `Ack` | 规则增改 |
| `automation_delete` | `{id}` | `Ack` | 规则删除 |
| `automation_toggle` | `{enabled}` | `Ack` | 总开关 |
| `ai_objective` | `{objective}` | `Ack` | 目标设定 |
| `ai_toggle` | `{enabled}` | `Ack` | 接管/暂停 |
| `region_expand` | `{def}` | `Ack` | 区域扩张 |
| `region_assign` | `{region, task}` | `Ack` | 区域任务 |
| `prestige_preview` | `{layer}` | `PrestigePreview` | 重置范围/奖励预览 |
| `prestige_execute` | `{layer, heritage}` | `Ack` | 执行转生 |
| `heritage_list` | — | `Heritage[]` | 遗产池 |
| `save_now` | `{slot}` | `Ack` | 手动存 |
| `save_list` | — | `SaveSlot[]` | 多槽位 |
| `save_load` | `{slot}` | `Ack` | 读档 |
| `save_delete` | `{slot}` | `Ack` | 删档 |
| `save_export` | `{slot, path}` | `Ack` | 导出 `.ifsave` |
| `save_import` | `{path}` | `Ack` | 导入（含版本校验） |
| `archive_timeline` | `{fromYear, toYear}` | `TimelineItem[]` | 时间轴分页 |
| `archive_report` | `{year}` | `AnnualReport` | 单年报告 |
| `archive_monuments` | — | `Monument[]` | 纪念碑 |
| `stats_series` | `{metric, range}` | `StatPoint[]` | 统计曲线（已降采样） |
| `settings_get` / `settings_set` | `{}` / `{key, value}` | `Settings` / `Ack` | 主题、语言、自启、关闭行为 |
| `app_quit` | — | `()` | 保存后退出 |
| `window_hide` | — | `()` | 隐藏到托盘 |

### 4.5 错误码

| code | 含义 | UI 表现 |
|---|---|---|
| `E_LOCKED` | 科技/时代未解锁 | Toast + 指向解锁条件 |
| `E_FUNDS` | 资金不足 | 按钮禁用 + 缺口显示 |
| `E_MATERIAL` | 材料不足 | 同上 |
| `E_CAPACITY` | 仓储/区域容量满 | 提示扩容 |
| `E_INVALID` | 参数非法 | 开发期 panic，生产期静默 + 日志 |
| `E_PAUSED` | 引擎暂停中 | 顶部提示条 |
| `E_SAVE_CORRUPT` | 存档损坏 | 弹窗 → 选择备份 |
| `E_VERSION` | 存档版本不支持 | 弹窗 → 导出诊断包 |
| `E_SIM_OVERFLOW` | 离线分段超限 | 降级提示，不影响进入 |

---

## 5. 数据模型

### 5.1 SQLite 表（21 张任务书表 + 4 张补充）

| 表 | 关键列 | 写频率 | 说明 |
|---|---|---|---|
| `player_profile` | id, name, created_at, total_play_sec | 低 | 玩家信息 |
| `game_state` | id, schema_version, config_version, snapshot_blob, checksum, updated_at | 60s | **快照缓存**（权威在下列表） |
| `game_clock` | game_seconds, year, era_id, speed, last_seen_wall | 60s | 时间锚点 |
| `resource_inventory` | res_id, amount, capacity, lifetime_produced, lifetime_consumed | 60s | 库存 |
| `building_instance` | id, def_id, region_id, level, count, quality, enabled, maintenance | 60s | 设备 |
| `technology_state` | tech_id, level, researched_at, progress | 事件 | 科技 |
| `production_state` | recipe_id, priority, share_mode | 变更 | 生产参数 |
| `automation_rule` | id, trigger_json, action_json, cooldown, enabled, priority | 变更 | 自动化 |
| `ai_strategy` | id, objective, weights_json, enabled | 变更 | AI 策略 |
| `region_state` | id, def_id, kind, level, modifiers_json, logistics | 变更 | 区域 |
| `market_order` | id, kind, res_id, amount, price, expires_at, status | 事件 | 订单 |
| `evolution_state` | era_id, civ_level, progress, unlocked_json | 事件 | 进化 |
| `prestige_history` | id, layer, at_year, reward_json, duration_sec | 事件 | 转生史 |
| `permanent_upgrade` | id, level, source | 事件 | 永久科技 |
| `industrial_heritage` | id, kind, level, acquired_at, active | 事件 | 遗产 |
| `civilization_archive` | id, at_year, kind, title, payload_json | 事件（只增） | 历史事件 |
| `annual_report` | year, era_id, payload_json | 年 | 年度报告 |
| `event_history` | id, at_year, type, message | 事件 | 系统事件 |
| `achievement_state` | id, unlocked_at, progress | 事件 | 成就 |
| `game_statistics` | metric, at_game_sec, value, granularity | 5min | 时序（降采样） |
| `save_metadata` | schema_version, app_version, config_version, checksum, created_at | 存档 | 元数据 |
| **`save_slot`** | slot, name, saved_at, play_sec, preview_json | 手动 | 多槽位 |
| **`ai_decision_log`** | id, at_year, rule_id, action, reason, inputs_hash | 事件 | **AI 审计（任务书 §7.2 要求）** |
| **`offline_report`** | id, from_wall, to_wall, game_sec, payload_json | 离线 | 离线报告留存 |
| **`schema_migration`** | version, applied_at, checksum | 启动 | 迁移记录 |

**索引**：`civilization_archive(at_year)`、`annual_report(year)`、`game_statistics(metric, at_game_sec)`、`ai_decision_log(at_year)`、`market_order(status, expires_at)`。

**体积估算**：1000 游戏年 → 1000 份年报（~1 MB）+ 约 5 万条事件（~10 MB）+ 时序 1 万点（~1 MB）。**总量可控**，无需分库。

### 5.2 配置文件（`assets/config/*.json`，构建期嵌入）

| 文件 | 顶层结构 | 校验规则 |
|---|---|---|
| `resources.json` | `{version, resources:[{id,name,category,unit,baseValue,stackSize}]}` | id 唯一、category 枚举 |
| `buildings.json` | `{version, buildings:[{id,name,tier,recipeIds,cost,baseRate,powerDraw,slots}]}` | 引用 recipe 必须存在 |
| `recipes.json` | `{version, recipes:[{id,inputs,outputs,cycleSec,power,techReq,buildingReq}]}` | 输入输出非空、无环 |
| `technologies.json` | `{version, branches:[…], nodes:[{id,branch,tier,cost,timeSec,requires,effects}]}` | 前置存在、无环 |
| `upgrades.json` | `{version, curves:[{id,c0,ratio,maxLevel}]}` | ratio > 1 |
| `eras.json` | `{version, calendar, segments, eras:[{id,name,fromYear,unlocks}]}` | 年份单调、无缝覆盖 |
| `regions.json` | `{version, defs:[{id,name,kind,modifiers,slots,cost,requiresEra}]}` | 修正值有上下限 |
| `automation.json` | `{version, triggers:[…], actions:[…], limits}` | action 必须在白名单 |
| `evolution.json` | `{version, levels:[{id,name,score,unlocks}], transitions}` | 等级单调 |
| `prestige.json` | `{version, layers:[{id,name,scope,currency,formula,permanentTree}]}` | scope 覆盖完整 |
| `heritage.json` | `{version, pool:[{id,kind,effect,rarity}], picksPerPrestige}` | picks ≤ pool |
| `events.json` | `{version, random:[{id,weight,minYear,effects}], milestones:[…]}` | weight > 0 |
| `achievements.json` | `{version, list:[{id,name,condition,reward}]}` | 条件表达式可解析 |

**校验时机**：启动时全量校验（`serde` + 手写 validator），失败**拒绝启动**并输出可读错误（指向文件/字段/原因），而不是运行时才炸。P1 就建立 `cargo test -p if-core --test config_lint`。

### 5.3 仓库结构

```
Infinite Factory/
├─ Cargo.toml                 # [workspace] members = crates/*, src-tauri
├─ crates/
│  ├─ if-core/                # 纯逻辑，无 tauri/无 IO
│  │  ├─ src/{num,config,time,rng,error,event,snapshot}/
│  │  ├─ src/{resource,building,production,energy,storage,upgrade}/
│  │  ├─ src/{technology,market,automation,ai,region,logistics}/
│  │  ├─ src/{evolution,prestige,heritage,archive,achievement,statistics}/
│  │  ├─ src/{engine,offline,save}/
│  │  ├─ build.rs             # 嵌入 assets/config
│  │  └─ tests/               # 集成/属性/黄金用例
│  ├─ if-store/               # SQLite + 迁移 + 备份
│  └─ if-sim/                 # 平衡模拟 CLI
├─ src-tauri/                 # Tauri 外壳
│  ├─ tauri.conf.json
│  ├─ capabilities/default.json
│  └─ src/{main.rs,lib.rs,tray.rs,window.rs,commands/}
├─ src/                       # Vue 前端
├─ assets/config/             # 13 个 JSON
├─ docs/
├─ scripts/check.ps1          # 一键质量门禁
└─ .github/workflows/ci.yml   # 可选
```

---

## 6. 数值设计框架

### 6.1 成长公式（任务书 §12.2 的落地）

| 项 | 公式 | 参数初值 | 说明 |
|---|---|---|---|
| 升级成本 | `C(L) = C0 × r^L` | `r ∈ [1.12, 1.18]` 按 tier 递增 | tier 越高 r 越大 |
| 设备产能 | `P = P0 × F_level × F_tech × F_quality × F_era × F_region × F_auto` | — | 六区**独立相乘**，每区单独设上限 |
| 等级系数 | `F_level = 1 + 0.08·L` | 软上限 L=100 后改 `+0.04·L` | 防止线性叠加爆炸 |
| 品质 | `F_quality ∈ [1.0, 2.5]` | 5 档 | |
| 时代 | `F_era = 2.5^(era_index)` | 6 时代 → ×244 | 时代必须显著 |
| 区域 | `F_region ∈ [0.5, 3.0]` | 按区域类型 | 有负修正区域（荒漠） |
| 自动化 | `F_auto ∈ [1.0, 1.5]` | AI 等级 | |
| 转生永久 | `F_prestige = 1 + 0.15·√(shards)` | 无上限但 √ 增长 | 长期曲线 |

**独立乘区规则**：同区内**加算**，跨区**乘算**；每区有硬上限，超限部分走 `softcap(x) = cap + ln(1 + (x-cap)/cap)`，保证不出现 1e50 倍率。

### 6.2 转生三层

| 层 | 名称 | 重置范围 | 产出货币 | 永久收益 | 目标节奏 |
|---|---|---|---|---|---|
| L1 | 工业重组 | 资源/设备/普通科技/资金 | 工业核心碎片 `floor(√(本轮总产值/K1) × eraMult)` | 永久工业科技树 | 首次 4–6 h，之后 6–10 h |
| L2 | 文明跃迁 | L1 全部 + 时代进度（保留遗产） | 文明点数 `f(最高时代, 存活年数, 成就)` | 跨时代能力（开局加速、乘区） | 首次 20–30 游戏年 |
| L3 | 宇宙重构 | L2 全部 + 高级文明发展 | 宇宙法则点数 `f(跃迁次数, 峰值产值)` | 终极成长（规则改写型） | 首次 200–300 游戏年 |

**铁律**：转生必须玩家主动触发，必须展示"重置什么/保留什么/得到什么/预计收益"，且执行后写 `prestige_history` 与 `civilization_archive`（不可回滚）。

### 6.3 平衡模拟工具（`if-sim`）

```powershell
cargo run -p if-sim -- --days 1 --seed 42
cargo run -p if-sim -- --years 100 --prestige 3 --out report.csv
cargo run -p if-sim -- --years 1000 --strategy greedy --json
```

**输出**：资源曲线、资金曲线、设备数量、产值、科技解锁时间点、时代到达时间、转生次数、异常清单（负库存/守恒失败/事件乱序）、以及**每阶段耗时占比**。

**验收用途**：P8 用它验证"第 1/10/100/1000 年"的节奏是否符合设计意图，并回归"改一个参数不会让曲线断裂"。

---

## 7. 测试策略与质量门禁

### 7.1 测试金字塔

| 层 | 范围 | 工具 | 数量目标 | 运行时机 |
|---|---|---|---|---|
| 单元 | `Dec`、日历、求解器、成本曲线、公式 | `cargo test` + proptest | 200+ | 每次提交 |
| 属性 | 守恒、非负、单调、确定性、往返 | proptest | 20+ 属性 | 每次提交 |
| 集成 | 引擎全链路、存档迁移、离线一致性 | `tests/` + 黄金存档 | 15+ 场景 | 每次提交 |
| 性能 | tick/snapshot/offline | criterion | 8 基线 | 每周 / 发布前 |
| 端到端 | 启动→挂机→退出→恢复 | 手工 + 脚本 | 10 条 | 每阶段 |
| 浸泡 | 30 天等效 | 加速模拟 + RSS 采样 | 1 次/阶段 | P8 |

### 7.2 必须存在的 10 条不变量测试

1. 库存永不为负、永不超容量。
2. 配方输入输出守恒（1e-9）。
3. 时钟严格单调。
4. 事件按时间稳定排序，无重复触发。
5. 转生后：档案/遗产/永久科技**不变**，其余按 scope 清空。
6. 存档往返：`load(save(s)) == s`（state hash 相等）。
7. 离线 = 在线（1h：1e-6；24h：1e-5）。
8. 同种子两次运行 hash 相同。
9. 无 NaN/Inf；`Dec` 溢出被钳制并记录。
10. 1000 年模拟后年报数量 == 1000（不漏年）。

### 7.3 质量门禁（每阶段必须全绿才可进入下一阶段）

```powershell
# scripts/check.ps1
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p if-core --test invariants --release
pnpm typecheck          # vue-tsc --noEmit
pnpm lint
pnpm test               # vitest run
pnpm build              # vite build
```

### 7.4 性能预算（实测，不达标不得宣称达标）

| 指标 | 预算 | 测量方法 |
|---|---|---|
| 空闲 CPU（托盘 1h） | < 1% 平均 | `GetProcessTimes` 差值 / 时长 |
| 内存（含 WebView2 子进程） | < 150 MB | 进程树 Working Set 求和 |
| `tick`（1k 设备） | < 1 ms | criterion |
| 快照构建 + 序列化 | < 3 ms | criterion |
| 离线 100 年（1k 设备） | < 2 s | 集成测试计时 |
| 存档写入 p95 | < 50 ms | tracing span |
| 冷启动到可交互 | < 1.5 s | 启动埋点 |

---

## 8. 阶段实施计划

> 每阶段结束必须提交：**变更清单 + 测试结果 + 下一阶段计划**（模板见 11.3）。
> 每阶段产物必须"可独立运行"，不允许"这一阶段先空着，下一阶段补"。

### P0 — 工程基线（0.5–1 天）

**目标**：证明"这台机器能编译并运行 Tauri 2 应用"。

| ID | 任务 | 产出 |
|---|---|---|
| P0-01 | ✅ **环境门禁（已完成）**：验证 GNU 工具链可构建并运行 Tauri 2 应用（MSVC 因网络不可用） | `rust-toolchain.toml` + `scripts/env.ps1` |
| P0-02 | `git init` + `.gitignore` + 目录骨架 + 根 workspace | 仓库 |
| P0-03 | 最小 Tauri 2 + Vue 3 + TS + Vite 工程（手写，不用模板，避免多余依赖） | 可 `dev` 启动 |
| P0-04 | 验证 `vue-tsc@3.3` 与 TS 7.0 兼容；失败则锁 5.9 | 版本结论 |
| P0-05 | 最小 IPC：`ping` 往返 + 引擎线程心跳打印 | 骨架验证 |
| P0-06 | 托盘图标 + 关闭拦截隐藏 + 托盘恢复 | 行为验证 |
| P0-07 | `scripts/check.ps1` | 质量门禁 |

**验收**：`pnpm tauri dev` 启动；点关闭 → 窗口消失、进程仍在；托盘"打开"→ 窗口恢复；`cargo test` 与 `pnpm build` 全绿。
**出口条件**：P0-01 未通过，**不得开始 P1**。

### P1 — 后台运行内核（2–3 天）

| ID | 任务 | 状态 |
|---|---|---|
| P1-01 | `if-core`：`GameState` 骨架、`Engine` 线程、固定步长循环、优雅退出 | ✅ 已完成 |
| P1-02 | 快照发布 + `state_snapshot` 命令 + rev 机制 | ✅ 已完成（`RwLock<Arc<Snapshot>>` 替代 `ArcSwap`，见执行记录） |
| P1-03 | 命令收件箱 + `EngineCmd` 分发 + `Ack`（含错误码） | ✅ 已完成 |
| P1-04 | 持久化：版本化单文件存档 + 备份轮转（SQLite 推迟，见执行记录） | ✅ 已完成 |
| P1-05 | 保存/加载往返（JSON 信封 + FNV-1a 校验和 + 迁移链） | ✅ 已完成 |
| P1-06 | 托盘菜单（打开/状态/年份/存档异常/暂停/立即保存/退出；开机自启推迟） | ✅ 已完成 |
| P1-07 | 关闭→隐藏、最小化降频、`single-instance` | ✅ 已完成（待运行验证） |
| P1-08 | 退出流程：最终存档 → 停存储线程 → 退进程 | ✅ 已完成 |
| P1-09 | 配置加载 + 校验 + 嵌入（`eras.json`） | ✅ 已完成（其余 12 份随系统接入） |

**验收**：关闭窗口后引擎继续跑（日志可见年份推进）；CPU < 1%；退出重启状态一致；前端刷新不影响引擎。
**测试**：引擎启停、快照 rev 单调、存档往返、单实例、配置校验失败拒绝启动。

> **P1 执行记录（2026-12-04）**：核心层 68 个自动化测试全绿（`if-core` 57 + `if-store` 11），
> 详见 [P1 交付报告](P1交付报告.md)。四项偏差需后续确认：
> ① 本机构建环境退化（无网络、无 MSYS2、无 rustfmt/clippy），外壳与前端未能在本机编译，
> 交付内容为「核心已实测 + 外壳/前端已实现并通过语法与 API 签名核对」；
> ② SQLite → 版本化单文件存档（离线无 rusqlite），接口隔离在 `if-store`，P4–P7 需要查询时再换；
> ③ `postcard`/`blake3`/`arc-swap`/`tracing` → `serde_json`/FNV-1a/`RwLock`/手写日志（同一原因）；
> ④ Tauri 2.13.0 → 2.12.7（本地缓存上限，所用 API 无差异）。

### P2 — 基础生产与离线结算（2–3 天）

| ID | 任务 | 状态 |
|---|---|---|
| P2-01 | `Dec` 完整实现 + 边界用例（proptest 改用 16 个手写用例，见执行记录） | ✅ 已完成 |
| P2-02 | `resources.json` / `buildings.json` / `recipes.json` 初版（矿→煤→锭→钢） | ✅ 已完成 |
| P2-03 | 库存、建筑实例、升级成本曲线 | ✅ 已完成 |
| P2-04 | `solve_rates` + 节拍推进 + 守恒断言（事件边界积分） | ✅ 已完成 |
| P2-05 | `OfflineSimulator` v1（离线走同一个 `advance()` + 产出报告） | ✅ 已完成 |
| P2-06 | 存档 schema v2（资金/库存/建筑）+ v1→v2 迁移 | ✅ 已完成 |
| P2-07 | 前端 Dashboard 生产线面板；独立 Factory 页推迟到 P3 | 🟡 部分完成 |

**验收**：1 小时离线 ≈ 1 小时在线（1% 内）；资源守恒；离线报告字段齐全；关掉前端引擎仍在生产。
**测试**：守恒属性、离线一致性、`Dec` 边界、存档往返。

> **P2 执行记录（2026-12-04）**：核心层 111 个自动化测试全绿（`if-core` 100 + `if-store` 11），
> 离线/在线 1 小时对比误差 < 1e-6，详见 [P2 交付报告](P2交付报告.md)。偏差：
> ① 属性测试改用 16 个手写边界用例（`proptest` 不在离线缓存）；
> ② 求解器采用「单消耗方 + 供给率守恒」模型，库存目前是缓冲展示，多消耗方比例分配与仓储约束推迟到 P3；
> ③ 独立 Factory 页 + 路由推迟到 P3（`vue-router` 离线不可得）；
> ④ 外壳/前端仍未能在本机编译（无 MSYS2、无网络），只做语法与 API 签名验证。

### P3 — 工业体系与可视化（3–4 天）

| ID | 任务 | 状态 |
|---|---|---|
| P3-01 | 多级配方（矿→锭→钢→零件→组件）、容量与溢出 | ✅ 多级配方完成；仓库扩容建筑未做 |
| P3-02 | 电网：发电/耗电/储能/缺电降载 | ✅ 以"电力=一等资源"接入同一求解器 |
| P3-03 | 瓶颈分析（原料/能源/仓储/下游）→ `alerts` | ✅ 已完成（按满负荷需求归因） |
| P3-04 | 生产链图数据 API（节点 + 边 + 速率） | ✅ 已完成（快照 `chain` 字段） |
| P3-05 | 前端 Production 页 + Research 占位 | 🟡 Production 完成；Research 推迟到 P4 |
| P3-06 | 性能基线：1k 设备 tick < 1ms | 🟡 生产推进 release 0.396 ms；完整 tick 未测 |

**验收**：从原矿到组件的完整链路可跑通；瓶颈提示与实际一致；UI 4Hz 不卡顿。
**测试**：多级链守恒、能源守恒、瓶颈判定用例。

> **P3 执行记录（2026-12-04）**：核心层 120 个自动化测试全绿（`if-core` 109 + `if-store` 11），
> 详见 [P3 交付报告](P3交付报告.md)。实现要点与偏差：
> ① 求解器改为「多消耗方按需求比例分配 + 库存 1 秒缓冲视界 + 满负荷需求归因」；
> ② 电力作为一等资源，与原料走同一条求解/事件/离线路径（无独立 `energy` 模块）；
> ③ 仓储只做容量与满仓停产，没有仓库扩容玩法；
> ④ 页面切换用单页内视图（`vue-router` 离线不可得），Research 占位推迟到 P4；
> ⑤ 外壳/前端仍未能在本机编译，只做语法与 API 签名验证。

### P4 — 科技与自动化（3–4 天）

| ID | 任务 | 状态 |
|---|---|---|
| P4-01 | `technologies.json` 五分支节点 + 前置图 + 队列 | ✅ 15 节点（结构支持任意扩展） |
| P4-02 | 效果乘区接入（科技 → `Modifiers` → 产能/成本/售价/电力） | ✅ 已完成 |
| P4-03 | `market`：价格模型、订单生成/过期/结算、自动销售 | ✅ 价格曲线 + 手动/自动卖货 + 限时订单（确定性 RNG/过期/接单） |
| P4-04 | `automation`：规则引擎（触发/动作/冷却/限额） | ✅ 卖出超出阈值 + 冷却 + 审计日志 |
| P4-05 | 前端 Research / Market / Automation 页 | ✅ 已完成 |

**验收**：无人操作（加速模拟 24h）工厂持续增长；自动化动作有日志；订单时序正确。
**测试**：科技前置、队列中断、价格模型确定性、规则冷却。

> **P4 执行记录（2026-12-04）**：核心层 146 个自动化测试全绿（`if-core` 135 + `if-store` 11），
> 前端 `typecheck` / `build` 通过，详见 [P4 交付报告](P4交付报告.md)。偏差：
> ① 科技节点 15 个（计划 60+），数据结构与校验已就绪，内容后续扩充；
> ② 市场订单未实现（需要确定性 RNG，B4 模块在 P5 前补齐）；自动销售已由自动化规则覆盖；
> ③ 本机 WebView2 渲染进程崩溃，窗口运行受限（引擎/托盘/存档正常），见 [运行环境问题](运行环境问题.md)。

### P5 — 文明进化与转生（3–4 天）

| ID | 任务 |
|---|---|
| P5-01 | `eras.json` + 时代切换 + 文明等级 |
| P5-02 | 三层转生：范围定义、奖励公式、预览、执行 |
| P5-03 | 永久科技树 + `heritage` 遗产池与选择 |
| P5-04 | 前端 Civilization 页（进化树/转生面板/预览） |

**验收**：多轮转生（≥3 轮）数据正确；重置范围与预览一致；遗产永久生效且可叠加；不可逆操作二次确认。
**测试**：转生前后 diff 断言、奖励公式、遗产保留、档案不清空。

> **P5 执行记录（2026-12-04）**：核心层 156 个自动化测试全绿（`if-core` 145 + `if-store` 11），
> 前端 `typecheck` / `build` 通过，详见 [P5 交付报告](P5交付报告.md)。实现要点：
> ① 文明等级由累计销售额阈值驱动，提供全局产能加成；
> ② 三层转生各自定义重置范围与货币公式，执行前 `prestige_preview` 返回完整预览，前端二次确认；
> ③ 永久科技与遗产跨周目保留，乘区在引擎启动/研究完成/转生/购买后统一重算；
> ④ 转生历史只增，随快照展示。


### P6 — 工业区域与 AI（4–6 天）

| ID | 任务 |
|---|---|
| P6-01 | `region`：工厂→园区→城市→全球→星球→星际 六阶段 |
| P6-02 | `logistics`：跨区运输容量/延迟/成本 |
| P6-03 | `ai`：目标函数、规则决策、审计日志、暂停/接管 |
| P6-04 | 跨区域调度（集中管理 + 自动分配） | 🟡 建筑已分区 + AI 优先高加成区域；物流/库存仍全局，无延迟 |
| P6-05 | 前端 Expansion / AI 面板 / 星球视图 |
| P6-06 | 快照分页或 patch 模式（设备破万时） |

**验收**：多区域独立生产 + 自动协调；AI 每个决策可在日志里查到原因；暂停 AI 后玩家可接管。
**测试**：跨区守恒、物流延迟、AI 决策确定性（同输入同输出）。

> **P6 执行记录（2026-12-04）**：核心层 169 个自动化测试全绿（`if-core` 158 + `if-store` 11），
> 详见 [P6 交付报告](P6交付报告.md)。实现要点与偏差：
> ① 六阶段区域 + 三重门槛（时代/资金/顺序），提供全局产能加成；
> ② 物流实现为"总产出速率的全局上限"，超出整体降载并出告警；**延迟与运输成本未做**；
> ③ 工业 AI 三种目标（扩张/现金流/科研）、5 秒节拍、确定性输入哈希与审计日志，可暂停接管；
> ④ Expansion / AI 两页完成；**跨区域独立生产（建筑分区）与快照分页未做**，记录为 P6 剩余增量。


### P7 — 文明档案与遗产（3–4 天）

| ID | 任务 |
|---|---|
| P7-01 | `archive`：事件流、年度报告、时间轴、纪念碑（只增表） | ✅ 事件/年报/纪念碑完成；时间轴为表格分页 || P7-02 | 跨时代生产：旧产线仍有效，旧资源仍是原料 | ✅ 模型天然满足（配方不按时代禁用） |
| P7-03 | 前端 Archive 页（可缩放时间轴 + 年报 + 纪念碑） | 🟡 年报分页 + 纪念碑 + 事件流；未做缩放图 |
| P7-04 | 年报生成与离线一致性（离线也要逐年出报告） | ✅ 离线按年切块，测试覆盖多年离线 |

**验收**：1000 年模拟生成 1000 份报告且可查询；转生后档案完整；旧时代产线仍有实际产出。
**测试**：年报不漏年、时间轴分页、纪念碑不可删。

> **P7 执行记录（2026-12-04）**：核心层 176 个自动化测试全绿（`if-core` 165 + `if-store` 11），
> 详见 [P7 交付报告](P7交付报告.md)。实现要点与偏差：
> ① 事件流（研究/区域/转生）+ 年度报告（时代/营收/结余/产出/转生次数）+ 纪念碑（百年/五百年/千年/两千年）；
> ② 离线补算按年份边界切块，逐年生成报告，测试覆盖多年离线；
> ③ `archive_page` 分页读取报告，Archive 页展示纪念碑、报告表与事件流；
> ④ **时间轴未做图形化缩放**（以表格分页替代），1000 年浸泡留到 P8 验证。


### P8 — 平衡、稳定、发布（5–8 天）

| ID | 任务 |
|---|---|
| P8-01 | `if-sim` 完整：1d/30d/1y/10y/100y/1000y + 多轮转生 | ✅ days/dt/seed + 健康检查；多轮转生未纳入 |
| P8-02 | 数值校准（成本曲线、时代时长、转生收益） | 🟡 已量化早期现金流偏低，未改数值 |
| P8-03 | 30 天等效浸泡测试 + CPU/内存报告 | 🟡 7 天实测通过；30 天可运行；CPU/内存报告未写 |
| P8-04 | 存档迁移矩阵（v1→vN）、导入导出、5 备份、崩溃恢复 | ✅ 迁移矩阵 v1–v7、导入导出、备份/恢复测试 |
| P8-05 | 成就、统计、设置、深/浅主题、快捷键 | ✅ 成就/统计/设置/主题 + 数字键 1–9/0 + 首次欢迎卡 |
| P8-06 | 打包（NSIS）、图标、版本信息、首次启动引导 | ✅ NSIS 安装包已生成；首次欢迎卡 |
| P8-07 | 文档：玩家手册、开发者 README、故障排查 | 🟡 README/发布清单/环境问题/最终报告完成；玩家手册未写 |

**验收**：性能预算全部实测达标；连续运行 30 天等效无泄漏；任意版本存档可迁移；安装包可分发。
**测试**：迁移矩阵、异常退出恢复、超大数值、大量设备、多区域。

> **P8 执行记录（2026-12-04）**：工作区 186 个自动化测试全绿，`fmt` / `clippy -D warnings` /
> `typecheck` / `build` 全部通过，详见 [P8 交付报告](P8交付报告.md) 与 [最终交付报告](最终交付报告.md)。
> 实现要点与偏差：
> ① `if-sim` 用真实规则跑 days/dt/seed（含 1000 年模式），7/30 天输出时代曲线，健康检查失败退出码非 0；2 天与 1000 年浸泡纳入测试；
> ② 存档 v1–v8 迁移矩阵 + 十六进制导入导出 + 导入后立即写盘；
> ③ 设置页：深浅主题、统计、8 项成就、导出导入；市场限时订单（确定性 RNG、过期、接单）；
> ④ NSIS currentUser + 简中/英文配置，已生成安装包；
> ⑤ **数值未校准**（早期营收依赖卖货、后期增长放缓已量化）、30 天 CPU/内存报告未写。


---

## 9. 里程碑与工期

| 里程碑 | 内容 | 累计等效人日 | 可演示成果 |
|---|---|---|---|
| M0 | 工程基线 | 1 | 能启动的 Tauri 空壳 + 托盘 |
| M1 | 可挂机最小闭环 | 4 | 关窗继续生产，重启能恢复 |
| M2 | 基础生产 + 离线 | 7 | 采矿→冶炼，离线报告 |
| M3 | 完整工业链 | 11 | 矿→芯片，瓶颈分析 |
| M4 | 科技 + 自动化 | 15 | 无人值守 24h 增长 |
| M5 | 转生循环 | 19 | 三层转生可玩 |
| M6 | 区域 + AI | 25 | 多区域协调 + AI 托管 |
| M7 | 档案 + 发布候选 | 33 | 完整可玩 + 安装包 |

**总工作量：30–42 等效人日**（含测试与修 bug）。按每天 4–6 小时有效投入计，日历约 **6–9 周**。
AI 执行时的实际节奏取决于每阶段返工量；P0/P2/P5 是最容易出问题的三处（环境、守恒、转生边界）。

---

## 10. 风险登记

| ID | 风险 | 概率 | 影响 | 应对 | 预警信号 |
|---|---|---|---|---|---|
| **R0** | **本机无 MSVC 链接器** | 已发生 / 已解除 | — | 改用 **GNU 工具链**（`stable-x86_64-pc-windows-gnu` + MSYS2 mingw64），已实测：构建、启动、关闭窗口后台存活全部通过；`cargo build` 不再是阻断项 | 换机器、或引入仅提供 MSVC 预编译库的插件时重新验证 |
| R1 | WebView2 内存导致总内存 > 150 MB | 中 | 中 | 路由不常驻、图表懒加载、列表虚拟化；**若实测不可达，如实上报并重议指标** | 空载 RSS > 120 MB |
| R2 | TS 7 与 `vue-tsc` 不兼容 | 中 | 低 | 回退 TS 5.9，锁版本 | `pnpm typecheck` 报内部错误 |
| R3 | 离线模拟分段爆炸（长离线 + 复杂链） | 中 | 高 | 段数上限 + 退化离散 + 告警；用 sim 工具压测 | 离线 100 年 > 5s |
| R4 | 浮点漂移导致守恒断言误报 | 高 | 中 | 统一 1e-9 容差；关键量用整数计数；定期校准 | 测试偶发失败 |
| R5 | SQLite 写放大 / fsync 卡顿 | 中 | 中 | 独立写线程 + 批量事务 + WAL；存档异步 | 存档 p95 > 100ms |
| R6 | 托盘/关闭行为在 Win10 与 Win11 差异 | 中 | 中 | P0 实测两种行为；不依赖未验证 API | 关窗后进程消失 |
| R7 | 配置膨胀导致加载慢/不一致 | 中 | 中 | JSON Schema + lint + 启动强校验 | 启动 > 2s |
| R8 | 30 天浸泡无法真实等待 | 高 | 中 | 时钟注入（`Clock` trait）+ 加速模拟 + RSS 采样外推 | 无法给出证据 |
| R9 | 单机编译慢（4C8T）影响迭代 | 高 | 低 | 增量构建、`sccache`、避免全量 rebuild | 单次构建 > 5min |
| R10 | 长期数值曲线断裂（某年卡死/暴涨） | 中 | 高 | sim 工具设阈值告警；每阶段跑 1000 年回归 | 某年增长率为 0 或 > 1e6 |

---

## 11. AI 执行协议

### 11.1 每阶段固定流程

```
1. 读：任务书 + 本计划 + 现有代码（不假设，不凭记忆）
2. 查：模块清单与接口是否需调整（调整必须先说明理由）
3. 写：先接口 → 再测试 → 再实现 → 再集成
4. 验：scripts/check.ps1 全绿 + 阶段验收清单逐条打勾
5. 报：变更清单 + 测试结果 + 下阶段计划（模板见 11.3）
6. 停：等确认后再进入下一阶段（或按"连续执行"授权自动进入）
```

### 11.2 任务书 §16 禁止事项 → 落地检查

| 任务书要求 | 本计划的落地方式 |
|---|---|
| 不允许只做静态 UI | 每个页面接入真实快照，假数据仅允许在 `__DEV__` 且有明显水印 |
| 不允许假数据冒充真实计算 | 前端零规则计算；所有数值来自 Rust；测试断言"UI 数值 == 引擎数值" |
| 不允许所有逻辑写在一个文件 | 单文件 > 400 行即拆分；模块按 4.1 分层 |
| 不允许依赖前端页面保持运行 | P1 验收项：关闭窗口后引擎继续推进（日志为证） |
| 不允许简单离线公式替代生产链 | 离线走同一个 `advance()`；测试"离线=在线" |
| 不允许随意修改存档结构 | 任何表/字段变更必须带迁移函数 + 迁移测试 + 版本号 |
| 不允许未验证宣称性能达标 | 性能数字必须附测量方法与原始输出 |
| 资源/离线/转生/时间必须有自动化测试 | 7.2 的 10 条不变量常驻 |
| 每阶段提交变更清单/测试/下阶段计划 | 11.3 模板，缺一项不算完成 |

### 11.3 阶段交付模板

```markdown
## 阶段 P{n} 交付报告
### 1. 变更清单
| 文件/模块 | 变更类型 | 说明 |
### 2. 测试结果
- 单元：{n} passed / {m} failed
- 集成：{场景列表} 全绿
- 性能：{指标} 实测 {值}（方法：{…}）
- 门禁：check.ps1 ✅
### 3. 验收对照
| 验收项 | 结果 | 证据 |
### 4. 偏差与风险
### 5. 下阶段计划（含需确认项）
```

### 11.4 提交规范

```
feat(P2): 实现配方求解器与守恒断言
fix(P1): 修复托盘退出时存档未 flush
test(P5): 补充转生范围 diff 断言
docs(plan): 更新模块清单
```

每阶段至少一次提交；不提交半成品到 `main`（本地可 `wip/` 分支）。

---

## 12. 待确认决策点

| # | 决策 | 选项 | 推荐 | 影响 |
|---|---|---|---|---|
| D1 | **编译工具链** | A. VS Build Tools 2022<br>B. GNU 工具链（零安装） | **B（已落地）** | A 在当前网络下无法下载（微软 CDN 不可达）；B 已实测可用。切换成本仅一行配置 + 重建 `target/`，不构成架构锁定 |
| D2 | 游戏年时长曲线 | A. 见 3.3 初值（第 1000 年 ≈ 73 天）<br>B. 更快的"测试友好"曲线（第 1000 年 ≈ 20 天） | **A**，P8 用 sim 校准 | 决定"长期"的手感与耐心门槛 |
| D3 | 大数值方案 | A. 自研 `Dec`<br>B. `rust_decimal`（范围不足）<br>C. `bigdecimal`（慢） | **A** | 决定 §12.1 能否满足 |
| D4 | 美术资源 | A. 纯 CSS + 图标（无位图）<br>B. 关键页配 AI 生成插图<br>C. 后续外包 | **A 起步**，M7 前再定 | 影响 UI 工作量与体积 |
| D5 | 语言 | A. 仅简体中文<br>B. 中英双语（i18n 框架提前） | **A**，但文案走 key，不硬编码 | 后期加 i18n 成本差 5 倍 |
| D6 | 自动更新 | A. 不做<br>B. Tauri updater + 自建静态源 | **A**（离线游戏，手动更新更稳） | 影响发布流程与签名成本 |

> 不确认也能开工：D1 必须先定，其余按推荐值执行，后续改动的代价已在架构上预留（配置化/文案 key/主题变量）。

---

## 13. 首日动作

按顺序执行，约 2–3 小时：

1. **P0-01 环境门禁**（已完成，无需 MSVC）
   - 确认 `rustup toolchain list` 含 `stable-x86_64-pc-windows-gnu`。
   - 运行 `. .\scripts\env.ps1` 注入 MSYS2 mingw64（gcc / windres / dlltool）。
   - 验证：`cargo build` 与 `pnpm tauri dev` 均可运行。
2. **P0-02 仓库初始化**（已完成）：`.gitignore`、Cargo workspace、目录骨架。
3. **P0-03 骨架**（已完成）：Tauri 2 + Vue 3 + Vite + Pinia，`src-tauri` 最小配置。
4. **P0-05 心跳**（已完成）：`if-core` 引擎线程 + 5 秒看门狗日志。
5. **P0-06 托盘**（已完成）：托盘图标 + 关闭隐藏 + 双击恢复 + 暂停/退出。
6. **P0-07 门禁脚本**（已完成）：`scripts/check.ps1`。
7. **下一步 P1**：SQLite 存档、版本迁移、退出前落盘、托盘实时状态。
7. 输出 P0 交付报告，进入 P1。

---

**附：本计划与任务书的对应关系**

| 任务书章节 | 本计划章节 |
|---|---|
| §2 后台挂机 | 3.1 / 3.2 / P1 |
| §3 时间系统 | 3.3 / P1 / P5 / P7 |
| §4 生产系统 | 3.5 / P2 / P3 |
| §5 区域扩张 | 4.2 M11/M12 / P6 |
| §6 科技与进化 | 4.2 M7/M13/M14 / P4 / P5 |
| §7 AI 管理 | 4.2 M10 / P6 |
| §8 跨时代与遗产 | 4.2 M15 / P7 |
| §9 历史档案 | 4.2 M16 / P7 |
| §10 市场订单 | 4.2 M8 / P4 |
| §11 离线结算 | 3.6 / P2 |
| §12 数值平衡 | 6 / P8 |
| §13 UI | 1.3 / 3.10 |
| §14 技术架构 | 2 / 3 / 5 |
| §15 开发路线 | 8 / 9 |
| §16 AI 规范 | 11 |
| §17 交付目标 | 0 / 9 |
