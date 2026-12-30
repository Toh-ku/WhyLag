# ADR-0006: 折叠专业时间轴数据契约与零依赖 SVG 双轨图架构

- **状态**：Accepted
- **日期**：2026-12-30
- **关联模块**：`crates/whylag-schema`、`crates/whylag-engine`、`apps/whylag-desktop`

## 背景与问题（Context）

[PRD](../spec/prd.md) 在 P1 规划了报告页底部的“展开专业数据”折叠专业时间轴（展示 Frametime / GPU Busy / GPU 频率曲线与卡顿打点），用于服务硬核玩家与论坛求助复核。实现该能力需要决定两件事：

1. **时间轴数据从哪来、如何存储**：是由 `whylag-engine` 在分析阶段直接降采样写入 `DiagnosisReport`，还是前端在展开折叠区时按需让后端重新解压原始 `.whylag.jsonl.zst` 逐帧回传？
2. **前端如何绘制图表**：是引入第三方图表库（如 ECharts / Recharts / Chart.js），还是用零依赖原生 React + SVG 渲染？

## 备选方案（Options Considered）

### 方案 A：引擎侧 1Hz 降采样写入可选 `DiagnosisReport::timeline` + 前端原生 SVG 双轨图（推荐）

- **数据契约（保持 `SCHEMA_VERSION = 1` 向后兼容）**：
  - 在 `whylag-schema` 新增 `ReportTimeline`、`TimelinePoint`、`TimelineStutterMarker`，在 `DiagnosisReport` 追加可选字段 `#[serde(default, skip_serializing_if = "Option::is_none")] pub timeline: Option<ReportTimeline>`；
  - `whylag-engine` 在离线分析时将有效游玩段按 1 秒等宽桶（超长录制自动放大桶宽使点数 `<= 300`）降采样为中位 `display_ms`、`gpu_busy_ms`、`gpu_freq_mhz`，并附带维度 B 卡顿打点（`stutters`）；
  - 桌面端加载老版历史记录时，若 `timeline.is_none()` 且存在 `.whylag.jsonl.zst` 副本，自动离线重算补齐。
- **前端绘制**：
  - 在 `ReportView` 折叠专业区内用零依赖原生 React + SVG 绘制双轨时间轴（上轨：Frametime vs GPU Busy + 卡顿彩色打点；下轨：GPU 有效频率），支持悬停十字线与精确读数条，并做 Y 轴尖峰自适应截顶防止单次大卡顿压扁常规曲线。
- **优点**：
  - 打开历史报告即可零延迟展开时间轴，不依赖反复解压 `.whylag.jsonl.zst`；
  - 每条报告 JSON 仅增加约 3～6 KB，零外部前端图表依赖，不增加桌面安装包体积；
  - `whylag-engine` 保持统计与时间轴单一真相源，跨平台单元测试可直接断言时间轴数据正确性。
- **缺点**：
  - 降采样为 1Hz 级中位数（非逐帧散点），极端瞬时单帧抖动需结合 `stutters` 打点查看；
  - 仅在桌面端折叠区展示，暂不嵌入 PNG 分享长图（避免长图高度膨胀）。

### 方案 B：前端按需读取原始 `.whylag.jsonl.zst` + 引入重型图表库（ECharts / Chart.js）

- 不扩展 `DiagnosisReport`，由前端展开时发起额外 IPC 读取并解压 `.whylag.jsonl.zst` 生成曲线，前端用 ECharts 渲染。
- **优点**：支持无损缩放至单帧级视图。
- **缺点**：
  - 没有留存 `.whylag.jsonl.zst` 的纯报告 JSON 无法展示时间轴；
  - 引入 ECharts 等图表库会使桌面端前端包体积暴增数百 KB～1 MB，且需在 IPC 与前端重复处理脏片段剔除区间，违背 `WhyLag` 克制轻量的定位。

## 最终决策（Decision）

采纳 **方案 A**：

1. 在 `whylag-schema` 定义 `ReportTimeline` / `TimelinePoint` / `TimelineStutterMarker`，以 `#[serde(default, skip_serializing_if = "Option::is_none")]` 挂载至 `DiagnosisReport::timeline`（`SCHEMA_VERSION = 1` 零破坏）；
2. 在 `whylag-engine` 实现平台无关降采样构建器 `build_report_timeline`（默认 1s 桶、上限 300 桶、卡顿打点上限 120 条）；
3. 桌面端 `LocalStore::load_record_for_locale` 在旧报告缺少 `timeline` 且本地存有回放包时自动离线回填；
4. 前端在 `ReportView` 折叠专业区内使用零依赖原生 React + SVG 双轨图展示，完整支持中英双语。

## 影响与权衡（Consequences）

- **正面影响**：
  - 历史记录秒开、零外部依赖膨胀、引擎与前端真相源一致；
  - 上轨 Frametime 与 GPU Busy 同轴对比，配合下轨 GPU 频率，可直观佐证 D2/D5/D6 归因与维度 B 卡顿打点。
- **负面影响 / 已知限制**：
  - 暂不支持单帧级缩放与刷选；若有硬核需求，后续可在同一折叠区内扩展独立局部缩放视图而不破坏当前契约。
- **后续演进路径**：
  - 本 ADR 随 `Plan 013` 落地；后续可视社区反馈评估是否向 `whylag-render` PNG 长图增加可选的紧凑缩略时间轴轨。
