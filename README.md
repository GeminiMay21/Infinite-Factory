# Infinite Factory ｜ 无限工厂

一款 **Windows 桌面端、长期运行、工业文明进化型挂机增量游戏**。
玩家从一座简陋的小工厂起步，用游戏时间走过数百上千年，把单厂扩张为跨星球的工业网络。

> 当前状态：**P5 完成（文明与转生）**。核心层 156 个测试全绿，前端 `typecheck` / `build` 通过；
> 本机 WebView2 渲染进程崩溃导致窗口无法显示，引擎/托盘/存档正常，详见
> [运行环境问题](docs/运行环境问题.md) 与 [P5 交付报告](docs/P5交付报告.md)。
> 已有：独立引擎线程、配置化日历、版本化存档、离线生产结算、四级产业链、电力约束、
> 比例分配、瓶颈告警、生产链图、市场与价格衰减、科技树与乘区、自动化规则、
> 文明等级、三层转生、永久科技与遗产、六页界面。

## 文档

| 文档 | 说明 |
|---|---|
| [任务书](docs/任务书.md) | 完整需求：17 章，从定位到交付目标 |
| [AI 开发计划](docs/AI开发计划.md) | 架构分析、模块清单、数据接口、8 阶段计划、风险与验收标准 |
| [P1 交付报告](docs/P1交付报告.md) | 后台运行内核：变更、测试、偏差与环境说明 |
| [P2 交付报告](docs/P2交付报告.md) | 基础生产与离线结算：求解器、守恒、离线一致性 |
| [P3 交付报告](docs/P3交付报告.md) | 工业体系：多级配方、电力、比例分配、瓶颈与链图 |
| [P4 交付报告](docs/P4交付报告.md) | 科技树、效果乘区、市场价格、自动化规则与三页 UI |
| [P5 交付报告](docs/P5交付报告.md) | 文明等级、三层转生、永久科技与遗产 |
| [运行环境问题](docs/运行环境问题.md) | WebView2 崩溃的排查记录与结论 |
| [UI 参考图](docs/无限工厂：工业文明进化仪表盘.png) | 深色工业风仪表盘，作为视觉与信息架构基准 |

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面外壳 | Tauri 2（WebView2） |
| 前端 | Vue 3 + TypeScript + Vite + Pinia |
| 游戏核心 | Rust（独立引擎线程，不依赖前端存活） |
| 持久化 | 版本化单文件存档（JSON 载荷 + 校验和 + 原子替换 + 备份轮转）；SQLite 推迟到需要查询/分页的 P4–P7，见偏差说明 |

## 开发前置

| 依赖 | 版本 | 说明 |
|---|---|---|
| Rust | 1.100+ | 默认 `stable-x86_64-pc-windows-msvc`（已写入 `rust-toolchain.toml`） |
| Visual Studio Build Tools | 2022+ | 勾选「使用 C++ 的桌面开发」：提供 `link.exe`、`rc.exe` 与 Windows SDK |
| Node.js | 24+ | |
| pnpm | 10+ | 可用 `corepack`；仓库已声明 `packageManager: pnpm@10.33.4` |

> **工具链已于 2026-12-04 切回 MSVC。** MSVC 自带链接器与 `rc.exe`（资源编译），
> 不再需要 MSYS2 / mingw64。`scripts/env.ps1` 会自动检测并校验 MSVC 安装。
>
> 如仍想用 GNU 工具链：改 `rust-toolchain.toml` 为 `stable-x86_64-pc-windows-gnu`，
> 安装 MSYS2 mingw64（提供 `gcc` / `as` / `windres` / `dlltool`），再用 `env.ps1 -Gnu`。

## 快速开始

```powershell
pnpm install                    # 前端依赖（没有 pnpm 时用 corepack pnpm install）
. .\scripts\env.ps1             # 校验 MSVC，并把 npm 全局 bin（pnpm）注入当前会话 PATH
pnpm tauri dev                  # 开发模式（或 .\scripts\dev.ps1）
```

调试时可以把玩家数据目录指到仓库内，避免污染 `%APPDATA%`：

```powershell
$env:IF_DATA_DIR = "E:\Pandorabox\Infinite-Factory\target\dev-data"
pnpm tauri dev
```

构建可发布的单文件程序：

```powershell
pnpm build                                          # 先产出 dist/
pnpm tauri build                                    # NSIS 安装包（推荐）
cargo build --release --features custom-protocol    # 或只出 exe
```

> `custom-protocol` 不能省：Tauri 2 用它区分「加载 devUrl」与「内嵌 dist」。
> 用 `pnpm tauri build` 时 CLI 会自动加；直接 `cargo build` 必须手动加。

质量门禁（提交前必须全绿）：

```powershell
.\scripts\check.ps1             # fmt + clippy + test + typecheck + build（默认联网）
.\scripts\check.ps1 -Offline    # 只用本地 cargo 缓存
.\scripts\verify-background.ps1 # 关窗后引擎仍运行的实证
```

> 门禁需要 `rustfmt` 与 `clippy`：`rustup component add rustfmt clippy`。

## 常见问题

| 现象 | 处理 |
|---|---|
| `link.exe not found` | 确认 VS Build Tools 勾选了「使用 C++ 的桌面开发」，然后重开终端 |
| `rc.exe not found` | 缺少 Windows SDK：在 VS Installer 里补装「Windows 10/11 SDK」 |
| `pnpm` 不在 PATH | `. .\scripts\env.ps1`（注入全局 bin），或直接用 `corepack pnpm` |
| 窗口白屏 | 开发模式需要 `pnpm dev` 在 1420 端口；发布构建需要先 `pnpm build` 且带 `custom-protocol` |
| 启动即崩、`拒绝访问 (os error 5)` | **UAC 必须启用**：WebView2 不支持在管理员完整性级别运行。检查 `EnableLUA=1`，改完需重启 |

## 项目结构

```
crates/if-core/     纯逻辑：配置、分段日历、Defs、Dec 大数、库存与建筑、生产求解、
                    瓶颈分析与链图、离线补算、存档编解码、引擎线程
crates/if-store/    持久化：原子落盘、备份轮转、损坏回滚、独立存储线程
src-tauri/          Tauri 外壳：窗口、托盘、生命周期、IPC、文件日志
src/                Vue 前端：API 层、Pinia store、总览页、生产链页
assets/config/      eras / resources / buildings / recipes（其余随系统逐个接入）
scripts/            env.ps1（工具链）/ check.ps1（门禁）/ dev.ps1（启动）
target/             构建产物（含测试临时目录，已 gitignore）
```

## 已实现能力

### P0 · 工程基线

- 引擎跑在独立线程（`if-engine`），固定节拍推进游戏时间，与 UI 完全解耦
- 快照通过 `rev` 版本号推送，未变化不重绘
- 关闭窗口 = 隐藏到托盘，引擎继续运行
- 托盘：打开主界面 / 运行状态 / 暂停·恢复 / 完全退出
- 窗口失焦与隐藏自动降频（250ms → 1000ms）

### P1 · 后台运行内核

- **配置驱动日历**：`assets/config/eras.json` 定义 6 个时代与分段年长，启动强校验（版本、单调、
  引用完整性、序号连续），校验失败拒绝启动并列出全部错误
- **版本化存档**：魔数 + 信封版本 + 状态 schema 版本 + 配置版本 + 校验和；载荷 JSON 可人眼检查；
  迁移函数链就位（当前 schema v1）
- **原子落盘**：`write tmp → fsync → rename`，写前备份旧档并轮转保留 5 份；
  主档损坏自动回退最近可用备份，并在启动报告里说明
- **离线补算**：按墙钟差折算游戏时间，30 天上限、时间回拨检测、可疑跳跃标记；
  暂停期间不推进；补算结果随快照下发给 UI
- **自动存档**：前台 60s / 后台 300s；手动存档只投递不阻塞引擎；退出前同步落盘后才退进程
- **独立存储线程**：引擎通过 `SaveSink` 投递，永不碰磁盘；存档状态投影进快照
- **托盘实时状态**：`运行中/已暂停 · 第 N 年 · 时代 · 存档异常`，每 5 秒刷新
- **倍率切换**：1/2/5/10（白名单），非法值拒绝并返回 `E_INVALID`
- **单实例**：第二个实例启动时激活已有窗口后退出
- **文件日志**：`<数据目录>/logs/app.log`，4 MB 切分，保留 5 份

### P2 · 基础生产与离线结算

- **`Dec` 大数**：f64 尾数 + i32 指数，饱和溢出、字符串序列化；前端只收格式化字符串
- **配置驱动定义**：资源 / 建筑 / 配方三份 JSON，启动校验 id 唯一、引用存在、数值合法、配方图无环
- **生产求解器**：按拓扑序算速率 `min(产能, 上游供给/输入量, 仓储余量)`，按事件边界积分
- **守恒账本**：每次推进记录产出/消耗/浪费；配方输入输出按循环数严格成比例
- **离线 = 在线**：`catch_up_factory()` 补时间后把同一批游戏秒交给同一个 `advance()`；
  1 小时对比误差 < 1e-6，离线产出写入启动报告
- **建造/升级/启停**：成本曲线 `base × ratio^n`，资源与资金不足返回 `E_FUNDS`/`E_MATERIAL`，
  上限返回 `E_CAPACITY`；失败不改状态
- **存档 schema v2**：新增资金、库存、建筑；带 v1 → v2 真实迁移函数

### P3 · 工业体系与可视化

- **四级产业链**：铁矿/煤炭 → 铁锭 → 钢材 → 机械零件 → 精密组件；共 7 种资源、8 座建筑、8 条配方
- **电力是一等资源**：风电/煤电产出，冶炼、炼钢、零件、组件消耗，与原料共用同一套求解与事件推进
- **多消耗方比例分配**：同一种资源被多条产线争用时按需求等比降载，结果确定、可测试
- **库存缓冲视界**：上游满仓停产时下游仍可消耗库存 1 秒的用量，不会一起停摆
- **瓶颈告警**：电力不足（error）、原料不足、仓储已满、设备闲置、未建造（info），归因来自求解器真实限速
- **生产链图 API**：快照下发节点（资源/配方）与带流量的边，前端渲染速率表
- **性能**：1000 个建筑实例的生产推进 release 实测 0.396 ms/拍

### P4 · 进行中（最小切片）

- **手动市场**：按 `resources.json` 的基础价值把资源全部卖出换资金，
  闭合「生产 → 卖钱 → 扩建」循环；价格曲线、订单与自动销售尚未实现
- 卖价与数量校验全部在 Rust 侧：未知资源 `E_INVALID`、库存不足 `E_MATERIAL`，失败不改状态

### P4 · 科技与自动化

- **科技树**：5 分支 15 节点，前置 DAG 校验；研究队列按游戏时间推进，离线同样生效
- **效果乘区**：产能、电力、成本、售价四类加算乘区，研究完成即重算并缓存
- **市场价格**：基础价值 × 科技乘区 ÷（1 + 累计卖出/衰减尺度），支持手动与自动化卖货
- **自动化规则**：资源超过阈值时卖出超出部分，带冷却与最近 30 条审计日志
- **五页界面**：总览 / 生产链 / 科技 / 市场 / 自动化（单页内切换，无路由依赖）

### 存档格式

```
偏移  长度  字段
0     8     magic = "IFSAVE01"
8     2     信封格式版本
10    2     保留
12    4     游戏状态 schema 版本（当前 v2）
16    4     配置版本
20    8     保存时间（Unix 毫秒）
28    4     载荷长度
32    8     载荷校验和（FNV-1a 64）
40    n     载荷（UTF-8 JSON 的 GameState）
```

## 下一步

**P5 · 文明进化与转生**：时代切换与文明等级、三层转生（范围/奖励/预览/执行）、
永久科技与遗产池、Civilization 页面。
