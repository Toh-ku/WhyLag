# ADR-0001: 采用 Intel PresentMon SDK v2 作为主遥测后端

- **状态**：Accepted
- **日期**：2026-12-27
- **关联模块**：`crates/whylag-collector-win`、`apps/whylag-desktop`

## 背景与问题（Context）

`WhyLag` 需要在不注入游戏进程、不触发反作弊的前提下，获取逐帧显示指标（含 DLSS/FSR 帧生成场景下的真实显示间隔）以及 NVIDIA / AMD / Intel 三家显卡的实时温度、频率、功耗、限频状态与显存使用率。

旧版设计试图一方面调用 PresentMon，另一方面自己通过 `libloading` 分别对接 `nvml.dll`、AMD `ADLX` 和 Intel `IGCL`。这会导致：
1. 重复造轮子，需自行维护三家差异巨大的 C/C++ SDK 绑定与驱动兼容异常；
2. 单人/小团队缺乏全套 N/A/I 独显及双显卡笔记本真机，盲写 ADLX/IGCL 极易线上崩溃；
3. 双显卡笔记本下的 GPU PCI-Bus-ID 精准归属极易出错。

## 备选方案（Options Considered）

### 方案 A：采用 Intel PresentMon SDK v2（`PresentMonService` + `PresentMonAPI2Loader.dll`）
- **优点**：
  - MIT 开源许可，由 Intel 持续维护并被 CapFrameX、多家硬件厂商控制面板广泛验证；
  - 原生提供帧流（`msBetweenPresents`、`msBetweenDisplayChange`、`msGPUBusy`、`msCPUBusy`、`FrameType`）**以及** N/A/I 三家 GPU 的温度/频率/功耗/限频/显存遥测，支持双显卡 PCI-Bus-ID 精准匹配；
  - 客户端通过标准 C API (`PresentMonAPI.h`) 与 `PresentMonAPI2Loader.dll` 动态连接服务，大幅降低 WhyLag 自身权限与维护负担。
- **缺点**：
  - 依赖后台 `PresentMonService` 运行，放弃“绝对单文件绿色免安装版”，需采用标准轻量安装包（或检测复用已安装的 PresentMon 服务）。

### 方案 B：内嵌 PresentMon C++ `PresentData` 源码 + 自写 NVML / ADLX / IGCL
- **优点**：可打包为单文件绿色版，无需安装后台服务。
- **缺点**：`PresentData` 不含硬件传感器遥测，仍需自行维护三家 GPU SDK 及 Windows ETW Schema 变更，工程维护成本极高，严重偏离 WhyLag“聚焦诊断算法”的核心竞争力。

### 方案 C：纯 Rust 从零编写 Windows ETW 图形事件解析器
- **优点**：纯 Rust，无 C++ FFI。
- **缺点**：DX9/11/12、Vulkan、DWM Flip Model、帧生成状态机的 ETW 边界极其复杂，重新实现并稳定对齐 PresentMon 需投入数月甚至数年的纯底层研发，性价比极低。

## 最终决策（Decision）

采用 **方案 A（Intel PresentMon SDK v2）** 作为 `WhyLag` 的主遥测与 GPU 传感器后端：
1. `whylag-collector-win` 通过动态加载 `PresentMonAPI2Loader.dll` 与 `PresentMonService` 通信，采集逐帧指标与多厂商 GPU 硬件遥测；
2. 安装包（NSIS/WiX）负责检测并按需部署兼容版本的 PresentMon 服务（MIT 开源可再分发），应用内设置页展示服务状态并提供一键修复；
3. **不再自行对接 NVML、ADLX、IGCL**，仅通过极薄的 Windows 原生补充层采集 PresentMon 未覆盖的系统级指标（见 [ADR-0002](./0002-windows-supplemental-collectors.md)）。

## 影响与权衡（Consequences）

- **正面影响**：
  - 直接省去三家 GPU SDK 绑定与多显卡适配的巨大工程坑；
  - 天然获得帧生成兼容指标（`msBetweenDisplayChange`、`FrameType`）与 `GPUTemperatureLimited` / `GPUPowerLimited` 等关键交叉验证字段；
  - 开发精力可集中于诊断引擎与真实样本校准。
- **负面影响 / 已知限制**：
  - 安装包需附带/管理 `PresentMonService`，首次部署比绿色单文件略重一步；
  - 仍需跟踪 PresentMon SDK v2 的小版本更新以兼容新版 Windows WDDM。
- **后续演进路径**：
  - 将 `PresentMon` 数据流抽象在 `whylag-collector-win` 内部，统一输出至 `whylag-schema` 契约，保证诊断引擎与底层遥测实现完全解耦。
