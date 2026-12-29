# 未决问题与待验证假设（Open Questions）

> [!NOTE]
> **文档定位**：按 [docs/README.md](../README.md) 约定，凡尚未通过代码、实机实验或官方文档最终核实的假设、选型边界与经验阈值，均在此登记编号（`QNN`），待有实证结论后关闭并同步回写 `spec/` 或 `adr/`。
> **关联文档**：[prd.md](./prd.md) · [design_spec.md](./design_spec.md) · [glossary.md](./glossary.md) · [docs/plans/README.md](../plans/README.md)

## 问题总表

| 编号 | 主题 | 关联文档 / 模块 | 阻塞里程碑 | 状态 |
| :--- | :--- | :--- | :--- | :--- |
| **Q01** | `PresentMonService` 私有实例部署与系统已有服务共存策略 | [ADR-0001](../adr/0001-presentmon-v2-telemetry-backend.md) / `whylag-collector-win` | M1 / M3 | `OPEN` |
| **Q02** | 精简版 Windows 缺失 PDH GPU 计数器时的 `D3DKMTQueryStatistics` 降级契约 | [ADR-0002](../adr/0002-windows-supplemental-collectors.md) / `whylag-collector-win` | M1 | `OPEN` |
| **Q03** | DLSS 3 / FSR 3 帧生成场景下 `EffectiveFrameInterval` 的精确对齐公式 | [design_spec.md](./design_spec.md) / `whylag-engine` | M2 | `OPEN` |
| **Q04** | 诊断引擎初始经验阈值（`GPU_Bound_Ratio`、显存溢出、卡顿尖峰、脏片段）实机校准 | [design_spec.md](./design_spec.md) / `fixtures/` | M2 | `OPEN` |
| **Q05** | Windows 开发与构建目标工具链确认（`windows-gnu` vs `windows-msvc`） | `Cargo.toml` / `apps/whylag-desktop` | M1 / M3 | `CLOSED` |
| **Q06** | `whylag-render` 后端 PNG 长图中文字体选型与分发体积控制 | [design_spec.md](./design_spec.md) / `whylag-render` | M2 | `CLOSED` |

---

## 详细追踪

### Q01：`PresentMonService` 私有实例部署与系统已有服务共存策略
- **当前假设**：安装包检测本机是否已运行兼容版本的 Intel `PresentMonService`，存在则复用，不存在则按需部署（或通过 `--control-pipe` / `--shm-name-prefix` / `--etw-session-name` 拉起私有隔离实例）。
- **Plan 005 真机实测进展（2026-12-28）**：
  - 实测本机 `PresentMon SDK v2.6.1`（`PresentMonAPI2.dll` + `PresentMonService.exe`，`pmGetApiVersion` 实测返回 `3.4.0`）：在**非提权标准用户令牌**（仅具备 `Performance Log Users` 组 `S-1-5-32-559`，`BUILTIN\Administrators` 处于 Deny-only 状态）下，通过 `--control-pipe \\.\pipe\whylag_pm_ctrl_<pid>_rec --shm-name-prefix whylag_pm_shm_<pid>_rec --etw-session-name WhyLagPresentMonETW_<pid>_rec --disable-ipc-log` 成功拉起私有隔离实例并完成 `pmOpenSessionWithPipe` 握手、`pmGetIntrospectionRoot`、帧查询与动态 GPU 遥测查询，退出时 RAII `Drop` 干净回收子进程无残留；
  - 实测受限令牌环境（无法创建带安全描述符的命名管道）时，`PresentMonService.exe` 的 `DuplexPipe::Make_` 报 `HRESULT 0x00000005`（拒绝访问）且不会主动退出进程，已在 `PrivatePresentMonService` 接入异步 `stderr` 监听实现快速识别并返回结构化 `CollectorError::PermissionDenied`。
- **剩余待验证点**：
  1. `PresentMonAPI2Loader.dll` 与系统已有不同小版本 `PresentMonService` 间的 ABI 向前/向后兼容边界（`--system-service` 模式）；
  2. M3 安装包部署场景下的服务检测与卸载清理策略。
- **关闭条件**：完成 `--system-service` 兼容性复核与 M3 安装包集成验证后关闭。

### Q02：精简版 Windows 缺失 PDH GPU 计数器时的 `D3DKMTQueryStatistics` 降级契约
- **当前假设**：优先通过 PDH `\GPU Process Memory(*)\Dedicated Usage` / `Shared Usage` 读取目标游戏进程的专用与共享显存；若系统精简导致计数器不可用，降级为 `D3DKMTQueryStatistics`。
- **Plan 004 真机实测进展（2026-12-27）**：
  - 在双显卡游戏本（`AMD Ryzen 9 7940HX` + `RTX 4060 Laptop GPU` + `AMD Radeon 610M`）上无需管理员权限即成功注册英文计数器 `\GPU Process Memory(*)`，并实测捕获目标 GPU 进程专用显存 `220.7 MiB`、共享显存 `13.5 MiB`；
  - PDH 实例名解析出的 `luid:0x00000000_0x00013C61` 与 `DXGI` `EnumAdapters1` 枚举的独显 `AdapterLuid` 精确 1:1 匹配；同时观察到双显卡 MUX 机型 `DXGI` 可能枚举出同一独显的两个不同 `LUID`，后续与 PresentMon `PCI Bus ID` 映射时需注意按 `LUID` 或 `PCI Bus ID` 去重绑定。
- **Plan 005 真机实测进展（2026-12-28）**：
  - 实测 `PresentMon v2.6.1` 在 `NVIDIA GeForce RTX 4060 Laptop GPU` 上返回 `PM_INTROSPECTION_DEVICE::pLuid == null`（仅暴露设备名称与 6 项 GPU 指标：温度 `50°C`、频率 `210 MHz`、功耗 `10.3 W`、`VRAM` 容量 `8188 MiB` / 已用 `2135 MiB` / 占比 `26.1%`）；
  - 已在 `SessionRecorder` 落地“优先使用 `PresentMon` `pLuid`，缺失时按 `DXGI` 适配器名称反查绑定（同时覆盖 MUX 双 `LUID` 如 `0x00013C2D` 与 `0x00022932`）”的融合策略，成功将 L2 GPU 传感器与 L3 PDH WDDM 显存统一对齐到 `luid:0x00000000_0x00013C2D`。
- **剩余待验证点**：
  1. 精简系统缺失 PDH 计数器时 `D3DKMTQueryStatistics` 降级实现的准确度对比。
- **关闭条件**：完成 `D3DKMTQueryStatistics` 降级验证后更新 [design_spec.md](./design_spec.md) 与 [ADR-0002](../adr/0002-windows-supplemental-collectors.md)。

### Q03：帧生成（DLSS 3 / FSR 3 FG）场景下 `EffectiveFrameInterval` 的精确对齐公式
- **当前假设**：开启帧生成时，流畅度（`Avg FPS` / `1% Low`）与卡顿检测统一使用 `msBetweenDisplayChange`，而 `GPU_Bound_Ratio` 需对齐原生渲染帧周期。
- **待验证点**：
  1. PresentMon SDK v2 在 NVIDIA DLSS 3 FG、AMD FSR 3 FG 与 Lossless Scaling 下输出的 `FrameType`、`msBetweenPresents`、`msBetweenDisplayChange` 与 `msGPUBusy` 实际数值特征；
  2. 是否需要针对“2× 插帧”与“多帧生成（MFG）”采用统一的原生帧窗口聚合公式，而非简单倍乘。
- **关闭条件**：收集 `fixtures/frame-gen/` 真实样本并验证计算误差。

### Q04：诊断引擎初始经验阈值实机校准
- **当前假设**：[design_spec.md](./design_spec.md) 中暂定的阈值（如 `GPU_Bound_Ratio >= 0.85 / <= 0.65`、专用显存 `> 92%` 且 `Shared Usage > 512MB`、卡顿 `max(33.3ms, 2.5 × RollingMedian_1s)`、静态菜单过滤 `> 3s`）为初步经验值。
- **首批真机样本校准发现（2026-12-28，2 份 16 GB Win11 真机样本）**：
  1. **16 GB Windows 11 机器的内存换页门槛（已初步校准 `0.90 -> 0.85`）**：连续两份 30s 真机样本均实测内存在 **86.9%~89.8%** 时 Windows 已发生剧烈硬分页（`\Memory\Page Reads/sec` 中位 `1752~6570/s`、峰值 `14088/s`，内核 ETW 实测游戏进程 30s 内触发 `19,949` 次硬分页错误，单次 213.9ms 卡顿窗口内高达 `1,205` 次硬分页）；已将 `EngineThresholds::ram_used_ratio_min` 从 `0.90` 校准为 `0.85` 并保持 `Page Reads/sec` / `HardFault` 双信号互证，既不误伤高占用零换页的正常缓存，也能准确覆盖 Win11 16 GB 真实换页区；
  2. **NVIDIA 消费级显卡的 PresentMon 传感器子集**：RTX 4060 Laptop 上 PresentMon v2.6.1 未导出 `GPUTemperatureLimited`、`GPUPowerLimited`、`GPUSustainedPowerLimit`（全部降级为 `Unavailable`），导致满血运行的 `GpuBound`（2595 MHz / 104~116 W）诚实降级为 `Medium` 置信度；待收集多卡样本后评估是否保留保守降级或引入基于频率/功耗分布的辅助校验；
  3. **轻量游戏静态菜单过滤过度误杀（2026-12-29，已通过 [ADR-0004](../adr/0004-conservative-cleaning-and-failed-capture-retention.md) 修正）**：原实现单独以 `msGPUBusy <= 2.0 ms` 判静态导致轻量游戏有效时长被清零为 `0.0s`，已收紧为保守过滤（仅断流空桶或 `<= 10 FPS` 且 GPU 低负载），并补齐 `CleaningBreakdown` 与桌面端 `failed-captures/` 保留契约；后续仍需结合真实窗口化游戏样本观察 `PresentModeChanged` ±1s 窗口是否存在高频抖动误伤。
- **待验证点**：上述阈值在老显卡、高刷 240Hz 电竞游戏、30~40fps 重负载 3A 游戏与笔记本 PL2->PL1 场景下是否存在误报或漏报。
- **关闭条件**：在 M1~M2 收集 15~20 份 `fixtures/` 标注样本并完成全量回归校准。

### Q05：Windows 开发与构建目标工具链确认（`windows-gnu` vs `windows-msvc`）（`CLOSED`）
- **最终结论（2026-12-28，Plan 004 / Plan 005 / M3 Tauri v2 探针实测关闭）**：
  - **本地开发默认采用 `x86_64-pc-windows-gnu`（无需安装 Visual Studio / MSVC Build Tools）**：
    - `windows v0.61.3`（`DXGI`、`PDH`、`Registry`、`Ioctl`、`NtQuerySystemInformation`、`ETW`）、`zstd-sys`、`resvg v0.45.1` 与 `libloading v0.8.9`（动态调用 Intel 官方 MSVC 编译的 `PresentMonAPI2.dll` `3.4.0`）全部在 `stable-x86_64-pc-windows-gnu`（Rust `1.101.0` + `gcc 13.2.0`）零警告编译并真机通过；
    - 独立 Tauri v2 探针（`tauri v2.13.1` + `tauri-build v2.8.1` + `wry v0.58.2` + `webview2-com-sys v0.39.1`）在 `stable-x86_64-pc-windows-gnu` 上编译链接通过，`windres.exe` 正常嵌入 `.ico` 资源，实机拉起 Edge WebView2 Runtime `159.0.4402.78` 并完成前端 `invoke` ↔ Rust IPC 往返；`objdump -p` 确认零 `libgcc`/`libstdc++`/`libwinpthread` 运行时依赖，仅需随同目录携带 `WebView2Loader.dll`（157 KiB，由 `webview2-com-sys` 自动复制到输出目录）。
  - **保留 Release CI 使用 `x86_64-pc-windows-msvc` 的空间**：
    - 代码、依赖与 `tauri.conf.json` 必须保持对 `windows-gnu` 与 `windows-msvc` 双目标兼容，不写死任何 GNU 专属链接参数或 MSVC 专属假定；
    - 本地开发与测试可全程使用 `windows-gnu`；后续搭建 GitHub Actions 正式 Release 流水线（`windows-latest`）时，可按需采用 `x86_64-pc-windows-msvc` 以获得静态链接 `WebView2LoaderStatic.lib` 与 Tauri 官方 NSIS/MSI 打包器的完整一等支持。

### Q06：`whylag-render` 后端 PNG 长图中文字体选型与体积控制（`CLOSED`）
- **最终结论（2026-12-28，Plan 007 实测关闭）**：
  - 采用 **`resvg v0.45.1` + 系统 CJK 字体优先级链（`Microsoft YaHei UI` -> `Microsoft YaHei` -> `PingFang SC` -> `Noto Sans CJK SC` -> `SimHei` -> `Segoe UI`）+ 可选 `RenderConfig::extra_font_paths` 扩展钩子**，并通过 `OnceLock` 缓存 `fontdb::Database`；
  - 既彻底消除打包内嵌中文字体带来的 10~20 MB 体积膨胀，又天然覆盖生僻字/日文假名/全角符号；
  - 在 Windows 11 真机使用真实样本实测渲染 `1840×2380 px`（`2x` HiDPI，930.5 KiB）PNG 诊断长图并完成高分辨率视觉核验：中文排版锐利无缺字、无避头点孤立标点、无截断或重叠。
