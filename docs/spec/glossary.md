# 专用术语表（Glossary）— WhyLag（为啥卡）

> [!NOTE]
> **文档定位**：本术语表用于统一 `WhyLag` 项目在**产品文案（UI/长图）**、**架构文档**、**代码与 Schema 字段命名**以及 **AI Coding Agent 协作**中的专有概念定义，消除跨领域沟通歧义。
> **关联文档**：[prd.md](./prd.md) · [design_spec.md](./design_spec.md) · [docs/adr/README.md](../adr/README.md)

---

## 一、帧流与流畅度指标（Frame Pacing & Display）

| 术语 / 字段 | 中文规范名 | 精确定义与工程说明 |
| :--- | :--- | :--- |
| **`msBetweenPresents`** | 应用提交帧间隔 | 游戏引擎连续两次调用图形 API `Present()` 的时间间隔（毫秒）。仅反映应用原生渲染提交节奏；**在开启帧生成（DLSS/FSR FG）时会忽略插帧，不能单独代表玩家肉眼流畅度**。 |
| **`msBetweenDisplayChange`** | 屏幕实际换帧间隔（Display Interval） | 屏幕上实际从上一帧切换到下一帧的时间间隔（毫秒），由 PresentMon 基于 DWM/显示管线 ETW 事件计算。**兼容帧生成，是计算有效平均帧、`1% Low` 和卡顿触发的首选口径**。 |
| **`EffectiveFrameInterval`** | 有效帧间隔 | 诊断引擎计算 `GPU_Bound_Ratio` 时使用的基准帧周期：常规渲染下取显示间隔；开启帧生成时需对齐到原生渲染帧周期，避免分母缩半导致比值畸变。 |
| **`Avg FPS`** | 有效平均帧 | 对清洗掉菜单/切屏等脏片段后的有效游玩段计算的整体平均帧率（基于真实显示帧间隔）。 |
| **`1% Low FPS`** | 流畅底线（1% Low） | 将有效段内最慢的 1% 帧（最长的 1% 帧时间）换算得到的帧率，直接反映团战、复杂场景和掉帧时的手感下限。 |
| **`Frame Display Spike` / `Stutter` / `Hitch`** | 明显卡顿（掉帧咯噔） | 瞬时帧时间尖峰。WhyLag 动态触发条件：$\text{DisplayInterval} > \max(33.3\text{ ms},\; 2.5 \times \text{RollingMedian}_{1\text{s}})$。 |
| **`msGPUBusy`** | 显卡实际渲染耗时 | 在单帧周期内，至少有一个 GPU 引擎真正处于活跃执行目标进程渲染工作的时间（毫秒）。比传统“GPU 占用率 %”更能准确反映显卡是否满载。 |
| **`GPU_Bound_Ratio`** | 显卡干活比例 | 有效游玩段内 $\text{median}(\text{msGPUBusy} / \text{EffectiveFrameInterval})$。**不可孤立使用**，必须结合 `GPUEffectiveFrequency` / `GPUPower` 交叉验证，防止显卡降频导致比值虚高。 |
| **`msCPUBusy` / `msCPUWait`** | CPU 帧处理耗时 / CPU 等待耗时 | PresentMon 提供的 CPU 侧逐帧时间拆解：`msCPUBusy` 为 CPU 主动准备和提交该帧的时间，`msCPUWait` 为 CPU 等待同步（如等待 GPU 或锁帧）的时间。 |
| **`Dropped`** | 丢帧标记 | PresentMon 标记的已提交但最终未被显示到屏幕上的帧（例如垂直同步/队列覆盖丢弃）。 |
| **`PresentMode`** | 呈现模式 | 帧送显的 Windows 图形管线路径（如 `Hardware: Legacy Flip`、`Hardware: Independent Flip`、`Composed: Flip` 等），可用于辅助识别窗口化合成或异常显示路径。 |
| **`FrameType` / Frame Generation (FG)** | 帧类型 / 帧生成（插帧） | 区分原生渲染帧（Rendered）与 AI/算法合成帧（如 DLSS 3 FG、FSR 3 FG、XeSS FG 插帧）。开启 FG 时报告头部需显式标注，避免用户误判原生性能。 |

---

## 二、硬件架构、显存与瓶颈术语（Hardware & Bottlenecks）

| 术语 / 字段 | 中文规范名 | 精确定义与工程说明 |
| :--- | :--- | :--- |
| **`Dedicated VRAM`** | 专用显存（独显显存） | 独立显卡板载高速物理显存的已用容量（PresentMon `GPUMemorySizeUsed` / PDH `\GPU Process Memory(*)\Dedicated Usage`）。 |
| **`WDDM Shared VRAM` / `NonLocal VRAM`** | 共享显存（借用系统内存） | 当独立显卡专用显存不足时，Windows WDDM 通过 PCIe 总线借用的系统物理内存。**专用显存接近上限且 `Shared Usage` 持续攀升/跃升，才是真实“爆显存（Shared VRAM Spill）”的核心铁证**（区别于引擎正常的显存预分配）。 |
| **`UMA`（Unified Memory Architecture）** | 统一内存架构 | 核显轻薄本、APU 与掌机（如 ROG Ally）采用的架构，GPU 与 CPU 共享同一块系统物理内存。诊断引擎对 UMA 设备自动豁免独立显卡的“爆显存”规则。 |
| **混合显卡 / `Optimus` / `PCI Bus ID`** | 双显卡与设备归属 | 笔记本同时拥有核显（iGPU）和独显（dGPU）的架构。PresentMon v2 通过 `PCI Bus ID` 精准绑定目标进程实际使用的 GPU，WhyLag 据此实现 **D0（误跑核显检测）**。 |
| **`Hard Page Fault` / `HardFault`** | 硬分页错误（虚拟内存读盘） | 进程访问的内存页不在物理内存中，必须从磁盘页面文件（Pagefile）或映射文件同步读入，会引发显著延迟。持续高发且物理内存高占是“爆内存”的直接证据。 |
| **`GPUTemperatureLimited` / `GPUPowerLimited`** | 显卡温度墙 / 显卡功耗墙 | PresentMon 暴露的硬件限频原因标志：前者表示显卡因触及温度上限被迫降频（过热）；后者表示触及显卡额定功耗上限（属正常设计边界，不等于散热故障）。 |
| **`GPUEffectiveFrequency`** | 显卡有效频率 | GPU 在当前负载下实际运行的有效时钟频率。用于与标称/基础频率比对，防止 CPU 瓶颈导致显卡节能降频拉长 `msGPUBusy` 而引发的误诊。 |
| **`TJMax`** | CPU 最高结温上限 | CPU 触发强制过热保护降频的临界温度阈值（常见为 95°C~105°C）。 |
| **`PL1` / `PL2`（Power Limit 1/2）** | 长时稳态功耗墙 / 短时睿频功耗墙 | 现代笔记本与桌面 CPU 的正常功耗管理机制：高负载前数十秒冲 `PL2` 高频，时间窗口（Tau）结束后回落至 `PL1` 稳态频率。**不可将正常的 PL2->PL1 降频误判为过热**。 |
| **`HWP` / `CPPC`** | 硬件自治调频 | Intel Speed Shift（HWP）与 AMD Collaborative Processor Performance Control（CPPC），由 CPU 内部硬件微秒级自主调频，导致旧 Win32 `CallNtPowerInformation` 读出的频率失真。 |
| **`Shader Compilation Stutter`** | 着色器编译卡顿 | 游戏首次遇到新材质/特效时在运行时编译着色器引发的瞬时卡顿。真实硬件特征为 **CPU 单核/多核瞬间冲顶 + GPU 瞬间空等（`msGPUBusy` 骤降）**，并非“硬件全闲”。 |

---

## 三、Windows 底层采集与开源技术栈（Telemetry & Stack）

| 术语 / 组件 | 中文规范名 | 精确定义与工程说明 |
| :--- | :--- | :--- |
| **`Intel PresentMon SDK v2`** | PresentMon v2 遥测框架 | Intel 主导的 MIT 开源图形遥测套件，由后台系统服务 `PresentMonService` 与客户端加载库 `PresentMonAPI2Loader.dll` 组成，原生覆盖逐帧指标及 NVIDIA / AMD / Intel 三家 GPU 硬件遥测（见 [ADR-0001](../adr/0001-presentmon-v2-telemetry-backend.md)）。 |
| **`ETW`（Event Tracing for Windows）** | Windows 事件追踪 | Windows 内核级低开销事件机制。WhyLag 复用其帧事件（由 PresentMon 消费）与轻量内核事件（`DiskIO`、`HardFault`），实现零进程注入、不触发反作弊的毫秒级对齐。 |
| **`QPC`（`QueryPerformanceCounter`）** | 高精度单调时钟 | Windows 亚微秒级单调递增硬件计数器。WhyLag 所有 L1~L4 采集数据一律打上统一 QPC 原始 tick，消除多源时间戳漂移。 |
| **`PDH`（Performance Data Helper）** | Windows 性能计数器接口 | Windows 原生性能查询接口。WhyLag 用于读取跨进程 WDDM 显存（`\GPU Process Memory(*)`）、CPU 单核负载、以及 CPU 有效频率公式（`Processor Frequency × % Processor Performance / 100`）（见 [ADR-0002](../adr/0002-windows-supplemental-collectors.md)）。 |
| **`D3DKMTQueryStatistics`** | WDDM 内核显存统计接口 | Windows 图形内核接口，当精简版系统缺失 PDH GPU 计数器时作为跨进程显存采集的降级方案。 |
| **`NtQuerySystemInformation`** | 原生系统进程快照接口 | Windows Native API（`SystemProcessInformation` 类别），用于 2~5Hz 极低开销（< 0.2ms）枚举进程 CPU 增量以抓捕后台偷跑进程，替代高开销的 PDH `Process(*)` 通配符。 |
| **`WDDM` / `DWM`** | Windows 显示驱动模型 / 桌面窗口管理器 | Windows 负责显存虚拟化、GPU 调度与窗口桌面合成的核心系统组件。最小化/隐藏 Tauri 窗口时 DWM 不对其进行 GPU 合成。 |
| **`RegisterHotKey`** | 安全系统全局热键 | 标准 Win32 热键注册 API，用于监听 `F9` 启停录制。**严禁使用 `SetWindowsHookEx(WH_KEYBOARD_LL)` 全局键盘钩子**，以防杀软误报与反作弊拦截。 |
| **`PawnIO`** | PawnIO 开源测温驱动 | 经微软数字签名的现代开源硬件读取驱动（替代已被封杀的旧 WinRing0），作为 P1 阶段可选 CPU 精准测温数据源，默认不安装。 |
| **`resvg`** | Rust SVG 渲染引擎 | 纯 Rust SVG 栅格化库，用于 `whylag-render` 在后端直接生成与 DPI 无关、中文字体稳定不截断的 PNG 诊断长图。 |

---

## 四、WhyLag 专属领域概念（Domain Concepts）

| 术语 | 中文规范名 | 精确定义与工程说明 |
| :--- | :--- | :--- |
| **`.whylag.jsonl.zst`** | 离线回放包（Trace Archive） | WhyLag 定义的版本化、Zstd 压缩 JSON Lines 录制格式，包含 `Header`、`Frame`、`Telemetry`、`SessionMarker` 四类 QPC 对齐记录，实现采集与诊断彻底解耦（见 [ADR-0003](../adr/0003-offline-replay-and-evidence-engine.md)）。 |
| **Dirty Segment Filtering** | 脏数据清洗 | 诊断前自动剔除首尾按热键过渡段、Alt+Tab 失焦切屏段、分辨率切换段及连续 > 3 秒的静态菜单/加载段，保护 `1% Low` 与平均帧不被污染。 |
| **3s Capture Guard** | 3 秒帧流守卫 | 防盲录交互机制：按下录制热键后 3 秒内若未从 PresentMon 收到目标渲染进程的 Present 帧，立刻通过提示音与系统通知告警，防止空录。 |
| **Dimension A（D0~D8）** | 维度 A：持续性瓶颈评估 | 面向有效游玩段的整体算力瓶颈分析管线（覆盖 D0 误跑核显、D1 锁帧、D2 过热、D3 爆显存、D4 爆内存、D5 显卡算力、D6 CPU/内存子系统、D7 硬件均未满载、D8 均衡）。 |
| **Dimension B** | 维度 B：瞬时卡顿切片归因 | 针对每一次触发动态阈值的卡顿时刻 `T`，回溯周边 QPC 对齐窗口并归因元凶的独立分析管线。 |
| **Multi-Factor Evidence & Cross-Validation** | 多维证据评分与交叉验证 | 诊断引擎核心方法论：拒绝单一指标下死结论，必须多指标互证，并允许同时输出**主因 + 次因 + 置信度（High / Medium / Low）**；证据不足时诚实降级为不确定。 |
| **Causal Absorption Chain** | 因果吸收链 | 维度 B 的归因优先级机制（如：显存溢出 -> 吸收其连带引发的物理内存硬分页与磁盘读盘），避免同一场连锁反应被重复计入多个元凶。 |
| **Fixture-Driven Development** | 样本驱动开发 | 将脱敏标注的真实游戏回放包沉淀至 `fixtures/` 作为自动化回归测试集，任何诊断阈值调整必须通过全样本回归，杜绝拍脑袋调参。 |
| **Sanitization** | 脱敏处理 | 导出 PNG 长图或 `.whylag.jsonl.zst` 回放包时自动剥离 Windows 用户名、用户目录绝对路径及无关个人隐私信息。 |

---

## 五、UI 面向用户的术语翻译速查表

所有前端页面与 PNG 诊断长图必须严格统一使用下表左侧“人话展示名”，仅在折叠专业区或括号内保留右侧专业术语：

| UI 主展示文案（人话） | 括号/专业区对应术语 | 禁用/避免的表达 |
| :--- | :--- | :--- |
| **有效平均帧** | `Avg FPS` | 裸写“帧率”未说明已过滤菜单 |
| **流畅底线** | `1% Low FPS` | 直接堆砌“第 99 百分位帧时间” |
| **明显卡顿（掉帧咯噔）** | `Frame Display Spike` | “微卡顿毛刺”等模糊词 |
| **爆显存（借用系统内存）** | `WDDM Shared VRAM Spill` | 只看“显存占用率 95%”就喊爆显存 |
| **撞温度墙降频** | `GPUTemperatureLimited` | 把功耗墙 `GPUPowerLimited` 混称为过热 |
| **显卡干活比例** | `GPU Busy / Display Interval` | 把它误称为“任务管理器 GPU 占用率” |
| **未观测到硬件瓶颈** | `No Hardware Bottleneck Observed` | 无证据时硬说“CPU/显卡太差” |
