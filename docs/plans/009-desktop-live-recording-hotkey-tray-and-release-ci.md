# Plan 009: 桌面端实时热键录制（`RegisterHotKey`）、系统托盘驻留、3 秒守卫与 `windows-msvc` Release CI

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat be5a99a..HEAD -- Cargo.toml crates/whylag-collector-win/ apps/whylag-desktop/ docs/spec/prd.md docs/spec/design_spec.md`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M3（Tauri v2 桌面端与 v0.1 发布 — Phase B：实时录制闭环与 Release CI）
- 规模：L
- 风险：MEDIUM
- 依赖：Plan 005（`DONE`）、Plan 006（`DONE`）、Plan 008（`DONE`）
- 规划基准：`be5a99a`, 2026-12-28

## 为什么做这件事

Plan 008 已完成 `apps/whylag-desktop` 的 3 视图界面、本地 20 条历史存储与高清 PNG 长图导出，但实时录制入口仍处于占位状态。本计划按 [prd.md](../spec/prd.md)（第 3~4 节）与 [design_spec.md](../spec/design_spec.md)（第 4 节）打通桌面端**从一键待命 -> 最小化至托盘 -> 游戏内按 `F9` 开录 -> 3 秒帧流守卫与提示音 -> 再按 `F9` 结束并自动弹出诊断报告卡**的完整用户闭环，并建立同时校验跨平台无 Win32 红线与 `x86_64-pc-windows-msvc` 打包发布的 GitHub Actions 流水线。

## 当前状态

- `HEAD`：`be5a99a`（工作区干净；72 项 Workspace 测试全通过；前端 `typecheck`/`vite build` 与真机 `--smoke-test` 全部通过）。
- `crates/whylag-collector-win` 的 `SessionRecorder::record` 目前仅按固定 `Duration` 结束，尚未暴露可由外部热键随时中止的 `record_until` 接口，且尚无 `RegisterHotKey` 全局热键与音频提示模块。
- `apps/whylag-desktop/src-tauri` 尚未启用 Tauri v2 内置 `tray-icon` 特性，也尚未接入实时录制状态机。
- 仓库尚未包含 `.github/workflows/` CI 与 Release 打包流水线。

## 范围边界

**范围内（In scope）：**

- **`whylag-collector-win` 新增桌面实时采集支撑能力（全部 Win32 FFI / `unsafe` 严格隔离于本 Crate）**：
  - `hotkey.rs`：`HotkeySpec` 解析器（支持 `F1`–`F12`、`Ctrl/Alt/Shift + 键` 等）与 RAII `GlobalHotkeyListener`（**严格使用 Win32 `RegisterHotKey` / `UnregisterHotKey` + 专用消息线程，严禁 `SetWindowsHookEx(WH_KEYBOARD_LL)`**）；
  - `audio.rs`：非阻塞轻量提示音 `AudioCue`（开始待命、首帧捕获确认音“滴”、3 秒无帧流三短警报音“嘀-嘀-嘀”、结束双音“滴-滴”）；
  - `recorder.rs`：新增 `foreground_process_info()`（安全读取前台渲染进程 PID 与脱敏进程名）与 `SessionRecorder::record_until(config, stop_flag, on_progress)`（支持热键实时优雅停录并落盘）。
- **`apps/whylag-desktop/src-tauri` 实时录制与系统托盘闭环（零 `unsafe`）**：
  - 启用 Tauri v2 内置 `tray-icon` 特性（复用本地缓存 `tray-icon v0.27.0`），构建系统托盘图标与右键菜单（显示主窗口 / 准备录制 / 停止录制并分析 / 退出）；
  - `recording.rs`：实现 `Idle -> Armed -> Recording -> Analyzing -> Idle` 状态机、`RecordingController`、录制期 `window.hide()` 零合成保活、3 秒无帧流守卫事件与自动回弹报告窗口；
  - 新增 IPC 命令：`get_recording_status`、`arm_recording`、`stop_or_cancel_recording`、`validate_hotkey`，并通过 `whylag://recording-status` 事件实时推送状态。
- **`apps/whylag-desktop/src/` 前端实时录制交互**：
  - 首页将【开始全面体检（托盘待命，按 `F9` 开录）】升级为真实可用主操作，展示待命/录制中/3 秒守卫告警/分析中实时状态条，录完后自动跳转报告页；
  - 设置页接入 `validate_hotkey` 实时校验自定义快捷键。
- **GitHub Actions CI & Release 流水线（`.github/workflows/`）**：
  - `ci.yml`：Windows (`x86_64-pc-windows-msvc`) 全 Workspace 检查、测试与前端构建 + Linux (`ubuntu-latest`) 平台无关 Crate（`whylag-schema` / `whylag-engine` / `whylag-render`）回归校验；
  - `release.yml`：Tag / 手动触发，在 `windows-latest` 上使用 `x86_64-pc-windows-msvc`（静态 `WebView2LoaderStatic.lib`）构建 `whylag-desktop` 与 `whylag-cli` 发布产物。

**范围外（Out of scope）：**

- 游戏内 Overlay 悬浮窗（红线禁区）
- PawnIO CPU 测温、A/B 画质对比与折叠时间轴（属 M4 / v0.2）
- 自动下载/静默安装系统级 `PresentMonService`（继续沿用本地/安装包显式部署策略，见 `Q01`）

## 架构红线检查（执行期间严禁违背）

- 全局热键**严禁使用 `SetWindowsHookEx(WH_KEYBOARD_LL)`**，必须使用 Win32 `RegisterHotKey`。
- 所有 Win32 FFI 与 `unsafe` 必须严格隔离在 `crates/whylag-collector-win` 内并配齐 `// SAFETY:` 注释与 RAII `Drop`；`apps/whylag-desktop` 保持 **零 `unsafe`**。
- `whylag-schema`、`whylag-engine`、`whylag-render` 必须保持 100% 平台无关。
- 工具严格只读、100% 本地零联网遥测。

## 常用命令

```powershell
# 前端类型检查与构建
npm --prefix apps/whylag-desktop run typecheck
npm --prefix apps/whylag-desktop run build

# 全 Workspace Rust 检查与测试
cargo fmt --all -- --check
cargo check --workspace --offline
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline

# 独立启动桌面端并执行冒烟验证
cargo build -p whylag-desktop --features custom-protocol --offline
target\debug\whylag-desktop.exe --smoke-test
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 在 `whylag-collector-win` 实现 `RegisterHotKey`、轻量提示音与可中止录制

在根 `Cargo.toml` 为 `windows` 增配 `Win32_UI_Input_KeyboardAndMouse` 与 `Win32_System_Diagnostics_Debug`，在 `crates/whylag-collector-win/src/` 新增 `hotkey.rs`、`audio.rs`，并在 `recorder.rs` 暴露 `foreground_process_info()` 与 `SessionRecorder::record_until`，补齐 `HotkeySpec` 解析、热键注册回收与可中止录制单元测试。

**Verify:** `cargo fmt --all -- --check; cargo clippy --workspace --all-targets --offline -- -D warnings; cargo test -p whylag-collector-win --offline` → 退出码 0，零警告，所有新增单测通过。
**Commit:** `feat(collector-win): add RegisterHotKey listener, audio cues, and cancellable recording`

### Step 2: 在 `whylag-desktop` 后端实现系统托盘、实时录制状态机与 IPC 命令

在根 `Cargo.toml` 为 `tauri` 开启 `tray-icon` 特性；在 `apps/whylag-desktop/src-tauri/src/` 新增 `recording.rs` 与 `tray.rs`，接入 `RecordingController`、录制期 `window.hide()`、前台游戏锁定、`SessionRecorder::record_until` 后台线程、3 秒帧流守卫告警、录完自动诊断入库并恢复主窗口，并编写状态机与快捷键校验单测。

**Verify:** `cargo fmt --all -- --check; cargo clippy --workspace --all-targets --offline -- -D warnings; cargo test --workspace --offline` → 退出码 0，零警告，全部 Workspace 测试通过。
**Commit:** `feat(desktop): add system tray, RegisterHotKey live recording controller, and 3s guard`

### Step 3: 升级前端首页与设置页对接实时热键录制与事件流

更新 `apps/whylag-desktop/src/`（`types.ts`、`api.ts`、`App.tsx`、`HomeView.tsx`、`SettingsView.tsx`、`styles.css`）：订阅 `whylag://recording-status` 事件、将首页主按钮对接 `arm_recording` / `stop_or_cancel_recording`、展示实时待命/录制/3 秒守卫/分析状态条、录制完成后自动加载并跳转至报告页，并在设置页实时校验快捷键。

**Verify:** `npm --prefix apps/whylag-desktop run typecheck; npm --prefix apps/whylag-desktop run build; cargo clippy --workspace --all-targets --offline -- -D warnings` → 全部退出码 0，零错误零警告。
**Commit:** `feat(desktop): connect live hotkey recording state and auto-open report UI`

### Step 4: 新增 GitHub Actions CI & `windows-msvc` Release 流水线、全链路冒烟验机与收尾

创建 `.github/workflows/ci.yml` 与 `.github/workflows/release.yml`（落实 `Q05` 中保留的 `windows-msvc` Release 打包路径与跨平台边界校验），执行全套本地构建、测试、真机 `--smoke-test`（验证托盘与新 IPC 均正常初始化）与 Markdown 链接校验，更新 `docs/plans/009-*.md` 与 `docs/plans/README.md`。

**Verify:** 全套 Cargo 与前端检查通过，真机 `whylag-desktop.exe --smoke-test` 通过，Markdown 链接/H1 校验零错误。
**Commit:** `ci(release): add GitHub Actions CI and windows-msvc release workflow` + `docs(plans): mark Plan 009 DONE and update M3 milestone`

## 测试计划

1. **`whylag-collector-win` 单元测试**：
   - `HotkeySpec::parse` 覆盖 `F1`–`F12`、大小写、空白、组合键（`Ctrl+Shift+F9`、`Alt+F10`）与非法键名拒绝；
   - `GlobalHotkeyListener` 真机注册不冲突热键并验证 `Drop` 干净释放线程与热键；
   - `foreground_process_info()` 在真机调用不 panic 且返回脱敏进程名。
2. **`whylag-desktop` 状态机与 IPC 单元测试**：
   - 验证 `RecordingPhase` 状态迁移（`Idle -> Armed -> Recording -> Analyzing -> Idle`）与非法重复待命保护；
   - 验证 `validate_hotkey` 正常与异常输入处理。
3. **前端构建与真机冒烟**：
   - `tsc --noEmit` + `vite build` 零错误；
   - `whylag-desktop.exe --smoke-test` 验证托盘图标初始化、WebView2 渲染与 `get_recording_status` + `get_system_overview` 真实 IPC 往返。

## 完成标准（Done criteria）

- [x] `whylag-collector-win` 全局热键严格使用 `RegisterHotKey`（零键盘钩子），且全部 `unsafe` 配有 `// SAFETY:` 注释
- [x] `apps/whylag-desktop` 保持零 `unsafe`，托盘驻留、实时录制状态机、3 秒守卫与自动弹出报告完整打通
- [x] `.github/workflows/ci.yml` 与 `.github/workflows/release.yml` 就位，保留 `windows-msvc` Release 打包与 Linux 平台无关红线校验
- [x] 全套 Cargo 检查（`fmt` / `check` / `clippy -D warnings` / `test`：77 项测试全通过）、前端 `typecheck` / `build` 与真机 `--smoke-test` 全部通过
- [x] 已按步骤原子提交并更新 `docs/plans/README.md`

## STOP 条件

- `tauri` 启用 `tray-icon` 特性在 `windows-gnu` 下链接失败或运行时托盘创建失败，尝试排查两次仍未解决。
- 任意改动导致 `whylag-schema` / `whylag-engine` / `whylag-render` 引入平台依赖。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实测结果（2026-12-28，Windows 11 + `stable-x86_64-pc-windows-gnu`）**：
  - `tauri` 启用内置 `tray-icon` 特性（`tray-icon v0.27.0`）在 `windows-gnu` 下零警告编过；
  - `GlobalHotkeyListener` 严格使用 Win32 `RegisterHotKey` / `UnregisterHotKey`，并在受限沙箱令牌下将 `E_ACCESSDENIED (0x80070005)` 结构化映射为 `CollectorError::PermissionDenied`；
  - `cargo build -p whylag-desktop --features custom-protocol` 构建产物实机运行 `target\debug\whylag-desktop.exe --smoke-test` 通过，输出 `WHYLAG_DESKTOP_SMOKE_OK: overview=15583MiB;history=0;fixtures=2;rec=idle`（退出码 `0`）；
  - 全 Workspace 77 项测试零警告通过，前端产物体积 `253.37 kB`（gzip `78.90 kB`）。
- **手工真机联调与后续修复记录（2026-12-28，Windows 11 + 《鸣潮》全屏独占）**：
  - 真机实测发现：当《鸣潮》（带 ACE 反作弊 / 提权运行）处于全屏独占前台时，普通权限启动的 `whylag-desktop.exe` 会被 Windows UIPI 拦截 `RegisterHotKey`（`WM_HOTKEY`），以管理员身份运行后 `F9` 实时录制闭环即刻正常；
  - 已补充提交 `7c6dba1` 与 `b42338c`：落地只读 `TokenElevation` 检测、首页/设置页透明权限状态提示与标准 UAC 一键【以管理员身份重启】（`ShellExecuteW("runas")`），并同步修复私有服务管道单调递增命名、回调放锁后刷新托盘/事件、重复待命先释放旧热键三处并发隐患（全 Workspace 79 项测试全通过）；
  - **已确认分层权限策略（已同步回写 `prd.md` 与 `design_spec.md`）**：v0.1 坚持“默认普通权限 + 按需透明提权”（不写死 `requireAdministrator`）；若后续社区反馈提权游戏用户对 UAC 敏感，在 v0.2 增量补齐“选进程直录（免热键）”模式，并视发布阶段推进 `PresentMonService` 服务特权分离与签名 `UIAccess`。
  - 后续可按真实玩家场景继续补充 `fixtures/` 样本推进 `Q03`/`Q04` 阈值校准，并在发布首个 `v0.1.0` Tag 时触发 `.github/workflows/release.yml`（`windows-msvc`）验证官方 NSIS/MSI 安装包构建。
