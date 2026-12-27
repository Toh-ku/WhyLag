# Plan 004: `whylag-collector-win` Windows 原生补充采集层与 `whylag-cli probe` 真机验证通过

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果，且按 [docs/plans/README.md](README.md) 要求**按步骤做细粒度独立提交**（禁止整份 Plan 压成单个大提交）。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 8be5831..HEAD -- docs/spec/design_spec.md docs/adr/0002-windows-supplemental-collectors.md Cargo.toml crates/whylag-collector-win/ crates/whylag-cli/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M1（采集原型与离线回放契约 — 第 2 个子计划）
- 规模：L
- 风险：MEDIUM
- 依赖：Plan 002（`DONE`）、ADR-0002（`Accepted`）；推进实测验证 `Q02`、`Q05`
- 规划基准：`8be5831`, 2026-12-27

## 为什么做这件事

按 [ADR-0002](../adr/0002-windows-supplemental-collectors.md) 与左移原则，先零外部依赖落地 Windows 原生补充采集层（`QPC` 时钟、硬件静态画像、RAII PDH 计数器、`NtQuerySystemInformation` 进程快照）并通过 `whylag-cli probe` 在本机真机实测，能够：
1. 在不依赖 PresentMon SDK 下载安装的前提下，立刻在真实 Windows 硬件上产出符合 `whylag-schema` 契约的 `HardwareProfile` 与 `TelemetrySample`；
2. 尽早验证 `windows` crate（`windows-rs`）在当前 `stable-x86_64-pc-windows-gnu` 工具链下的编译链接可行性（推进 `Q05`）；
3. 现场检验本机英文 PDH 计数器（特别是 `\GPU Process Memory(*)` 与 `\Processor Information(*)`）的实际可用性与 `luid_` 格式（推进 `Q02`），并为 Plan 005（PresentMon SDK v2 动态 FFI + 轻量 ETW + `record`）打好时钟与硬件底座。

## 当前状态

- `HEAD`：`8be5831`（工作区干净；`whylag-schema` 10 测、`whylag-engine` 16 测全通过）。
- 工具链：`rustc 1.101.0` / `cargo 1.101.0`（`stable-x86_64-pc-windows-gnu`），`gcc.exe 13.2.0` 可用。
- `crates/whylag-collector-win/Cargo.toml` 仅依赖 `whylag-schema`，`src/lib.rs` 为空壳。
- `crates/whylag-cli/src/main.rs` 仅为骨架占位输出。

## 范围边界

**范围内（In scope）：**

- 在根 `Cargo.toml` 的 `[workspace.dependencies]` 引入 `windows`（最小特性集），仅在 `crates/whylag-collector-win/Cargo.toml` 中通过 `[target.'cfg(windows)'.dependencies]` 接入（同时复用 `thiserror`），确保非 Windows 目标与其他平台无关 Crate 零污染
- 在 `crates/whylag-collector-win/src/` 实现 6 个隔离模块（所有 `unsafe` 严格限制在 FFI 封装层并附 `// SAFETY:` 注释，原始句柄全部用 RAII `Drop` 托管）：
  - `error.rs`：结构化 `CollectorError`
  - `qpc.rs`：`QpcClock`（`QueryPerformanceFrequency` -> `NonZeroU64`，`now() -> QpcTick`）
  - `hardware.rs`：`probe_hardware(game_path: Option<&Path>) -> Result<HardwareProfile, CollectorError>`（注册表读 CPU 型号、`GetLogicalProcessorInformationEx` 读物理/逻辑核、`GlobalMemoryStatusEx` 读总内存、`DXGI` `CreateDXGIFactory1` 枚举 GPU 及 `LUID`/UMA/独显分类、`EnumDisplaySettingsW` 读主屏刷新率与分辨率、`IOCTL_STORAGE_QUERY_PROPERTY` 探测游戏盘 `NVMe` / `SATA SSD` / `HDD` 并优雅降级 `Unknown`）
  - `pdh.rs`：`PdhCollector`（RAII `PdhQueryHandle` + `Drop` 释放；使用语言无关的 `PdhAddEnglishCounterW` 采集 CPU 基准频率 × `% Processor Performance / 100` 有效频率、CPU 总载与单核最高 `% Processor Utility`、`\Memory\Page Reads/sec`、按 PID 过滤的 `\GPU Process Memory(*)\Dedicated Usage` & `Shared Usage`；任意单计数器不可用时降级返回 `MetricValue::Unavailable`，绝不 panic 或中断采样）
  - `process.rs`：`ProcessSnapshotCollector`（使用 `NtQuerySystemInformation(SystemProcessInformation)` 按增量计算非游戏进程 CPU 占比 Top N，进程名统一经 `whylag_schema::sanitize_process_name` 脱敏，严禁使用 PDH `Process(*)` 通配符）
  - `supplemental.rs` & `lib.rs`：`SupplementalCollector` 门面，整合 `QpcClock` + `GlobalMemoryStatusEx` + `PdhCollector` + `ProcessSnapshotCollector`，输出 QPC 对齐且通过 `whylag_schema::validate_telemetry` 校验的 `TelemetrySample`
- 在 `crates/whylag-cli/src/main.rs` 实现无额外第三方依赖的轻量命令行分发：
  - `whylag-cli probe [--pid <PID>] [--secs <N>]`（Windows 真机探针：输出本机 `HardwareProfile` 并以 5Hz 采集 N 秒汇总验证）
  - `whylag-cli analyze <ARCHIVE_PATH>`（读取 `.whylag.jsonl.zst` 并调用 `whylag-engine::analyze_archive_default` 打印诊断摘要）
- 编写纯逻辑单元测试（PDH GPU 实例名 PID/LUID 解析、进程 CPU 增量计算与脱敏、频率公式边界）与 Windows 真机集成测试

**范围外（Out of scope）：**

- Intel PresentMon SDK v2 FFI（`PresentMonAPI2Loader.dll` / `PresentMonService.exe`）接入（属 Plan 005）
- 轻量内核 ETW（`DiskIO` / `HardFault`）会话订阅（属 Plan 005）
- `D3DKMTQueryStatistics` 降级实现（仅在实测确认 PDH GPU 计数器缺失或 Plan 005 补齐降级时落地，本计划先完成真机 PDH 探测与 `Q02` 实证记录）
- 全局热键 `RegisterHotKey` 与游戏录制命令 `whylag-cli record`（属 Plan 005）
- `whylag-render` PNG 渲染（属后续 M2 计划）

## 架构红线检查（执行期间严禁违背）

- 严禁调用 `IDXGIAdapter3::QueryVideoMemoryInfo` 查询目标游戏显存（`DXGI` 仅用于 `EnumAdapters1` 静态硬件枚举）。
- 严禁调用 `CallNtPowerInformation` 读取现代 CPU 睿频有效频率。
- 严禁使用 PDH 通配符 `Process(*)` 高频轮询进程。
- 严禁引入 `windows` crate 到 `whylag-schema`、`whylag-engine`、`whylag-render`。

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli -- probe --secs 3
```

## 实施步骤（每步通过 Verify 后独立提交）

### Step 1: 接入 `windows` crate 并实现 `CollectorError`、`QpcClock` 与 `HardwareProbe`

在根 `Cargo.toml` 声明 `windows` 最小特性集，在 `crates/whylag-collector-win` 实现 `error.rs`、`qpc.rs`、`hardware.rs` 并验证在当前 `stable-x86_64-pc-windows-gnu` 工具链下的编译与实机硬件探测结果。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win` → 退出码 0，零警告，`QpcClock` 单调递增与 `probe_hardware` 真机单测通过。
**Commit:** `feat(collector-win): add error types, QPC clock, and hardware profile probe`

### Step 2: 实现 RAII `PdhCollector`（CPU 有效频率/单核峰值、硬分页与 WDDM 跨进程显存）

新增 `crates/whylag-collector-win/src/pdh.rs`：
- 封装 RAII `PdhQueryHandle`（`Drop` 调用 `PdhCloseQuery`），使用 `PdhAddEnglishCounterW`；
- 实现 `parse_gpu_process_instance(name)` 解析 `pid_<PID>_luid_0x...` 实例名并配套纯逻辑单测；
- 单计数器添加或查询失败时自动降级返回 `MetricValue::Unavailable`。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win pdh` → 退出码 0，零警告，PDH 解析与真机采样单测通过。
**Commit:** `feat(collector-win): add RAII PDH collector for CPU, paging, and WDDM VRAM`

### Step 3: 实现 `ProcessSnapshotCollector`（`NtQuerySystemInformation` 低开销进程快照）

新增 `crates/whylag-collector-win/src/process.rs`：
- 通过 `NtQuerySystemInformation(SystemProcessInformation)` 枚举全系统进程内核+用户态时间（带安全缓冲区扩容循环与 `// SAFETY:` 注释）；
- 计算相邻采样周期的进程 CPU 占用增量，过滤 Idle/目标游戏 PID，经 `sanitize_process_name` 脱敏后返回 Top N `BackgroundProcessSpike`。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win process` → 退出码 0，零警告，增量排序与真机快照单测通过。
**Commit:** `feat(collector-win): add NtQuerySystemInformation background process snapshot`

### Step 4: 封装 `SupplementalCollector` 统一门面

新增 `crates/whylag-collector-win/src/supplemental.rs` 并在 `lib.rs` 导出公共接口：
- 整合 `QpcClock`、`GlobalMemoryStatusEx`、`PdhCollector`、`ProcessSnapshotCollector`；
- `sample(target_pid: Option<u32>) -> TelemetrySample` 产出的样本必须通过 `whylag_schema::validate_telemetry`。

**Verify:** `cargo clippy -p whylag-collector-win --all-targets -- -D warnings; cargo test -p whylag-collector-win` → 退出码 0，零警告，端到端采样并通过 schema 脱敏与数值校验。
**Commit:** `feat(collector-win): add unified supplemental telemetry collector facade`

### Step 5: 实现 `whylag-cli probe` 与离线 `analyze` 子命令并执行真机探针验收

更新 `crates/whylag-cli/src/main.rs`：
- `whylag-cli probe [--pid <PID>] [--secs <N>]`：打印 `HardwareProfile` 并以 5Hz 采样 N 秒，汇总打印 CPU 有效频率、单核峰值、内存占用、硬分页、指定 PID（或当前进程）WDDM 显存与 Top 3 后台进程；
- `whylag-cli analyze <ARCHIVE_PATH>`：离线读取 `.whylag.jsonl.zst` 并调用 `whylag-engine` 打印诊断结论。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; cargo run -p whylag-cli -- probe --secs 3` → 全部退出码 0，真实输出本机硬件配置与实时遥测。
**Commit:** `feat(cli): add probe and offline analyze subcommands`

### Step 6: 根据真机实测结果回写 `Q02` / `Q05` 与 Plan 004 状态

将本机实测验证的 `windows-rs` + `windows-gnu` 编译表现与 PDH `\GPU Process Memory(*)` 实测现象补充至 `docs/spec/open-questions.md`（更新 `Q02`/`Q05` 进展），勾选本计划完成标准并在 `docs/plans/README.md` 将本计划更新为 `DONE`。

**Verify:** 全仓库 Markdown 相对链接校验通过，工作区干净。
**Commit:** `docs(plans): mark Plan 004 complete and record Q02/Q05 findings`

## 测试计划

1. **纯逻辑单元测试**：
   - `parse_gpu_process_instance`：正确解析 `pid_4242_luid_0x00000000_0x00012345_phys_0` 提取 PID 与 LUID，忽略非法格式；
   - `compute_cpu_delta_pct`：正确计算跨采样窗口多核归一化 CPU 百分比并钳制在 `[0.0, 100.0]`；
   - `effective_cpu_freq_mhz`：验证 `base * (perf / 100.0)` 公式在睿频（>100%）与降频（<100%）下的计算精度。
2. **Windows 真机集成测试（`#[cfg(windows)]`）**：
   - `QpcClock` 连续两次调用满足单调非递减；
   - `probe_hardware` 成功返回非空 CPU 型号、物理/逻辑核数 `> 0`、物理内存 `> 0`、至少 1 个 GPU 适配器且通过 `validate_header` 脱敏校验；
   - `SupplementalCollector::sample` 返回的 `TelemetrySample` 通过 `whylag_schema::validate_telemetry` 校验（无 `NaN`、无负值、无个人路径泄露）。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与全部测试实际运行并通过（全 Workspace 36 passed, 0 failed）
- [x] `whylag-cli probe --secs 3` 在本机 Windows 真机成功输出硬件画像与实时遥测
- [x] 所有 `unsafe` 严格隔离在 `whylag-collector-win` 且均附 `// SAFETY:` 注释，零生产 `.unwrap()`
- [x] 未引入任何禁用 Win32 接口（`IDXGIAdapter3::QueryVideoMemoryInfo`、`CallNtPowerInformation`、PDH `Process(*)`）
- [x] 已按细粒度步骤分别提交并更新 `docs/spec/open-questions.md` 与 `docs/plans/README.md`

## STOP 条件

- `windows` crate 在当前 `stable-x86_64-pc-windows-gnu` 工具链下因缺失导入库或 ABI 不兼容无法编译，且尝试修复两次仍失败（立即记录到 `Q05` 并停下汇报，决定是否切换 `windows-msvc`）。
- 某项 Windows API 在无管理员权限的常规终端下直接导致进程崩溃而非优雅降级 `Unavailable`。
- 发现 `whylag-schema` 现有字段不足以承载某项核心补充采集指标而被迫修改公共契约（先停下汇报确认）。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **真机实测摘要（AMD Ryzen 9 7940HX + RTX 4060 Laptop GPU + Radeon 610M 双显卡本）**：
  - 硬件画像：正确识别 `16 physical / 32 logical cores`、`15583 MiB RAM`、`NvmeSsd`、`2560x1600 @ 165 Hz`、`QPC 10000000 Hz`，并准确将 `RTX 4060 Laptop GPU` 归类为 `Discrete`、`AMD Radeon(TM) 610M` 归类为 `UMA/iGPU`。
  - 实时遥测：无需管理员权限成功采集 CPU 总载 `11.4%`、单核峰值 `100.0%`、有效频率 `2792.2 MHz`、RAM 占用、目标 GPU 进程 `WDDM` 专用显存 `220.7 MiB` / 共享显存 `13.5 MiB`（`luid:0x00000000_0x00013C61` 与 `DXGI` 独显精确匹配）及 Top 3 后台进程。
- **真机左移捕获的 2 处底层缺陷**：
  1. `GetLogicalProcessorInformationEx` 中单个 `RelationProcessorCore` 条目（48 字节）小于完整 tagged union 大小，循环边界原误用 `size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>()` 导致漏数最后一个核心（16 核报成 15 核），已修正为先读 8 字节头再按 `entry_size` 边界检查。
  2. Windows PDH 单核通配符路径应为 `\Processor Information(*)\% Processor Utility`（而非 `(*, *)`），已修正并通过实机验证。
- **Plan 005 接手事项**：
  - 双显卡 MUX 机型 `DXGI` 枚举出同一独显的两个 `LUID`，Plan 005 接入 PresentMon SDK v2 时需注意按 `PCI Bus ID` / `LUID` 去重绑定活跃渲染适配器；
  - `windows v0.61.3` 已证实完全兼容 `stable-x86_64-pc-windows-gnu`，Plan 005 可继续基于 `libloading` 动态加载 `PresentMonAPI2Loader.dll`。
