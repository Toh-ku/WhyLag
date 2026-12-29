# ADR-0004: 脏片段保守清洗原则与失败录制回放包保留契约

- **状态**：Accepted
- **日期**：2026-12-29
- **关联模块**：`crates/whylag-engine`、`apps/whylag-desktop`、`crates/whylag-cli`

## 背景与问题（Context）

实机录制轻量游戏时，桌面端出现 `诊断分析失败：effective gameplay duration (0.0s) is below minimum required (15.0s)`，且本地没有留下任何录制回放包，导致用户感知为“根本没录制成功”，开发者也无法拿到现场样本复现。

代码排查暴露出三项耦合的设计与契约缺陷：

1. **静态菜单过滤在零注入约束下过度激进（`whylag-engine/src/cleaner.rs`）**：
   - [design_spec.md](../spec/design_spec.md) §2.2 原设计为剔除连续 > 3 秒“极低帧且 GPU 负载极低”的加载/静态菜单片段；
   - 实际实现写成了 `if idle_gpu || (low_fps && median_gpu_busy.is_none())`，只要某 1 秒窗口内 `msGPUBusy` 中位数 `<= 2.0 ms`，**无视帧率**直接判定为静态菜单并整段剔除；
   - 在严禁注入游戏进程（无游戏内部状态钩子）的红线下，轻量 2D/独立/老游戏、高刷轻量电竞游戏，以及部分驱动/API 下 `msGPUBusy` 恒报 `0.0` 的场景，均会在流畅游玩时持续满足 `msGPUBusy <= 2.0 ms`，导致 100% 有效游玩段被误杀清零。
2. **录制落盘生命周期与诊断成功强耦合（`apps/whylag-desktop/src-tauri/src/recording.rs`）**：
   - 桌面端实时录制将 `.whylag.jsonl.zst` 写入 `temp/` 后直接调用 `diagnose_and_store_archive`，无论诊断成功还是失败都会在结束后执行 `fs::remove_file(&temp_archive)`；
   - 一旦发生“采集成功但未通过清洗门槛”的情况，已录制的脱敏回放包被直接销毁，违背 [ADR-0003](./0003-offline-replay-and-evidence-engine.md) “用离线回放包复现误诊与排查社区问题”的核心定位。
3. **清洗失败错误契约不透明（`whylag-engine/src/error.rs`）**：
   - `EngineError::InsufficientEffectiveDuration` 仅返回 `effective_secs` 与 `min_required_secs`，未说明原始录制跨度、实际抓帧数以及首尾裁剪、失焦、模式切换、静态加载、断流分别剔除了多少秒，用户与开发者均无法从报错判断究竟是“没抓到帧”“切屏失焦”还是“被静态规则误杀”。

## 备选方案（Options Considered）

### 议题一：静态菜单与加载片段的过滤策略

#### 方案 1A：保守过滤原则（宁漏勿误，严格要求低帧或断流）
- **做法**：仅在 1 秒窗口内**完全无帧（断流/黑屏停滞）**，或**帧率极低（`avg_fps <= static_menu_max_fps`，默认 `10 FPS`）且 GPU 处于低负载（或缺少 `msGPUBusy` 遥测）**且连续超过 `static_menu_min_secs`（3 秒）时剔除；**绝不**仅凭 `msGPUBusy <= 2.0 ms` 剔除流畅高帧率片段。
- **优点**：
  - 彻底消除轻量游戏、2D/复古游戏、强显卡高刷电竞游戏与 `msGPUBusy == 0.0` 场景的误杀；
  - 与 [design_spec.md](../spec/design_spec.md) §2.2 的规范定义保持一致；
  - 零额外采集开销，不触碰游戏注入/截屏红线。
- **缺点**：
  - 若玩家在 60+ FPS 的暂停/主菜单界面停留很长时间，纯帧流数据无法将其与 60 FPS 轻量游戏区分，不会自动剔除（需靠录制引导文案提示在实战中按热键）。

#### 方案 1B：调低 `static_menu_max_gpu_busy_ms` 或改用 `GPU_Bound_Ratio` 比例阈值
- **优点**：试图继续自动识别 60 FPS 静态菜单。
- **缺点**：在不读取游戏内部状态的前提下，60 FPS 轻量像素/卡牌游戏的 GPU 耗时同样可低至 `0.2~0.5 ms`（占比 `< 3%`），任何单靠 GPU 负载的阈值在物理上都无法区分两者，仍会持续误伤轻量游戏。

#### 方案 1C：引入屏幕画面 Diff（Desktop Duplication / 截屏）识别静止画面
- **优点**：理论上能识别 60 FPS 静止菜单。
- **缺点**：引入持续抓屏的额外 GPU/内存开销，触及反作弊敏感面与玩家桌面隐私顾虑，与 `WhyLag` 零侵入、极低开销原则冲突。

### 议题二：诊断失败时的录制回放包生命周期与错误反馈

#### 方案 2A：解耦录制落盘与诊断成功 + 结构化清洗明细
- **做法**：
  1. `EngineError::InsufficientEffectiveDuration` 附带结构化清洗统计（`CleaningBreakdown`：原始录制秒数、捕获帧数、首尾裁剪 / 失焦 / 分辨率与呈现模式切换 / 静态加载 / 断流剔除秒数），由 CLI 与桌面端格式化为可读中文诊断说明；
  2. 桌面端录制器成功采集并产出通过 `validate_archive` 脱敏校验的非空 `.whylag.jsonl.zst` 后，若离线分析失败，不再直接删除临时文件，而是转存至本地有界目录（`failed-captures/`，FIFO 最多保留最近 `5` 份，纳入本地数据目录与清理范围），并在桌面 UI 明确告知“录制已保存但未达诊断门槛”、具体剔除原因，以及引导用户打开数据目录查看/反馈样本。
- **优点**：
  - 彻底区分“采集失败”与“采集成功但未达分析门槛”，避免用户误以为录制失效；
  - 保留脱敏现场样本，直接打通离线排障与 `fixtures/` 样本沉淀闭环；
  - 有界 FIFO 上限（5 份）防止失败录制无限占用磁盘。
- **缺点**：
  - 桌面端本地存储增加一类受管文件（`failed-captures/`），需配套清理逻辑与单元测试；
  - `EngineError::InsufficientEffectiveDuration` 新增字段属于 `whylag-engine` 公共错误契约变更，需同步更新下游匹配点。

#### 方案 2B：仅丰富报错文案，诊断失败继续直接删除临时回放包
- **优点**：本地存储结构零改动。
- **缺点**：一旦出现非预期清洗异常（如窗口模式频繁 `PresentModeChanged` 抖动、奇异帧时间分布），现场数据立即永久丢失，无法离线复现。

## 最终决策（Decision）

采用 **方案 1A + 方案 2A**：

1. **确立清洗管道“宁漏勿误”保守原则（`whylag-engine`）**：
   - 1 秒静态/加载桶判定收紧为：`bucket.is_empty() || (low_fps && (median_gpu_busy.is_none() || idle_gpu))`；
   - 任何正常帧率（`> static_menu_max_fps`）的游玩片段均不得仅因 `msGPUBusy` 偏低或为 `0.0` 被剔除；后续由维度 A 正常评估（例如命中 `D1` 锁帧或 `D7` 硬件均未跑满）。
2. **结构化清洗归因契约（`whylag-engine`）**：
   - 在 `whylag-engine` 中新增 `CleaningBreakdown` 结构，同时暴露于 `CleanedSession` 与 `EngineError::InsufficientEffectiveDuration`；
   - 至少包含：`total_frames`、`total_duration_secs`、`filtered_dirty_secs`、`trim_secs`、`focus_loss_secs`、`mode_switch_secs`、`static_menu_secs`、`frame_gap_secs`；
   - `whylag-cli` 与 `whylag-desktop` 遇到该错误时，展示具体剔除明细与针对性建议（例如提示录制时长不足、中途切屏失焦或呈现模式频繁抖动）。
3. **录制落盘与诊断通过解耦（`apps/whylag-desktop`）**：
   - 仅在 `SessionRecorder::record_until` 失败、文件损坏未通过脱敏校验、或诊断成功已归档至 `history/archives/` 时删除 `temp/` 临时文件；
   - 当采集成功产出合法脱敏回放包但诊断失败（`InsufficientEffectiveDuration` / `NoValidFrames`）时，将其移入 `LocalStore` 管理的 `failed-captures/` 目录（最多保留最近 5 份，FIFO 淘汰，脱敏校验不通过则拒绝保留），在 `RecordingStatus` 中返回保留文件名与清晰中文提示，并允许用户一键打开本地数据目录取用该脱敏回放包。
4. **回归测试左移**：
   - 在 `whylag-engine` 补充轻量高帧游戏（`msGPUBusy = 0.5 ms @ 120 FPS`）、零 GPU 耗时（`0.0 ms @ 60 FPS`）、真实低帧加载黑屏（`<= 10 FPS` + 低 GPU 耗时）、断流空桶及 `CleaningBreakdown` 单元测试；
   - 在 `whylag-desktop` 补充诊断失败时脱敏回放包保留、FIFO 淘汰与损坏文件清理的单元测试。

## 影响与权衡（Consequences）

- **正面影响**：
  - 彻底修复轻量游戏、独立游戏、高刷电竞游戏被静态过滤误杀为 `0.0s` 的问题；
  - 用户不再遇到“明明录了却啥也没留下、只弹一句英文 `0.0s`”的黑盒体验；
  - 保留下的失败回放包可直接用于离线 `whylag-cli analyze` 调试与 `Q04` 阈值校准。
- **负面影响 / 已知限制**：
  - 60+ FPS 的游戏菜单界面不会被自动剔除，需要通过 UI 引导玩家在进入实战后再按快捷键开录；
  - `failed-captures/` 最多额外保留 5 份压缩回放包（通常总计仅数 MB）。
- **后续演进路径**：
  - 结合后续收集到的真实轻量游戏与窗口化游戏样本，持续校准 `Q04` 中的清洗参数（例如评估是否需要对高频抖动的 `PresentModeChanged` 标记做去抖合并，避免窗口化模式切换误吞整段录制）。
