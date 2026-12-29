# Plan 010: 保守脏片段清洗、结构化清洗归因与失败录制回放包保留

> **执行者须知：** 严格按步骤顺序执行本计划。每完成一步都必须运行对应的 **Verify** 命令并比对预期结果。一旦触发任何 **STOP 条件**，立即停下并向维护者汇报，不要擅自发挥。全部完成后，在 `plans/README.md` 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat 7b5c505..HEAD -- crates/whylag-engine/src/cleaner.rs crates/whylag-engine/src/error.rs crates/whylag-engine/src/lib.rs apps/whylag-desktop/src-tauri/src/recording.rs apps/whylag-desktop/src-tauri/src/store.rs apps/whylag-desktop/src-tauri/src/error.rs apps/whylag-desktop/src/App.tsx`
> 如果相关文件已发生变化，导致下方「当前状态」不再准确，立即 **STOP**。

## 基本信息

- 里程碑：M2 / M3
- 规模：M
- 风险：LOW
- 依赖：Plan 003 / Plan 009 / [ADR-0004](../adr/0004-conservative-cleaning-and-failed-capture-retention.md)
- 规划基准：`7b5c505`, 2026-12-29

## 为什么做这件事

实现 [ADR-0004](../adr/0004-conservative-cleaning-and-failed-capture-retention.md) 的三项核心契约：

1. 彻底消除轻量游戏、高刷电竞游戏与 `msGPUBusy == 0.0` 场景被静态菜单过滤误杀成 `0.0s` 的问题；
2. 让 `whylag-engine` 在有效游玩时长不足时返回结构化清洗明细（`CleaningBreakdown`），CLI 与桌面端输出可读中文原因；
3. 将桌面端录制落盘与诊断通过解耦，采集成功但未过分析门槛时在 `failed-captures/` 保留最近 5 份脱敏回放包，并在界面提供明确提示与一键打开目录入口。

## 当前状态

- `crates/whylag-engine/src/cleaner.rs` 中 `collect_static_menu_intervals` 当前使用 `if idle_gpu || (low_fps && median_gpu_busy.is_none())`，无视帧率将任何 `median_gpu_busy <= 2.0 ms` 的连续 > 3s 片段判为静态菜单。
- `crates/whylag-engine/src/error.rs` 中 `EngineError::InsufficientEffectiveDuration` 仅包含 `effective_secs` 和 `min_required_secs`，缺少各阶段剔除统计。
- `apps/whylag-desktop/src-tauri/src/recording.rs` 中 `start_live_capture` 在 `diagnose_and_store_archive` 失败后仍无条件 `fs::remove_file(&temp_archive)`，导致合法脱敏录制包丢失。
- `apps/whylag-desktop/src-tauri/src/store.rs` 尚无 `failed-captures/` 有界目录管理逻辑。
- `apps/whylag-desktop/src/App.tsx` 与 `types.ts` 的 `RecordingStatus` 尚未携带失败保留文件名与一键打开数据目录动作。

## 范围边界

**范围内（In scope）：**

- `crates/whylag-engine`：收紧静态菜单判定、新增 `CleaningBreakdown`、扩展 `CleanedSession` 与 `EngineError::InsufficientEffectiveDuration`、补充轻量/零 GPU 耗时/真实加载屏/断流单测。
- `apps/whylag-desktop/src-tauri`：在 `LocalStore` 中增加 `failed-captures/`（FIFO 最多 5 份 + 脱敏校验 + 随清理可选清理）；在 `recording.rs` 中解耦录制落盘与诊断失败；在 `error.rs` 中将 `EngineError` 转为带清洗明细的可读中文错误；在 `RecordingStatus` 中暴露 `retained_failed_archive`。
- `apps/whylag-desktop/src`：同步 `RecordingStatus` TypeScript 类型，当录制失败且保留了回放包时，在提示条展示中文原因与“打开数据目录”快捷按钮。
- `crates/whylag-cli`：输出带清洗明细的友好诊断失败信息。
- `docs/spec/design_spec.md` 与 `docs/spec/open-questions.md`：同步保守清洗原则与 `Q04` 进展记录。

**范围外（Out of scope）：**

- 不修改 `.whylag.jsonl.zst` 的 Schema 版本号与字段定义（`whylag-schema` 无破坏性改动）。
- 不修改 `PresentModeChanged` 去抖阈值（待收集真机窗口化失败样本后再于 `Q04` 评估）。
- 不引入任何截屏/画面 Diff 或进程注入检测。

## 常用命令

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix apps/whylag-desktop run build
```

## 实施步骤

### Step 1: 引擎保守清洗与 `CleaningBreakdown` 契约（`whylag-engine`）

1. 在 `crates/whylag-engine/src/cleaner.rs` 新增公共结构 `CleaningBreakdown`（含 `total_frames`、`total_duration_secs`、`filtered_dirty_secs`、`trim_secs`、`focus_loss_secs`、`mode_switch_secs`、`static_menu_secs`、`frame_gap_secs`），并从 `crates/whylag-engine/src/lib.rs` 导出。
2. 在 `collect_static_menu_intervals` 中分离“帧流断流（空桶）”与“极低帧静态菜单（`low_fps && (median_gpu_busy.is_none() || idle_gpu)`）”，不再仅因 `idle_gpu` 剔除流畅帧段，同时精确统计各类剔除秒数（基于各自合并区间，总剔除仍为总并集 `filtered_dirty_secs`）。
3. 在 `CleanedSession` 中挂载 `breakdown: CleaningBreakdown`；在 `EngineError::InsufficientEffectiveDuration` 中附带 `breakdown: CleaningBreakdown`，在 `Display` 中输出简明摘要（总录制时长、剩余有效时长与主要剔除项）。
4. 更新并新增 `cleaner.rs` 单元测试（覆盖：轻量高帧游戏 `0.5ms @ 120 FPS`、零 GPU 耗时 `0.0ms @ 60 FPS`、低帧加载屏 `5 FPS + 0.5ms`、完整断流空桶、`CleaningBreakdown` 数值校验）。

**Verify:** `cargo test -p whylag-engine` 与 `cargo clippy -p whylag-engine --all-targets -- -D warnings` → 全部通过且零警告。

### Step 2: 桌面端失败回放包保留与中文错误明细（`apps/whylag-desktop`）

1. 在 `apps/whylag-desktop/src-tauri/src/store.rs` 中新增 `MAX_FAILED_CAPTURES: usize = 5` 与 `LocalStore::retain_failed_capture(&self, src_path: &Path, process_name: &str) -> Result<String, DesktopError>`：
   - 先用 `read_archive_from_path` + `validate_archive` 校验脱敏与完整性（不合法则拒绝保留）；
   - 复制至 `failed-captures/failed-<unix_ms>-<sanitized_name>.whylag.jsonl.zst`；
   - 按文件名/时间排序，超出 5 份按 FIFO 淘汰最旧文件；
   - `clear_history` 同步清理 `failed-captures/`（或在存储测试中验证目录可控）。
2. 在 `apps/whylag-desktop/src-tauri/src/error.rs` 中为 `DesktopError::Engine(EngineError)` 格式化可读中文错误说明（特别针对 `InsufficientEffectiveDuration` 展示原始录制时长、帧数、各阶段剔除秒数及操作建议，针对 `NoValidFrames` 提示未捕获有效显示帧）。
3. 在 `apps/whylag-desktop/src-tauri/src/recording.rs` 中：
   - 给 `RecordingStatus` 新增 `retained_failed_archive: Option<String>`；
   - 当 `record_res` 为 `Ok(summary)` 且 `diagnose_and_store_archive` 返回 `Err(err)` 时，调用 `store.retain_failed_capture(&temp_archive, &summary.target.process_name)`，将保留后的文件名写入 `retained_failed_archive` 并附入错误提示；随后再清理 `temp_archive`。
4. 更新 `apps/whylag-desktop/src/types.ts` 与 `apps/whylag-desktop/src/App.tsx`：同步 `retained_failed_archive` 字段，在错误 Toast 中当存在 `retained_failed_archive` 时提供“打开数据目录”快捷按钮。
5. 为 `store.rs` 与 `error.rs` 补充单元测试（失败录制保留、FIFO 淘汰 5 份上限、非法/损坏包拒绝保留、中文清洗明细文案断言）。

**Verify:** `cargo test -p whylag-desktop`、`cargo clippy -p whylag-desktop --all-targets -- -D warnings`、`npm --prefix apps/whylag-desktop run build` → 全部通过且零警告。

### Step 3: CLI 错误反馈同步、规范文档更新与全量验证

1. 检查 `crates/whylag-cli/src/main.rs`，确认 `analyze` / `render` / `record --analyze` 在 `EngineError::InsufficientEffectiveDuration` 时直接清晰展示 `CleaningBreakdown` 细节（必要时补充友好提示）。
2. 更新 `docs/spec/design_spec.md` §2.2（写明保守清洗原则、结构化清洗明细与桌面端失败回放包保留策略）与 `docs/spec/open-questions.md`（在 `Q04` 追加 2026-12-29 轻量游戏误杀修复记录）。
3. 运行全仓库最终检查并在 `docs/plans/README.md` 将 Plan 010 状态更新为 `DONE`。

**Verify:**
- `cargo fmt --all -- --check` → 退出码 0
- `cargo check --workspace` → 退出码 0
- `cargo clippy --workspace --all-targets -- -D warnings` → 退出码 0
- `cargo test --workspace` → 全部通过
- `npm --prefix apps/whylag-desktop run build` → 构建成功

## 测试计划

- `whylag-engine`：
  - 轻量高帧游戏（`120 FPS`、`ms_gpu_busy = 0.5 ms`）完整通过清洗，不被静态规则剔除；
  - 零 GPU 耗时游戏（`60 FPS`、`ms_gpu_busy = 0.0 ms`）完整通过清洗；
  - 真实低帧静态加载屏（`5 FPS` + `ms_gpu_busy = 0.5 ms`，持续 6 秒）正常被识别并计入 `static_menu_secs`；
  - 帧流断流（空桶持续 6 秒）正常被识别并计入 `frame_gap_secs`；
  - `InsufficientEffectiveDuration` 返回准确的 `CleaningBreakdown` 数值。
- `whylag-desktop`：
  - `LocalStore::retain_failed_capture` 校验并保留脱敏回放包；
  - 连续保留 7 份时仅留存最新 5 份（FIFO 淘汰）；
  - 含个人路径或损坏的包被拒绝保留；
  - `DesktopError::Engine(InsufficientEffectiveDuration)` 中文格式化包含原始时长与剔除明细。
- 仓库 `fixtures/` 回归测试全量通过。

## 完成标准（Done criteria）

- [x] 仓库静态检查（`fmt` / `check` / `clippy -D warnings` / `test`）与前端 `npm run build` 均实际运行并通过
- [x] 已同步更新 `docs/spec/design_spec.md`、`docs/spec/open-questions.md`、`docs/adr/README.md`
- [x] 已在 `docs/plans/README.md` 将 Plan 010 状态更新为 `DONE`
- [x] 按职责拆分为原子提交

## STOP 条件

- 发现 `fixtures/` 既有真机样本的回归结论因本改动发生意外漂移。
- 发现 `apps/whylag-desktop` 前端构建环境缺失导致无法验证 TypeScript 类型变更。
- 同一项检查在尝试修复两次后依然失败。

## 维护备注（Maintenance notes）

- 2026-12-29：全量执行完成，`whylag-engine`、`whylag-desktop`（Rust + TypeScript/Vite）与全 Workspace 测试及 `fixtures/` 回归全部零警告通过；后续如在真机窗口化游戏中通过 `failed-captures/` 捕获到高频 `PresentModeChanged` 抖动样本，再于 `Q04` 评估是否引入模式切换去抖策略。
