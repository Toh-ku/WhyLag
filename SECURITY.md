# 安全承诺、隐私边界与安装包验真（Security Policy）

**WhyLag（为啥卡）** 是一款面向 Windows 玩家的纯本地、严格只读诊断工具。由于本工具涉及系统性能计数器读取、全局热键与第三方遥测服务集成，我们在本文件中把安全边界、权限原因与二进制验真步骤完全透明地公开。

---

## 一、核心安全与隐私红线

WhyLag 在源码、架构与 CI 层面强制遵守以下承诺（详见 [docs/spec/prd.md](docs/spec/prd.md) 与 [AGENTS.md](AGENTS.md)）：

1. **严格只读，零硬件写入**：不修改游戏配置文件，不执行超频、降压、风扇调速或任何驱动层硬件写入操作。
2. **零游戏进程注入**：不做游戏内悬浮窗（Overlay），不向游戏进程注入 DLL，不 Hook DirectX/Vulkan 渲染管线，规避反作弊误封风险。
3. **零键盘钩子**：全局快捷键严格使用标准 Win32 `RegisterHotKey`，严禁使用 `SetWindowsHookEx(WH_KEYBOARD_LL)`。
4. **100% 本地离线、零联网遥测**：运行期不主动发起任何网络请求，无使用统计、崩溃自动上报或后台静默上传。
5. **出口强制脱敏**：`whylag-schema` 在写入 `.whylag.jsonl.zst` 回放包与生成 PNG 诊断长图时强制剥离 Windows 用户名、盘符路径、UNC 路径与敏感命令行参数；含个人路径的数据会被校验器直接拒绝落盘。

---

## 二、常见安全提示说明（SmartScreen 与 UAC）

### 1. 为什么首次运行会出现 Windows SmartScreen 提示？

- 商业 EV 代码签名证书成本较高，当前个人开源阶段尚未购买商业证书，因此未签名的安装包或便携版在 Windows 上首次运行可能触发“Windows 已保护你的电脑”。
- 在接入开源免费代码签名计划（如 SignPath.io 等面向成熟开源项目的签名通道）之前，我们通过 **GitHub Actions 公开流水线构建 + `SHA256SUMS.txt` + GitHub Artifact Attestations（SLSA 构建出处证明）** 提供密码学级别的透明度，供任何人独立验证下载产物与公开源码一致。

### 2. 为什么部分游戏需要点击“以管理员身份重启”？

- WhyLag 默认以**普通用户权限**启动（Manifest 未声明 `requireAdministrator`），离线回放诊断、导出长图与绝大多数非提权游戏录制均无需管理员权限。
- 仅在两类受 Windows 内核安全边界限制的场景下，用户可自主点击“以管理员身份重启”（调用标准 `ShellExecuteW("runas")`）：
  1. 目标游戏自身以管理员权限或内核级反作弊提权运行时，Windows UIPI（用户界面特权隔离）会拦截普通权限进程接收全局 `WM_HOTKEY`；
  2. 需要采集轻量内核 ETW（`DiskIO` / `HardFault`）事件以精确定位毫秒级卡顿（普通权限下会自动优雅降级，保留全部基础指标）。

---

## 三、如何验证官方发布产物（分发可信度）

请仅从本仓库官方 [GitHub Releases](https://github.com/Toh-ku/WhyLag/releases) 页面下载安装包或便携版，并可通过以下任一方式独立验真：

### 1. 校验 `SHA256SUMS.txt`

在 PowerShell 中对下载的文件计算 SHA-256，并与发布页同批次的 `SHA256SUMS.txt` 逐字符比对：

```powershell
Get-FileHash .\WhyLag-v0.1.0-windows-x64-portable.zip -Algorithm SHA256
```

### 2. 验证 GitHub 构建出处证明（SLSA Build Provenance）

从包含构建出处证明的 Release 起，所有官方发布产物（`.exe` / `.msi` / `.zip` / `SHA256SUMS.txt`）均由 [.github/workflows/release.yml](.github/workflows/release.yml) 通过 `actions/attest-build-provenance` 自动签发加密构建证明。安装 [GitHub CLI (`gh`)](https://cli.github.com/) 后，可执行以下命令验证文件确实由本仓库 GitHub Actions 从公开源码构建、未经篡改：

```powershell
gh attestation verify .\WhyLag-v0.1.0-windows-x64-portable.zip --repo Toh-ku/WhyLag
```

### 3. 核验内置第三方组件供应链

- 官方安装包与便携版内置的 **Intel PresentMon SDK v2**（MIT 协议）在 [.github/workflows/release.yml](.github/workflows/release.yml) 构建阶段直接从 Intel 官方 GitHub Release 下载，并由固定 `PRESENTMON_MSI_SHA256` 常量进行强校验，校验不通过立即中止构建。
- 所有第三方开源依赖与许可证清单详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

---

## 四、报告安全漏洞或隐私泄露

如果你发现了以下问题：

- 导出的 `.whylag.jsonl.zst` 回放包或 PNG 长图意外包含个人路径、用户名或敏感命令行；
- `whylag-collector-win` 的 FFI / `unsafe` 封装存在内存安全隐患、提权边界漏洞或管道权限缺陷；
- 构建流水线或发布产物供应链存在可疑异常；

请**不要**直接在公开 Issue 中贴出敏感信息或可利用细节：

1. 优先通过 GitHub 仓库的 **Security → Advisories → Report a vulnerability**（Private Vulnerability Reporting）私密提交；
2. 若私密通道暂不可用，请新建不含敏感附件的最小化 Issue 说明“请求私密安全联络通道”，维护者会尽快回复处理；
3. 我们将优先响应隐私脱敏漏洞与安全边界问题，在修复并发布新版本后公开致谢与说明。
