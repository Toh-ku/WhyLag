# AGENTS.md — WhyLag 开发与协作规范

本文件面向人类开发者与 Coding Agent，定义 `WhyLag` 仓库的通用开发规范、架构红线与验证标准。

---

## 一、项目概览与文档先行原则

`WhyLag`（为啥卡）是一款面向 Windows 玩家的开源游戏卡顿与硬件瓶颈诊断工具（Rust Cargo Workspace + Tauri v2），基于 **Intel PresentMon SDK v2** 与轻量 Windows 原生补充采集，核心壁垒在于**离线回放 + 多维证据诊断引擎**。

动手改动前，必须先查阅对应权威文档（[docs/README.md](docs/README.md)）：

- **What（规范与契约）**：[PRD](docs/spec/prd.md) · [工程架构与诊断设计](docs/spec/design_spec.md) · [专用术语表](docs/spec/glossary.md) · [未决问题](docs/spec/open-questions.md)
- **Why（架构决策）**：[ADR 索引](docs/adr/README.md)（`Accepted` 状态的 ADR 正文不可直接篡改，替代决策需新增 ADR）
- **How（实施计划）**：[Plans 总表](docs/plans/README.md)

### 文档同步铁律
1. **未核实假设必须登记**：未经代码、实测或官方文档确认的假设，必须在文档标注 `**(待验证)**` 并登记至 [docs/spec/open-questions.md](docs/spec/open-questions.md)。
2. **严格遵循 Plan 执行**：按 `docs/plans/NNN-*.md` 实施时，先执行 Drift check；每步完成后必须跑对应 Verify 命令；触发任意 STOP 条件立即停止并汇报。
3. **同一次提交同步演进**：代码、规范文档、测试与 Plan 状态在同一批改动中保持一致，禁止“只改代码不改文档”。

### ADR 主动编写与决策前置规范
不要把 ADR 狭义理解成“立项初期的顶层选型”。当存在 2 个及以上合理方案且影响后续维护或用户体验的折中，哪怕最终改动代码量不大，只要未来开发者会追问“为什么当年选 A 不选 B，Agent 必须在编写业务代码前**主动起草一篇新的 `Proposed` ADR**（复制 [docs/adr/template.md](docs/adr/template.md) 为 `docs/adr/NNNN-short-kebab-title.md` 并登记至 [docs/adr/README.md](docs/adr/README.md)），经维护者确认转为 `Accepted` 后再拆 Plan 编码：

- **反模式禁令**：禁止把隐含架构取舍的问题包装成“顺手修个小 Bug”直接改代码；排查 Bug 时一旦发现根因是原有设计假设失效或权衡失衡，应先停下写 `Proposed` ADR 对齐决策，再进入 Plan 与实施。
- **不可变原则**：已为 `Accepted` 的 ADR 正文不可直接篡改；补充细化或推翻旧决策时，必须新增 ADR 并在新文档中明确引用或标注 `Supersedes ADR-XXXX`。

### 左移原则（Shift-Left Principle）
把缺陷发现、契约校验、测试与安全把关尽可能前置到研发流程的更早阶段，拒绝“先写完再说、留到联调/上线兜底”：
1. **设计左移**：架构分歧、接口边界与未核实假设必须在编码前通过 `spec/`、`adr/` 与 `open-questions.md` 收敛，不带着模糊假设直接写代码。
2. **编译期左移**：优先用 Rust 类型系统（强类型包装、枚举状态机、受控构造器、静态 Lint `-D warnings`）让非法状态无法表示，将错误尽早拦在编译期而非运行期。
3. **验证与测试左移**：改动同步补齐单元测试与 `fixtures/` 离线回归用例，优先在离线纯 Rust 层快速复现与验证，再进入真机采集联调。
4. **安全与隐私左移**：脱敏校验、只读红线与平台依赖隔离在数据结构边界和 Crate 依赖层提前强制约束，不依赖事后人工审查。

---

## 二、仓库结构与模块边界

```text
crates/
├── whylag-schema/         # 离线回放包 (.whylag.jsonl.zst) 与诊断报告数据结构契约
├── whylag-engine/         # 纯 Rust 多维证据诊断引擎（清洗、维度 A/B 归因）
├── whylag-render/         # 后端原生 PNG 诊断长图渲染（SVG + resvg）
├── whylag-collector-win/  # Windows 采集层（PresentMon SDK v2 + PDH/ETW/Win32）
└── whylag-cli/            # 命令行入口（录制、离线分析、样本回归、出图）
apps/whylag-desktop/       # Tauri v2 桌面端（M3 初始化前不接入 Cargo Workspace）
fixtures/                  # 脱敏真实游戏录制样本集（供诊断引擎回归测试）
```

### 依赖隔离红线
- `whylag-schema`、`whylag-engine`、`whylag-render` **必须保持平台无关**，严禁引入 `windows` crate、Win32 FFI 或实时采集逻辑。
- 所有 Windows API、PresentMon FFI、PDH、ETW 代码必须严格隔离在 `whylag-collector-win` 内；`whylag-cli` 仅通过 `[target.'cfg(windows)'.dependencies]` 条件引入。
- 禁止跨层循环依赖；新增第三方依赖需克制，优先复用已有 Workspace 依赖。

---

## 三、构建与提交前必跑检查

所有代码改动完成后，必须实际运行以下检查并确保 **零错误、零警告**：

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

- 严禁跳过检查或对未实际执行的命令宣称“已通过”。
- 若改动了 Markdown 文档，需确认所有仓库内相对路径链接有效且每页仅有一个一级标题（H1）。

---

## 四、Rust 编码规范

### 1. 工具链与 Lint
- 统一使用 `edition = "2024"`、`rust-version = "1.101.0"`，所有 Crate 必须继承根 [Cargo.toml](Cargo.toml) 的 `[lints] workspace = true`（启用 `clippy::all`、`clippy::pedantic`、`missing_docs`、`unsafe_code = "warn"`）。
- 格式遵守 [.editorconfig](.editorconfig)：UTF-8、LF 换行、Rust 4 空格缩进、Markdown/TOML/JSON/前端文件 2 空格缩进。
- 公共类型、函数、模块必须编写文档注释；注释中的驼峰专有名词或代码符号（如 `` `WhyLag` ``、`` `PresentMon` ``）需加反引号以满足 `clippy::doc_markdown`。

### 2. 错误处理与容错
- 库 Crate（`whylag-schema` / `whylag-engine` / `whylag-render` / `whylag-collector-win`）返回显式结构化错误类型，不对外暴露模糊字符串错误；顶层聚合错误仅用于 `whylag-cli` 与桌面端入口。
- **生产代码禁止随意使用 `.unwrap()` / `.expect()`**（单元测试与明确不可达不变式除外，后者须写清原因）。
- 底层单个硬件传感器、PDH 计数器或动态 DLL 缺失/失败时，必须**优雅降级标记为 `Unavailable`** 并由引擎降低置信度，严禁 panic 中断主录制流程。

### 3. `unsafe` 与 FFI 规范
- 除 `whylag-collector-win` 的 FFI/Win32 封装层外，**禁止在其余 Crate 引入 `unsafe`**。
- 每一处 `unsafe` 块必须紧邻编写 `// SAFETY: ...` 注释，说明指针有效性、生命周期、对齐与线程安全保证。
- 将原始 FFI 句柄封装为带 `Drop` 实现的 RAII 安全抽象，防止句柄/内存泄漏。

---

## 五、架构与安全红线（不可违背）

以下红线源自 [prd.md](docs/spec/prd.md) 与 [ADR-0001](docs/adr/0001-presentmon-v2-telemetry-backend.md) / [ADR-0002](docs/adr/0002-windows-supplemental-collectors.md)，任何代码不得违反：

1. **严禁游戏进程注入与硬件写入**：不做游戏内 Overlay，不修改游戏配置文件，不执行超频/调压/风扇写入，工具严格只读。
2. **严禁全局低级键盘钩子**：全局热键必须使用 Win32 `RegisterHotKey`，禁止 `SetWindowsHookEx(WH_KEYBOARD_LL)`。
3. **严禁重复对接厂商 GPU SDK**：不自行接入 NVML、AMD ADLX、Intel IGCL，跨厂商 GPU 遥测统一走 Intel PresentMon SDK v2。
4. **严禁使用已知错误 Win32 接口**：
   - 禁止用 `IDXGIAdapter3::QueryVideoMemoryInfo` 查询目标游戏显存（改用 PDH `\GPU Process Memory(*)` / `D3DKMTQueryStatistics`）；
   - 禁止用 `CallNtPowerInformation` 读取现代 CPU 睿频有效频率（改用 PDH `Processor Frequency × (% Processor Performance / 100)`）；
   - 禁止用 PDH 通配符 `Process(*)` 高频轮询后台进程（改用 `NtQuerySystemInformation(SystemProcessInformation)`）。
5. **统一单调时钟**：所有 L1~L4 采集数据一律打上 `QueryPerformanceCounter` (QPC) 原始 tick，禁止混用 wall-clock 做毫秒级事件对齐。
6. **100% 本地与零遥测**：禁止加入任何联网数据上报、埋点统计或自动上传功能。

---

## 六、测试、样本与隐私规范

- **测试覆盖**：涉及脏数据清洗、统计计算、维度 A/B 规则的改动必须配套单元测试，覆盖正常路径、边界值与典型反例（GPU 降频、帧生成、核显误跑、PL2->PL1 功耗墙、UMA 核显、硬件均未满载）。
- **样本驱动校准**：修改 `whylag-engine` 诊断阈值前必须通过 `fixtures/` 全样本回归测试，禁止无样本依据拍脑袋改阈值。
- **强制脱敏**：提交到 `fixtures/` 的回放包及导出的诊断长图严禁包含 Windows 用户名、个人绝对路径或敏感命令行参数。

---

## 七、Git 提交与协作习惯

- **提交信息（Conventional Commits）**:
  - 标题格式：<type>(<scope>): <简短英文摘要>
  - type：feat、fix、docs、style、refactor、perf、test、build、ci、chore、revert
  - scope：可选，表示影响范围
  - 摘要：用英文祈使句，小写开头，不加句号，尽量不超过 72 字符
  - 标题只概括“做了什么”；具体改动、原因和影响写在空行后的正文中
  - 破坏性变更用 ! 或 BREAKING CHANGE: 标明

- **原子提交**：每次提交只聚焦一个明确目标，避免将无关格式化、文档与大范围重构混在同一提交中。
- **不提交构建与本地产物**：禁止提交 `target/`、`node_modules/`、本地未脱敏 `.whylag.jsonl*` 或临时截图。
- **变更边界沟通**：当实现过程中发现必须修改既有公共契约、核心 Schema 或打破某条 ADR 时，先停下与维护者确认并同步更新文档。
