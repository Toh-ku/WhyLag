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
| **Q05** | Windows 开发与构建目标工具链确认（`windows-gnu` vs `windows-msvc`） | `Cargo.toml` / `apps/whylag-desktop` | M1 / M3 | `OPEN` |
| **Q06** | `whylag-render` 后端 PNG 长图中文字体选型与分发体积控制 | [design_spec.md](./design_spec.md) / `whylag-render` | M2 | `OPEN` |

---

## 详细追踪

### Q01：`PresentMonService` 私有实例部署与系统已有服务共存策略
- **当前假设**：安装包检测本机是否已运行兼容版本的 Intel `PresentMonService`，存在则复用，不存在则按需部署（或通过 `--control-pipe` / `--nsm-prefix` 拉起私有隔离实例）。
- **待验证点**：
  1. `PresentMonAPI2Loader.dll` 与不同小版本 `PresentMonService` 间的 ABI 向前/向后兼容边界；
  2. 私有命名管道模式在标准权限进程 + 提权服务下的权限配置与卸载清理行为。
- **关闭条件**：在 M1 原型中实测 `PresentMonAPI2Loader.dll` 动态连接并记录实测版本与启动参数。

### Q02：精简版 Windows 缺失 PDH GPU 计数器时的 `D3DKMTQueryStatistics` 降级契约
- **当前假设**：优先通过 PDH `\GPU Process Memory(*)\Dedicated Usage` / `Shared Usage` 读取目标游戏进程的专用与共享显存；若系统精简导致计数器不可用，降级为 `D3DKMTQueryStatistics`。
- **Plan 004 真机实测进展（2026-12-27）**：
  - 在双显卡游戏本（`AMD Ryzen 9 7940HX` + `RTX 4060 Laptop GPU` + `AMD Radeon 610M`）上无需管理员权限即成功注册英文计数器 `\GPU Process Memory(*)`，并实测捕获目标 GPU 进程专用显存 `220.7 MiB`、共享显存 `13.5 MiB`；
  - PDH 实例名解析出的 `luid:0x00000000_0x00013C61` 与 `DXGI` `EnumAdapters1` 枚举的独显 `AdapterLuid` 精确 1:1 匹配；同时观察到双显卡 MUX 机型 `DXGI` 可能枚举出同一独显的两个不同 `LUID`，后续与 PresentMon `PCI Bus ID` 映射时需注意按 `LUID` 或 `PCI Bus ID` 去重绑定。
- **剩余待验证点**：
  1. 与 PresentMon SDK v2 报告的 `PCI Bus ID` 的精确映射；
  2. 精简系统缺失 PDH 计数器时 `D3DKMTQueryStatistics` 降级实现的准确度对比。
- **关闭条件**：M1（Plan 005）完成 PresentMon 联调并确认降级路径后更新 [design_spec.md](./design_spec.md) 与 [ADR-0002](../adr/0002-windows-supplemental-collectors.md)。

### Q03：帧生成（DLSS 3 / FSR 3 FG）场景下 `EffectiveFrameInterval` 的精确对齐公式
- **当前假设**：开启帧生成时，流畅度（`Avg FPS` / `1% Low`）与卡顿检测统一使用 `msBetweenDisplayChange`，而 `GPU_Bound_Ratio` 需对齐原生渲染帧周期。
- **待验证点**：
  1. PresentMon SDK v2 在 NVIDIA DLSS 3 FG、AMD FSR 3 FG 与 Lossless Scaling 下输出的 `FrameType`、`msBetweenPresents`、`msBetweenDisplayChange` 与 `msGPUBusy` 实际数值特征；
  2. 是否需要针对“2× 插帧”与“多帧生成（MFG）”采用统一的原生帧窗口聚合公式，而非简单倍乘。
- **关闭条件**：收集 `fixtures/frame-gen/` 真实样本并验证计算误差。

### Q04：诊断引擎初始经验阈值实机校准
- **当前假设**：[design_spec.md](./design_spec.md) 中暂定的阈值（如 `GPU_Bound_Ratio >= 0.85 / <= 0.65`、专用显存 `> 92%` 且 `Shared Usage > 512MB`、卡顿 `max(33.3ms, 2.5 × RollingMedian_1s)`、静态菜单过滤 `> 3s`）为初步经验值。
- **待验证点**：上述阈值在老显卡、高刷 240Hz 电竞游戏、30~40fps 重负载 3A 游戏与笔记本 PL2->PL1 场景下是否存在误报或漏报。
- **关闭条件**：在 M1~M2 收集 15~20 份 `fixtures/` 标注样本并完成全量回归校准。

### Q05：Windows 开发与构建目标工具链确认（`windows-gnu` vs `windows-msvc`）
- **当前现状**：当前本地已安装 `stable-x86_64-pc-windows-gnu`（Rust `1.101.0` + `gcc 13.2.0`）。
- **Plan 004 真机实测进展（2026-12-27）**：
  - `windows v0.61.3`（`DXGI`、`PDH`、`Registry`、`Ioctl`、`NtQuerySystemInformation`）与 `zstd-sys` 在 `stable-x86_64-pc-windows-gnu` 下**零错误、零警告编译链接并通过全部 36 项单测与真机探针**，M1 原生采集层无需强制依赖 MSVC；
  - 若 Plan 005 采用 `libloading` 运行时动态加载 `PresentMonAPI2Loader.dll`，预期同样可兼容 `windows-gnu`。
- **剩余待验证点**：M3 引入 Tauri v2（`webview2-com-sys` 官方要求 MSVC）时是否统一要求开发者切换至 `x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools。
- **关闭条件**：Plan 005 完成 PresentMon 动态加载验证、M3 初始化 Tauri v2 前最终固化。

### Q06：`whylag-render` 后端 PNG 长图中文字体选型与体积控制
- **当前假设**：使用 `resvg` + 内置轻量开源中文字体子集渲染高清 PNG 长图。
- **待验证点**：游戏名（含生僻字、日文假名、符号）动态变化，静态子集化字体可能缺字；需权衡“内嵌完整轻量开源字体（如思源黑体/霞鹜文楷裁剪版）”与“优先加载 Windows 系统自带 `Microsoft YaHei UI` + 内嵌兜底字体”。
- **关闭条件**：M2 实现 `whylag-render` 时完成多语言游戏名渲染测试与安装包体积评估。
