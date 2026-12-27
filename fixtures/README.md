# 诊断回归样本集（Fixtures）

本目录用于存放经**脱敏处理**的真实游戏录制回放包（`.whylag.jsonl.zst`）及其对应的人工标注真值文件（Expected Diagnosis），驱动 `whylag-engine` 的样本回归测试（详见 [ADR-0003](../docs/adr/0003-offline-replay-and-evidence-engine.md)）。

## 规划中的样本分类目录

- `d0-igpu-fallback/`：双显卡笔记本误跑核显样本
- `d1-fps-cap/`：锁帧 / 垂直同步 / G-Sync + Reflex 样本
- `d2-thermal/`：明确撞温度墙降频样本（附带正常 PL2->PL1 功耗墙反例）
- `d3-vram-spill/`：独显爆显存（共享显存跃升）样本（附带 UMA 核显反例）
- `d4-ram-paging/`：物理内存不足 + 硬分页换页样本
- `d5-gpu-bound/`：常规显卡算力瓶颈样本
- `d6-cpu-bound/`：CPU/内存子系统瓶颈样本（含显卡自动降频防误诊样本）
- `frame-gen/`：开启 DLSS / FSR 帧生成样本
- `stutter-cases/`：着色器编译卡顿、硬盘加载卡顿、后台进程抢占与无硬件异常样本

> [!IMPORTANT]
> 所有合入本目录的样本必须通过 `whylag-schema` 脱敏校验，禁止包含 Windows 用户名、个人绝对路径或敏感进程命令行参数。
