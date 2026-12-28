# Plan 005: `PresentMon SDK v2` 动态 FFI、私有服务托管与 `whylag-cli record` 真机录制闭环

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat c4f2284..HEAD -- docs/spec/design_spec.md docs/adr/0001-presentmon-v2-telemetry-backend.md Cargo.toml crates/whylag-collector-win/ crates/whylag-cli/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M1（采集原型与离线回放契约 — 第 3 个子计划）
- 规模：L
- 风险：MEDIUM
- 依赖：Plan 002（`DONE`）、Plan 004（`DONE`）、ADR-0001（`Accepted`）；推进关闭 `Q01`、`Q02`、`Q05`
- 规划基准：`c4f2284`, 2026-12-27

## 为什么做这件事

按 [ADR-0001](../adr/0001-presentmon-v2-telemetry-backend.md)，`WhyLag` 复用意图明确的 MIT 开源 **Intel PresentMon SDK v2** 统一采集 L1 逐帧指标（含帧生成 `msBetweenDisplayChange` / `FrameType` 与 `msGPUBusy`）和 L2 跨厂商（N/A/I）GPU 硬件遥测（温度、频率、功耗、限频标志、显存与 `LUID`）。

完成本计划后，`whylag-cli record` 将把 **PresentMon L1/L2 + Plan 004 原生补充层 L3** 合并写入脱敏 `.whylag.jsonl.zst` 回放包，并直接串联 `whylag-engine` 完成首次真机游戏端到端诊断，为沉淀首批 `fixtures/` 真实样本集与关闭 `Q01`/`Q02`/`Q05` 打通全链路。

## 当前状态

- `HEAD`：`c4f2284`（工作区干净；36 项 Workspace 测试全通过；`.gitignore` 已忽略 `third_party/`）。
- 本地 `third_party/presentmon-sdk/` 已就绪 4 个 v2.6.1 官方文件：
  - `PresentMonAPI.h`（API v3.4 权威 C 头文件，468 行）
  - `PresentMonAPI2.dll`（2.0 MB，直接导出全套 `pm*` C 接口）
  - `PresentMonAPI2Loader.dll`（572 KB）
  - `PresentMonService.exe`（3.4 MB，实测支持 `--control-pipe`、`--shm-name-prefix`、`--etw-session-name`、`--disable-ipc-log`、`--enable-mock-telemetry`）
- `whylag-collector-win` 已落地 `QpcClock`、`probe_hardware`、`PdhCollector`、`ProcessSnapshotCollector`、`SupplementalCollector`。
- 尚无 PresentMon FFI 绑定、私有服务生命周期托管与 `whylag-cli record` 录制命令。

## 范围边界

**范围内（In scope）：**

- 在根 `Cargo.toml` 引入 `libloading = "0.8"`，仅在 `crates/whylag-collector-win/Cargo.toml` 的 `[target.'cfg(windows)'.dependencies]` 下接入（同时按需补 `Win32_UI_WindowsAndMessaging` / `Win32_System_Threading` 以读取前台窗口焦点变化 `SessionMarker`）
- 在 `crates/whylag-collector-win/src/` 新增 3 个模块（所有 `unsafe` 严格附 `// SAFETY:` 注释，全部句柄用 RAII `Drop` 托管）：
  - `presentmon_ffi.rs`：严格按 `third_party/presentmon-sdk/PresentMonAPI.h`（API v3.4）定义 `#[repr(C)]` 枚举/结构体，通过 `libloading::Library` 运行时加载 `PresentMonAPI2.dll`（或 `PresentMonAPI2Loader.dll`）解析全套 C 函数指针，并配套字节大小/枚举值对齐单元测试
  - `presentmon.rs`：RAII 安全抽象：
    - `PrivatePresentMonService`：按需拉起随包 `PresentMonService.exe`（使用隔离的 `--control-pipe`、`--shm-name-prefix`、`--etw-session-name`、`--disable-ipc-log`），`Drop` 时优雅终止子进程不留后台残留
    - `PresentMonSession`：支持连接私有管道（`pmOpenSessionWithPipe`）或系统既有服务（`pmOpenSession`），`Drop` 自动 `pmCloseSession`
    - `IntrospectionInfo`：调用 `pmGetIntrospectionRoot` 解析 GPU 设备列表（含归一化 `luid:0xHIGH_0xLOW`）与各设备可用 `PM_METRIC` 集合，读取完毕立即 `pmFreeIntrospectionRoot`
    - `FrameStream`（`pmRegisterFrameQuery` + `pmConsumeFrames` -> `Vec<FrameSample>`，`Drop` 自动 `pmFreeFrameQuery`）
    - `GpuTelemetryPoller`（仅注册经 Introspection 确认 `Available` 的 GPU 指标，经 `pmRegisterDynamicQuery` + `pmPollDynamicQuery` 输出 `GpuTelemetry`，缺失指标自动降级为 `MetricValue::Unavailable`）
  - `recorder.rs`：统一 `SessionRecorder` 录制编排器：
    - 整合 `HardwareProbe`（补齐 PresentMon 活跃 GPU 列表信息）、`PresentMonSession`（L1 逐帧 + L2 1~2Hz GPU 遥测）、`SupplementalCollector`（L3 5Hz WDDM 显存/CPU 有效频率与单核/RAM/后台进程）以及前台焦点变化监控（`FocusLost`/`FocusGained` `SessionMarker`）；
    - 内置 **3 秒帧流守卫（3s Capture Guard）**，若 3 秒内未从目标 PID 收到任何 Present 帧，向调用方回报明确告警状态；
    - 实时流式写入 `whylag_schema::TraceWriter`（`.whylag.jsonl.zst`），全过程统一 QPC 时钟与强制脱敏校验
- 在 `crates/whylag-cli/src/main.rs` 新增 `record` 子命令：
  - `whylag-cli record --pid <PID> [--secs <N>] [--out <FILE>] [--sdk-dir <DIR>] [--system-service] [--analyze]`
  - 支持直接对录制的 `.whylag.jsonl.zst` 串联运行 `whylag-engine` 打印诊断结论

**范围外（Out of scope）：**

- 轻量内核 ETW（`DiskIO` / `HardFault`）独立事件消费（留待 Plan 006 独立实现，避免本计划风险耦合）
- 全局热键 `RegisterHotKey` 与托盘交互（属 M3 桌面端或后续 CLI 交互增强）
- `D3DKMTQueryStatistics` PDH 缺失降级实现（属后续加固计划）
- `whylag-render` PNG 长图渲染（属 M2 后续计划）

## 架构红线检查（执行期间严禁违背）

- 严禁自行对接 NVML / AMD ADLX / Intel IGCL，所有跨厂商 GPU 遥测统一经 PresentMon SDK v2 获取。
- 严禁游戏进程注入、写入配置或使用全局低级键盘钩子。
- PresentMon FFI 必须动态运行时加载，任意单个 GPU 指标不被设备支持时优雅降级为 `MetricValue::Unavailable`，绝不 panic 或中止录制。
- 所有 `unsafe` 仅限 `whylag-collector-win` 且逐块标注 `// SAFETY:`，生产路径零 `.unwrap()`。

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli -- record --pid <GAME_PID> --secs 30 --out sample.whylag.jsonl.zst --analyze
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 引入 `libloading` 并实现字节精确的 `PresentMonAPI` 动态 FFI 层（`presentmon_ffi.rs`）

在根 `Cargo.toml` 声明 `libloading = "0.8"`，在 `crates/whylag-collector-win/src/presentmon_ffi.rs` 逐字对照 `PresentMonAPI.h`（API v3.4）实现全部所需 `#[repr(C)]` 枚举、结构体与 `PresentMonApi` 动态加载器，编写 ABI 布局断言与 `pmGetApiVersion` 实机加载测试。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win presentmon_ffi` → 退出码 0，零警告，ABI 对齐与 DLL 版本探测测试通过。
**Commit:** `feat(collector-win): add dynamic PresentMon SDK v2 C FFI bindings`

### Step 2: 实现 RAII `PresentMon` 私有服务托管、Introspection 与查询封装（`presentmon.rs`）

新增 `crates/whylag-collector-win/src/presentmon.rs`：
- 实现 `PrivatePresentMonService`（隔离 `--control-pipe` / `--shm-name-prefix` / `--etw-session-name` 与 `Drop` 自动清理）、`PresentMonSession`、`IntrospectionInfo`（含 `LUID` 归一化与单指标可用性检测）、`FrameStream` 与 `GpuTelemetryPoller`；
- 编写针对枚举映射、动态 blob 偏移读取与 `LUID` 归一化的单元测试；若本地存在 `third_party/presentmon-sdk/`，验证服务启动、会话握手与 `pmGetIntrospectionRoot` 生命周期（若需管理员权限则优雅识别权限错误并返回结构化 `CollectorError`）。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win presentmon` → 退出码 0，零警告。
**Commit:** `feat(collector-win): add RAII PresentMon session, introspection, and query wrappers`

### Step 3: 实现统一录制编排器 `SessionRecorder`（`recorder.rs`）

新增 `crates/whylag-collector-win/src/recorder.rs` 并在 `lib.rs` 导出：
- 合并 PresentMon L1 帧流、L2 GPU 遥测与 `SupplementalCollector` L3 指标（按 `LUID` 融合 `GpuTelemetry` 的 `wddm_dedicated_mb` / `wddm_shared_mb`）；
- 记录前台窗口焦点变化（`FocusLost`/`FocusGained`），实现 **3 秒帧流捕获守卫**；
- 统一以 QPC 时间戳流式写入脱敏 `.whylag.jsonl.zst` 回放包，所有进程名均经过 `sanitize_process_name`。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win` → 退出码 0，零警告，全部测试通过。
**Commit:** `feat(collector-win): add unified SessionRecorder with 3s capture guard`

### Step 4: 为 `whylag-cli` 新增 `record` 录制与即时分析子命令

更新 `crates/whylag-cli/src/main.rs`：
- 实现 `whylag-cli record --pid <PID> [--secs <N>] [--out <FILE>] [--sdk-dir <DIR>] [--system-service] [--analyze]`；
- 清晰提示权限不足（需管理员或 `Performance Log Users` 组）、SDK 路径缺失与 3 秒无帧流告警；支持 `--analyze` 录完即出诊断结论。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; cargo run -p whylag-cli -- --help` → 全部退出码 0，零警告。
**Commit:** `feat(cli): add PresentMon-backed record subcommand with instant analyze`

### Step 5: 实机验证、回写 `Q01`/`Q02`/`Q05` 与计划收尾

在本地核验 `libloading` 加载 `PresentMonAPI2.dll` + 私有服务拉起行为（如实机游戏录制需维护者在管理员终端手动运行一次 `whylag-cli record`，则将本计划状态按 `docs/plans/README.md` 标为 `DONE (manual run pending)` 并给出精确的一行实测命令；若已在管理员环境验证通过则标为 `DONE`），同步更新 `docs/spec/open-questions.md` 与 `docs/plans/README.md`。

**Verify:** 全仓库 Markdown 相对链接校验通过，工作区干净。
**Commit:** `docs(plans): update Plan 005 status and PresentMon Q01/Q05 verification notes`

## 测试计划

1. **FFI 布局与转换单元测试（`presentmon_ffi.rs`）**：
   - 断言 `size_of::<PmVersion>() == 40`、`size_of::<PmQueryElement>() == 32`；
   - 断言关键 `PmMetric` / `PmPresentMode` / `PmFrameType` / `PmStatus` 枚举值与 `PresentMonAPI.h` 完全一致；
   - 本地存在 `third_party/presentmon-sdk/PresentMonAPI2.dll` 时，测试动态加载并调用 `pmGetApiVersion` 验证返回 `major == 3, minor == 4`。
2. **Query 解析与降级单元测试（`presentmon.rs` & `recorder.rs`）**：
   - 验证从动态 query 字节 blob 按 `dataOffset`/`dataSize` 解码 `FrameSample` 与 `GpuTelemetry`（含 `PM_FRAME_TYPE_INTEL_XEFG` / `AMD_AFMF` 映射至 `FrameType::Interpolated`）；
   - 验证 L2 GPU 遥测与 L3 WDDM 显存按 `LUID` 合并且在单指标不可用时保持 `MetricValue::Unavailable`；
   - 验证 3 秒捕获守卫在无帧输入时正确返回告警标志。
3. **真机端到端手工验收（管理员终端）**：
   - 启动任意 3D 游戏，运行 `cargo run -p whylag-cli -- record --pid <GAME_PID> --secs 30 --out sample.whylag.jsonl.zst --analyze` 验证真实帧流、GPU 温度/频率/功耗、WDDM 显存与诊断输出。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与全部自动化测试实际运行并通过（52 项 Workspace 测试全通过）
- [x] `PresentMonAPI2.dll` 动态加载、`pmGetApiVersion` 与私有 `PresentMonService.exe` 启动/清理逻辑实测验证
- [x] 所有 `unsafe` 严格隔离在 `whylag-collector-win` 且均附 `// SAFETY:` 注释，所有句柄均由 RAII `Drop` 托管
- [x] 未引入任何厂商 GPU SDK（NVML / ADLX / IGCL）
- [x] 已按细粒度步骤分别提交并更新 `docs/spec/open-questions.md` 与 `docs/plans/README.md`

## STOP 条件

- `libloading` 动态调用 `PresentMonAPI2.dll` 在 `stable-x86_64-pc-windows-gnu` 下出现调用约定/ABI 异常，且尝试修复两次仍失败（立即记录到 `Q05` 并停下汇报）。
- `PresentMonService.exe` 私有管道模式（`--control-pipe`）因签名校验或服务模式限制无法通过 `pmOpenSessionWithPipe` 握手（记录到 `Q01` 并停下汇报）。
- 发现 `whylag-schema` 现有字段不足以承载关键 PresentMon 指标而被迫修改公共契约（先停下汇报确认）。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实测结果（2026-12-28，Windows 11 + `AMD Ryzen 9 7940HX` + `RTX 4060 Laptop GPU` + `stable-x86_64-pc-windows-gnu`）**：
  - `PresentMonAPI2.dll`（v2.6.1）动态加载成功，`pmGetApiVersion` 返回 `3.4.0`；
  - 在非提权标准用户令牌（归属 `Performance Log Users` 组）下，私有 `PresentMonService.exe` 经 `--control-pipe` / `--shm-name-prefix` / `--etw-session-name` / `--disable-ipc-log` 顺利握手并通过 `pmGetIntrospectionRoot` 发现 `NVIDIA GeForce RTX 4060 Laptop GPU`（6 项可用 GPU 指标：温度、频率、功耗、`VRAM` 容量/已用/占用率），实测输出脱敏 `.whylag.jsonl.zst` 回放包并触发 3 秒无帧流捕获守卫，结束后 RAII `Drop` 彻底回收 `PresentMonService.exe` 无残留；
  - 发现 `PresentMon v2.6.1` 在该独显上 `PM_INTROSPECTION_DEVICE::pLuid` 为空，已在 `SessionRecorder` 补齐按 `DXGI` 适配器名称反查 `LUID`（兼容 MUX 双 `LUID`）并在真机回放包中验证 `pci_bus_id = "luid:0x00000000_0x00013C2D"` 正常落盘。
- **真机 3D 游戏端到端验收通过（2026-12-28，状态正式更新为 `DONE`）**：
  - 针对真实 3D 游戏进程 `Client-Win64-Shipping.exe`（2560×1600，`RTX 4060 Laptop GPU` + `15583 MiB RAM`）完整录制 30s，采集 **2,320 帧**（`HardwareIndependentFlip`、`msBetweenPresents` / `msBetweenDisplayChange` / `msGPUBusy` / `msCPUBusy` / `msCPUWait` 齐全）与 **133 条** L2+L3 融合遥测（GPU 80°C / 2595 MHz / 103.8 W / 5304 MiB 整卡显存 + PDH WDDM 3715 MiB 专用 / 298 MiB 共享 + 物理内存 88%~92.8% + 硬分页读盘中位 1,752/s）；
  - `whylag-cli analyze` 准确诊断主因 `RamPaging [High]` + 次因 `GpuBound [Medium]`；脱敏样本已归档至 `fixtures/d4-ram-paging/2026-12-28-ue-rtx4060-16g-ram-paging.whylag.jsonl.zst` 并纳入 `whylag-engine` 回归测试。
- **Plan 006 接手事项**：
  - 轻量内核 `ETW`（`DiskIO` / `HardFault`）独立事件消费并写入 `TelemetrySample::kernel_events`，打通维度 B 毫秒级磁盘/硬分页卡顿归因；
  - 结合 `whylag-cli record` 采集首批 `fixtures/` 脱敏真机样本并进入 M2 `whylag-render` PNG 长图渲染。
