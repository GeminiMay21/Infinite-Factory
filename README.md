# Infinite Factory ｜ 无限工厂

一款 **Windows 桌面端、长期运行、工业文明进化型挂机增量游戏**。
玩家从一座简陋的小工厂起步，用游戏时间走过数百上千年，把单厂扩张为跨星球的工业网络。

> 当前状态：**规划阶段**（未开始编码）。开发计划已就绪，等待环境门禁通过。

## 文档

| 文档 | 说明 |
|---|---|
| [任务书](docs/任务书.md) | 完整需求：17 章，从定位到交付目标 |
| [AI 开发计划](docs/AI开发计划.md) | 架构分析、模块清单、数据接口、8 阶段实施计划、风险与验收标准 |
| [UI 参考图](docs/无限工厂：工业文明进化仪表盘.png) | 深色工业风仪表盘，作为视觉与信息架构基准 |

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面外壳 | Tauri 2（WebView2） |
| 前端 | Vue 3 + TypeScript + Vite + Pinia + vue-router + ECharts |
| 游戏核心 | Rust（独立引擎线程，不依赖前端存活） |
| 持久化 | SQLite（WAL，多存档 + 备份 + 版本迁移） |

## 目录规划

```
crates/if-core/   纯逻辑：数值、时间、生产链、科技、转生、档案、引擎
crates/if-store/  SQLite 持久化、迁移、备份
crates/if-sim/    平衡模拟 CLI（1 天 ~ 1000 年、多轮转生）
src-tauri/        Tauri 外壳：托盘、窗口、IPC
src/              Vue 前端：12 个页面
assets/config/    13 个 JSON 配置（资源/设备/配方/科技/时代/区域/转生…）
```

## 开发前置

- Rust 1.100+（`x86_64-pc-windows-msvc`）
- Node.js 24+ / pnpm 10+
- **Visual Studio Build Tools 2022**（C++ 生成工具 + Windows 10/11 SDK）
- WebView2 Runtime（Win10/11 通常已内置）

> ⚠️ 当前机器缺少 MSVC 链接器，`cargo build` 会失败（详见开发计划 R0）。安装 Build Tools 后即可继续。

## 下一步

1. 解决 R0 环境门禁
2. 执行计划 P0：工程基线（Tauri 骨架 + 引擎心跳 + 托盘 + 关闭隐藏）
3. 按 P1–P8 逐阶段推进，每阶段提交变更清单、测试结果与下阶段计划
