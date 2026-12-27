# Plan 002: `whylag-schema` 离线回放包读写、脱敏校验与诊断报告契约通过全量单测

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报，不要擅自发挥。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 5b3e92a..HEAD -- docs/spec/design_spec.md docs/adr/0003-offline-replay-and-evidence-engine.md Cargo.toml crates/whylag-schema/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M1（采集原型与离线回放契约 — 第 1 个子计划）
- 规模：M
- 风险：LOW
- 依赖：Plan 001（`DONE`）、ADR-0003（`Accepted`）
- 规划基准：`5b3e92a`, 2026-12-27

## 为什么做这件事

按 [ADR-0003](../adr/0003-offline-replay-and-evidence-engine.md) 与左移原则，`whylag-schema` 是整个 `WhyLag` 仓库的唯一底层数据契约：上游 `whylag-collector-win` 写入 `.whylag.jsonl.zst` 回放包，下游 `whylag-engine` 消费回放包输出 `DiagnosisReport`，`whylag-render` 与桌面端消费 `DiagnosisReport` 渲染长图与 UI。

先将纯 Rust、零平台依赖的 `whylag-schema` 契约、流式 Zstd JSONL 编解码与强制脱敏校验落地并通过单测，既不受 Windows FFI/工具链待决项（`Q01`/`Q02`/`Q05`）阻塞，也能让后续采集层、诊断引擎与渲染层并行解耦开发。

## 当前状态

- `HEAD`：`5b3e92a`（工作区干净，M0 骨架已全部提交，`.gitattributes` 已就位）。
- 工具链：`rustc 1.101.0` / `cargo 1.101.0`（`stable-x86_64-pc-windows-gnu`），本机已有 `gcc.exe 13.2.0` 可编译 `zstd-sys`。
- `crates/whylag-schema/Cargo.toml` 当前无任何第三方依赖，`crates/whylag-schema/src/lib.rs` 仅为文档占位注释。
- `Cargo.toml` 的 `[workspace.dependencies]` 仅声明了内部 Crate 路径，尚未引入 `serde`、`serde_json`、`thiserror`、`zstd`。

## 范围边界

**范围内（In scope）：**

- 在根 `Cargo.toml` 的 `[workspace.dependencies]` 引入 `serde`（`derive`）、`serde_json`、`thiserror`、`zstd`，并仅在 `whylag-schema` 中接入
- 在 `crates/whylag-schema/src/` 实现 5 个内聚模块：
  - `error.rs`：结构化错误类型 `SchemaError`
  - `types.rs`：强类型包装（`QpcTick`、`MetricValue<T>`、`DiskType`、`PresentMode`、`FrameType`、`SeverityLight`、`Confidence`、`BottleneckKind`、`StutterCause`、`ActionPriority` 等）
  - `trace.rs`：版本化离线回放记录（`SCHEMA_VERSION = 1`、`TraceHeader`、`HardwareProfile`、`GpuAdapterInfo`、`TargetProcessInfo`、`FrameSample`、`TelemetrySample`、`GpuTelemetry`、`CpuTelemetry`、`MemoryTelemetry`、`BackgroundProcessSpike`、`KernelStutterEvent`、`SessionMarker`、`TraceRecord`、`TraceArchive`）
  - `sanitize.rs`：脱敏与边界校验（路径脱敏提取进程文件名、拒绝含盘符/`\Users\`/`/Users/` 等个人路径的字段、拒绝 `NaN`/无穷大/负耗时）
  - `codec.rs`：流式 Zstd JSONL 编解码器（`TraceWriter<W>` 强制首条为 `Header` 且自动执行脱敏与数值校验；`TraceReader<R>` 校验版本与首条 `Header`；提供路径与内存缓冲便捷读写函数）
  - `report.rs`：诊断报告共享契约（`DiagnosisReport`、`FluencyMetrics`、`BottleneckFinding`、`StutterCategorySummary`、`ActionRecommendation`、`ProMetricsSummary`）
- 编写覆盖正常路径、边界值、版本不兼容、损坏 JSONL 与脱敏拦截的单元测试

**范围外（Out of scope）：**

- 任何诊断算法、阈值计算或脏片段清洗逻辑（属 `whylag-engine` / M2）
- 任何 Windows API、PresentMon FFI 或实时采集代码（属 `whylag-collector-win` / Plan 003）
- `whylag-cli` 子命令参数解析与真实文件录制（属 Plan 004）
- PNG 渲染实现（属 `whylag-render` / M2）

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p whylag-schema
cargo test --workspace
```

## 实施步骤

### Step 1: 在 Workspace 中引入最小必要依赖

在根 `Cargo.toml` 的 `[workspace.dependencies]` 中声明 `serde`（`features = ["derive"]`）、`serde_json`、`thiserror`、`zstd`，并在 `crates/whylag-schema/Cargo.toml` 中通过 `.workspace = true` 引用。

**Verify:** `cargo check -p whylag-schema` → 退出码 0，依赖解析与 `zstd-sys` 编译成功，无警告。

### Step 2: 定义结构化错误、强类型基础类型与离线回放数据结构

新增 `crates/whylag-schema/src/error.rs`、`types.rs`、`trace.rs`：
- 严格采用 `MetricValue<T>` 显式区分 `Available(T)` 与 `Unavailable`（满足容错降级契约）；
- 所有时间戳统一为 `QpcTick(u64)`，`TraceHeader.qpc_frequency_hz` 使用 `NonZeroU64`（编译期禁止 0 频率）；
- 全部公共类型与字段补齐 rustdoc，驼峰专有名词加反引号满足 `clippy::doc_markdown`。

**Verify:** `cargo clippy -p whylag-schema --all-targets -- -D warnings` → 退出码 0，零警告。

### Step 3: 实现脱敏校验与数值合法性守卫（安全左移）

新增 `crates/whylag-schema/src/sanitize.rs`：
- `sanitize_process_name(&str) -> String`：剥离 Windows/POSIX 路径前缀与盘符，仅保留纯进程名；
- `validate_record(&TraceRecord) -> Result<(), SchemaError>`：检查所有字符串字段不含个人绝对路径（如 `C:\`、`D:\`、`\Users\`、`/Users/`、`/home/`、`%USERPROFILE%`），并检查浮点耗时/百分比非 `NaN`/非无穷且符合物理范围（如耗时 >= 0、百分比在 `[0.0, 100.0]` 或合理上界）。

**Verify:** `cargo test -p whylag-schema sanitize` → 退出码 0，所有脱敏与非法数值单测通过。

### Step 4: 实现 `.whylag.jsonl.zst` 流式编解码器与诊断报告契约

新增 `crates/whylag-schema/src/codec.rs` 与 `crates/whylag-schema/src/report.rs`，并在 `src/lib.rs` 中统一导出公共 API：
- `TraceWriter<W>` 在写入首条记录时强制要求为 `TraceRecord::Header`（非 Header 返回 `SchemaError::MissingHeader`），后续禁止重复写 `Header`（返回 `SchemaError::DuplicateHeader`），写入前自动调用 `validate_record`；
- `TraceReader<R>` 解压读取 Zstd JSONL 流，校验首条为 `Header` 且 `schema_version == SCHEMA_VERSION`（不匹配返回 `SchemaError::UnsupportedVersion`）；
- `DiagnosisReport` 完整覆盖 [prd.md](../spec/prd.md) 5.2 体检卡与 [design_spec.md](../spec/design_spec.md) 维度 A（D0~D8）/维度 B（优先级 1~6）所需展示字段，并支持 JSON 序列化往返。

**Verify:** `cargo test -p whylag-schema` → 退出码 0，全量单元测试通过。

### Step 5: 全 Workspace 静态检查、文档同步与状态更新

运行全量格式化、编译、Clippy 严格模式与全 Workspace 测试；若契约设计过程中产生新假设，登记至 `docs/spec/open-questions.md`；将 `docs/plans/README.md` 中本计划状态更新为 `DONE`。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace` → 全部退出码 0，零警告。

## 测试计划

在 `crates/whylag-schema` 中新增以下单元测试（覆盖正常、边界与反例）：
1. **往返编解码测试**：包含 `Header` + 多条 `Frame`（含原生帧与插帧）+ `Telemetry`（含 `Available` 与 `Unavailable` 字段、后台突发与内核 ETW 事件）+ `SessionMarker` 的完整 `TraceArchive`，经 Zstd 压缩写入再流式读出，逐字段断言完全一致。
2. **协议契约反例测试**：
   - 空流读取 -> `SchemaError::EmptyArchive`
   - 首条非 `Header` 写入/读取 -> `SchemaError::MissingHeader`
   - 重复写入 `Header` -> `SchemaError::DuplicateHeader`
   - 未来版本号（如 `schema_version = 999`）读取 -> `SchemaError::UnsupportedVersion`
   - 损坏 JSON 行 -> `SchemaError::Json`
3. **安全脱敏测试**：
   - `sanitize_process_name` 正确剥离 `C:\Users\Alice\Games\BlackMyth\b1.exe` -> `b1.exe`
   - `TraceWriter` 拒绝包含 `C:\Users\Alice\...` 或 `/Users/alice/...` 的 `process_name` / `collector_version`，返回 `SchemaError::UnsanitizedPath`
4. **数值边界测试**：拒绝 `f64::NAN`、`f64::INFINITY`、负帧时间 `-1.0`，返回 `SchemaError::InvalidMetricValue`。
5. **诊断报告序列化测试**：`DiagnosisReport`（含复合主因/次因与置信度）JSON 序列化与反序列化往返一致。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与本计划涉及的全部测试均实际运行并通过
- [x] `whylag-schema` 保持严格平台无关（零 Windows 依赖、零 `unsafe`）
- [x] 如有行为、契约或架构边界变动，已同步更新 `docs/spec/`、`docs/adr/README.md`（无契约破坏性变更）
- [x] 如关闭或新增未决问题，已附证据更新 `docs/spec/open-questions.md`（无新增未决问题）
- [x] 已在 `plans/README.md` 更新本计划状态

## STOP 条件

- 发现 `docs/spec/` 中记录的某项事实与实际情况不符（先记录到 `docs/spec/open-questions.md` 并停下汇报）。
- `zstd`（`zstd-sys`）在当前 `stable-x86_64-pc-windows-gnu` 工具链下因 C 编译/链接环境失败，且尝试修复两次仍无法通过（需记录到 `Q05` 并停下汇报）。
- 某个步骤被迫修改本计划未提及的核心契约或需要引入额外未声明的第三方依赖。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **实际锁定依赖版本**：`serde 1.0.230`、`serde_json 1.0.157`、`thiserror 2.0.24`、`zstd 0.13.6`（`zstd-sys 2.2.1+zstd.1.6.0`），在 `stable-x86_64-pc-windows-gnu` + `gcc.exe 13.2.0` 下一次编译通过。
- **安全与隐私左移**：`TraceWriter` 与 `TraceReader` 均在序列化/反序列化边界强制执行 `validate_record`，拒绝盘符/用户目录路径、`NaN`/无穷大/负耗时及超界百分比；`TraceHeader.qpc_frequency_hz` 使用 `NonZeroU64` 从编译期杜绝 0 频率除零。
- **下游接手事项**：
  - `whylag-collector-win`（Plan 003）写入进程名时应先经 `sanitize_process_name` 清洗，再通过 `TraceWriter` 流式落盘；
  - `whylag-engine`（M2）可直接消费 `TraceArchive` 或流式 `TraceReader`，输出 `DiagnosisReport`。
