# Infinite Factory ｜ 无限工厂

一款 **Windows 桌面端、长期运行、工业文明进化型挂机增量游戏**。
玩家从一座简陋的小工厂起步，用游戏时间走过数百上千年，把单厂扩张为跨星球的工业网络。

> 当前状态：**P0 工程基线已完成**。Tauri 外壳、独立 Rust 引擎线程、托盘、关闭隐藏、IPC 全链路打通。
> 尚未接入资源/生产/科技等玩法数值——那些从 P2 开始。

## 文档

| 文档 | 说明 |
|---|---|
| [任务书](docs/任务书.md) | 完整需求：17 章，从定位到交付目标 |
| [AI 开发计划](docs/AI开发计划.md) | 架构分析、模块清单、数据接口、8 阶段计划、风险与验收标准 |
| [UI 参考图](docs/无限工厂：工业文明进化仪表盘.png) | 深色工业风仪表盘，作为视觉与信息架构基准 |

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面外壳 | Tauri 2（WebView2） |
| 前端 | Vue 3 + TypeScript + Vite + Pinia |
| 游戏核心 | Rust（独立引擎线程，不依赖前端存活） |
| 持久化 | SQLite（P1 接入，WAL + 多存档 + 备份 + 版本迁移） |

## 开发前置

| 依赖 | 版本 | 说明 |
|---|---|---|
| Rust | 1.100+ | **GNU 工具链** `stable-x86_64-pc-windows-gnu` |
| MSYS2 | mingw64 | 提供 `gcc` / `windres` / `dlltool` |
| Node.js | 24+ | |
| pnpm | 10+ | |

> **不需要 Visual Studio / MSVC。** 本项目走 GNU 工具链：产物依赖 `WebView2Loader.dll`，
> `tauri-build` 会自动把它拷到可执行文件旁边。详见 [开发计划 R0](docs/AI开发计划.md#10-风险登记)。

## 快速开始

```powershell
pnpm install                    # 前端依赖
. .\scripts\env.ps1             # 注入 MSYS2 mingw64（gcc / windres）
pnpm tauri dev                  # 开发模式（或 .\scripts\dev.ps1）
```

构建可发布的单文件程序：

```powershell
pnpm build                                                    # 先产出 dist/
cargo build --release --features custom-protocol              # 产物 target\release\infinite-factory.exe
```

> `custom-protocol` 不能省：Tauri 2 用它区分「加载 devUrl」与「内嵌 dist」。
> 用 `pnpm tauri build` 时 CLI 会自动加；直接 `cargo build` 必须手动加，否则窗口会去连 `localhost:1420`。
> 运行前请确保 `WebView2Loader.dll` 与 exe 同目录（`tauri-build` 会自动拷贝）。

质量门禁（提交前必须全绿）：

```powershell
.\scripts\check.ps1             # fmt + clippy + test + typecheck + build
.\scripts\verify-background.ps1 # 关窗后引擎仍运行的实证

```

> 网络受限时 cargo 默认走 `--offline`（本地缓存）。需要联网时加 `-Online`。

## 项目结构

```
crates/if-core/   纯逻辑：时钟、状态、快照、引擎线程（不依赖 Tauri）
src-tauri/        Tauri 外壳：窗口、托盘、IPC 命令
src/              Vue 前端：API 层、Pinia store、视图
scripts/          env.ps1（工具链）/ check.ps1（门禁）/ dev.ps1（启动）
assets/config/    13 个 JSON 配置（P1 起接入）
```

## 已实现的 P0 能力

- 引擎跑在独立线程（`if-engine`），固定节拍推进游戏时间，与 UI 完全解耦
- 快照通过 `rev` 版本号推送给前端，未变化不重绘
- 关闭窗口 = 隐藏到托盘，引擎继续运行（5 秒一次心跳日志可验证）
- 托盘：打开主界面 / 运行状态 / 暂停·恢复 / 完全退出
- 窗口失焦与隐藏自动降频（250ms → 1000ms）
- 前端展示真实引擎指标，不造假数据

## 下一步

**P1 · 后台运行内核**：SQLite 存档、版本化迁移、退出前落盘、托盘实时状态。
