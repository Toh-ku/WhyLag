# Plan 006: 轻量内核 `ETW`（`DiskIO` / `HardFault`）事件采集与 M1 采集层闭环

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat e062b8a..HEAD -- docs/spec/design_spec.md docs/adr/0002-windows-supplemental-collectors.md Cargo.toml crates/whylag-collector-win/ crates/whylag-cli/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M1（采集原型与离线回放契约 — 第 4 个子计划，补齐 L3 轻量内核 ETW 闭环）
- 规模：M
- 风险：MEDIUM
- 依赖：Plan 004（`DONE`）、Plan 005（`DONE`）、ADR-0002（`Accepted`）
- 规划基准：`e062b8a`, 2026-12-28

## 为什么做这件事

按 [ADR-0002](../adr/0002-windows-supplemental-collectors.md) 与 [design_spec.md](../spec/design_spec.md)，200ms 轮询（5 Hz）只能捕捉宏观均值，无法精确捕获 30~80ms 级别的瞬时物理读盘与硬分页尖峰。

完成本计划后，`whylag-collector-win` 将具备**零冲突、独立命名、统一 QPC 时钟**的轻量内核 `ETW`（仅订阅 `DiskIO` 与 `HardFault`）消费者，并将毫秒级对齐的 `KernelStutterEvent` 流式写入 `.whylag.jsonl.zst` 回放包，彻底打通 M1 的 L1+L2+L3 全链路采集与维度 B（`RamPaging` / `DiskReadLatency` / `BackgroundProcess` 磁盘抢占）精准归因；在无管理员权限的非提权终端下优雅降级为 `Unavailable` 而不阻塞录制。

## 当前状态

- `HEAD`：`e062b8a`（工作区干净；54 项 Workspace 测试全通过，含首份真实游戏回归样本 `fixtures/d4-ram-paging/`）。
- `whylag-schema` 已定义 `KernelStutterEvent::DiskIo` / `KernelStutterEvent::HardFault` 及 `TelemetrySample::kernel_events` 契约与脱敏校验。
- `whylag-engine::dimension_b` 已实现 `[T - 150ms, T + 50ms]` 窗口内对 `KernelStutterEvent` 的因果吸收归因逻辑。
- `whylag-collector-win` 尚未接入内核 `ETW`，当前 `TelemetrySample::kernel_events` 恒为空向量。

## 范围边界

**范围内（In scope）：**

- 在根 `Cargo.toml` 为 `windows` 启用 `Win32_System_Diagnostics_Etw` 特性
- 新增 `crates/whylag-collector-win/src/etw.rs`（所有 `unsafe` 附 `// SAFETY:` 注释，全部句柄用 RAII `Drop` 托管）：
  - **纯 Rust 解析与聚合层**（平台无关、可全量离线单测）：
    - `DiskIo_TypeGroup1`（v2/v3，x64 布局）与 `PageFault_HardFault` 二进制 payload 解码；
    - `HighResResponseTime`（QPC ticks）到毫秒延迟精确换算与低噪声过滤（仅保留显著延迟或大块物理读盘事件，控制回放包体积）；
    - `HardFault` 短窗口（~25ms）按进程聚合器，防止高换页场景下 JSONL 事件爆炸同时保持维度 B `[-150ms, +50ms]` 窗口内的毫秒级对齐精度；
    - `ProcessNameCache`：结合 `NtQuerySystemInformation` 映射 `PID` / `TID` -> 脱敏进程名（通过 `sanitize_process_name`），无需对反作弊进程调用 `OpenProcess`。
  - **RAII Windows 实时内核会话 `KernelEtwCollector`**：
    - 使用 `EVENT_TRACE_SYSTEM_LOGGER_MODE | EVENT_TRACE_REAL_TIME_MODE` 与独立命名会话 `WhyLagKernelETW_<pid>_<nonce>`（**不抢占全局 `"NT Kernel Logger"`**）；
    - 强制设置 `Wnode.ClientContext = 1`（`QPC` 时钟域），与 `PresentMon` 和 `QpcClock` 零漂移对齐；
    - 仅启用 `EVENT_TRACE_FLAG_DISK_IO | EVENT_TRACE_FLAG_MEMORY_HARD_FAULTS`；
    - 后台消费线程运行 `ProcessTrace`，将事件通过有界队列传递给录制主循环；`Drop` 时调用 `ControlTraceW(EVENT_TRACE_CONTROL_STOP)`、`CloseTrace` 并 `join` 线程，确保零会话/线程泄漏；
    - 遇到 `ERROR_ACCESS_DENIED`（如非提权终端）返回结构化 `CollectorError::PermissionDenied`。
- 更新 `crates/whylag-collector-win/src/recorder.rs` 与 `crates/whylag-cli/src/main.rs`：
  - `SessionRecorder` 自动尝试开启 `KernelEtwCollector`；若权限不足则优雅降级继续录制 L1+L2+L3，并在 `RecordProgress` / `RecordSummary` 透明报告内核 ETW 启用状态与捕获事件数；
  - 将捕获的 `KernelStutterEvent` 按事件自身 `QPC` 时间戳流式写入 `.whylag.jsonl.zst`；
  - `whylag-cli record` 展示内核 ETW 状态与捕获事件计数。

**范围外（Out of scope）：**

- `D3DKMTQueryStatistics` PDH 缺失降级（留待后续加固）
- PawnIO 可选 CPU 测温（属 M4）
- `whylag-render` PNG 长图渲染（属 Plan 007 / M2）
- 批量采集 15~20 份多场景 `fixtures/` 样本（由维护者使用本计划产出持续录制积累）

## 架构红线检查（执行期间严禁违背）

- 严禁劫持全局 `"NT Kernel Logger"` 会话，必须使用独立命名的 `EVENT_TRACE_SYSTEM_LOGGER_MODE` 会话并在 `Drop` 时彻底停止清理。
- 严禁使用系统墙钟时间，ETW 会话必须使用 `ClientContext = 1`（`QPC`）。
- 严禁记录完整文件路径或个人目录，所有进程名必须经 `sanitize_process_name` 脱敏。
- 内核 ETW 权限不足或启动失败时必须优雅降级，绝不中断主录制流程。
- 所有 `unsafe` 仅限 `whylag-collector-win` 且逐块标注 `// SAFETY:`，生产路径零 `.unwrap()`。

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 启用 `ETW` 特性并实现纯 Rust 内核事件解码、聚合与脱敏层（`etw.rs`）

在根 `Cargo.toml` 启用 `Win32_System_Diagnostics_Etw`，在 `crates/whylag-collector-win/src/process.rs` 扩展 `PID`/`TID` 进程名快照映射（复用 `NtQuerySystemInformation`，零 `OpenProcess`），在 `crates/whylag-collector-win/src/etw.rs` 实现 `DiskIo_TypeGroup1` 与 `PageFault_HardFault` 二进制解析、`HardFault` 25ms 突发聚合器与低噪声过滤逻辑，配套完整单元测试。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win etw` → 退出码 0，零警告，所有解码与聚合单测通过。
**Commit:** `feat(collector-win): add kernel ETW DiskIO and HardFault payload decoders and aggregator`

### Step 2: 实现 RAII `KernelEtwCollector` 独立实时内核会话

在 `crates/whylag-collector-win/src/etw.rs` 实现 `KernelEtwCollector`（`StartTraceW`、`OpenTraceW`、后台 `ProcessTrace` 回调线程、`drain_events()`、`Drop` 时 `ControlTraceW(STOP)` + `CloseTrace` + 线程 `join`），处理 `ERROR_ACCESS_DENIED` -> `CollectorError::PermissionDenied`，补齐实时会话生命周期/权限降级测试。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win etw` → 退出码 0，零警告，无残留内核 ETW 会话。
**Commit:** `feat(collector-win): add RAII KernelEtwCollector real-time system logger session`

### Step 3: 接入 `SessionRecorder` 优雅降级与 `whylag-cli record` 状态展示

更新 `crates/whylag-collector-win/src/recorder.rs` 与 `crates/whylag-cli/src/main.rs`：
- `SessionRecorder::record` 自动尝试启动 `KernelEtwCollector`，成功则实时消费并按精确 `QPC` tick 写入 `TelemetrySample { kernel_events, .. }`，遇权限不足则发出降级提示继续完成录制；
- 在 `RecordProgress` / `RecordSummary` 与 CLI 输出中明确展示 `Kernel ETW: Active / Degraded (requires Administrator)` 与捕获的内核事件数量；
- 新增从 `etw` 聚合产出到 `whylag-engine` 维度 B `DiskReadLatency` / `RamPaging` 归因的联调单元测试。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace` → 全部退出码 0，零警告。
**Commit:** `feat(collector-win,cli): integrate kernel ETW events into SessionRecorder with graceful degradation`

### Step 4: 真机验证与 Plan 006 状态收尾

在本机核验 `whylag-cli record` 的内核 ETW 状态（非提权下验证优雅降级与零报错；若维护者后续在管理员终端实测捕获到真实 `DiskIo`/`HardFault` 事件则可记录实测数据），确认无任何残留 `WhyLagKernelETW_*` 会话（`logman query -ets`），更新 `docs/plans/006-*.md` 与 `docs/plans/README.md`。

**Verify:** 全仓库 Markdown 链接/H1 检查零错误，全套 Cargo 检查零警告，工作区干净。
**Commit:** `docs(plans): update Plan 006 status and kernel ETW verification notes`

## 测试计划

1. **二进制 payload 解码单元测试（`etw.rs`）**：
   - 构造标准 64-bit `DiskIo_TypeGroup1` v2 与 v3 字节负载，验证 `TransferSize`、`HighResResponseTime` -> `latency_ms`（QPC 换算）及 `IssuingThreadId` 解析；
   - 构造 64-bit `PageFault_HardFault` 字节负载，验证 `InitialTime`、`TThreadId`、`ByteCount` 解析；
   - 验证截断/畸形 payload 安全返回 `None` 绝不 panic。
2. **聚合与脱敏单元测试（`etw.rs`）**：
   - 验证 25ms 窗口内同进程多次 `HardFault` 合并为单条带 `count` 的 `KernelStutterEvent::HardFault`，跨窗口自动刷出；
   - 验证低延迟小块 `DiskIo` 被过滤、高延迟（>= 5ms）或大块读盘被保留且进程名经 `sanitize_process_name` 脱敏。
3. **实时会话与权限降级测试（`etw.rs`）**：
   - 在本机启动 `KernelEtwCollector::start(...)`：具备管理员权限时验证正常启动、`drain_events` 与 `Drop` 回收；非提权环境验证返回 `CollectorError::PermissionDenied` 且无残留会话。
4. **录制端到端验证**：
   - 运行 `whylag-cli record` 验证内核 ETW 降级/启用行为及生成的 `.whylag.jsonl.zst` 严格通过 `whylag-schema` 校验。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与全部自动化测试实际运行并通过（60 项 Workspace 测试全通过）
- [x] `KernelEtwCollector` 独立命名系统会话与 `Drop` 回收机制实现完成，非提权环境实测优雅降级不中断录制且无残留会话
- [x] 所有 `unsafe` 严格隔离在 `whylag-collector-win` 且均附 `// SAFETY:` 注释，生产路径零 `.unwrap()`
- [x] 已按细粒度步骤分别提交并更新 `docs/plans/README.md` 与维护备注

## STOP 条件

- `windows v0.61` `Win32_System_Diagnostics_Etw` 结构体布局在 `windows-gnu` 工具链下出现链接/ABI 异常，且尝试修复两次仍失败。
- `StartTraceW` 无法正确停止残留 `WhyLagKernelETW_*` 会话导致系统会话泄漏。
- 发现 `whylag-schema` 现有 `KernelStutterEvent` 契约无法承载必要字段而被迫修改公共契约（先停下确认）。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实测结果（2026-12-28，Windows 11 + `stable-x86_64-pc-windows-gnu`）**：
  - `windows v0.61.3`（新增 `Win32_System_Diagnostics_Etw` + `Win32_System_Time`）在 `windows-gnu` 下零警告编译通过；
  - 60 项全量单测（含 `DiskIo_TypeGroup1` v2/v3、`PageFault_HardFault` 解码、25ms 突发聚合、脱敏过滤及 `etw -> recorder -> whylag-engine` 维度 B `DiskReadLatency` / `RamPaging` 联调单测）全部通过；
  - 本机非提权标准终端实测 `whylag-cli record`：`Kernel ETW` 优雅降级输出 `Degraded (requires Administrator privileges for kernel DiskIO/HardFault ETW)`，不影响 L1/L2/L3 录制，`logman query -ets` 确认零 `WhyLagKernelETW_*` 残留会话。
- **管理员终端真机内核 `ETW` 端到端验收通过（2026-12-28，状态正式更新为 `DONE`）**：
  - 首次管理员实测暴露 Windows `ProcessTrace` 未传 `PROCESS_TRACE_MODE_RAW_TIMESTAMP` 时会将 `ClientContext = 1` 的 QPC 时间戳隐式转为 1601 `FILETIME`，已通过 `aa4db93` 修复并补充 QPC 范围单元测试断言；
  - 修复后复测 30s 真实 3D 游戏（`Client-Win64-Shipping.exe`，2560×1600，`RTX 4060 Laptop GPU` + `15583 MiB RAM`）：
    - 三层时间戳严丝合缝落在同一 QPC 时钟域（帧流 `186911612436..187209547439`、状态快照 `186912136037..187211850460`、内核 ETW `186911546268..187217524541`）；
    - 共捕获 **3,909 条内核 ETW 记录**（`2,073` 条 `DiskIO` + `1,836` 条 `HardFault` 聚合桶，合计 `48,287` 次硬分页、其中 `39,658` 次来自目标游戏），Top 10 大卡顿全部在 `[-150ms, +50ms]` 窗口内直接命中数百次目标游戏硬分页，`whylag-cli analyze` 准确输出 `Primary: RamPaging [High]` + `Secondary: GpuBound [Medium]` + `34x [RamPaging]`；
    - 录制结束后 `logman query -ets` 确认零 `WhyLagKernelETW_*` 残留会话。
- **Plan 007 接手事项**：
  - 进入 M2 `whylag-render`（SVG 模板 + `resvg` 后端原生 PNG 诊断长图渲染 + `whylag-cli render`，推进关闭 `Q06`）。
