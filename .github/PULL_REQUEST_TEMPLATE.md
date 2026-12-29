## 改动摘要

<!-- 简述本次 PR 解决的问题、改动范围与背景；如关联 Issue 或 Open Question（Q01~Q06），请注明。 -->

- 关联 Issue / 讨论：
- 关联文档 / ADR / Plan：

## 改动类型

- [ ] `feat`：新功能
- [ ] `fix`：缺陷修复 / 误诊校准
- [ ] `test` / `fixtures`：新增脱敏样本或测试
- [ ] `docs`：文档、规范、ADR 或 Plan 更新
- [ ] `chore` / `ci`：构建、CI 或工程维护

## 提交前必检清单

- [ ] 已运行 `cargo fmt --all -- --check`（零格式差异）
- [ ] 已运行 `cargo check --workspace`（零错误）
- [ ] 已运行 `cargo clippy --workspace --all-targets -- -D warnings`（零警告）
- [ ] 已运行 `cargo test --workspace`（全量通过，含 `fixtures_regression`）
- [ ] 若改动了桌面前端（`apps/whylag-desktop`），已运行 `pnpm --dir apps/whylag-desktop run typecheck` 与 `build`
- [ ] 遵守依赖隔离红线（`whylag-schema` / `whylag-engine` / `whylag-render` 保持 100% 平台无关）与架构安全红线（只读、零注入、零键盘钩子、零遥测）
- [ ] 若涉及设计权衡或阈值调整，已同步更新对应 ADR / `docs/spec/` / `docs/plans/`

## 若本 PR 包含 `fixtures/` 真实样本

- [ ] `.whylag.jsonl.zst` 与同名 `.expected.json` 成对放置于对应分类子目录，单包体积 `<= 5 MiB`
- [ ] 样本已通过 `whylag-schema` 脱敏校验，不含 Windows 用户名、个人绝对路径或敏感命令行参数，第三方后台进程名已按需匿名化
- [ ] `cargo test -p whylag-engine --test fixtures_regression` 全量通过
