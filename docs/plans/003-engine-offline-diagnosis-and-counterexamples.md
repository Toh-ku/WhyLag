# Plan 003: `whylag-engine` 离线清洗、维度 A/B 多维证据诊断与反例回归测试通过

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报，不要擅自发挥。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 1654d9e..HEAD -- docs/spec/design_spec.md docs/adr/0003-offline-replay-and-evidence-engine.md crates/whylag-schema/ crates/whylag-engine/`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M2（样本驱动诊断引擎与 PNG 出图 — 第 1 个子计划，优先离线左移）
- 规模：L
- 风险：MEDIUM
- 依赖：Plan 002（`DONE`）、ADR-0003（`Accepted`）；经验阈值后续待 `Q03`/`Q04` 真机样本校准
- 规划基准：`1654d9e`, 2026-12-27

## 为什么做这件事

按 [ADR-0003](../adr/0003-offline-replay-and-evidence-engine.md) 与 [AGENTS.md](../../AGENTS.md) 的**验证与测试左移原则**，优先在纯 Rust、零平台依赖的 `whylag-engine` 中落地完整的离线诊断管线（脏片段清洗 -> 流畅度统计 -> 维度 A `D0`~`D8` 多维证据交叉验证 -> 维度 B 因果吸收切片归因 -> 行动清单生成），并用覆盖全部典型反例的合成回放测试集验证正确性。

这样在进入 Windows FFI 采集层（`whylag-collector-win`）与真机录制前，就能先用离线纯 Rust 测试确保核心诊断逻辑不触发已知误诊陷阱（GPU 降频、帧生成、核显误跑、PL2->PL1 功耗墙、UMA 核显、硬件均未满载、连锁反应重复归因）。

## 当前状态

- `HEAD`：`1654d9e`（`whylag-schema` 已完成并通过 10 项契约单测，工作区干净）。
- `crates/whylag-engine/Cargo.toml` 当前仅依赖 `whylag-schema`，`crates/whylag-engine/src/lib.rs` 为空壳。
- 根 `Cargo.toml` 的 `[workspace.dependencies]` 已有 `thiserror = "2"`，可直接复用于 `whylag-engine` 的结构化错误定义，无需新增其他第三方依赖。
- 尚未采集真机 `fixtures/` 样本，因此本计划采用可配置的 `EngineThresholds` 承载 [design_spec.md](../spec/design_spec.md) 初始经验阈值（`Q04`），待真机样本就绪后再做全量回归校准。

## 范围边界

**范围内（In scope）：**

- 在 `crates/whylag-engine/Cargo.toml` 复用 workspace 的 `thiserror`（不引入任何新增第三方依赖，严禁引入 Windows/IO/采集依赖）
- 在 `crates/whylag-engine/src/` 实现 7 个纯函数/无副作用模块：
  - `error.rs`：`EngineError`（包装 `SchemaError`、`NoValidFrames`、`InsufficientEffectiveDuration { effective_secs, min_required_secs }`）
  - `config.rs`：`EngineThresholds`（集中管理全部可校准阈值并提供与 `design_spec.md` 一致的 `Default`，便于后续样本校准）
  - `cleaner.rs`：脏片段清洗管道（首 2s / 尾 1s 过渡剔除、`FocusLost`~`FocusGained` 及 ±1s 剔除、分辨率/呈现模式切换 ±1s 剔除、连续 `> 3s` 静态菜单/黑屏加载段剔除、有效时长 `< 15s` 拒绝）
  - `metrics.rs`：帧间隔口径与统计计算（`msBetweenDisplayChange` 优先、`FrameType::Interpolated` 帧生成检测与 `EffectiveFrameInterval` 对齐、`Avg FPS`、`1% Low FPS`、1 秒滚动中位数、`ProMetricsSummary` 汇总）
  - `dimension_a.rs`：维度 A `D0`~`D8` 独立评估与交叉验证（支持主因 + 次因 + 置信度；GPU 频率/功耗交叉验证防降频误诊；CPU 负载/`msCPUBusy` 交叉验证；UMA 豁免爆显存；忽略纯功耗墙/PL2->PL1；低负载诚实降级为 `D7`）
  - `dimension_b.rs`：维度 B 卡顿检测（`DisplayInterval > max(33.3ms, 2.5 × RollingMedian_1s)`）与 6 级因果吸收链（`VramSpill` -> `RamPaging` -> `DiskReadLatency` -> `BackgroundProcess` -> `CpuSpikeOrShaderCompile` -> `NoHardwareAnomaly`）
  - `advice.rs` & `lib.rs`：按 `FreeImmediate` -> `MaintenanceOrBackground` -> `HardwareUpgrade` 严格排序生成行动建议（`D0`/`D1`/`D2`/`D7`/`D8` 与 `Confidence::Low` 严禁输出硬件升级建议）；导出 `analyze_archive` 与 `analyze_archive_default`
- 编写覆盖全部正常路径、边界值与反例的单元测试与集成测试

**范围外（Out of scope）：**

- PNG 长图渲染实现（属 `whylag-render`）
- Windows 实时采集与 PresentMon FFI（属 `whylag-collector-win`）
- `whylag-cli` 离线分析子命令接入（可作为后续轻量计划）
- 真机 `fixtures/` 样本采集与阈值最终调参（依赖 M1 采集器，跟踪于 `Q03`/`Q04`）

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p whylag-engine
cargo test --workspace
```

## 实施步骤

### Step 1: 建立 `EngineError`、`EngineThresholds` 与脏数据清洗模块（`cleaner.rs`）

在 `crates/whylag-engine/Cargo.toml` 接入 `thiserror.workspace = true`，新增 `error.rs`、`config.rs`、`cleaner.rs`：
- 入口先调用 `whylag_schema::validate_archive` 保证契约合法性；
- 按 QPC 时间轴剔除首 2s / 尾 1s、失焦段（`FocusLost` 到 `FocusGained` 及前后 1s）、分辨率/呈现模式切换前后 1s、以及连续 `> 3s` 的静态菜单/加载段；
- 有效游玩时长不足 `15.0s` 时返回 `EngineError::InsufficientEffectiveDuration`。

**Verify:** `cargo test -p whylag-engine cleaner` → 退出码 0，所有脏片段清洗与时长门槛单测通过。

### Step 2: 实现流畅度统计与帧生成口径模块（`metrics.rs`）

新增 `crates/whylag-engine/src/metrics.rs`：
- 统一采用 `ms_between_display_change.unwrap_or(ms_between_presents)` 作为显示间隔 `DisplayInterval`；
- 检测 `FrameType::Interpolated` 占比判断 `frame_gen_detected`，并计算 `EffectiveFrameInterval`（帧生成开启时基于原生渲染帧周期对齐 `GPU_Bound_Ratio`，同时在注释标明待 `Q03` 真机验证）；
- 计算 `Avg FPS`、`1% Low FPS`（最慢 1% 帧时间的均值换算）、1 秒窗口滚动中位数，以及 `ProMetricsSummary` 聚合指标。

**Verify:** `cargo test -p whylag-engine metrics` → 退出码 0，帧率统计、1% Low 与帧生成口径单测通过。

### Step 3: 实现维度 A 多维证据评分与交叉验证（`dimension_a.rs`）

新增 `crates/whylag-engine/src/dimension_a.rs`：
- 独立评估 `D0`~`D8`，输出带置信度与证据列表的候选集合，按优先级取主因 + 可选次因（允许如 `D3 VramSpill` + `D5 GpuBound` 的复合瓶颈）；
- **强制交叉验证规则**：
  - `D0`：存在独显但活跃 `pci_bus_id` 对应非独显适配器；
  - `D1`：贴合 `display_refresh_hz`、G-Sync/Reflex 区间（`refresh - 3..=6`）或 `30/60/120`，且帧时间方差极小、GPU/CPU 均未满载；
  - `D2`：`GPUTemperatureLimited` 占比 `> 20%` 或（有 `PawnIO` 数据时）CPU 接近 `TJMax`；严禁将 `GPUPowerLimited` 或笔记本正常 PL2->PL1 主频回落误判为过热；
  - `D3`：仅非 `UMA` 独显生效，专用显存占比 `> 92%` 且 `wddm_shared_mb` 较基线持续抬升 `> 512 MiB`；
  - `D4`：内存占比 `> 90%` 且持续高 `page_reads_per_sec`（当仅为 `D3` 轻微连带上涨时不重复抢主因）；
  - `D5`：`GPU_Bound_Ratio >= 0.85` **且**（`GPUEffectiveFrequency >= 85% 标称` 或接近功耗墙/`GPUPowerLimited`）；若显卡明显降频节能，拒绝判 `D5`；
  - `D6`：`GPU_Bound_Ratio <= 0.65`（或显卡明显降频空等）**且**（CPU 单核峰值 `>= 85%` 或 `msCPUBusy / EffectiveFrameInterval >= 0.80`）；
  - `D7`：未命中 `D0`~`D6` 且 GPU/CPU 均未满载 -> `Confidence::Low` + `SeverityLight::GrayUncertain`；
  - `D8`：`0.65 < GPU_Bound_Ratio < 0.85` 且无 `D0`~`D4` -> `Balanced`。

**Verify:** `cargo clippy -p whylag-engine --all-targets -- -D warnings` → 退出码 0，零警告。

### Step 4: 实现维度 B 因果吸收链、行动建议与顶层分析入口（`dimension_b.rs` / `advice.rs` / `lib.rs`）

新增 `dimension_b.rs`、`advice.rs` 并在 `lib.rs` 组装 `analyze_archive` / `analyze_archive_default`：
- 维度 B 捕获满足 `DisplayInterval > max(33.3ms, 2.5 × RollingMedian_1s)` 的每次卡顿时刻 `T`，回溯 QPC 对齐窗口（ETW 事件 `[T - 150ms, T + 50ms]`，状态快照最近邻窗口），按优先级 1~6 单一归因（高优先级吸收次生连锁症状）；
- 行动建议严格按 `FreeImmediate` -> `MaintenanceOrBackground` -> `HardwareUpgrade` 排序，且在 `D0`/`D1`/`D2`/`D7`/`D8` 或 `Confidence::Low` 时绝不输出付费升级建议；
- 编写覆盖全部正常场景与反例的端到端集成测试 `crates/whylag-engine/tests/engine_diagnosis.rs`。

**Verify:** `cargo test -p whylag-engine` → 退出码 0，全部单元与反例回归测试通过。

### Step 5: 全 Workspace 检查与计划收尾

运行全量格式化、编译、Clippy 严格模式与全 Workspace 测试；更新 `docs/plans/003-engine-offline-diagnosis-and-counterexamples.md` 完成标准与维护备注；在 `docs/plans/README.md` 更新本计划状态为 `DONE`。

**Verify:** `cargo fmt --all -- --check; cargo check --workspace; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace` → 全部退出码 0，零警告。

## 测试计划

在 `crates/whylag-engine` 中新增以下必测用例（覆盖 `AGENTS.md` 第六章列举的全部反例）：
1. **脏数据清洗测试**：首尾过渡剔除、Alt+Tab 失焦段剔除、分辨率切换剔除、连续 > 3s 静态菜单段剔除、清洗后不足 15s 返回 `EngineError::InsufficientEffectiveDuration`。
2. **D0 核显误跑测试**：双显卡配置下游戏 `pci_bus_id` 指向核显 -> 主因 `IgpuFallback`（`High`），无硬件升级建议。
3. **D1 锁帧测试**：覆盖 60 FPS 锁帧与 144Hz 显示器 G-Sync+Reflex 138 FPS 锁帧 -> 主因 `FrameRateCapped`（`High`），无硬件升级建议。
4. **D2 过热与 PL2->PL1 反例测试**：
   - 正例：`GPUTemperatureLimited` 持续 > 20% -> `ThermalThrottling`（`High`）；
   - 反例：笔记本开局高主频后回落 28%（模拟 PL2->PL1 功耗墙，无 `GPUTemperatureLimited` 且无 CPU 温度）-> **不得误判为 `ThermalThrottling`**。
5. **D3 爆显存、UMA 反例与复合瓶颈测试**：
   - 正例：独显专用显存 > 92% 且 `wddm_shared_mb` 较基线跃升 > 512MB -> `VramSpill`（`High`）；
   - 复合正例：同时满足显卡高载高有效频率 -> 主因 `VramSpill` + 次因 `GpuBound`；
   - 反例：`is_uma = true` 的核显/掌机同等内存特征 -> **豁免 `VramSpill`**。
6. **D4 爆内存测试**：物理内存 > 90% 且持续高 `page_reads_per_sec` -> `RamPaging`（`High`）。
7. **D5 显卡瓶颈与 GPU 降频反例测试**：
   - 正例：`GPU_Bound_Ratio >= 0.85` 且 `GPUEffectiveFrequency >= 85% 标称` -> `GpuBound`（`High`）；
   - 反例：`GPU_Bound_Ratio = 0.88` 但 `GPUEffectiveFrequency` 降至标称的 55%（CPU 瓶颈导致显卡节能降频），且 CPU 单核 >= 92% -> **必须判为 `CpuOrMemoryBound`，严禁误判 `GpuBound`**。
8. **D6 CPU 瓶颈与 D7 硬件均未满载反例测试**：
   - 正例：`GPU_Bound_Ratio <= 0.65` 且 CPU 单核 >= 90% -> `CpuOrMemoryBound`（`High`）；
   - 反例：`GPU_Bound_Ratio <= 0.55` 且 CPU 单核仅 35%、无锁帧 -> 诚实降级为 `UnderutilizedHardware`（`Confidence::Low`、`SeverityLight::GrayUncertain`、零硬件升级建议）。
9. **帧生成口径测试**：含 `FrameType::Interpolated` 帧的回放包 -> `frame_gen_detected = true`，流畅度与卡顿基于 `msBetweenDisplayChange` 计算。
10. **维度 B 因果吸收链测试**：
    - 连锁反应吸收：同一卡顿窗口同时出现 `wddm_shared_mb` 跃升 + `HardFault` + 高延迟 `DiskIo` -> 仅计入 1 次 `StutterCause::VramSpill`；
    - 着色器编译特征：游戏 CPU 单核冲顶 >= 95% 且 `msGPUBusy` 骤降 -> 归因 `CpuSpikeOrShaderCompile`；
    - 后台抢占点名：非游戏进程 CPU > 25% -> 归因 `BackgroundProcess` 且 detail 点名脱敏进程名；
    - 硬件平稳闲置 -> 归因 `NoHardwareAnomaly`。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings`）与本计划涉及的全部测试均实际运行并通过
- [x] `whylag-engine` 保持严格平台无关（零 Windows 依赖、零 `unsafe`、零生产路径 `.unwrap()`）
- [x] 如有行为、契约或架构边界变动，已同步更新 `docs/spec/`、`docs/adr/README.md`（无契约破坏性变更）
- [x] 如关闭或新增未决问题，已附证据更新 `docs/spec/open-questions.md`（`Q03`/`Q04` 保持待真机样本校准）
- [x] 已在 `plans/README.md` 更新本计划状态

## STOP 条件

- 发现 `docs/spec/` 或 `whylag-schema` 现有字段不足以表达某项维度 A/B 规则，被迫修改 `whylag-schema` 公共契约（先停下汇报并确认后再改契约）。
- 发现 `docs/spec/` 中记录的某项规则逻辑存在自相矛盾。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- **测试覆盖统计**：`whylag-engine` 共落地 16 项自动化测试（`cleaner` 4 项、`metrics` 2 项、端到端与反例回归集成测试 10 项），覆盖全部 `D0`~`D8` 规则、维度 B 6 级因果吸收链与全部关键反例（GPU 降频、帧生成、核显误跑、PL2->PL1 功耗墙、UMA 核显、硬件均未满载）。
- **测试左移捕获的真实边界缺陷**：端到端测试暴露了 144Hz 显示器 138 FPS（G-Sync + Reflex）场景下，因浮点均值微弱舍入（`144.0 - 137.99999999999997 > 6.0`）导致 `D1` 漏判的边界问题，已在 `dimension_a.rs` 中为 G-Sync/Reflex 偏移区间补充 `±0.5 FPS` 容差。
- **下游接手事项**：
  - `whylag-render` 可直接消费 `analyze_archive_default` 产出的 `DiagnosisReport` 渲染高清 PNG 长图；
  - `whylag-collector-win`（M1 Plan 004+）完成真机录制并沉淀 `fixtures/` 样本后，可直接用本引擎跑全样本回归并校准 `EngineThresholds`（关闭 `Q03`/`Q04`）。
