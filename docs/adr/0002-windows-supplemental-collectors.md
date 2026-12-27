# ADR-0002: Windows 系统级补充采集接口选型（纠偏显存、CPU 频率与后台卡顿溯源）

- **状态**：Accepted
- **日期**：2026-12-27
- **关联模块**：`crates/whylag-collector-win`

## 背景与问题（Context）

即便使用 Intel PresentMon SDK v2 负责帧流与 GPU 硬件传感器，仍有四类对因果诊断至关重要的系统级指标需要补充采集：
1. **目标游戏进程的 WDDM 专用/共享显存（`NonLocal` 溢出）**；
2. **CPU 单核最高负载与纯用户态实时有效频率**；
3. **非游戏后台进程的 CPU/IO 突发（抓偷跑内鬼）**；
4. **毫秒级磁盘读盘延迟与硬分页错误（精准对齐 30~80ms 瞬时卡顿）**。

旧版设计在以上接口选型上存在明确的技术误用：
- `IDXGIAdapter3::QueryVideoMemoryInfo` 仅返回**调用方自身进程**的显存占用与预算，无法跨进程查询目标游戏；
- `CallNtPowerInformation(ProcessorInformation)` 的 `CurrentMhz` 在现代 HWP/CPPC CPU 上不反映真实睿频与有效频率；
- 若使用 PDH 通配符 `Process(*)` 高频轮询抓后台进程，性能开销过大且可能诱发微卡顿；仅靠 200ms 轮询也会抹平 40ms 级别的瞬时磁盘/硬分页尖峰。

## 备选方案（Options Considered）

### 方案 A：精准组合原生低开销 Win32 / PDH / 轻量内核 ETW（推荐）
- **跨进程显存溢出**：优先使用 Windows 任务管理器同源的 PDH `\GPU Process Memory(*)\Dedicated Usage` 与 `\GPU Process Memory(*)\Shared Usage`（按 PID 匹配），缺失时降级至 `D3DKMTQueryStatistics`。
- **CPU 单核负载与有效频率**：使用 PDH `\Processor Information(*, *)\% Processor Utility` 捕获单核峰值；有效频率采用任务管理器同款公式：`(\Processor Information(_Total)\Processor Frequency) × (\Processor Information(_Total)\% Processor Performance / 100)`。
- **后台进程突发快照**：使用原生 `NtQuerySystemInformation(SystemProcessInformation)` 按 2~5Hz 计算增量（单次调用耗时 < 0.2ms），严禁使用 PDH `Process(*)` 通配符。
- **毫秒级卡顿事件**：复用管理员/ETW 权限开启极轻量的内核 ETW 事件过滤（仅订阅 `DiskIO` 与 `HardFault`），直接打上 QPC 时间戳与帧流微秒对齐。

### 方案 B：统一依赖 5Hz 全量轮询（WMI / 全量 PDH）
- **优点**：代码逻辑看似统一。
- **缺点**：WMI 和通配符 PDH 轮询开销极高，不仅自身容易造成游戏微卡顿，而且 200ms 粒度无法准确捕捉 30~80ms 瞬时卡顿的真实物理磁盘/硬分页元凶。

## 最终决策（Decision）

采用 **方案 A**，并设定以下强制约束：
1. 严禁在跨进程显存监控中使用 `IDXGIAdapter3::QueryVideoMemoryInfo`；
2. 严禁依赖 `CallNtPowerInformation` 判定 CPU 睿频或过热降频；
3. 任意单个补充采集源初始化失败或系统精简缺失计数器时，只将该字段标记为 `Unavailable` 并由诊断引擎自动降级置信度，绝不中断主录制流程；
4. 所有采样点与事件一律统一使用 `QueryPerformanceCounter` (QPC) 原始 tick 落盘，彻底避免系统时钟漂移。

## 影响与权衡（Consequences）

- **正面影响**：
  - 彻底修复旧版设计中的 Win32 API 误用；
  - 在保持极低 CPU 开销（< 0.5%）的同时，获得能够真实支撑毫秒级卡顿归因的 `Shared VRAM`、物理 `DiskIO` 与 `HardFault` 证据。
- **负面影响 / 已知限制**：
  - 跨进程 PDH GPU 计数器无法拿到精确的 DXGI `Budget` 值，需通过“专用显存占比 > 92% + `Shared Usage` 持续攀升”的组合特征来判定爆显存；
  - 极少数深度精简版 Windows 可能禁用部分 PDH 计数器，需做好 `D3DKMTQueryStatistics` 降级与缺失容错。
- **后续演进路径**：
  - v0.2 可选接入开源签名驱动 PawnIO 作为 L4 CPU 精准温度补充源，与本 ADR 定义的纯用户态采集层解耦。
