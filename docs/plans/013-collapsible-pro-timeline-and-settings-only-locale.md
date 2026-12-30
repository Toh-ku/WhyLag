# Plan 013: 报告折叠专业时间轴与语言切换入口收口至设置页

> **执行者须知：** 按 [ADR-0006](../adr/0006-collapsible-pro-timeline-contract-and-svg-chart.md) 分步实施并完成对应 **Verify** 检查，保持 `SCHEMA_VERSION = 1` 向后兼容、零外部图表库依赖与平台无关红线。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 80acce4..HEAD -- crates/ apps/whylag-desktop/`

## 基本信息

- 里程碑：M4（v0.2 专业诊断体验增强）
- 规模：M
- 风险：LOW
- 依赖：Plan 003 / Plan 012 / [ADR-0006](../adr/0006-collapsible-pro-timeline-contract-and-svg-chart.md)
- 规划基准：`80acce4`, 2026-12-30

## 为什么做这件事

1. 在诊断报告页底部“展开专业数据”折叠区提供直观的 **Frametime / GPU Busy / GPU 有效频率双轨时间轴 + 卡顿打点**，帮助进阶玩家与论坛硬件大佬快速复核瓶颈与瞬时卡顿；
2. 收口桌面端顶栏按钮，移除首页/顶栏的快捷语言切换入口，将中英双语切换统一收敛至设置页，保持首页与顶栏极致克制。

## 范围边界

**范围内（In scope）：**

- `crates/whylag-schema`：新增 `ReportTimeline`、`TimelinePoint`、`TimelineStutterMarker`，以向后兼容可选字段挂载至 `DiagnosisReport::timeline`。
- `crates/whylag-engine`：新增 `timeline.rs` 实现 1Hz 自适应桶降采样（上限 300 桶）与卡顿打点映射（上限 120 条），挂载到 `analyze_archive_localized` 输出并补充单元测试与真实 `fixtures/` 回归校验。
- `apps/whylag-desktop/src-tauri`：`LocalStore::load_record_for_locale` 在历史记录缺失 `timeline` 且存在本地 `.whylag.jsonl.zst` 时自动离线重算补齐。
- `apps/whylag-desktop/src`：
  - 移除 `App.tsx` 顶栏中的 `EN / 中文` 切换按钮（仅保留 `SettingsView` 中的语言选择器）；
  - 新增零依赖原生 SVG 双轨交互组件 `src/components/ProTimelineChart.tsx`，集成进 `ReportView.tsx` 折叠专业区，支持悬停读数与双语标签。

**范围外（Out of scope）：**

- 不改动 `whylag-render` 的 PNG 分享长图版式（不向 PNG 添加时间轴）。
- 不在本计划中实现“选进程直录”或“后台进程友好名称库”。

## 实施步骤

### Step 1: 扩展 `whylag-schema` 与 `whylag-engine` 时间轴降采样

1. 在 `crates/whylag-schema/src/report.rs` 新增 `TimelinePoint`、`TimelineStutterMarker`、`ReportTimeline`，在 `DiagnosisReport` 追加 `#[serde(default, skip_serializing_if = "Option::is_none")] pub timeline: Option<ReportTimeline>` 并从 `lib.rs` 导出。
2. 在 `crates/whylag-engine/src/timeline.rs` 实现 `build_report_timeline(&CleanedSession, &DimensionBResult) -> Option<ReportTimeline>` 并接入 `analyze_archive_localized`。
3. 补齐 `schema_contract.rs`（旧 JSON 无 `timeline` 反序列化兼容）与 `timeline.rs` / `engine_diagnosis.rs`（1Hz 降采样、长录制桶上限、真实样本时间轴非空且含卡顿打点）测试。

**Verify:** `cargo test -p whylag-schema -p whylag-engine` 与 `cargo clippy -p whylag-schema -p whylag-engine --all-targets -- -D warnings` → 零警告通过。

### Step 2: 桌面后端旧历史回填 `timeline`

在 `apps/whylag-desktop/src-tauri/src/store.rs` 更新 `load_record_for_locale`，当 `record.report.timeline.is_none()` 且存在本地回放包时自动离线重算回填，并补齐单元测试。

**Verify:** `cargo test -p whylag-desktop` 与 `cargo clippy -p whylag-desktop --all-targets -- -D warnings` → 零警告通过。

### Step 3: 前端原生 SVG 双轨专业时间轴与移除顶栏语言切换按钮

1. 更新 `apps/whylag-desktop/src/types.ts` 同步 `ReportTimeline` / `TimelinePoint` / `TimelineStutterMarker` 类型。
2. 在 `apps/whylag-desktop/src/App.tsx` 移除顶栏 `EN / 中文` 按钮（保留设置页语言切换）。
3. 新增 `apps/whylag-desktop/src/components/ProTimelineChart.tsx` 并接入 `ReportView.tsx` 折叠专业区，完善 `styles.css` 样式。

**Verify:** `npm --prefix apps/whylag-desktop run typecheck`、`npm --prefix apps/whylag-desktop run build` 与全套 `cargo fmt --check` / `check` / `clippy -D warnings` / `test` 零错误零警告通过。

## 完成标准（Done criteria）

- [x] `DiagnosisReport::timeline` 向后兼容既有 JSON 与 `fixtures/`
- [x] `whylag-engine` 为真实样本输出准确的 1Hz 降采样曲线与卡顿打点
- [x] 桌面端首页/顶栏无语言切换按钮，仅在设置页保留语言切换
- [x] 报告页折叠专业区展示原生 SVG 双轨时间轴（Frametime / GPU Busy + 卡顿打点 + GPU 频率），支持悬停读数与中英双语
- [x] 全套 Cargo 与前端检查零错误零警告通过
