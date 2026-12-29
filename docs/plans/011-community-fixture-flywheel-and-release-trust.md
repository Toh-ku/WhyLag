# Plan 011: 社区样本飞轮基础设施与分发可信度体系

> **执行者须知：** 按步骤顺序实施并执行对应 **Verify** 检查。全部完成后在 [docs/plans/README.md](README.md) 更新本计划状态。

> **漂移检查（Drift check，执行前必跑）：** `git diff --stat db481d1..HEAD -- crates/whylag-engine/ .github/ fixtures/ README.md`

## 基本信息

- 里程碑：M2 / M3（社区样本飞轮与 `v0.1.0` 公开分发准备）
- 规模：M
- 风险：LOW
- 依赖：Plan 003（`DONE`）、Plan 009（`DONE`）、Plan 010（`DONE`）
- 规划基准：`db481d1`, 2026-12-29

## 为什么做这件事

个人开发者在单一硬件环境下难以凑齐覆盖 NVIDIA / AMD / Intel 多代显卡、不同内存容量、帧生成（DLSS 3 / FSR 3）与各类卡顿场景的 `fixtures/` 样本集（`Q03` / `Q04`）；同时，`WhyLag` 作为尚未购买商业代码签名证书的开源 Windows 工具，在公开发布时需要通过**可审计的构建出处证明、透明的安全只读承诺与极低门槛的样本提交入口**建立玩家信任，让真实用户的脱敏回放包持续反哺诊断引擎校准。

## 当前状态

- `fixtures/` 仅收录 2 份 `d4-ram-paging` 真机样本，且 `crates/whylag-engine/tests/engine_diagnosis.rs` 通过硬编码路径逐条加载，每新增一份社区样本都需要手写 Rust 测试函数。
- 仓库尚无 `.github/ISSUE_TEMPLATE/`、`.github/PULL_REQUEST_TEMPLATE.md`、`CONTRIBUTING.md` 与 `SECURITY.md`。
- `.github/workflows/release.yml` 已生成 `SHA256SUMS.txt` 并固定 PresentMon MSI 的 SHA-256 哈希，但尚未附加 GitHub Artifact Attestations（SLSA Build Provenance）构建出处证明，Release Notes 中也缺少直达样本反馈入口。

## 范围边界

**范围内（In scope）：**

- **数据驱动 `fixtures/` 自动回归套件**：在 `crates/whylag-engine/tests/fixtures_regression.rs` 自动递归发现并验证 `fixtures/` 下所有 `.whylag.jsonl.zst` + `.expected.json` 配对，强制执行脱敏校验、单包体积上限校验、诊断结论断言与可选 QPC 内核 ETW 时钟域校验。
- **GitHub 社区协作模板**：新增 `.github/ISSUE_TEMPLATE/config.yml`、`sample-submission.yml`（脱敏样本贡献 / 误诊反馈）、`bug-report.yml`（采集异常 / Bug 反馈）与 `.github/PULL_REQUEST_TEMPLATE.md`。
- **贡献与安全可信度文档**：新增 `CONTRIBUTING.md`、`SECURITY.md`，并同步更新 `fixtures/README.md` 与根 `README.md`。
- **Release 构建出处证明**：升级 `.github/workflows/release.yml` 生成 SLSA Build Provenance 证明，并在 Release Notes 中补齐校验命令与样本反馈入口。

**范围外（Out of scope）：**

- 不修改 `whylag-engine` 既有诊断阈值与 `whylag-schema` 数据契约。
- 不在本计划中购买或配置商业 EV 代码签名证书（在 `SECURITY.md` 中说明未来开源代码签名与 `UIAccess` 规划）。

## 实施步骤

### Step 1: 在 `whylag-engine` 落地全自动 `fixtures/` 数据驱动回归测试

1. 在 `crates/whylag-engine/Cargo.toml` 的 `[dev-dependencies]` 中复用 workspace 依赖 `serde` 与 `serde_json`（零新增外部依赖）。
2. 新增 `crates/whylag-engine/tests/fixtures_regression.rs`：
   - 递归扫描 `fixtures/`，校验每个 `.whylag.jsonl.zst` 必须与同名 `.expected.json` 成对出现（无孤儿文件）；
   - 强制校验每个样本文件不超过 `5 MiB` 且通过 `read_archive_from_path` + `validate_archive` 脱敏与结构完整性校验；
   - 按 `.expected.json` 契约自动校验 `primary_kind`、`primary_min_confidence`、`secondary_kind`、`frame_gen_detected`、`expected_stutter_causes` 及可选 `requires_qpc_aligned_kernel_etw`；
   - 补齐单测验证非空发现与完整断言通过。

**Verify:** `cargo test -p whylag-engine --test fixtures_regression` 与 `cargo clippy -p whylag-engine --all-targets -- -D warnings` → 零警告全通过。

### Step 2: 新增 GitHub Issue 表单模板与 PR 检查模板

创建 `.github/ISSUE_TEMPLATE/config.yml`、`.github/ISSUE_TEMPLATE/sample-submission.yml`、`.github/ISSUE_TEMPLATE/bug-report.yml` 与 `.github/PULL_REQUEST_TEMPLATE.md`，把桌面端导出脱敏回放包、`failed-captures/` 失败包提取与隐私确认流程清晰嵌入表单。

**Verify:** YAML 与 Markdown 结构合法，文件编码 UTF-8、LF 换行、2 空格缩进符合 `.editorconfig`。

### Step 3: 编写 `CONTRIBUTING.md`、`SECURITY.md` 并更新 `fixtures/README.md` 与 `README.md`

1. 新增 `CONTRIBUTING.md`：分“普通玩家（零代码贡献脱敏样本）”与“开发者（样本入库、规则 PR、本地验证）”两条路径。
2. 新增 `SECURITY.md`：写明只读/零遥测/零注入承诺、SmartScreen 与 UAC 透明说明、`SHA256SUMS.txt` 与 `gh attestation verify` 验真步骤、供应链哈希审计方式与漏洞披露渠道。
3. 更新 `fixtures/README.md`：补充 `.expected.json` 精确 Schema、命名规范、体积与隐私红线、以及自动回归命令。
4. 更新 `README.md`：补充“贡献真实样本与反馈误诊”与“安全校验与可信分发”小节并链接到对应文档。

**Verify:** 所有仓库内相对路径链接有效，每篇 Markdown 文档仅包含一个一级标题（H1）。

### Step 4: 升级 `.github/workflows/release.yml` 与全量收尾验证

1. 在 `.github/workflows/release.yml` 增加 `id-token: write` 与 `attestations: write` 权限，接入官方 `actions/attest-build-provenance` 为安装包、便携包与 `SHA256SUMS.txt` 生成构建出处证明。
2. 更新 Release Notes 模板，补齐 `SHA256SUMS.txt` / `gh attestation verify` 验真指引与样本提交直达链接。
3. 运行全套 Workspace 验证并更新 [docs/plans/README.md](README.md) 与本计划状态为 `DONE`。

**Verify:**
- `cargo fmt --all -- --check` → 退出码 0
- `cargo check --workspace` → 退出码 0
- `cargo clippy --workspace --all-targets -- -D warnings` → 退出码 0
- `cargo test --workspace` → 全部通过

## 完成标准（Done criteria）

- [x] `fixtures_regression` 自动扫描并验证 `fixtures/` 全量真实样本，无硬编码路径
- [x] GitHub Issue/PR 模板、`CONTRIBUTING.md`、`SECURITY.md`、`fixtures/README.md` 与 `README.md` 全部就位且互链有效
- [x] `.github/workflows/release.yml` 集成官方 SLSA Build Provenance 证明与验真/反馈指引
- [x] 全套 Cargo 检查（`fmt` / `check` / `clippy -D warnings` / `test`）零错误零警告通过

## STOP 条件

- `fixtures_regression` 与现有 2 份 `.expected.json` 出现契约不兼容或断言失败。
- 任何改动破坏了 `whylag-schema` / `whylag-engine` / `whylag-render` 的平台无关红线。
