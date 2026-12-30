# 实施计划（Plans）

计划是一份**无需猜测即可按步骤执行**的实施说明书，面向 Coding Agent 与人类开发者。

**保留历史原则：** 计划文件永远不删除，只在下方总表中更新状态，以便追溯每次变更的上下文与实测结论。

## 命名与格式

- 复制 [TEMPLATE.md](TEMPLATE.md) 创建新计划。
- 文件命名：`NNN-<达成的结果-kebab-case>.md`，名称必须描述**完成后什么成为事实**，而不是笼统的模块名（例如 `001-workspace-skeleton-builds-cleanly.md`）。
- 每一份 `plans/NNN-*.md` 都必须登记在下方总表中。

## 状态说明

`TODO`（待执行）｜`IN PROGRESS`（进行中）｜`DONE`（已完成）｜`DONE (manual run pending)`（代码完成，待手工实测）｜`BLOCKED: <原因>`（阻塞）｜`WITHDRAWN`（已撤回）｜`SUPERSEDED BY NNN`（已被替代）。

## 执行与提交粒度规范

- **禁止“一个 Plan 压成单个大提交”**：一份 Plan 通常包含计划文档、多个独立子模块、缺陷修复、测试套件与状态收尾，必须按实施步骤或职责边界拆分为**细粒度、高区分度、每步独立可编译**的原子提交（例如 `docs(plans)`、`feat(...)`、`fix(...)`、`test(...)` 各自独立提交）。
- **先验证再提交**：每完成一个独立语义的步骤并通过对应 `Verify` 检查后再提交，确保提交历史清晰可追溯且支持 `git bisect`。

## 里程碑

| 编号 | 名称 | 核心产出 | 对应计划 | 退出验收标准（Exit criteria） | 状态 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **M0** | 工程骨架与文档对齐 | Cargo Workspace 5 个 Crate 骨架、`fixtures/` 规范、`spec/` + `adr/` + `plans/` 对齐 | [001](001-workspace-skeleton-builds-cleanly.md) | `cargo fmt --check`、`cargo check`、`cargo clippy -- -D warnings`、`cargo test` 与 `whylag-cli` 零警告通过 | `DONE` |
| **M1** | 采集原型与离线回放契约 | `whylag-schema`（`.whylag.jsonl.zst`）+ `whylag-collector-win`（PresentMon SDK v2 + PDH/ETW）+ `whylag-cli` 录制与脱敏 + 15~20 份 `fixtures/` 样本 | [002](002-schema-archive-roundtrip-and-sanitization.md)、[004](004-win-supplemental-collectors-and-cli-probe.md)、[005](005-presentmon-v2-ffi-and-cli-record.md)、[006](006-kernel-etw-disk-hardfault-and-m1-closure.md) | 真机游戏录制无感低开销，生成可校验的脱敏回放包，关闭 `Q01`、`Q02`、`Q05` | `IN PROGRESS` |
| **M2** | 样本驱动诊断引擎与 PNG 出图 | `whylag-engine`（脏片段清洗、D0~D8 多维证据评分、维度 B 因果吸收链）+ `whylag-render`（`resvg` 高清 PNG 长图） | [003](003-engine-offline-diagnosis-and-counterexamples.md)、[007](007-native-png-diagnosis-card-renderer.md) | `fixtures/` 全样本回归测试通过，CLI 可直接离线分析并导出高清 PNG 求助图，关闭 `Q03`、`Q04`、`Q06` | `IN PROGRESS` |
| **M3** | Tauri v2 桌面端与 v0.1 发布 | `apps/whylag-desktop` 3 视图 UI、托盘驻留、`RegisterHotKey`、3 秒帧流守卫、本地历史记录与安装包 | [008](008-desktop-shell-offline-workbench-and-png-export.md)、[009](009-desktop-live-recording-hotkey-tray-and-release-ci.md) | 端到端录制->防盲录确认->报告展示->导出长图/回放包跑通并打通 Release 打包 | `DONE (manual run pending)` |
| **M4** | v0.2 社区增强 | PawnIO 可选 CPU 测温、防冷缓存受控 A/B 对比、折叠专业时间轴、中英双语 | 待拆解 | 按 v0.1 社区真实样本反馈逐项落地验收 | `TODO` |

## 计划总表

| 编号 | 达成结果 | 里程碑 | 规模 | 依赖 | 状态 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [001](001-workspace-skeleton-builds-cleanly.md) | Cargo Workspace 工程骨架零警告编译运行且与文档体系对齐 | M0 | S | ADR-0001 / ADR-0002 / ADR-0003 | `DONE` |
| [002](002-schema-archive-roundtrip-and-sanitization.md) | `whylag-schema` 离线回放包读写、脱敏校验与诊断报告契约通过全量单测 | M1 | M | Plan 001 / ADR-0003 | `DONE` |
| [003](003-engine-offline-diagnosis-and-counterexamples.md) | `whylag-engine` 离线清洗、维度 A/B 多维证据诊断与反例回归测试通过 | M2 | L | Plan 002 / ADR-0003 | `DONE` |
| [004](004-win-supplemental-collectors-and-cli-probe.md) | `whylag-collector-win` Windows 原生补充采集层与 `whylag-cli probe` 真机验证通过 | M1 | L | Plan 002 / ADR-0002 | `DONE` |
| [005](005-presentmon-v2-ffi-and-cli-record.md) | `PresentMon SDK v2` 动态 FFI、私有服务托管与 `whylag-cli record` 真机录制闭环 | M1 | L | Plan 002 / Plan 004 / ADR-0001 | `DONE` |
| [006](006-kernel-etw-disk-hardfault-and-m1-closure.md) | 轻量内核 `ETW`（`DiskIO` / `HardFault`）事件采集与 M1 采集层闭环 | M1 | M | Plan 004 / Plan 005 / ADR-0002 | `DONE` |
| [007](007-native-png-diagnosis-card-renderer.md) | `whylag-render` 后端原生 PNG 诊断长图渲染与 `whylag-cli render` | M2 | M | Plan 002 / Plan 003 | `DONE` |
| [008](008-desktop-shell-offline-workbench-and-png-export.md) | `apps/whylag-desktop` Tauri v2 桌面端骨架、3 视图离线诊断工作台与高清 PNG 导出 | M3 | L | Plan 003 / Plan 006 / Plan 007 | `DONE` |
| [009](009-desktop-live-recording-hotkey-tray-and-release-ci.md) | 桌面端实时热键录制（`RegisterHotKey`）、系统托盘驻留、3 秒守卫与 `windows-msvc` Release CI | M3 | L | Plan 005 / Plan 006 / Plan 008 | `DONE` |
| [010](010-conservative-cleaning-and-failed-capture-retention.md) | `whylag-engine` 保守脏片段清洗、结构化清洗归因与桌面端失败录制回放包保留 | M2 / M3 | M | Plan 003 / Plan 009 / ADR-0004 | `DONE` |
| [011](011-community-fixture-flywheel-and-release-trust.md) | 社区样本飞轮基础设施（自动回归与提交模板）与分发可信度体系（SLSA 证明与安全文档） | M2 / M3 | M | Plan 003 / Plan 009 / Plan 010 | `DONE` |
| [012](012-bilingual-i18n-engine-render-cli-and-desktop.md) | 中英双语（i18n）诊断引擎、高清 PNG 长图、CLI 与桌面端全链路落地 | M4 | L | ADR-0005 / Plan 003 / Plan 007 / Plan 009 / Plan 010 | `DONE` |
| [013](013-collapsible-pro-timeline-and-settings-only-locale.md) | 报告折叠专业时间轴（SVG 双轨曲线 + 卡顿打点）与语言切换收口至设置页 | M4 | M | ADR-0006 / Plan 003 / Plan 012 | `DONE` |
| [014](014-dechromed-single-canvas-desktop-and-light-tonal-png.md) | De-chromed Single-Canvas 桌面端重构与极简浅灰白 Tonal Layering PNG 长图 | M4 | M | ADR-0007 / Plan 012 / Plan 013 | `DONE` |
