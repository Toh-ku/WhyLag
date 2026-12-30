# Architecture Decision Records (ADR)

本目录记录 `WhyLag` 在架构设计、协议契约、安全模型与技术选型上的关键决策，确保团队成员与 AI Coding Agent 在演进过程中保持上下文一致。

## 决策索引

| 编号 | 标题 | 状态 | 日期 |
| :--- | :--- | :--- | :--- |
| [ADR-0001](./0001-presentmon-v2-telemetry-backend.md) | 采用 Intel PresentMon SDK v2 作为主遥测后端 | Accepted | 2026-12-27 |
| [ADR-0002](./0002-windows-supplemental-collectors.md) | Windows 系统级补充采集接口选型（纠偏显存、CPU 频率与后台卡顿溯源） | Accepted | 2026-12-27 |
| [ADR-0003](./0003-offline-replay-and-evidence-engine.md) | 离线回放数据契约与多维证据诊断引擎架构 | Accepted | 2026-12-27 |
| [ADR-0004](./0004-conservative-cleaning-and-failed-capture-retention.md) | 脏片段保守清洗原则与失败录制回放包保留契约 | Accepted | 2026-12-29 |
| [ADR-0005](./0005-bilingual-i18n-report-and-ui-architecture.md) | 中英双语（i18n）诊断报告、长图渲染与桌面端架构 | Accepted | 2026-12-29 |
| [ADR-0006](./0006-collapsible-pro-timeline-contract-and-svg-chart.md) | 折叠专业时间轴数据契约与零依赖 SVG 双轨图架构 | Accepted | 2026-12-30 |
| [ADR-0007](./0007-dechromed-single-canvas-and-light-tonal-ui.md) | De-chromed Single-Canvas 桌面端架构与极简浅灰白 Tonal Layering 视觉体系 | Accepted | 2026-12-30 |


## 状态说明

- **Proposed**：提案讨论中，尚未合入实施。
- **Accepted**：已确认采纳，代码实现必须遵循。
- **Deprecated**：已过时，不再推荐但尚未被替代。
- **Superseded by ADR-XXXX**：已被更新的决策替代（保留原文件作为历史审计记录）。

## 如何新增一条 ADR

1. 复制 [template.md](./template.md) 为 `docs/adr/NNNN-short-kebab-title.md`（四位递增编号）。
2. 填写背景、备选方案对比、最终决策与正反面影响。
3. 更新本文件的「决策索引」表格，并随 PR 一同提交。
