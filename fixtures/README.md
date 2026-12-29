# 诊断回归样本集（Fixtures）

本目录存放经**脱敏处理**的真实游戏录制回放包（`.whylag.jsonl.zst`）及其对应的人工标注真值文件（`.expected.json`），用于驱动 `whylag-engine` 的全自动样本回归测试（详见 [ADR-0003](../docs/adr/0003-offline-replay-and-evidence-engine.md) 与 [fixtures_regression.rs](../crates/whylag-engine/tests/fixtures_regression.rs)）。

> [!TIP]
> **没有写代码经验也可以贡献样本**：普通玩家可直接通过 [样本提交 Issue 模板](../.github/ISSUE_TEMPLATE/sample-submission.yml) 上传脱敏包，详细流程见 [CONTRIBUTING.md](../CONTRIBUTING.md)。

---

## 样本分类目录

| 目录 | 覆盖场景 |
| :--- | :--- |
| `d0-igpu-fallback/` | 双显卡笔记本误跑集成核显样本 |
| `d1-fps-cap/` | 锁帧 / 垂直同步 / G-Sync + Reflex 样本 |
| `d2-thermal/` | 明确撞温度墙降频样本（附带正常 PL2→PL1 功耗墙反例） |
| `d3-vram-spill/` | 独显爆显存（共享显存跃升）样本（附带 UMA 核显反例） |
| `d4-ram-paging/` | 物理内存不足 + 硬分页换页样本 |
| `d5-gpu-bound/` | 常规显卡算力瓶颈样本 |
| `d6-cpu-bound/` | CPU / 内存子系统瓶颈样本（含显卡自动降频防误诊样本） |
| `frame-gen/` | 开启 DLSS 3 / FSR 3 / XeSS 帧生成样本 |
| `stutter-cases/` | 着色器编译卡顿、硬盘加载卡顿、后台进程抢占与无硬件异常样本 |

---

## 入库规范与 `.expected.json` 契约

`fixtures_regression` 测试会自动递归扫描本目录下所有文件，并强制执行以下规则（无需手动修改 Rust 测试代码）：

1. **严格成对命名**：每份 `<slug>.whylag.jsonl.zst` 必须与同目录下 `<slug>.expected.json` 成对出现（推荐命名：`YYYY-MM-DD-<engine_or_genre>-<gpu>-<ram>-<scenario>`，全小写短横线分隔）。
2. **体积与脱敏红线**：
   - 单个 `.whylag.jsonl.zst` 体积上限 **`5 MiB`**；
   - 必须通过 `whylag-schema` 的 `read_archive_from_path` + `validate_archive` 校验，严禁包含 Windows 用户名、个人绝对路径或敏感命令行参数；
   - 非系统/非目标游戏的第三方后台进程名建议匿名化为 `bg_app_01.exe` 等占位名。
3. **真值清单格式（`.expected.json`）**：

```json
{
  "fixture": "2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst",
  "captured_at": "2026-12-28",
  "host_summary": "AMD Ryzen 9 7940HX + NVIDIA GeForce RTX 4060 Laptop GPU (7956 MiB) + 15583 MiB RAM + NVMe SSD @ 2560x1600",
  "scenario": "一句话描述采集场景、负载特征与卡顿现象",
  "sanitization": "说明后台进程匿名化等脱敏处理（可选）",
  "expected": {
    "primary_kind": "ram_paging",
    "primary_min_confidence": "high",
    "secondary_kind": "gpu_bound",
    "forbid_secondary": false,
    "frame_gen_detected": false,
    "expected_stutter_causes": ["ram_paging"],
    "requires_qpc_aligned_kernel_etw": true
  }
}
```

- `primary_kind` / `secondary_kind` 可选值：`igpu_fallback`、`frame_rate_capped`、`thermal_throttling`、`vram_spill`、`ram_paging`、`gpu_bound`、`cpu_or_memory_bound`、`underutilized_hardware`、`balanced`。
- `primary_min_confidence` 可选值：`low`、`medium`、`high`（断言实际置信度 `>=` 该值）。
- `expected_stutter_causes` 可选值：`vram_spill`、`ram_paging`、`disk_read_latency`、`background_process`、`cpu_spike_or_shader_compile`、`no_hardware_anomaly`。
- `secondary_kind`、`forbid_secondary`、`frame_gen_detected`、`expected_stutter_causes`、`requires_qpc_aligned_kernel_etw` 均为可选字段。

---

## 本地一键验证

```powershell
# 离线查看单份样本的完整诊断输出
cargo run -p whylag-cli -- analyze fixtures/<category>/<slug>.whylag.jsonl.zst

# 通过 CLI 逐条校验 fixtures/ 下所有样本（CI 同款回归命令，便携版亦可直接运行 whylag-cli.exe）
cargo run -p whylag-cli -- verify-fixtures --dir fixtures

# 自动发现并全量回归 fixtures/ 下所有样本（cargo test 回归套件）
cargo test -p whylag-engine --test fixtures_regression
```
