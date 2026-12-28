# WhyLag（为啥卡）

*PC Game Stutter & Hardware Bottleneck Doctor*

基于 **Intel PresentMon SDK v2** 与 Windows 原生轻量遥测的 Windows 游戏卡顿与硬件瓶颈诊断工具：零游戏注入、不触发反作弊、100% 本地离线，通过离线回放与多维证据引擎输出可信的瓶颈归因与高清 PNG 求助长图。

## 玩家快速开始（Windows 10 / 11 x64）

1. 前往 [GitHub Releases](https://github.com/Toh-ku/WhyLag/releases) 下载最新版本：
   - **安装版（推荐）**：`*_x64-setup.exe`（NSIS）或 `*_x64_*.msi`；
   - **免安装便携版**：`WhyLag-*-windows-x64-portable.zip`（解压后双击 `whylag-desktop.exe` 即可，附带 `whylag-cli.exe`）。
   - 安装版与便携版均已内置官方 **Intel PresentMon SDK v2**，**下载即用**，无需自行配置依赖。
2. 启动 WhyLag，点击首页 **开始全面体检（托盘待命，按 F9 开录）**，主窗口会自动隐藏至系统托盘。
3. 切回游戏，在卡顿或高负载场景按下 **`F9`** 开始录制（听到提示音“滴”即已锁定游戏帧流），游玩 30~60 秒后再次按 **`F9`** 结束，主窗口自动弹出诊断结论与证据卡片，支持一键导出高清 PNG 长图或脱敏回放包（`.whylag.jsonl.zst`）。

### 首次使用常见提示

- **Windows SmartScreen 提示**：本项目尚未购买商业代码签名证书，首次运行可能弹出“Windows 已保护你的电脑”，点击 **更多信息 → 仍要运行** 即可（也可对照发布页的 `SHA256SUMS.txt` 校验文件完整性）。
- **部分反作弊 / 提权全屏游戏按 `F9` 无响应**：Windows 安全机制（UIPI）会拦截普通权限进程向管理员权限游戏窗口投递热键。请在首页或设置页点击 **以管理员身份重启** 后再待命录制。
- **隐私与只读承诺**：100% 本地离线运行，无任何联网上报或埋点；严格只读，不注入游戏进程、不修改游戏配置、不写入任何超频/调压/风扇设置；导出的 PNG 长图与回放包强制剥离用户名与个人路径。

## 协议说明

- 本项目源码与产物采用 **MIT + NO CLAUDE License（`MITNC-1.0` / `LicenseRef-MITNC-1.0`）**，除条款中排除的实体外，允许全球任何个人与组织自由使用、修改、分发与商用，详见 [LICENSE](LICENSE)。
- 本项目依赖并随发行包分发的第三方开源组件（包括 **MIT 协议**的 Intel PresentMon SDK v2 与 **MPL-2.0 协议**的 `resvg`）继续受其各自原协议约束，不受本项目协议额外限制，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 文档导航

本项目采用文档先行开发体系，完整文档见 [docs/README.md](docs/README.md)：

- **What（规范与术语）**：[PRD](docs/spec/prd.md) · [工程架构与诊断设计](docs/spec/design_spec.md) · [专用术语表](docs/spec/glossary.md) · [未决问题](docs/spec/open-questions.md)
- **Why（架构决策）**：[ADR 索引](docs/adr/README.md)
- **How（实施计划）**：[Plans 总表](docs/plans/README.md)

## 工程结构

```text
WhyLag/
├── crates/
│   ├── whylag-schema/         # 离线回放包 (.whylag.jsonl.zst) 与诊断报告数据结构契约
│   ├── whylag-engine/         # 纯 Rust 多维证据诊断引擎（无平台依赖）
│   ├── whylag-render/         # 后端原生 PNG 诊断长图渲染（SVG + resvg）
│   ├── whylag-collector-win/  # Windows 采集层（PresentMon SDK v2 + PDH/ETW 补充）
│   └── whylag-cli/            # 独立命令行工具（录制、离线分析、回归验证、出图）
├── apps/
│   └── whylag-desktop/        # Tauri v2 桌面端（托盘待命、热键录制、离线工作台与出图）
├── fixtures/                  # 脱敏真实游戏录制样本集（供诊断引擎回归测试）
└── docs/                      # 文档体系（spec / adr / plans）
```

## 本地构建与检查

- **最低 Rust 版本（MSRV）**：`1.101.0`（`edition = "2024"`）
- **目标平台说明**：本地开发支持 `windows-gnu` 与 `windows-msvc`；GitHub Actions Release 流水线采用 `x86_64-pc-windows-msvc` 构建静态 WebView2 产物与 NSIS/MSI 安装包（详见 [Q05](docs/spec/open-questions.md)）：

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli
```
