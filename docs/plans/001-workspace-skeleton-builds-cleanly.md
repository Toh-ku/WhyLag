# Plan 001: Cargo Workspace 工程骨架零警告编译运行且与文档体系对齐

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报，不要擅自发挥。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat <planned-at-sha>..HEAD -- docs/ Cargo.toml`
> （注：本计划执行时仓库尚未创建首个 commit，待维护者执行首次提交后以该 commit 作为后续计划基准。）

## 基本信息

- 里程碑：M0
- 规模：S
- 风险：LOW
- 依赖：ADR-0001、ADR-0002、ADR-0003
- 规划基准：`unborn-main`（首次 commit 前），2026-12-27

## 为什么做这件事

在编写任何业务代码之前，建立符合 [design_spec.md](../spec/design_spec.md) 分层约束的 Rust Cargo Workspace 工程骨架，确保所有静态检查（`rustfmt`、`clippy -D warnings`、`unused_dependencies`）在第一天就零警告通过，并同步把 `spec/open-questions.md`、`plans/README.md` 与现状文档对齐。

## 当前状态

- `docs/spec/`（`prd.md`、`design_spec.md`、`glossary.md`、`open-questions.md`）、`docs/adr/`（`ADR-0001`~`0003`）与 `docs/plans/` 目录已建立；
- 本机已安装 Rust `1.101.0`（`stable-x86_64-pc-windows-gnu`），Git 仓库已初始化（`main` 分支，尚无 commit）；
- 尚未编写任何业务数据结构或采集逻辑代码。

## 范围边界

**范围内（In scope）：**

- 根 `Cargo.toml`、`rust-toolchain.toml`、`.gitignore`、`.editorconfig`、`README.md`
- 5 个 Workspace Crate 空壳与依赖拓扑：`whylag-schema`、`whylag-engine`、`whylag-render`、`whylag-collector-win`、`whylag-cli`
- `apps/whylag-desktop/README.md` 与 `fixtures/README.md` 占位规范
- 填充 `docs/spec/open-questions.md`、补齐 `design_spec.md` 的 `**(待验证)**` 标记、填充 `docs/plans/README.md` 里程碑表

**范围外（Out of scope）：**

- 任何具体 Schema 字段定义、诊断算法逻辑、PresentMon/Win32 FFI 代码或第三方依赖引入
- `apps/whylag-desktop` 的 Tauri v2 / 前端脚手架初始化

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli
```

## 实施步骤

### Step 1: 建立 Workspace 根配置与 5 个 Crate 依赖骨架

创建根 `Cargo.toml`、`rust-toolchain.toml`、`.gitignore`、`.editorconfig`、`README.md`，以及 `crates/` 下 5 个 Crate 的 `Cargo.toml` 与最小占位入口文件；用 `use <crate> as _;` 保持依赖边声明清晰且不触发 Cargo 1.101 `unused_dependencies` 警告。

**Verify:** `cargo check --workspace` → 退出码 0，无任何 warning。

### Step 2: 跑通全量静态检查、测试与 CLI 占位运行

确保 doc comments 符合 `clippy::pedantic`（含 `doc_markdown` 反引号规范），通过格式化、Clippy 严格模式与单测骨架检查。

**Verify:** `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; cargo run -p whylag-cli` → 全部退出码 0，输出 `whylag-cli workspace skeleton initialized.`。

### Step 3: 对齐文档体系

填充 `docs/spec/open-questions.md`（`Q01`~`Q06`），在 `docs/spec/design_spec.md` 中为未核实假设补标 `**(待验证)**` 并对齐里程碑 `M0`~`M4`，更新 `docs/spec/prd.md`、`docs/plans/README.md` 与根 `README.md` 的交叉引用。

**Verify:** 检查所有文档相对链接目标存在且无断链。

## 测试计划

本计划仅包含工程骨架，无新增业务逻辑测试；要求 `cargo test --workspace` 完整编过并执行 0 failed。

## 完成标准（Done criteria）

- [x] 仓库静态检查与本计划涉及的全部测试均实际运行并通过
- [x] 如有行为、契约或架构边界变动，已同步更新 `docs/spec/`、`docs/adr/README.md`
- [x] 已将已知未核实假设登记至 `docs/spec/open-questions.md`
- [x] 已在 `plans/README.md` 更新本计划状态为 `DONE`

## STOP 条件

- 发现 `docs/spec/` 中记录的某项事实与实际情况不符（先记录到 `docs/spec/open-questions.md` 并停下汇报）。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **工具链提醒（已登记为 `Q05`）**：当前本地默认工具链为 `stable-x86_64-pc-windows-gnu`（Rust `1.101.0`）。该工具链可顺利编译 M0 与纯 Rust 核心库，但进入 M1（Windows SDK / PresentMon C 接口对接）及 M3（Tauri v2 / WebView2）前，强烈建议安装 Visual Studio C++ Build Tools 并切换至 `stable-x86_64-pc-windows-msvc`。
- 仓库尚无初始 commit，建议维护者在检查无误后执行首次 `git commit`，供后续 `Plan 002+` 填写准确的 `planned-at-sha`。
