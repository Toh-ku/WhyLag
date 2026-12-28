# Plan 008: `apps/whylag-desktop` Tauri v2 桌面端骨架、3 视图离线诊断工作台与高清 PNG 导出

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat ad770c7..HEAD -- docs/spec/prd.md docs/spec/design_spec.md docs/spec/open-questions.md Cargo.toml crates/whylag-render/ crates/whylag-engine/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M3（Tauri v2 桌面端与 v0.1 发布 — Phase A：桌面骨架 + 离线诊断工作台 + 长图导出）
- 规模：L
- 风险：MEDIUM
- 依赖：Plan 003（`DONE`）、Plan 006（`DONE`）、Plan 007（`DONE`）；已关闭 `Q05` 与 `Q06`
- 规划基准：`ad770c7`, 2026-12-28

## 为什么做这件事

M1（Windows 采集闭环）与 M2（纯 Rust 诊断引擎 + `resvg` 原生 PNG 渲染）均已就绪，且已在真机上实测验证 **`stable-x86_64-pc-windows-gnu` 可零警告编译并运行 Tauri v2 + Edge WebView2**（详见 [Q05](../spec/open-questions.md)）。
本计划开启 M3，先将 `apps/whylag-desktop` 正式接入仓库与 Cargo Workspace，按照 [prd.md](../spec/prd.md)（第 5 节）完成克制的 **3 视图桌面界面（首页 / 全面体检报告卡 / 设置页）**、本地 20 条历史记录存储与一键原生 PNG 长图/脱敏回放包导出，让桌面端先在离线回放与系统硬件体检上跑通完整闭环，为下一步（Plan 009：托盘常驻 + `RegisterHotKey` 全局热键 + 3 秒帧流守卫 + 实时录制）打下稳固底座。

## 当前状态

- `HEAD`：`ad770c7`（工作区干净；67 项 Workspace 测试全通过）。
- `apps/whylag-desktop/` 尚未初始化，根 `Cargo.toml` 尚未将其加入 `[workspace.members]`。
- 本机环境已核验：`stable-x86_64-pc-windows-gnu`（Rust `1.101.0` + `gcc 13.2.0` + `windres.exe`）、`Node v24.20.0`、`pnpm`、`Edge WebView2 Runtime 159.0.4402.78`。
- `crates/whylag-schema`、`whylag-engine`、`whylag-render`、`whylag-collector-win` 已提供完整库 API。

## 范围边界

**范围内（In scope）：**

- **工程骨架与双工具链兼容**：
  - 初始化 `apps/whylag-desktop/`（Vite + React + TypeScript 前端 + `src-tauri/` Tauri v2 Rust 后端），并将 `apps/whylag-desktop/src-tauri` 接入根 `Cargo.toml` `[workspace.members]`；
  - `src-tauri` 继承 Workspace Lints（零 `unsafe`、`-D warnings`、`missing_docs`），仅通过 `[target.'cfg(windows)'.dependencies]` 条件引入 `whylag-collector-win`；
  - 生成规范的 WhyLag 应用图标（`icons/icon.ico`、`icons/32x32.png`、`icons/128x128.png`），更新 `.gitignore` 允许追踪 `apps/whylag-desktop/src-tauri/icons/*.png` 并忽略 `src-tauri/gen/`；
  - 保持代码与构建配置对 **`x86_64-pc-windows-gnu`（本地开发）与 `x86_64-pc-windows-msvc`（保留给未来 Release CI）双目标兼容**。
- **Rust 后端状态管理与 Tauri IPC 命令（`apps/whylag-desktop/src-tauri/src/`）**：
  - `error.rs`：序列化友好的结构化命令错误 `DesktopError`；
  - `store.rs`：本地持久化存储（`%LOCALAPPDATA%\WhyLag\`，支持单元测试传入自定义临时目录）：
    - 历史记录管理（最多保留最近 20 条，支持列表查询、按 ID 读取完整 `DiagnosisReport`、删除单条、清空全部、记录脱敏校验）；
    - 用户设置持久化（快捷键文本默认 `F9`、提示音开关与音量 `0..=100`、系统通知开关、自定义 `PresentMon` 路径覆盖）；
  - `commands.rs`：Tauri IPC 命令：
    - `get_system_overview`：读取脱敏本机硬件摘要（精确 `MiB`、CPU、独显/核显列表、物理内存、存储介质类型）与 `PresentMon` 服务探针状态；
    - `pick_archive_and_diagnose` / `diagnose_archive_path`：通过原生系统文件对话框（`tauri-plugin-dialog`）或显式路径读取 `.whylag.jsonl.zst`，调用 `whylag-engine::diagnose_archive_file` 诊断并写入本地历史记录；
    - `list_history` / `load_history_report` / `delete_history_entry` / `clear_history`；
    - `export_report_png`：通过原生保存对话框调用 `whylag-render::render_report_to_png_file` 导出 2x 高清 PNG 诊断长图；
    - `export_sanitized_archive`：校验并导出脱敏 `.whylag.jsonl.zst` 回放包副本；
    - `get_settings` / `save_settings` / `open_data_dir`；
- **3 视图前端 UI（`apps/whylag-desktop/src/`，严格遵守 `prd.md` 第 5 节）**：
  - **首页（Home）**：顶部本机硬件配置摘要条（精确 `MiB`）+ `PresentMon` 就绪徽章 + 右上角【设置】入口；居中醒目【开始全面体检】主操作卡（清晰展示三步录制指引 + 立即可用的【打开离线回放包体检】与【快速体验内置演示/拖放导入】入口，同时注明实时热键录制将在 Plan 009 接入）；底部【最近体检记录】（默认展示最近 5 条，可切换展开全部最近 20 条）。
  - **全面体检报告卡（Report）**：与 `whylag-render` 深色卡片同源的视觉排版：顶部标题/分辨率/有效时长/帧生成标记 + 【保存高清 PNG 长图】与【导出脱敏回放包】按钮；红/黄/绿/灰状态灯主/次因 + 置信度徽章 + 一句话白话结论；3 列流畅度 KPI；卡顿元凶比例条拆解与过滤脏片段透明提示；分色排序行动清单；可折叠 `[▶ 展开专业数据]` 6 宫格（缺失指标诚实展示“未提供”）。
  - **设置页（Settings）**：热键偏好（默认 `F9`）、提示音开关与音量、系统通知开关、`PresentMon` 状态检测刷新、本地数据目录打开与历史清理、100% 本地零上传隐私声明。

**范围外（Out of scope，留待 Plan 009）：**

- Win32 `RegisterHotKey` 全局热键注册、系统托盘驻留与 `window.hide()` 录制状态机
- 3 秒帧流守卫、开始/告警/结束音效播放与 Windows Toast 通知
- 桌面端实时启动 `SessionRecorder` 录制（Plan 008 先在首页预留入口说明，由 Plan 009 正式接线）
- GitHub Actions Release CI（`windows-msvc` NSIS/MSI 自动打包流水线，在 Plan 009 同步补齐）

## 架构红线检查（执行期间严禁违背）

- 严格遵守 `AGENTS.md`：桌面端不得直接调用厂商 GPU SDK，不得引入键盘钩子，不得包含任何联网上报/埋点代码（100% 本地离线运行）。
- `whylag-schema`、`whylag-engine`、`whylag-render` 不得反向依赖桌面端；`src-tauri` 零 `unsafe` 代码。
- 所有内存/显存数字统一精确显示 `MiB`，不私自四舍五入为 `GB`。
- 所有配置与构建脚本必须同时兼容本地 `x86_64-pc-windows-gnu` 与未来 CI `x86_64-pc-windows-msvc`。

## 常用命令

```powershell
# 前端依赖安装（Windows 沙箱外执行 pnpm install）
pnpm --dir apps/whylag-desktop install

# 前端类型检查与构建
pnpm --dir apps/whylag-desktop run typecheck
pnpm --dir apps/whylag-desktop run build

# 全 Workspace Rust 检查与测试
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 初始化 `apps/whylag-desktop` Tauri v2 + Vite/React/TS 骨架并接入 Workspace

创建 `apps/whylag-desktop/` 前端工程（`package.json`、`tsconfig.json`、`vite.config.ts`、`index.html`、占位 `src/`）与 `apps/whylag-desktop/src-tauri/`（`Cargo.toml`、`build.rs`、`tauri.conf.json`、`capabilities/default.json`、生成的 WhyLag 品牌 `.ico`/`.png` 图标），更新根 `Cargo.toml`（加入 `apps/whylag-desktop/src-tauri` 与共享 `tauri` / `tauri-build` / `tauri-plugin-dialog` 依赖）及 `.gitignore`，安装前端依赖并验证前后端均可干净构建。

**Verify:** `pnpm --dir apps/whylag-desktop run build; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings` → 全部退出码 0，零警告，确认 `WebView2Loader.dll` 出现在输出目录。
**Commit:** `feat(desktop): scaffold Tauri v2 and React/Vite desktop workspace member`

### Step 2: 实现 Rust 后端本地存储（历史/设置）与 Tauri IPC 命令层

在 `apps/whylag-desktop/src-tauri/src/` 实现 `error.rs`、`store.rs`、`commands.rs` 与 `lib.rs`/`main.rs`，打通本机硬件与 `PresentMon` 概览查询、离线 `.whylag.jsonl.zst` 对话框打开与诊断、最多 20 条本地历史持久化、设置读写、一键 `whylag-render` PNG 导出与脱敏回放包导出，并编写 `store.rs` 与 `commands.rs` 的单元测试（覆盖 20 条上限淘汰、设置持久化、隐私路径拦截、真实 `fixtures/` 样本诊断与 PNG 导出）。

**Verify:** `cargo fmt --all -- --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace` → 退出码 0，零警告，新增桌面端单测全通过。
**Commit:** `feat(desktop): add Tauri IPC commands, local history store, and PNG export`

### Step 3: 构建 3 视图桌面端前端 UI（首页 / 体检报告卡 / 设置页）

在 `apps/whylag-desktop/src/` 实现强类型 TypeScript IPC 契约（与 `whylag-schema` JSON 字段严格 1:1 对应）、深色主题视觉样式、首页（硬件摘要条 + 开始体检/打开离线包卡 + 最近历史列表）、全面体检报告卡（严格对齐 `prd.md` 第 5.2 节与 `whylag-render` 视觉语言，含一键导出高清 PNG 与导出脱敏回放包、可折叠专业数据区）与设置页（热键/提示音/通知/PresentMon 状态/本地目录与隐私承诺）。

**Verify:** `pnpm --dir apps/whylag-desktop run typecheck; pnpm --dir apps/whylag-desktop run build; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings` → 全部退出码 0，零类型错误、零警告。
**Commit:** `feat(desktop): implement 3-view home, diagnosis report card, and settings UI`

### Step 4: 全链路集成验机（实测构建、启动自检与真实样本诊断/出图）与收尾

执行全套 Workspace 检查（`fmt` / `check` / `clippy -D warnings` / `test`）与前端生产构建，使用内置 `--smoke-test`（或自动退出探针模式）实机启动编译出的 `whylag-desktop.exe` 验证前端资源加载、WebView2 IPC 连通性及使用真实 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst` 完成诊断与 PNG 导出，同步更新 `docs/plans/008-*.md` 与 `docs/plans/README.md`（标为 `DONE`）。

**Verify:** 全套 Cargo 与前端检查通过，真机桌面端启动与真实样本 IPC 冒烟验证通过，Markdown 相对链接/H1 检查零错误。
**Commit:** `docs(plans): mark Plan 008 DONE after desktop workbench verification`

## 测试计划

1. **本地历史与设置持久化测试（`store.rs`）**：
   - 验证插入超过 20 条记录时自动按时间保留最新 20 条并清理旧条目；
   - 验证保存/读取用户设置（快捷键、音量边界裁剪 `0..=100`、通知开关）往返一致；
   - 验证历史索引中严禁持久化未脱敏的个人路径。
2. **离线诊断与 PNG 导出命令测试（`commands.rs`）**：
   - 使用真实脱敏样本 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst` 测试诊断落历史库、加载报告与导出 2x PNG 文件（校验 PNG 魔数头与非零尺寸）。
3. **前端静态与生产构建校验**：
   - `tsc --noEmit` 严格 TypeScript 类型检查零错误；
   - `vite build` 成功输出 `dist/` 静态产物并正确被 `tauri::generate_context!()` 打包嵌入。
4. **真机桌面端冒烟测试**：
   - 启动 `whylag-desktop.exe` 核验 `WebView2Loader.dll` 同目录自动就绪、窗口正常渲染且 JS ↔ Rust IPC 正常响应。

## 完成标准（Done criteria）

- [x] `apps/whylag-desktop/src-tauri` 接入根 Cargo Workspace 且全套 Cargo 检查（`fmt` / `check` / `clippy -D warnings` / `test`）零错误零警告（72 项 Workspace 测试全通过）
- [x] 前端 `typecheck` 与 `vite build` 零错误通过（产物 `249.26 kB` / `77.63 kB gzip`）
- [x] 3 视图（首页 / 体检报告卡 / 设置页）完整打通离线回放包诊断、20 条本地历史、原生 PNG 长图导出与脱敏回放包导出
- [x] 真机 `x86_64-pc-windows-gnu` 启动验证通过（`WHYLAG_DESKTOP_SMOKE_OK: overview=15583MiB;history=0;fixtures=2`），且未破坏未来 `x86_64-pc-windows-msvc` Release CI 兼容性
- [x] 已按细粒度步骤分别提交并更新 `docs/plans/README.md`

## STOP 条件

- `tauri-plugin-dialog` 或新增 Tauri 插件在 `stable-x86_64-pc-windows-gnu` 下编译或链接失败，尝试排查两次未解决。
- 引入 `apps/whylag-desktop/src-tauri` 后导致既有 5 个 Crate 出现依赖冲突或破坏 `whylag-schema` / `whylag-engine` / `whylag-render` 平台无关红线。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实测结果（2026-12-28，Windows 11 + `stable-x86_64-pc-windows-gnu`）**：
  - Tauri v2（`tauri v2.13.1`、`tauri-plugin-dialog v2.9.0`、`wry v0.58.2`、`webview2-com-sys v0.39.1`）在无 MSVC 的 `windows-gnu` 环境下零警告编过；移除移动端专用的 `cdylib` 产物类型，规避了 Windows PE 65,535 导出序号上限报错；
  - 输出目录自动携带 `WebView2Loader.dll`（160,880 B），同时已在 `third_party/webview2/WebView2Loader.dll`（被 `.gitignore` 忽略）留存副本；
  - 前端 React 19 + Vite 6 + TypeScript 生产包 `dist/assets/*.js` 为 `249.26 kB`（gzip `77.63 kB`），CSS `11.78 kB`（gzip `2.75 kB`）；
  - 通过 `cargo build -p whylag-desktop --features custom-protocol` 构建独立可执行文件并实机运行 `whylag-desktop.exe --smoke-test`，真机 WebView2 窗口正常加载内嵌前端并完成前后端 IPC 握手（`WHYLAG_DESKTOP_SMOKE_OK: overview=15583MiB;history=0;fixtures=2`），零错误退出。
- **Plan 009 接手清单**：
  - 接入 Win32 `RegisterHotKey` 全局热键（默认 `F9`，严禁键盘钩子）、系统托盘驻留与录制期 `window.hide()`；
  - 接入 3 秒帧流守卫、开始/告警/结束音效与 Windows Toast 通知，将首页“实时热键录制”按钮正式对接 `whylag-collector-win::SessionRecorder`；
  - 补齐 GitHub Actions Release CI（保留使用 `windows-latest` + `x86_64-pc-windows-msvc` 进行静态链接 `WebView2LoaderStatic.lib` 与官方 NSIS/MSI 打包）。
