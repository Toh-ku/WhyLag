# WhyLag（为啥卡）

*PC Game Stutter & Hardware Bottleneck Doctor*

基于 **Intel PresentMon SDK v2** 与 Windows 原生轻量遥测的开源游戏卡顿诊断工具：零游戏注入、不触发反作弊，通过离线回放与多维证据引擎输出可信的瓶颈归因与高清 PNG 求助长图。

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
│   └── whylag-desktop/        # Tauri v2 桌面端（Phase 3 初始化）
├── fixtures/                  # 脱敏真实游戏录制样本集（供诊断引擎回归测试）
└── docs/                      # 文档体系（spec / adr / plans）
```

## 本地构建与检查

- **最低 Rust 版本（MSRV）**：`1.101.0`（`edition = "2024"`，当前本地基线工具链：`stable-x86_64-pc-windows-gnu`）
- **目标平台说明**：纯 Rust 骨架与离线诊断模块可在 `windows-gnu` 或 `windows-msvc` 下构建；进入 M1（Windows SDK / PresentMon FFI）与 M3（Tauri v2）阶段建议统一使用 Windows **Rust MSVC** 工具链（`rustup` + Visual Studio C++ Build Tools，详见 [Q05](docs/spec/open-questions.md)）：

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p whylag-cli
```
