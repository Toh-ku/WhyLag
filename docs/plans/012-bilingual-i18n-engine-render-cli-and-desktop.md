# Plan 012: 中英双语（i18n）诊断报告、PNG 长图、CLI 与桌面端实现

> **执行者须知：** 严格按 [ADR-0005](../adr/0005-bilingual-i18n-report-and-ui-architecture.md) 方案 A 顺序实施并验证每一步，保持 `SCHEMA_VERSION = 1` 向后兼容、零新增外部 i18n 依赖、以及 `whylag-schema` / `whylag-engine` / `whylag-render` 平台无关红线。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat e3515e1..HEAD -- crates/ apps/whylag-desktop/`

## 基本信息

- 里程碑：M4（v0.2 国际化 / 全球 PC 玩家支持）
- 规模：L
- 风险：LOW
- 依赖：Plan 003 / Plan 007 / Plan 009 / Plan 010 / [ADR-0005](../adr/0005-bilingual-i18n-report-and-ui-architecture.md)
- 规划基准：`e3515e1`, 2026-12-29

## 为什么做这件事

按 [ADR-0005](../adr/0005-bilingual-i18n-report-and-ui-architecture.md) 将 `WhyLag` 全链路双语化（简体中文 `zh-CN` / 英文 `en-US`），使海外 PC 玩家（GitHub / Reddit）能直接使用英文桌面端、获取地道英文诊断报告、导出无乱码且排版合理的英文高清 PNG 分享长图，并通过 `whylag-cli --lang en` 离线分析与出图。

## 范围边界

**范围内（In scope）：**

- `whylag-schema`：新增 `ReportLocale::{ZhCn, EnUs}`（默认 `ZhCn`，`serde` 序列化为 `"zh-cn"` / `"en-us"`），为 `DiagnosisReport` 追加 `#[serde(default)] pub locale: ReportLocale`（保持 `SCHEMA_VERSION = 1` 100% 兼容）。
- `whylag-engine`：新增 `analyze_archive_with_locale` 与 `analyze_archive_localized`，将 `dimension_a`（`D0`～`D8`）、`dimension_b`（6 级卡顿原因）、`advice`（行动徽章与具体建议）与硬件摘要全部双语化，保留 `analyze_archive_default` / `analyze_archive` 既有签名零破坏；补充英文报告端到端单测（验证不含中文字符且结论与中文一致）。
- `whylag-render`：按 `report.locale` 自动切换 SVG/PNG 长图全部标题、状态徽章、KPI、卡顿/行动/专业区文案与页脚；英文模式使用拉丁优先 + CJK 回退字体栈，确保混合中英文游戏名清晰渲染且不溢出；补充真实样本英文 PNG 渲染回归测试。
- `whylag-cli`：为 `analyze`、`render`、`record` 增加 `--lang <zh|en>`（兼容 `zh-cn` / `en-us`）选项并同步输出与测试。
- `apps/whylag-desktop`：
  - Rust 后端：`DesktopSettings` 新增 `#[serde(default)] pub language: ReportLocale`；录制、导入回放包、打开历史记录（存在本地 `.whylag.jsonl.zst` 时按当前语言自动重算）与 PNG 导出全面对齐当前语言；`DesktopError`、录制状态提示与系统托盘菜单双语化。
  - React 前端：新增零依赖 `src/i18n.ts` 双语字典，覆盖顶栏语言快捷切换、`HomeView`、`ReportView`、`SettingsView`、录制状态条、失败保留 Toast 与权限提示。

**范围外（Out of scope）：**

- 不引入第三方 i18n 运行时依赖（如 `i18next`、`fluent`）。
- 不破坏 `SCHEMA_VERSION = 1` 与既有 `history.json` / `fixtures/`。

## 实施步骤

### Step 1: `whylag-schema` 与 `whylag-engine` 双语契约与诊断文案

1. 在 `crates/whylag-schema/src/types.rs` 定义 `ReportLocale`（含 `from_str_lossy` / `is_english` 等轻量辅助方法），并在 `DiagnosisReport` 上添加 `#[serde(default)] pub locale: ReportLocale`；补齐向后兼容反序列化单测（缺 `locale` 字段的旧 JSON 默认反序列化为 `ZhCn`）。
2. 在 `crates/whylag-engine` 新增 `analyze_archive_with_locale` 与 `analyze_archive_localized`，并把 `dimension_a.rs`、`dimension_b.rs`、`advice.rs` 的全部用户可见文本按 `ReportLocale` 输出中/英文；保持既有函数签名默认 `ReportLocale::ZhCn`。
3. 在 `crates/whylag-engine/tests/engine_diagnosis.rs` 补齐英文报告全维度回归与字符集断言测试。

**Verify:** `cargo test -p whylag-schema -p whylag-engine` 与 `cargo clippy -p whylag-schema -p whylag-engine --all-targets -- -D warnings` → 零警告全通过。

### Step 2: `whylag-render` 双语长图模板与 `whylag-cli --lang`

1. 在 `crates/whylag-render` 中按 `report.locale` 切换 SVG/PNG 长图全部静态文案、单位标签、空状态文案及拉丁优先字体回退链（`Segoe UI, Arial, Microsoft YaHei UI, ...`），并补充英文样本 PNG 渲染集成测试。
2. 在 `crates/whylag-cli` 中为 `analyze`、`render`、`record` 增加 `--lang <zh|en>` 参数与双语终端输出摘要，补充参数解析单测。

**Verify:** `cargo test -p whylag-render -p whylag-cli` 与 `cargo clippy -p whylag-render -p whylag-cli --all-targets -- -D warnings` → 零警告全通过。

### Step 3: `apps/whylag-desktop` 后端双语与历史重算

1. 在 `apps/whylag-desktop/src-tauri/src/store.rs` 为 `DesktopSettings` 增加 `#[serde(default)] pub language: ReportLocale`，并在历史查询/重算逻辑中支持按目标语言重算带有 `.whylag.jsonl.zst` 的记录。
2. 在 `commands.rs`、`recording.rs`、`error.rs`、`tray.rs` 中接入当前 `language`：新录制、导入回放包、PNG 导出、清洗明细错误、托盘菜单与状态事件均跟随用户语言，并在语言切换后即时刷新托盘标签。
3. 补齐后端单元测试（含中/英错误格式化、带/不带 `language` 的旧 `settings.json` 兼容、以及历史记录切换语言离线重算）。

**Verify:** `cargo test -p whylag-desktop` 与 `cargo clippy -p whylag-desktop --all-targets -- -D warnings` → 零警告全通过。

### Step 4: `apps/whylag-desktop` React 前端 3 视图全量双语化与全仓验收

1. 新增 `apps/whylag-desktop/src/i18n.ts`，更新 `types.ts`、`api.ts`、`App.tsx`、`HomeView.tsx`、`ReportView.tsx`、`SettingsView.tsx` 与 `styles.css`，提供顶栏一键 `中文 / EN` 切换与设置页语言选择，全量替换硬编码中文 UI 文本。
2. 运行前端 `pnpm run typecheck` + `pnpm run build` 及全 Workspace `fmt` / `check` / `clippy -D warnings` / `test`。
3. 更新 [docs/plans/README.md](README.md) 与本计划状态为 `DONE`。

**Verify:**
- `pnpm --dir apps/whylag-desktop run typecheck` & `build` → 退出码 0
- `cargo fmt --all -- --check` → 退出码 0
- `cargo check --workspace` → 退出码 0
- `cargo clippy --workspace --all-targets -- -D warnings` → 退出码 0
- `cargo test --workspace` → 全量通过

## 完成标准（Done criteria）

- [ ] `ReportLocale` 向后兼容既有 `history.json` 与 `fixtures/`
- [ ] `whylag-engine` 与 `whylag-render` 支持真实样本中文 & 英文双语诊断与高清 PNG 出图
- [ ] `whylag-cli` 支持 `--lang zh|en`
- [ ] 桌面端 3 视图、设置持久化、托盘菜单、错误提示与历史切换语言重算全量通过验证
- [ ] 全套 Cargo 与前端检查零错误零警告通过

## STOP 条件

- 任意改动破坏 `whylag-schema` / `whylag-engine` / `whylag-render` 的平台无关红线或导致现有 `fixtures/` 回归漂移。
- 英文 PNG 长图出现严重文字溢出、截断或缺失字体问题。
