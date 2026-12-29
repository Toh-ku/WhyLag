# ADR-0005: 中英双语（i18n）诊断报告、长图渲染与桌面端架构

- **状态**：Accepted
- **日期**：2026-12-29
- **关联模块**：`crates/whylag-schema`、`crates/whylag-engine`、`crates/whylag-render`、`crates/whylag-cli`、`apps/whylag-desktop`

## 背景与问题（Context）

[PRD](../spec/prd.md) 已为 `WhyLag` 预留了面向海外 PC 玩家的英文定位（*PC Game Stutter & Hardware Bottleneck Doctor*），以服务 GitHub、Reddit（`r/pcgaming`、`r/pcmasterrace`）等国际社区。要实现真正可用的中英双语（`zh-CN` / `en-US`），需要同时覆盖四层输出：

1. **诊断引擎文案**（`whylag-engine`）：`DiagnosisReport` 中的 `label`、`summary`、`evidence`、`stutter_breakdown[].detail`、`actions[].badge` / `detail`；
2. **后端原生 PNG 诊断长图**（`whylag-render`）：卡片标题、状态灯徽章、指标表头、卡顿/行动/专业区标题、页脚，以及英文排版字宽估算与字体回退链；
3. **CLI 交互与输出**（`whylag-cli`）：离线分析与出图支持显式指定语言；
4. **桌面端 UI 与系统集成**（`apps/whylag-desktop`）：首页 / 报告页 / 设置页界面文案、设置持久化、系统托盘菜单、后端错误提示以及已有历史记录的语言切换体验。

核心设计矛盾在于：**当前 `DiagnosisReport`（`SCHEMA_VERSION = 1`）直接承载自然语言字符串，并被桌面端持久化保存在 `history.json` 中**。需要在“保持 Schema 兼容与单点文案真相源”和“历史记录多语言动态切换”之间做出明确架构取舍。

## 备选方案（Options Considered）

### 方案 A：向后兼容的 `ReportLocale` + 引擎原生按 Locale 生成 + 桌面端基于回放包重算（推荐）

- **契约演进（零破坏 `SCHEMA_VERSION = 1`）**：
  - 在 `whylag-schema` 新增 `ReportLocale` 枚举（`ZhCn` / `EnUs`，`#[serde(rename_all = "kebab-case")]`，默认 `ZhCn`）；
  - 在 `DiagnosisReport` 上追加 `#[serde(default)] pub locale: ReportLocale`（老版 JSON 反序列化自动回退为 `ZhCn`）。
- **单一诊断文案真相源（Rust 侧集中维护）**：
  - `whylag-engine` 在 `EngineThresholds` 外新增 `analyze_archive_with_locale(archive, locale)`（或 `EngineOptions`），保留既有 `analyze_archive_default` 与 `analyze_archive` 默认中文签名不变；
  - 维度 A / 维度 B / 行动建议在 Rust 侧直接按 `ReportLocale` 生成地道中文或英文文案；
  - `whylag-render` 自动读取 `report.locale` 渲染双语 SVG/PNG 模板，英文模式采用 `Segoe UI, Arial, Microsoft YaHei UI, ...`（优先拉丁字体，同时保留 CJK 回退以兼容中文游戏名），并在 `wrap_text` 中对英文按单词边界折行、避免截断单词；
  - `whylag-cli` 为 `analyze`、`render`、`record --analyze` 增加 `--lang <zh|en>` 参数（默认 `zh`）。
- **桌面端交互与历史记录策略**：
  - `DesktopSettings` 增加 `#[serde(default)] pub language: ReportLocale`（并在设置页与顶栏提供一键 `中文 / EN` 切换）；
  - 前端 UI 使用轻量化零第三方依赖的 TypeScript 字典（`src/i18n.ts`），切换即刻生效；
  - 查看某条历史记录或导出 PNG 时，若该记录的 `report.locale != current_language` 且本地仍存有对应 `.whylag.jsonl.zst` 回放包，桌面后端自动用目标语言离线重算报告（毫秒级耗时）后再渲染/出图；若历史记录无回放包，则按原保存语言展示并提示。
- **优点**：
  - 100% 保持 `SCHEMA_VERSION = 1` 与既有 `history.json`、`fixtures/` 兼容；
  - 诊断文案只在 `whylag-engine` 维护一份，CLI、桌面 UI 与 `whylag-render` PNG 长图天然同源零漂移；
  - 零新增第三方 i18n 运行时依赖，不增大安装包体积，严格遵守平台无关红线。
- **缺点**：
  - 没有留存 `.whylag.jsonl.zst` 副本的极少数历史条目无法自动切换既有诊断正文的语言（仍显示原始录制语言）。

### 方案 B：全结构化消息 Key（破坏性升级至 `SCHEMA_VERSION = 2`）

- 删除 `DiagnosisReport` 中的 `label`、`summary`、`evidence`、`detail`、`badge` 字符串，改为结构化事件/证据 AST，由前端 TypeScript 与后端 `whylag-render` 分别维护两套完整翻译与插值逻辑。
- **优点**：
  - 即使没有 `.whylag.jsonl.zst` 副本，纯 JSON 历史记录也能随时切换显示语言。
- **缺点**：
  - 破坏 `SCHEMA_VERSION = 1` 契约，需迁移 `history.json` 与所有测试断言；
  - Rust（`whylag-render` / `whylag-cli`）与 TypeScript（`apps/whylag-desktop`）必须维护两套复杂的多维证据文案拼接逻辑，极易产生前端展示与导出 PNG 文案不一致的漂移；
  - 工程改造成本显著高于收益（桌面端默认已为每条历史留存 `.whylag.jsonl.zst` 副本）。

## 最终决策（Decision）

拟采用 **方案 A（向后兼容的 `ReportLocale` + 引擎原生按 Locale 生成 + 桌面端基于回放包重算）**：

1. **`whylag-schema`**：导出 `ReportLocale::{ZhCn, EnUs}`（默认 `ZhCn`），为 `DiagnosisReport` 增加 `#[serde(default)] pub locale: ReportLocale`，保持 `SCHEMA_VERSION = 1` 不变；
2. **`whylag-engine`**：新增按 `ReportLocale` 生成双语报告的公开入口，并覆盖 `D0`～`D8`、维度 B 卡顿归因、行动清单与硬件摘要的中英文地道表达；
3. **`whylag-render`**：按 `report.locale` 切换长图卡片文案、拉丁/CJK 字体优先级链与英文单词边界换行算法；
4. **`whylag-cli`**：为 `analyze` / `render` / `record` 增加 `--lang zh|en` 选项；
5. **`apps/whylag-desktop`**：持久化 `DesktopSettings::language`，实现前端 3 视图 + 托盘菜单 + 后端错误双语化，并对携带回放包的历史记录支持切换语言即时离线重算与双语 PNG 导出。

## 影响与权衡（Consequences）

- **正面影响**：
  - `whylag-cli`、`whylag-render` 与 `apps/whylag-desktop` 共享单一诊断文案来源，PNG 分享长图可直接面向中文社区（贴吧/NGA/B站）与英文社区（Reddit/GitHub）；
  - 不破坏既有 `fixtures/`、`history.json` 和所有现有公开函数签名；
  - 零外部 i18n 库依赖，编译与运行时开销近乎为零。
- **负面影响 / 已知限制**：
  - `whylag-engine` 内部需要维护中英双语字符串分支，后续新增诊断维度或卡顿原因时需同步补齐中英两份文案（通过单元测试强校验英文报告不含中文字符、中文报告不含遗漏占位符）；
  - 英文单词长度显著长于中文短语，需在 `whylag-render` 的单元测试与视觉核验中确保卡片徽章与标题不溢出。
- **后续演进路径**：
  - 本 ADR 确认转为 `Accepted` 后，拆解为 `Plan 012` 分步实施（`schema + engine` → `render + cli` → `desktop backend + frontend` → 视觉与回归验收）；
  - 未来若扩展至 3 种以上语言（如日文、韩文），可在 `ReportLocale` 上继续平滑扩展，无需推翻当前架构。
