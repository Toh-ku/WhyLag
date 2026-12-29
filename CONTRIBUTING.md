# 贡献指南（Contributing）

感谢你关注 **WhyLag（为啥卡）**！本项目的核心壁垒在于**跨硬件、跨游戏的真实样本驱动校准**。无论你是否会写 Rust，只要你有一台能玩游戏的 Windows 电脑，都可以直接帮助把诊断引擎磨得更准。

---

## 一、普通玩家：零代码贡献真实脱敏样本（最急需）

单台开发机无法覆盖 NVIDIA / AMD / Intel 多代显卡、核显掌机、不同内存容量以及 DLSS 3 / FSR 3 帧生成组合。你只需按以下 3 步提交一份脱敏回放包，就能帮项目消除一类误诊：

1. **录制并获取脱敏回放包（`.whylag.jsonl.zst`）**：
   - **已正常生成报告**：在桌面端报告页底部点击 **导出脱敏回放包**；
   - **录制提示有效时长不足 / 分析失败**：点击错误提示条上的 **打开数据目录**，进入 `failed-captures/` 文件夹取最新一份 `.whylag.jsonl.zst` 文件。
2. **打包上传**：GitHub Issue 网页默认不支持直接拖拽 `.zst` 扩展名，请将 `.whylag.jsonl.zst` 文件右键**压缩为 `.zip`**。
3. **填写样本表单**：前往 [贡献脱敏回放样本 / 反馈误诊](.github/ISSUE_TEMPLATE/sample-submission.yml)（在 GitHub Issues 页面选择对应模板），拖入 `.zip` 附件，简述你的硬件配置、游戏画质设置与实际体感即可。

### 当前最紧缺的样本类型

| 目录 | 场景说明 | 典型贡献价值 |
| :--- | :--- | :--- |
| `d0-igpu-fallback/` | 双显卡笔记本误跑集成核显 | 验证 `D0` 跨 GPU 识别 |
| `d1-fps-cap/` | 锁帧 / 垂直同步 / G-Sync + Reflex | 防止把稳定锁帧误判为瓶颈 |
| `d2-thermal/` | 明确撞温度墙降频 / 笔记本正常 PL2→PL1 功耗墙反例 | 校准 `D2` 防把正常功耗墙误报为过热 |
| `d3-vram-spill/` | 8G/6G 独显拉满贴图爆显存 / 核显 UMA 反例 | 校准 `D3` 共享显存增量阈值 |
| `d5-gpu-bound/` | 常规纯显卡算力瓶颈（覆盖 N/A/I 三家） | 校准 `D5` 置信度与降频交叉校验 |
| `d6-cpu-bound/` | 低分辨率高刷电竞 / 开放世界重 CPU 场景（含显卡降频） | 校准 `D6` 防降频误诊 |
| `frame-gen/` | 开启 DLSS 3 / FSR 3 / XeSS / Lossless Scaling 帧生成 | 推动关闭 [Q03](docs/spec/open-questions.md) |
| `stutter-cases/` | 着色器编译、机械硬盘/流式加载、后台软件抢占、无硬件异常卡顿 | 校准维度 B 因果吸收链 |

> [!NOTE]
> 所有由 WhyLag 导出的回放包在写入前都会经过 `whylag-schema` 强制脱敏校验，自动剥离 Windows 用户名与个人绝对路径；纳入 `fixtures/` 前，维护者还会进一步将与本次问题无关的第三方后台进程名匿名化为 `bg_app_XX.exe`。

---

## 二、开发者：样本入库、规则调优与代码 PR

在动手改动代码前，请先阅读 [AGENTS.md](AGENTS.md) 与 [docs/README.md](docs/README.md)，了解本仓库的**文档先行**、**ADR 决策前置**、**依赖隔离红线**与**架构安全红线**。

### 1. 向 `fixtures/` 提交样本 PR

`whylag-engine` 已内置数据驱动自动回归套件（[fixtures_regression.rs](crates/whylag-engine/tests/fixtures_regression.rs)），无需手改 Rust 代码即可自动接管新样本：

1. 将脱敏回放包 `<name>.whylag.jsonl.zst` 与人工标注真值 `<name>.expected.json` 成对放入 `fixtures/<category>/`（字段契约与体积限制见 [fixtures/README.md](fixtures/README.md)）；
2. 用 CLI 离线复核诊断输出：
   ```powershell
   cargo run -p whylag-cli -- analyze fixtures/<category>/<name>.whylag.jsonl.zst
   ```
3. 运行自动样本回归测试确认脱敏合法且断言通过：
   ```powershell
   cargo run -p whylag-cli -- verify-fixtures --dir fixtures
   cargo test -p whylag-engine --test fixtures_regression
   ```

### 2. 提交代码或规则 PR 前的必跑检查

所有代码提交必须通过以下检查且零错误、零警告（同时在 GitHub Actions 的 Linux 与 Windows MSVC 环境中校验）：

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

若改动了桌面前端（`apps/whylag-desktop`），需额外执行：

```powershell
pnpm --dir apps/whylag-desktop run typecheck
pnpm --dir apps/whylag-desktop run build
```

### 3. 架构红线与决策纪律

- **严禁破坏模块边界**：`whylag-schema`、`whylag-engine`、`whylag-render` 必须保持 100% 平台无关；所有 Win32 / FFI / `unsafe` 仅限 `whylag-collector-win`。
- **严守只读与反作弊安全红线**：绝不做游戏进程注入（Overlay）、绝不使用 `SetWindowsHookEx(WH_KEYBOARD_LL)`、绝不写入游戏配置或硬件超频参数、绝不引入任何联网遥测。
- **涉及阈值修改必须以样本为依据**：调整诊断规则前需提供对应 `fixtures/` 样本并跑通全量回归测试。
- **涉及架构权衡先立 ADR**：在 [docs/adr/README.md](docs/adr/README.md) 起草 `Proposed` ADR 对齐方案后再拆 Plan 编码；提交信息遵循 Conventional Commits（详见 [AGENTS.md](AGENTS.md)）。

---

## 三、协议提醒

参与本仓库贡献即表示你同意所提交的改动按本仓库协议（[LICENSE](LICENSE)，`MITNC-1.0`）发布；随发行包分发的第三方组件继续受各自开源协议约束（详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)）。
