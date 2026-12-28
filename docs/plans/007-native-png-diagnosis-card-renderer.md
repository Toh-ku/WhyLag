# Plan 007: `whylag-render` 后端原生 PNG 诊断长图渲染与 `whylag-cli render`

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat ab02d64..HEAD -- docs/spec/prd.md docs/spec/glossary.md Cargo.toml crates/whylag-render/ crates/whylag-cli/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M2（样本驱动诊断引擎与 PNG 出图 — 后端原生出图闭环）
- 规模：M
- 风险：LOW
- 依赖：Plan 002（`DONE`）、Plan 003（`DONE`）；推进关闭 `Q06`
- 规划基准：`ab02d64`, 2026-12-28

## 为什么做这件事

按 [prd.md](../spec/prd.md)（第 5.2 节）与 [design_spec.md](../spec/design_spec.md)（第 4 节），`WhyLag` 放弃脆弱的前端 `html2canvas` 截屏，直接在平台无关的纯 Rust Crate `whylag-render` 中通过 **SVG 模板 + `resvg`** 原生栅格化高清诊断长图，实现 DPI 无关、中文字体稳定不截断、且 `whylag-cli` 阶段即可直接产出可发往贴吧/NGA/B站/QQ群的清晰求助卡。

## 当前状态

- `HEAD`：`ab02d64`（工作区干净；61 项 Workspace 测试全通过，含 2 份真实脱敏 `fixtures/` 样本）。
- `crates/whylag-render` 目前仅为空壳（仅引入 `whylag-schema`）。
- `whylag-cli` 已具备 `probe`、`record`、`analyze` 子命令，尚无 `render` 出图命令。

## 范围边界

**范围内（In scope）：**

- 在根 `Cargo.toml` 引入 `resvg = "0.45"`，在 `crates/whylag-render/Cargo.toml` 接入 `resvg` 与 `thiserror`（严格保持平台无关，零 `windows` crate、零 `unsafe`）
- 在 `crates/whylag-render/src/` 实现完整渲染管线：
  - `error.rs`：结构化错误类型 `RenderError`（包含隐私路径拦截、字体缺失、SVG 解析、PNG 编码、I/O）
  - `layout.rs`：严格遵守 `prd.md` 第 5.2 节与 `glossary.md` 第 5 节文案规范的深色主题诊断卡 SVG 生成器，包含：
    - 精确 CJK + ASCII 混合宽度折行算法与动态画布高度计算（零文字截断、零重叠）；
    - XML 特殊字符转义与 Shift-Left 隐私路径校验（拒绝渲染含个人目录的报告）；
    - 完整 7 区块：标题/配置头（精确 `MiB` + 分辨率 + 有效时长 + 帧生成标记）、红黄绿灰主/次因判定卡与置信度徽章、3 列流畅度 KPI（有效平均帧 / 流畅底线 `1% Low` / 明显卡顿频率）、卡顿元凶比例条拆解、按“免费可调 -> 排查散热/后台 -> 硬件升级方向”分色排序的行动清单、专业硬件指标摘要（缺失指标诚实显示 `未提供`）及脱敏页脚。
  - `lib.rs`：`RenderConfig`（默认逻辑宽 `920px`、`scale = 2.0` 输出 `1840px` 高清 PNG，优先加载系统 `Microsoft YaHei UI` / `Microsoft YaHei` / CJK 字体族并支持 `extra_font_paths` 扩展）与 `render_report_to_svg` / `render_report_to_png` / `render_report_to_png_file` 公共 API。
- 在 `crates/whylag-cli/src/main.rs` 新增：
  - `whylag-cli render <ARCHIVE_PATH> [--out <PNG_PATH>] [--svg-out <SVG_PATH>] [--scale <1|2>]`
  - 为 `analyze` 与 `record --analyze` 补充可选 `--png <PNG_PATH>` 参数，实现“录完 -> 诊断 -> 出图”一步到位。
- 使用 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst` 真实样本实测渲染 PNG 并人工视觉核验中文排版与清晰度，同步更新 `Q06`。

**范围外（Out of scope）：**

- 内嵌大型开源中文字体二进制文件至仓库（`Q06` 阶段先采用系统字体零体积方案，预留 `extra_font_paths` 钩子）
- P1 折叠时间轴折线图（属 v0.2）
- Tauri v2 桌面端集成（属 M3）

## 架构红线检查（执行期间严禁违背）

- `whylag-render` 必须保持 100% 平台无关，严禁引入 `windows` crate 或 `unsafe` 代码。
- 导出长图前必须执行脱敏校验（`contains_personal_path`），严禁把包含 Windows 用户名或个人绝对路径的文本渲染进 PNG。
- 所有缺失指标（`MetricValue::Unavailable`）必须诚实展示为“未提供/不可用”，严禁伪造为 `0`。

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli -- render fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst --out card.png
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 引入 `resvg` 并实现结构化错误与 SVG 诊断卡布局引擎（`error.rs` / `layout.rs`）

在根 `Cargo.toml` 与 `crates/whylag-render/Cargo.toml` 引入 `resvg = "0.45"` 和 `thiserror`，实现 `RenderError`、CJK/ASCII 宽度折行器、XML 转义、隐私路径拦截和完整 7 区块 SVG 模板渲染，编写针对折行、XML 转义、隐私拦截、4 种状态灯（绿/黄/红/灰）与缺失指标的单元测试。

**Verify:** `cargo clippy -p whylag-render --all-targets -- -D warnings; cargo test -p whylag-render` → 退出码 0，零警告，所有 SVG 与隐私单测通过。
**Commit:** `feat(render): add SVG diagnosis card layout engine with CJK wrapping and privacy guard`

### Step 2: 实现 `resvg` 高清 PNG 栅格化与系统字体加载（`lib.rs`）

在 `crates/whylag-render/src/lib.rs` 实现 `RenderConfig`、系统字体数据库初始化（优先 `Microsoft YaHei UI` / `Microsoft YaHei` + 跨平台 CJK 兜底链 + `extra_font_paths`）、`render_report_to_png` 与 `render_report_to_png_file`，编写集成测试验证基于真实 `fixtures/` 样本生成的 PNG 魔数头（`\x89PNG`）、2x 高清尺寸与非空白像素覆盖率。

**Verify:** `cargo clippy -p whylag-render --all-targets -- -D warnings; cargo test -p whylag-render` → 退出码 0，零警告，PNG 渲染集成测试通过。
**Commit:** `feat(render): add resvg PNG rasterizer with system CJK font loading`

### Step 3: 为 `whylag-cli` 新增 `render` 子命令与 `--png` 出图联动

更新 `crates/whylag-cli/src/main.rs`：
- 新增 `whylag-cli render <ARCHIVE_PATH> [--out <PNG_PATH>] [--svg-out <SVG_PATH>] [--scale <1|2>]`；
- 为 `analyze` 与 `record --analyze` 增加 `--png <PNG_PATH>` 联动参数；
- 补充参数解析单元测试。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; cargo run -p whylag-cli -- --help` → 全部退出码 0，零警告。
**Commit:** `feat(cli): add render subcommand and optional PNG export for analyze and record`

### Step 4: 真机样本渲染视觉验收、推进 `Q06` 与 Plan 007 收尾

用 `whylag-cli render` 渲染真实样本 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst` 至临时 PNG 并检查渲染图像（核验中文无乱码、无截断、排版清晰美观），更新 `docs/spec/open-questions.md`（`Q06` 实测结论）、`docs/plans/007-*.md` 与 `docs/plans/README.md`（标为 `DONE`）。

**Verify:** 全仓库 Markdown 相对链接/H1 检查零错误，全套 Cargo 检查零警告，工作区干净。
**Commit:** `docs(plans): mark Plan 007 DONE and record Q06 font rendering verification`

## 测试计划

1. **排版与安全单元测试（`layout.rs`）**：
   - 验证中英文混排折行（CJK 宽字与 ASCII 窄字）严格不超过最大列宽；
   - 验证 `<` / `>` / `&` / `"` 等游戏名特殊字符正确转义，产出合法 XML；
   - 验证含 `C:\Users\Alice\...` 等个人路径的报告被 `RenderError::UnsanitizedContent` 拒绝；
   - 验证绿/黄/红/灰 4 种状态灯、帧生成开启标记、无次因/有次因、无卡顿/多卡顿、全 `Unavailable` 专业指标均正常产出 SVG。
2. **PNG 栅格化集成测试（`crates/whylag-render/tests/render_card.rs`）**：
   - 加载真实脱敏样本 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst`，经 `whylag-engine` 诊断后渲染 PNG，校验 PNG 文件头、宽 = `1840`（`920 * 2`）、高合理且图像包含丰富非背景像素（证明字体渲染非空白）。
3. **视觉验收**：
   - 渲染真实样本长图并直接查看图像，确认中文排版、徽章对齐、指标清晰度达到可直接发帖水准。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与全部自动化测试实际运行并通过（67 项 Workspace 测试全通过）
- [x] `whylag-render` 保持零 `windows` 依赖、零 `unsafe` 代码
- [x] 真实样本渲染出的 PNG 长图经视觉核验无中文缺字、无截断、无重叠
- [x] 已按细粒度步骤分别提交并更新 `docs/spec/open-questions.md` 与 `docs/plans/README.md`

## STOP 条件

- `resvg = "0.45"` 在 `stable-x86_64-pc-windows-gnu` 下编译失败且尝试升级/调整版本两次仍失败。
- Windows 系统字体加载后中文渲染为空白豆腐块且排查两次未解决。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实测结果（2026-12-28，Windows 11 + `stable-x86_64-pc-windows-gnu`）**：
  - `resvg v0.45.1`（`usvg v0.45.1` + `tiny-skia v0.11.4` + `fontdb v0.23.0`）纯 Rust 零警告编译通过；
  - 使用真实脱敏样本 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst` 实测 `whylag-cli render`，输出 `1840×2380 px`（`2x` HiDPI，930.5 KiB）高清 PNG 长图；
  - 高分辨率人工视觉复核首版发现长句末尾孤立句号折行，已在 `layout.rs` 补齐中文避头点（Kinsoku）保护与行宽/卡片留白微调，二版复核达到可直接发帖水准；`Q06` 已正式关闭。
- **后续接手事项**：
  - M1 采集层与 M2 引擎 + 原生 PNG 渲染均已全链路打通；下一步可继续补充多场景 `fixtures/` 样本推进 `Q03`/`Q04` 校准，或进入 **M3 `apps/whylag-desktop`（Tauri v2 桌面端，先确认 `Q05` 是否切换 `x86_64-pc-windows-msvc` 工具链）**。
