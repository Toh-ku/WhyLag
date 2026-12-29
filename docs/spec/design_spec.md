# WhyLag（为啥卡）— 核心诊断引擎与工程架构设计

> [!NOTE]
> **项目名称**：`WhyLag`（中文名：**为啥卡**；英文副标题：*PC Game Stutter & Hardware Bottleneck Doctor*）
> **架构总原则**：**不重造底层监控轮子**——充分复用 MIT 开源的 **Intel PresentMon SDK v2** 获取跨厂商（NVIDIA / AMD / Intel）帧流与 GPU 遥测，WhyLag 自身只维护极薄的 Windows 补充采集层，把核心工程精力全部投入到**“多维证据诊断引擎 + 离线样本回放测试集 + 清晰可传播的报告呈现”**。
> **关联文档**：产品规划见 [prd.md](./prd.md)；专用术语定义见 [glossary.md](./glossary.md)；未决问题见 [open-questions.md](./open-questions.md)；实施计划见 [docs/plans/README.md](../plans/README.md)；关键决策见 [ADR-0001](../adr/0001-presentmon-v2-telemetry-backend.md)、[ADR-0002](../adr/0002-windows-supplemental-collectors.md)、[ADR-0003](../adr/0003-offline-replay-and-evidence-engine.md)。

---

## 一、底层数据采集分层设计（复用开源 + 精准补缺）

采集严格划分为“主遥测（PresentMon SDK v2）”与“Windows 原生补充层（`windows-rs`）”，杜绝重复对接 NVML / AMD ADLX / Intel IGCL 三家厂商 SDK 的维护泥潭。

| 层级 | 采样方式 / 频率 | 数据来源 | 核心采集指标 | 设计意图与避坑要点 |
| :--- | :--- | :--- | :--- | :--- |
| **L1：帧流与显示节奏** | 事件驱动（逐帧，QPC 微秒对齐） | **Intel PresentMon SDK v2**<br>(`PresentMonAPI2Loader.dll` + `PresentMonService`) | `msBetweenPresents`（应用提交间隔）<br>`msBetweenDisplayChange`（**屏幕实际换帧间隔**）<br>`msGPUBusy`（显卡实际渲染耗时）<br>`msCPUBusy` / `msCPUWait`<br>`Dropped`、`PresentMode`、`FrameType`<br>`ProcessId`（真实输出帧的渲染进程） | 1. **无注入、不触发反作弊**。<br>2. 必须采 `msBetweenDisplayChange` 与 `FrameType`，兼容 DLSS/FSR 帧生成场景，避免仅看 `msBetweenPresents` 导致的节奏失真。<br>3. 锚定真实产出 Present 帧的进程，避免仅靠 `GetForegroundWindow()` 误锁启动器/副屏窗口。 |
| **L2：跨厂商 GPU 遥测** | 1Hz~2Hz（由 PresentMon Service 内部托管） | **Intel PresentMon SDK v2**<br>（内置 N/A/I 三家硬件遥测与 PCI Bus ID 精准匹配） | `GPUTemperature`、`GPUTemperatureLimited`<br>`GPUFrequency`、`GPUEffectiveFrequency`<br>`GPUPower`、`GPUSustainedPowerLimit`、`GPUPowerLimited`<br>`GPUMemorySize`、`GPUMemorySizeUsed`、`GPUMemoryUtilization`<br>以及系统侧 `CPUUtilization`、`CPUFrequency` | 1. **彻底省去手写 NVML / ADLX / IGCL**，原生支持 N/A/I 独显及双显卡笔记本 PCI-Bus-ID 绑定。<br>2. `GPUFrequency` + `GPUPowerLimited` 是修正 `GPU_Bound_Ratio` 降频误诊的关键证据。<br>3. 自动识别多 GPU 环境下游戏是否误跑在核显上。 |
| **L3：系统与跨进程补充层** | 状态 **5Hz** (200ms)<br>+ 事件驱动轻量 ETW | **Windows 原生 API (`windows-rs`)**<br>(`PDH`, `NtQuerySystemInformation`, `ETW Kernel`) | **WDDM 跨进程专用/共享显存**：PDH `\GPU Process Memory(*)\Dedicated Usage` & `Shared Usage`（按 PID，兼容降级 `D3DKMTQueryStatistics`，**(待验证)** 见 [Q02](./open-questions.md#q02精简版-windows-缺失-pdh-gpu-计数器时的-d3dkmtquerystatistics-降级契约)）<br>**CPU 单核最高占用**：PDH `\Processor Information(*)\% Processor Utility`<br>**CPU 有效频率校验**：PDH `Processor Frequency × (% Processor Performance / 100)`<br>**物理内存与硬分页**：`GlobalMemoryStatusEx` + PDH `\Memory\Page Reads/sec`<br>**后台进程突发 Top 3**：`NtQuerySystemInformation(SystemProcessInformation)`（2~5Hz，耗时 < 0.2ms）<br>**毫秒级卡顿事件对齐**：轻量 ETW 内核 `DiskIO` 与 `HardFault` 事件 | 1. **禁用 `IDXGIAdapter3::QueryVideoMemoryInfo`**（该 API 仅查当前进程，无法查目标游戏）。<br>2. **禁用 `CallNtPowerInformation` 读睿频**（现代 HWP/CPPC CPU 上不反映真实有效频率）。<br>3. **禁用 PDH 通配符 `Process(*)` 高频轮询**（开销过大且易引发微卡顿）。<br>4. 用 ETW 事件补齐 200ms 轮询抓不住的 30~80ms 瞬时磁盘/硬分页尖峰。 |
| **L4：CPU 精准测温（P1 可选）** | 1Hz（按需开启） | **PawnIO**（开源签名驱动）或 PresentMon 受支持平台遥测 | CPU 封装温度、最高核心温度、距 `TJMax` 温差 | 默认关闭，不随核心静默强制安装；v0.1 不在纯用户态用“主频跌 > 25%”草率判定笔记本过热（易与正常 PL2->PL1 功耗墙混淆）。 |

---

## 二、数据清洗与离线回放契约

诊断引擎**绝不直接耦合实时采集 API**。所有采集线程统一打上 Windows 高精度单调时钟 **QPC (`QueryPerformanceCounter`)** 时间戳，流式写入标准原始回放包：

### 2.1 离线回放数据格式（`.whylag.jsonl.zst`）
一次录制落盘为一个 Zstd 压缩的 JSON Lines 文件（脱敏，不含 Windows 用户名或绝对用户路径）：
* **Header 记录**：硬件静态画像（CPU 型号/核心数、所有 GPU 列表及是否 UMA 核显、物理内存容量、显示器当前刷新率与分辨率、目标进程所在磁盘类型 SSD/HDD、采集后端版本）。
* **Frame 记录流**：每帧的 QPC 时间戳、`msBetweenPresents`、`msBetweenDisplayChange`、`msGPUBusy`、`msCPUBusy`、`Dropped`、`PresentMode`、`FrameType`。
* **Telemetry 记录流**：GPU 频率/温度/功耗/限频标志/显存、WDDM 进程专用与共享显存、CPU 单核峰值与总载、内存硬分页、后台异常进程快照、ETW 磁盘/硬分页事件。
* **SessionMarker 记录**：窗口焦点变化（Alt+Tab）、分辨率变化、用户启停时间点。

### 2.2 录制脏数据清洗管道（分析前必经步骤）
在计算任何统计指标前，先将时间轴按 1 秒窗口切分并剔除无效段（遵循 [ADR-0004](../adr/0004-conservative-cleaning-and-failed-capture-retention.md) 保守清洗原则）：
1. **首尾过渡剔除**：丢弃开始后前 2 秒与结束前 1 秒（避免按 `F9` 时的瞬时抖动）。
2. **失焦/切换剔除**：剔除目标进程丢失焦点（Alt+Tab）或发生分辨率/全屏模式切换的前后 1 秒窗口。
3. **保守静态加载/断流剔除（宁漏勿误）**：仅剔除连续 > 3 秒的**帧流断流（空桶）**或**极低帧（`<= 10 FPS`）且 GPU 低负载（或无有效 `msGPUBusy`）**片段，并在报告中透明注明“已自动过滤 XX 秒菜单/切屏片段”；**绝不**仅因 `msGPUBusy <= 2.0 ms` 或 `0.0 ms` 剔除正常帧率的轻量/高刷游玩段。
4. **有效时长门槛与失败回放保留**：清洗后有效游玩时长不足 15 秒时，拒绝给出硬件升级建议，返回结构化清洗明细（`CleaningBreakdown`：原始录制时长、帧数与各阶段剔除秒数）并温和提示录制建议；桌面端在采集成功但诊断未达门槛时，保留最近最多 5 份通过脱敏校验的 `.whylag.jsonl.zst` 回放包至本地 `failed-captures/` 以便排查或反馈。

---

## 三、核心诊断引擎（多维证据评分 + 交叉验证模型）

摒弃易误诊的单路径 `if/else` 决策树，升级为**“维度 A：多因并发的持续瓶颈评估（输出主因 + 次因 + 置信度）”**与**“维度 B：带因果吸收链的瞬时卡顿切片归因”**。

### 维度 A：持续性瓶颈评估（支持主因 + 次因 + 置信度）

所有规则基于清洗后的有效游玩段运行，输出每个瓶颈候选维度的**证据强度（High / Medium / Low / None）**，按优先级排序取主因与次因（下方数值阈值均为初始假设，**(待验证)** 见 [Q04](./open-questions.md#q04诊断引擎初始经验阈值实机校准)）：

| 检测维度 | 触发与交叉验证条件 | 避坑修正说明 | 输出结论与置信度 |
| :--- | :--- | :--- | :--- |
| **D0：误跑核显（双显卡本专属）** | 系统存在高性能独显，但 PresentMon 报告目标游戏渲染设备 PCI Bus ID 为集成核显 | 硬件小白最高性价比排雷，直接免去后续误判 | **高置信度**：游戏正运行在核显上，请在 Windows 图形设置中切换至独显 |
| **D1：锁帧 / 垂直同步 / 刷新率上限** | 真实显示帧率高度贴合显示器刷新率（含 G-Sync + Reflex 常见的 `RefreshRate - 3~6 FPS` 区间）或常见整数上限（30/60/120），帧时间方差极小，且 GPU 与 CPU 均未满载 | 结合 `EnumDisplaySettings` 读取实际刷新率，防止漏判 138fps（144Hz+Reflex）或游戏自带 60 帧锁 | **高置信度**：已触发锁帧或垂直同步，当前运行平稳 |
| **D2：明确过热 / 供电降频** | PresentMon 明确报告 `GPUTemperatureLimited` 持续占比 > 20%，或（开启 PawnIO 时）CPU 持续接近 `TJMax` 且频率阶梯式持续下滑；仅 `GPUPowerLimited` 不判过热 | **绝不用“主频较开局峰值跌 25%”硬判过热**，彻底避免把笔记本正常 PL2->PL1 功耗墙当成过热误报 | **高置信度**：明确撞温度墙降频，优先清灰/换硅脂/调高风扇策略 |
| **D3：显存溢出（爆显存）** | 非 UMA 独显环境下：专用显存占比持续 > 92% **且** WDDM `Shared Usage`（共享显存）相对游戏基线持续攀升（> 512MB）或频繁抖动 | 1. 对核显/掌机 UMA 架构自动豁免本条。<br>2. 用 `Shared Usage` 增量验证真实溢出，不被引擎预分配欺骗。 | **高置信度**：爆显存（被迫借用慢速系统内存），优先降贴图/关光追 |
| **D4：系统内存不足（爆内存）** | 物理内存占用持续 >= 85% **且** 硬分页读盘（`Page Reads/sec`）持续偏高（且排除纯粹由 D3 显存溢出引发的轻微连带上涨） | 区分“高占用但无换页（正常缓存）”与“真正内存不足换页”；Win11 16GB 真机样本实测 86.9%~89.8% 已触发剧烈换页 | **高置信度**：物理内存吃紧并触发虚拟内存读盘，先关后台再考虑加内存 |
| **D5：显卡算力瓶颈** | 计算 `GPU_Bound_Ratio = median(msGPUBusy / EffectiveFrameInterval)` **>= 0.85**，**且交叉验证**：`GPUEffectiveFrequency` 处于正常高负载频率区间（>= 标称/基础频率的 85%）或 `GPUPower` 接近功耗墙 | **关键防误诊**：防止 CPU 瓶颈导致显卡自动降频节能 -> `msGPUBusy` 变长 -> 比值虚高，把 CPU 瓶颈错判成显卡瓶颈！ | **高置信度**：显卡算力瓶颈（可降阴影/体积雾/开 DLSS/FSR，升级优先显卡） |
| **D6：CPU / 内存子系统瓶颈** | `GPU_Bound_Ratio <= 0.65`（或显卡高频空等 + 明显降频节能），**且交叉验证**：CPU 单核最高负载持续 >= 85% 或 `msCPUBusy / EffectiveFrameInterval >= 0.80` | **关键防误诊**：只有“显卡在等”+“CPU 真的忙”同时成立才判 CPU 瓶颈！ | **高置信度**：CPU / 内存子系统瓶颈（降常规画质收效甚微，优先查双通道/XMP 或降人群/视距） |
| **D7：硬件均未满载（诚实降级）** | `GPU_Bound_Ratio <= 0.65` 且 GPU 温度/显存/内存均正常，但 CPU 单核与总负载也偏低 | 常见于游戏引擎单线程/锁帧限制、驱动阻塞、电源计划异常或网游同步等待 | **低置信度 / 非典型瓶颈**：CPU 与显卡均未跑满，**不建议盲目升级硬件**，请检查游戏引擎上限、电源模式或显卡驱动 |
| **D8：基本均衡** | 未触发 D0~D4，且 `0.65 < GPU_Bound_Ratio < 0.85` | 允许在报告中展示偏向趋势，但不强行下极端结论 | **中置信度**：CPU 与显卡当前匹配较为均衡 |

> [!IMPORTANT]
> **关于帧生成（DLSS 3 / FSR 3 FG）的特殊处理**：
> 当 PresentMon `FrameType` 检测到存在插帧时，流畅度（Avg FPS / `1% Low`）与卡顿检测一律基于 **`msBetweenDisplayChange`**（真实显示节奏）；同时 `EffectiveFrameInterval` 在计算 `GPU_Bound_Ratio` 时需对齐原生帧渲染周期（**(待验证)** 见 [Q03](./open-questions.md#q03帧生成dlss-3--fsr-3-fg场景下-effectiveframeinterval-的精确对齐公式)），并在报告头部显式标注 `帧生成: 已开启`。

---

### 维度 B：瞬时卡顿（Stutter / Hitch）切片归因与因果吸收链

1. **动态卡顿触发条件（基于真实显示节奏）**：
   $$\text{DisplayInterval} > \max(33.3\text{ ms},\; 2.5 \times \text{RollingMedian}_{1\text{s}})$$
2. **精准切片窗口与因果吸收优先级**：
   捕获每次卡顿时刻 `T`，取前后对齐的精细窗口（ETW 事件取 `[T - 150ms, T + 50ms]`，状态快照取最近对齐点），**严格按以下因果优先级归因（高优先级吸收次生连锁反应，避免一次卡顿重复计多笔账）**：

| 优先级 | 异常特征（多指标交叉） | 诊断标签（人话） | 说明与纠偏 |
| :---: | :--- | :--- | :--- |
| **1** | 切片内进程 `Shared VRAM`（共享显存）瞬间跃升 | **显存溢出换页卡顿** | 吸收由此连锁引发的内存硬分页与磁盘抖动 |
| **2** | 物理内存高占 + ETW 捕获目标进程大量 `HardFault` / `Page Reads` 突增 | **内存不足 / 虚拟内存换页卡顿** | 精准对齐毫秒级硬分页，不被 200ms 均值抹平 |
| **3** | ETW `DiskIO` 捕获高延迟物理读盘（> 30ms）且归属游戏进程 | **硬盘加载 / 流式读取卡顿** | 结合游戏盘类型（HDD/SSD）提示迁移至 NVMe SSD |
| **4** | **非游戏进程**在窗口内出现 CPU 骤增（> 25%）或显著物理磁盘 IO 抢占 | **后台软件抢资源（点名进程）** | 仅当后台突增与卡顿高度共现时点名，减少冤枉常驻软件 |
| **5** | 游戏进程 CPU 单核/多核瞬间冲顶（>= 95%）**且** 伴随 `msGPUBusy` 骤降（GPU 空等） | **CPU 瞬时尖峰 / 疑似着色器编译或区域加载** | **修正旧设计错误**：着色器编译的典型特征是 CPU 瞬间飙高 + GPU 空等，而非“硬件全闲” |
| **6** | 上述所有硬件与 ETW 指标均平稳闲置 | **未观测到硬件瓶颈（疑似引擎/网络同步/驱动等待）** | 诚实告知硬件无异常，不要甩锅给电脑配置 |

---

## 四、整体工程架构（Cargo Workspace + Tauri v2）

把仓库组织为清晰的 **Cargo Workspace**，使“纯诊断算法与离线回放”彻底脱离 Windows 平台依赖，便于跨平台单元测试和社区贡献规则：

```text
WhyLag/
├── crates/
│   ├── whylag-schema/         # 统一数据契约 (.whylag.jsonl.zst 读写、版本兼容、脱敏)
│   ├── whylag-engine/         # 纯 Rust 诊断引擎（脏数据清洗、多维证据评分、卡顿归因、单元测试集）
│   ├── whylag-render/         # 后端原生 PNG 诊断长图渲染（SVG 模板 + resvg，DPI 无关、字体稳定）
│   ├── whylag-collector-win/  # Windows 采集层（PresentMon SDK v2 FFI + PDH/ETW/Win32 补充）
│   └── whylag-cli/            # Phase 1 独立 CLI（录制 -> 落盘 -> 离线分析 -> 出图 / 回归验证）
├── apps/
│   └── whylag-desktop/        # Tauri v2 桌面端（托盘常驻、安全热键 RegisterHotKey、报告 UI）
├── fixtures/                  # 脱敏的真实游戏录制样本集（供诊断引擎回归测试）
└── docs/                      # PRD、架构设计、ADR
```

```mermaid
flowchart LR
    subgraph App["桌面壳子 (Tauri v2 - 托盘常驻, 录制期最小化隐藏)"]
        UI["极简首页 / 诊断报告卡 / 设置页"]
        Tray["托盘 + RegisterHotKey (F9) + 捕获确认音效"]
    end

    subgraph Core["Rust 核心层"]
        Collector["whylag-collector-win<br/>(QPC 时钟对齐 + 3秒帧流守卫)"]
        Schema["whylag-schema<br/>(.whylag.jsonl.zst 离线回放包)"]
        Engine["whylag-engine<br/>(清洗 + 多维证据评分 + 卡顿归因)"]
        Render["whylag-render<br/>(resvg 高清 PNG 长图)"]
    end

    subgraph OS["底层数据源 (借力开源, 零注入)"]
        PM["Intel PresentMon SDK v2<br/>(帧流 + N/A/I 三家 GPU 遥测)"]
        Win["Windows 原生 API<br/>(PDH 显存/CPU + NtQuery 进程 + 轻量 ETW Disk/Fault)"]
    end

    PM --> Collector
    Win --> Collector
    Tray --> Collector
    Collector --> Schema
    Schema --> Engine
    Engine --> UI
    Engine --> Render
```

### 关键工程取舍与防踩坑规范

1. **PresentMon SDK v2 部署策略（详见 [ADR-0001](../adr/0001-presentmon-v2-telemetry-backend.md)，**(待验证)** 见 [Q01](./open-questions.md#q01presentmonservice-私有实例部署与系统已有服务共存策略)）**：
   * 放弃“纯绿色单文件 + 自写三家显卡 SDK”的高维护成本路线，采用标准轻量安装包（NSIS/WiX），集成官方 MIT 开源的 `PresentMonService` 与 `PresentMonAPI2Loader.dll`（若本机已安装兼容版 Intel PresentMon 服务可直接复用，否则由安装器按需部署）。
   * 开发期若需快速验证算法，支持先用 `whylag-cli` 直接读取 PresentMon 数据落盘验证。
2. **安全热键与防误报**：
   * 全局快捷键严格使用 Win32 `RegisterHotKey`，**禁止使用全局低级键盘钩子 (`SetWindowsHookEx(WH_KEYBOARD_LL)`)**，最大程度规避杀软误报与反作弊拦截。
   * 录制前 3 秒内置“帧流守卫”：若未从 PresentMon 收到目标渲染进程的 Present 事件，立刻通过提示音与 Windows Toast 告知用户。
3. **务实的窗口保活策略**：
   * v0.1 录制期间只需调用 `window.hide()` 隐藏主窗口至托盘并停止前端轮询/动画（隐藏状态下 DWM 不合成 WebView，GPU 占用为 0），**不做复杂的销毁与冷重建 WebView2**，换取更稳定的状态管理与更快的结束弹窗速度；仅在后续实测 8GB 内存老机出现显著压力时，再评估按需销毁优化。
4. **后端原生 PNG 长图渲染**：
   * 使用 `whylag-render`（基于 SVG 模板 + `resvg` + 字体策略，已闭环见 [Q06](./open-questions.md#q06whylag-render-后端-png-长图中文字体选型与体积控制closed)）直接在 Rust 侧生成诊断长图，彻底规避前端 `html2canvas` 在 Windows 125%/150% DPI 缩放、字体截断和阴影渲染错位上的顽疾，同时让 `whylag-cli` 也能直接出图。
5. **分层权限模型与最小权限原则（应对 Windows UIPI 与内核 ETW 限制）**：
   * **v0.1 策略（默认普通权限 + 按需透明提权）**：
     * 严禁在主程序 Manifest 中写死 `requireAdministrator`（避免启动即弹 UAC 引起敏感用户反感）；离线回放诊断、高清 PNG 出图与绝大多数非提权游戏录制全程以普通权限完成。
     * 仅在两类受 Windows 内核安全边界限制的场景下才需要管理员权限：（a）目标游戏自身以管理员/内核反作弊提权启动（如《鸣潮》），导致 Windows UIPI 拦截发往普通权限进程的 `WM_HOTKEY`；（b）用户需要启用轻量内核 ETW（`DiskIO` / `HardFault`）事件（普通权限下自动优雅降级，保留全部 L1/L2/L3 基础指标）。
     * 桌面端检测当前进程 `TokenElevation`，普通权限下以轻量提示透明说明“只读采集、不注入、不改游戏、不联网”，并由用户自主决定是否点击【以管理员身份重启】（标准 Win32 `ShellExecuteW("runas")`）；正式版由 GitHub Actions `windows-msvc` 公开流水线构建以支持源码级审计与复现。
   * **v0.2+ 无提权演进预案（按社区反馈按需补齐）**：
     * **选进程直录（免热键）**：若社区反馈提权游戏玩家对 UAC 敏感，在首页提供直接选择运行中游戏进程并按预设时长（60s / 120s）开录的入口，彻底绕开跨 UIPI 全局热键依赖；
     * **服务特权分离（关联 [Q01](./open-questions.md#q01presentmonservice-私有实例部署与系统已有服务共存策略)）**：安装期部署官方 MIT 开源的 Intel `PresentMonService` 系统服务后，日常采集主程序保持普通权限；
     * **代码签名 + `UIAccess="true"`（远期可选）**：具备受信任开源代码签名证书并安装至 `Program Files` 后，可在不提权为管理员的前提下合法跨 UIPI 接收全局热键。

---

## 五、务实的分阶段落地路线图（对齐里程碑 M0~M4）

严格贯彻**“先拿到真实数据、再用真实样本调出高准度引擎、最后套桌面壳子”**的顺序，各阶段与 [docs/plans/README.md](../plans/README.md) 中的里程碑一一对应：

* **M0（工程骨架）**：初始化 Cargo Workspace、代码规范、文档体系与可编译空壳。
* **M1 / Phase 1：采集原型 + 离线回放 Schema（`whylag-schema` + `whylag-collector-win` + `whylag-cli`）**
  * 打通 PresentMon SDK v2 FFI（通过 `PresentMonAPI2Loader.dll`）与 Windows 补充采集层（PDH WDDM 显存、CPU 单核与有效频率、`NtQuerySystemInformation` 进程快照、轻量 ETW `DiskIO`/`HardFault`）；
  * 实现 QPC 统一对齐与 `.whylag.jsonl.zst` 录制落盘；
  * 在真实电脑（覆盖不同游戏与人为制造的瓶颈：拉满贴图爆显存、锁低分辨率压 CPU、开启帧生成、后台起磁盘读盘干扰、锁帧）采集 **15~20 份带人工标注的真实样本**，存入 `fixtures/`。
* **M2 / Phase 2：样本驱动的诊断引擎 + PNG 出图（`whylag-engine` + `whylag-render`）**
  * 实现脏数据清洗、D0~D8 多维证据评分模型、维度 B 因果吸收链；
  * 对着 `fixtures/` 跑自动化回归测试，反复校准交叉验证阈值与置信度分级，确保常见误诊场景（GPU 降频、着色器编译、帧生成、核显误跑）全部通过；
  * 完成 `whylag-render` 后端 PNG 长图渲染，CLI 阶段即可产出可直接发论坛的体检长图。
* **M3 / Phase 3：Tauri v2 桌面封装与 v0.1 公测发布（`apps/whylag-desktop`）**
  * 完成 3 个极简视图（首页 / 体检报告卡 / 设置页）、托盘常驻、`RegisterHotKey`、3 秒捕获守卫与提示音；
  * 完善本地历史记录管理、脱敏回放包导出与安装包打包流水线，对外发布 v0.1 收集真实社区样本。
* **M4 / Phase 4（v0.2）：按社区反馈增量补齐**
  * 接入 PawnIO 可选 CPU 测温；
  * 若社区反馈提权游戏玩家对管理员 UAC 敏感，补齐“选进程直录（免热键）”模式；
  * 在解决冷缓存校验规范后，上线受控版画质 A/B 对比模式；
  * 补齐折叠专业时间轴与中英双语支持。
