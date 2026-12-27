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
- **待验证点**：
  1. 多 GPU（核显 + 独显）环境下 PDH 实例名中的 `luid_` 与 PresentMon 报告的 `PCI Bus ID` 如何一一映射；
  2. `D3DKMTQueryStatistics` 在非管理员/管理员权限下按 PID 聚合 `Dedicated` 与 `Shared` 显存的准确度对比。
- **关闭条件**：M1 在双显卡与单显卡真机上跑通实测对比，并更新 [design_spec.md](./design_spec.md) 与 [ADR-0002](../adr/0002-windows-supplemental-collectors.md)。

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
- **当前现状**：当前本地已安装 `stable-x86_64-pc-windows-gnu`（Rust `1.101.0`），可正常编译与测试纯 Rust 骨架及 `whylag-schema` / `whylag-engine` / `whylag-render`。
- **待验证点**：M1 引入 `PresentMonAPI2Loader` C 头文件/库链接、以及 M3 引入 Tauri v2（`webview2-com-sys` 官方要求 MSVC）时，是否统一要求开发者切换至 `x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools。
- **关闭条件**：M1 首次接入 Windows 采集层 FFI 时确认并在根目录 `README.md` 与 `rust-toolchain.toml` 固化。

### Q06：`whylag-render` 后端 PNG 长图中文字体选型与体积控制
- **当前假设**：使用 `resvg` + 内置轻量开源中文字体子集渲染高清 PNG 长图。
- **待验证点**：游戏名（含生僻字、日文假名、符号）动态变化，静态子集化字体可能缺字；需权衡“内嵌完整轻量开源字体（如思源黑体/霞鹜文楷裁剪版）”与“优先加载 Windows 系统自带 `Microsoft YaHei UI` + 内嵌兜底字体”。
- **关闭条件**：M2 实现 `whylag-render` 时完成多语言游戏名渲染测试与安装包体积评估。
