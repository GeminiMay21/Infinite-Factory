# Infinite Factory ｜ 无限工厂

一款 **Windows 桌面端、长期运行、工业文明进化型挂机增量游戏**。
玩家从一座简陋的小工厂起步，用游戏时间走过数百上千年，把单厂扩张为跨星球的工业网络。

> 当前状态：**P1 · 后台运行内核已完成**（核心层全绿；外壳/前端因本机构建环境退化未能重新编译，详见 [P1 交付报告](docs/P1交付报告.md)）。
> 已有：独立引擎线程、配置化分段日历、版本化存档（原子落盘 + 备份回滚 + 校验和）、
> 离线补算、自动/退出存档、托盘实时状态、可切换倍率、单实例。
> 尚无玩法数值——资源/设备/配方从 P2 开始。

## 文档

| 文档 | 说明 |
|---|---|
| [任务书](docs/任务书.md) | 完整需求：17 章，从定位到交付目标 |
| [AI 开发计划](docs/AI开发计划.md) | 架构分析、模块清单、数据接口、8 阶段计划、风险与验收标准 |
| [P1 交付报告](docs/P1交付报告.md) | 本阶段变更清单、测试结果、验收对照、偏差与环境说明 |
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
| Rust | 1.99+ | **GNU 工具链** `stable-x86_64-pc-windows-gnu` |
| MSYS2 | mingw64 | 提供 `gcc` / `as` / `windres` / `dlltool` —— 外壳构建必需 |
| Node.js | 24+ | |
| pnpm | 10+ | |

> **不需要 Visual Studio / MSVC。** 本项目走 GNU 工具链。
> `if-core` / `if-store` 两个纯 Rust crate 用 rustup 自带的 self-contained 链接器即可编译与测试；
> 但 **Tauri 外壳** 需要 MSYS2 的 `as.exe`（GNU `dlltool` 生成导入库时调用）与 `windres.exe`
> （`tauri-build` 编译应用资源），缺一不可。

## 快速开始

```powershell
pnpm install                    # 前端依赖
. .\scripts\env.ps1             # 注入 MSYS2 mingw64（as / windres / gcc）
pnpm tauri dev                  # 开发模式（或 .\scripts\dev.ps1）
```

调试时可以把玩家数据目录指到仓库内，避免污染 `%APPDATA%`：

```powershell
$env:IF_DATA_DIR = "E:\Pandorabox\Infinite-Factory\target\dev-data"
pnpm tauri dev
```

构建可发布的单文件程序：

```powershell
pnpm build                                                    # 先产出 dist/
cargo build --release --features custom-protocol              # 产物 target\release\infinite-factory.exe
```

> `custom-protocol` 不能省：Tauri 2 用它区分「加载 devUrl」与「内嵌 dist」。
> 用 `pnpm tauri build` 时 CLI 会自动加；直接 `cargo build` 必须手动加。

质量门禁（提交前必须全绿）：

```powershell
.\scripts\check.ps1             # fmt + clippy + test + typecheck + build
.\scripts\verify-background.ps1 # 关窗后引擎仍运行的实证
```

> 门禁需要 `rustfmt` 与 `clippy` 组件：
> `rustup component add rustfmt clippy --toolchain stable-x86_64-pc-windows-gnu`。
> 网络受限时 cargo 默认走 `--offline`（本地缓存）；需要联网时加 `-Online`。

## 项目结构

```
crates/if-core/     纯逻辑：配置、分段日历、状态、存档编解码、离线补算、引擎线程
crates/if-store/    持久化：原子落盘、备份轮转、损坏回滚、独立存储线程
src-tauri/          Tauri 外壳：窗口、托盘、生命周期、IPC、文件日志
src/                Vue 前端：API 层、Pinia store、仪表盘
assets/config/      13 个 JSON 配置（P1 已接入 eras.json，其余随系统逐个接入）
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

### 存档格式

```
偏移  长度  字段
0     8     magic = "IFSAVE01"
8     2     信封格式版本
10    2     保留
12    4     游戏状态 schema 版本
16    4     配置版本
20    8     保存时间（Unix 毫秒）
28    4     载荷长度
32    8     载荷校验和（FNV-1a 64）
40    n     载荷（UTF-8 JSON 的 GameState）
```

## 下一步

**P2 · 基础生产与离线结算**：`Dec` 大数、资源库存、建筑与配方求解器、离线按生产链结算、
Dashboard/Factory 两页接入真实数据。
