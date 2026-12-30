# Plan 014: De-chromed Single-Canvas 桌面端重构与极简浅灰白 Tonal Layering PNG 长图

> **执行者须知：** 按 [ADR-0007](../adr/0007-dechromed-single-canvas-and-light-tonal-ui.md) 分步实施并完成对应 **Verify** 检查，保持全链路中英双语、零额外前端依赖、`whylag-render` 平台无关与脱敏红线。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 2a23e8a..HEAD -- apps/whylag-desktop/ crates/whylag-render/`

## 基本信息

- 里程碑：M4（v0.2 交互与视觉体验重构）
- 规模：M
- 风险：LOW
- 依赖：Plan 012 / Plan 013 / [ADR-0007](../adr/0007-dechromed-single-canvas-and-light-tonal-ui.md)
- 规划基准：`2a23e8a`, 2026-12-30

## 为什么做这件事

将 `WhyLag` 桌面客户端与导出的 PNG 诊断长图统一重构为 **De-chromed Single-Canvas + Content-First + Tonal Layering + Quiet UI** 的极简浅灰白体系（DeepSeek / Linear 风格）：去掉盒装顶栏、满屏线框、冗余解释文案与重复入口，以侧栏承接历史记录并在底部收口「原地居中设置弹窗（横向胶囊 Tab）」，同步升级 PNG 长图排版，使其在贴吧、NGA、微信等浅色社群场景下高雅融图且证据完备。

## 范围边界

**范围内（In scope）：**

- `apps/whylag-desktop/src/`：
  - `App.tsx`：重构为可折叠左侧边栏（品牌标识 + 新体检 + 历史记录列表 + 底部设置入口）+ 单一居中主画布 + 轻浮 Toast + 原地 `SettingsModal`。
  - `views/HomeView.tsx`：重构为居中极简开始画布，遵循 Single Primary CTA 与 Quiet UI；消除录制态重复按钮与三步大卡片；离线导入与示例样本降噪为主画布下方低调单行入口（示例样本按需折叠展开）。
  - `views/ReportView.tsx` 与 `components/ProTimelineChart.tsx`：重构为内容优先的无描边浅灰白 Tonal Layering 排版，SVG 双轨时间轴同步适配浅色高对比配色。
  - `components/SettingsModal.tsx`（替代原全页 `views/SettingsView.tsx`）：原地居中弹窗 + 横向胶囊 Tab（录制与常规 / 环境与硬件 / 数据与隐私），开关/语言即时生效，减少中间态。
  - `styles.css`：全面重写为极简浅灰白 Tonal Layering 设计系统。
- `apps/whylag-desktop/src-tauri/tauri.conf.json`：窗口默认背景色更新为 `#FFFFFF`。
- `crates/whylag-render/src/layout.rs`：重构 SVG/PNG 诊断长图为极简浅灰白 Tonal Layering（`#F4F5F7` 画布 + `#FFFFFF` 无描边主区块 + `#F6F7F9` 子块），去掉顶栏渐变彩条与满屏线框，保留底部 6 项专业硬件摘要与全部脱敏/双语/尺寸契约。
- `docs/spec/prd.md`、`docs/adr/README.md`、`docs/plans/README.md`：同步更新文档与状态。

**范围外（Out of scope）：**

- 不改动 `whylag-schema`、`whylag-engine`、`whylag-collector-win` 的采集与诊断算法契约。
- 不在本计划中增加暗色/浅色双主题切换开关。

## 实施步骤

### Step 1: 桌面端 De-chromed Single-Canvas + In-Context Settings Modal 重构

1. 更新 `apps/whylag-desktop/src-tauri/tauri.conf.json` 窗口 `backgroundColor` 为 `#FFFFFF`。
2. 新增 `apps/whylag-desktop/src/components/SettingsModal.tsx`（原地居中弹窗 + 横向胶囊 Tab），移除不再使用的全页 `views/SettingsView.tsx`。
3. 重构 `App.tsx`、`views/HomeView.tsx`、`views/ReportView.tsx`、`components/ProTimelineChart.tsx` 与 `styles.css`，全面落实浅灰白 Tonal Layering、Single Primary CTA、Progressive Disclosure 与 Quiet UI。

**Verify:** `pnpm --dir apps/whylag-desktop run typecheck` 与 `pnpm --dir apps/whylag-desktop run build` → 零错误零警告通过。

### Step 2: `whylag-render` PNG 长图浅灰白 Tonal Layering 重构

1. 重构 `crates/whylag-render/src/layout.rs` 配色与版式：无描边多级浅灰白表面（`#F4F5F7` / `#FFFFFF` / `#F6F7F9`），去除顶栏渐变彩条，精炼标签与留白，保留底部 6 项专业硬件摘要与中英双语、脱敏校验。
2. 渲染一份真实 `fixtures/` 样本的中文与英文 PNG 进行实图目视核验（无重叠、无截断、对比度舒适）。

**Verify:** `cargo test -p whylag-render` 与 `cargo clippy -p whylag-render --all-targets -- -D warnings` → 零警告全通过。

### Step 3: 全量 Workspace 检查与文档收尾

运行仓库必跑检查并同步更新 `docs/plans/README.md` 状态。

**Verify:** `cargo fmt --all -- --check`、`cargo check --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全通过。

## 完成标准（Done criteria）

- [x] 桌面端重构为 De-chromed Single-Canvas + 左侧边栏 + 原地居中设置弹窗（横向胶囊 Tab）
- [x] 桌面端无底部导航栏、无重复入口，严格遵循 Single Primary CTA 与 Quiet UI
- [x] 客户端与导出 PNG 长图统一采用极简浅灰白 Tonal Layering，无满屏描边线框与炫光渐变条
- [x] PNG 长图实图目视检查通过（中/英双语无截断、无重叠、留白均衡）
- [x] 前端 typecheck/build 与全套 Cargo 检查零错误零警告通过
