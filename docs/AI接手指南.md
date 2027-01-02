# LL远程开发与接手指南

当前正式版 0.1.28。发布与使用见 [README](../README.md)，有效工作区规则见 [AGENTS](../AGENTS.md)，主题资料见[文档索引](README.md)。

## 代码地图

| 主题 | 主要入口 |
| --- | --- |
| 主窗口、导航、配对 | `src/App.vue`、`src/router.ts`、`src/pages/`、`src/components/` |
| 状态、命令与类型 | `src/stores/app.ts`、`src/bridge.ts`、`src/types.ts`；Rust `commands.rs`、`model.rs`、`lib.rs` |
| 连接、取消、角色与退出 | Rust `runtime.rs`、`runtime/direct.rs`、`engines/` |
| 皎月连与 Wintun | Rust `engines/nat.rs`；`component-tools/EngineHost.cpp`、`GetPeerAddress.ps1` |
| Sunshine、配对与 UAC | Rust `engines/sunshine.rs`、`sunshine_service.rs`、`capture_service.rs` |
| 会话控制、标注与共享 | Rust `controls.rs`；`src/pages/SessionPanel.vue`、`SessionAnnotationToolbar.vue`；`third-party/moonlight-extension/` |
| 设备、迁移与凭据 | Rust `storage.rs`、`model.rs`；`src/domain.ts` |
| 官网签到 | Rust `signin.rs`、`signin_status.rs`、`signin-login.js`、`signin-submit.js` |
| 显示、电源与系统能力 | Rust `platform.rs`、`host_audio.rs`；`component-tools/ConfigureVirtualDisplay.ps1`、`VirtualDisplay*.cs` |
| 规则、打包与资源 | `component-tools/Configure*.ps1`、`scripts/package.ps1`、`scripts/build-delivery.py`、`engines/manifest.json` |
| 安装与卸载 | `scripts/installer/LLRemote.nsi`、`scripts/installer/Maintenance.ps1`、`scripts/test-installer-maintenance.ps1`、`scripts/smoke-installer.ps1` |
| 检查与在线更新 | `src/components/UpdateDialog.vue`、`src/stores/updates.ts`、Rust `updates.rs`、`scripts/installer/Update.ps1`、`scripts/test-online-update.py` |

表中 Rust 文件均相对 `src-tauri/src/`。网页预览使用 `src/preview.ts`，不执行真实登录、组网或远控；全局样式在 `src/styles.css` 和 `src/app.css`。

## 环境与验证

Windows x64、Node.js 24、Rust MSVC、VS C++ Build Tools、Windows SDK、系统 Evergreen WebView2。Moonlight 构建使用 `.tools/Qt/6.12.0/msvc2022_64` 和 jom；Python PE 工具需要 pefile。新环境的固定资源恢复见 [Git 上传清单](Git上传清单.md)。

```powershell
npm ci
npm run dev
npm run check
npm run build
npm test
npm run test:ui
npm run rust:check
npm run rust:test
```

按任务选择命令；已有依赖时不必重装。Rust/Tauri 包装脚本负责找到 Cargo 与 VS 环境，不修改全局 PATH。忽略的 Rust 原生测试仍未执行，旧版本测试数量不能作为当前结果。

| 验证 | 范围 |
| --- | --- |
| `tests/unit/` | 配对、设备状态、草稿、签到、观看与显示设置 |
| `tests/e2e/` | 网页预览及隔离的原生状态替身、窗口尺寸与交互 |
| `scripts/test-annotation.mjs`、`test-moonlight-input.mjs` | Qt／TLS 回环、共享与输入隔离 |
| `test-annotation-firewall.ps1`、`test-annotation-script-paths.mjs` | 模拟规则事务、真实 PowerShell 路径入口 |
| `test-virtual-display-*.ps1`、`test-physical-display-probe.ps1` | 拓扑、日志、模式、兼容与原生只读检查 |
| `smoke-packaged.mjs`、`smoke-system-webview2.mjs`、`smoke-onboarding.mjs`、`smoke-wallpaper.mjs` | 隔离副本的启动、WebView2、首用与壁纸 |
| `verify-bundle.py` | 资源、依赖与清单校验，不证明远控成功 |

先读原生脚本的隔离和清理逻辑再运行；驱动测试默认只读，`test-virtual-display-native.ps1 -Apply` 会改系统，要求管理员并只恢复本次准确设备。真实桌面、UAC、双机、Win10／4060 Ti 和长期多屏测试须单独记录。

## 数据与生命周期

- `lib.rs` 的 `profile_location` 统一选择应用与 WebView2 资料目录。便携版通过 `portable.flag` 或 `--portable` 使用 EXE 旁的 Data。安装版使用 `%LOCALAPPDATA%\LLRemote`，发布构建将工作目录切换到这里，兼容相对路径的 `config`。首次导入复制资料，后续独立保存。
- `LLREMOTE_TEST_DATA` 只在 Debug 生效，不能用来隔离 Release。Release 测试须使用独立副本与空 Data。
- 设备、历史、壁纸及凭据引用按账号隔离；密码由 DPAPI 保存，跨机器或 Windows 用户需重新认证。升级保留 Data 和根目录 config，不修改外部 Sunshine 的配置与配对。
- 后台刷新不能清空用户草稿，旧请求不能覆盖新账号。操作取得锁后重新读取偏好；停止启动要等待实际内核确认，失败保留可重试状态。
- 首次 PIN、证书、UUID 和实际渲染帧属于不同阶段。修改命令时同步前后端类型、注册及 capabilities，保留原生窗口标签与管理锁校验。
- 断开区分内部画质重连与真实结束，只清理 LL 拥有的进程和会话；自动角色恢复等待原会话与组网结束，手动停止／账号变化撤销旧恢复。

## 内核与网络约束

皎月连主程序为 x64 协调 x86 宿主；保留原 `cdecl Run(int port)`、DLL 参数与受限加载路径。Wintun 日志接入依赖固定 SDK 哈希和布局，升级不能沿用旧内存偏移。错误须与当前 PID、时间和操作阶段对应。[连接流程](连接流程与组网地址.md) · [Wintun 排查](虚拟网卡创建故障排查.md)

`conpc` 第 4 项可能是本机地址，同账号对端优先查询 `pcinfo`。皎月连编号和同名不等于 Sunshine 身份，沿用证书与 UUID 校验；当前在线目录决定侧栏成员，旧磁盘在线标记不生效。

规则按实际程序、接口、地址、端口和网络配置匹配并回读。Windows Block 可覆盖 Allow，不能关闭全局防火墙代替定位。自定义／组织规则不接管，临时变更先持久化恢复事务，保留用户后续编辑；规则失败单独提示，不关闭已经启动的 Sunshine。

Moonlight 管道限制用户、令牌和 PID；窗口和输入操作交给 SDL 会话线程。指标来自真实采集／渲染状态，性能监测在视频内绘制。观看与标注、共享、隐私屏及 UAC 的约束见对应主题文档。

## 构建与交付

### 在线更新

启动检查只显示入口，手动检查可查看网络错误。正式发布使用 `v<版本>` 标签，正文用于升级详情，附上 `LLRemote-Setup-x64-<版本>.exe` 和同名 `.sha256.txt`，校验文件内容为小写哈希、两个空格和完整文件名。检查 GitHub API 已返回安装包的 SHA-256 后再将发布设为最新正式版。试用包后缀不参与比较。首发 0.1.28 需手动安装一次同版本修订包。

仅主窗口可请求在线更新。Rust 核对用户安装项、版本和路径，重新读取 GitHub 正式发布信息，校验安装包大小、摘要与校验文件。程序未签名，发布权限与 HTTPS 是信任基础。下载后内嵌的 Update.ps1 锁定并复核安装包，在原进程确认会话空闲并退出后启动 NSIS 的 `/LLUPDATE` 模式。升级成功并复核注册信息、安装清单和主程序摘要后才打开新版。修改 Update.ps1 需要重建主程序。

`python scripts/test-online-update.py` 在临时目录和独立 HKCU 项使用两份小型测试程序，验证取消、摘要不符、等待旧进程、原位升级和自动打开。需要 NSIS、系统 WebView2、.NET Framework 4.x 的 csc.exe 和 Python 打包依赖。使用 `npm run rust:test -- github_installer_readback -- --ignored --nocapture` 可下载并校验当前公开的完整安装包，结束后移除临时文件，不运行安装包。

### 打包步骤

同版本修订时保留首发标签和原发布回执。把首发安装包存到 `release/original-<版本>/` 后，用 `scripts/smoke-installer.ps1 -FromOriginal` 核对回执摘要并测试首发到修订版的原位覆盖。发布页给出新主程序对应的源码提交，避免把保留的旧标签当成修订源码。

只改 LL 时沿用现有内核和宿主。准备 NSIS 3 Unicode 和 Python 3.11+（pefile、Pillow）。脚本依次查找 `MAKENSIS` 指向的编译器、PATH、Tauri 缓存及默认 NSIS 安装目录。

```powershell
npm run package:windows
npm run test:installer
```

1. `package:windows` 先运行 Tauri `--no-bundle`，再由 `scripts/build-delivery.py` 调用 `package.ps1`，在 `.work/package-current` 建立干净目录。Tauri 的默认打包已关闭。原始 engines 可能含本机资料，不能整目录交给打包器。试用包在完成 Tauri 构建后用 `python scripts/build-delivery.py --trial v1`，同步时使用相同的 `-TrialSuffix v1`。
2. 脚本按 `package.json` 版本生成便携 ZIP、安装 EXE、对应源码 ZIP 和三个 SHA-256 校验文件。便携 ZIP 逐项解压校验。安装程序仅使用已验证的干净文件，替换说明和清单、去掉便携标记和 Data。两种运行包都含 licenses，不含 docs、notices 或用户资料。公开分发时同时提供匹配源码。
3. `test:installer` 先跑隔离资料与失败回滚测试，再在当前用户注册临时安装，核实文件、锁定保护、覆盖安装、快捷方式和卸载。要求当前没有安装版和运行中的 LL。默认不启动管理员程序。试用安装包可用 `-Installer` 指定。若便携版正在运行且没有注册安装版，可用 `scripts/smoke-installer.ps1 -FilesOnly` 单独核对新目录安装、资源、覆盖和卸载，跳过启动和快捷方式。
4. 本机升级前确认旧版完全退出。首次建立本机新目录时，用 `-MigrateFrom` 指定 release 下的旧便携目录名，逐文件复制并校验整份 Data 和根 config。已有目标目录再次同步时省略该参数，保留现有资料。若仅更新分发附件，使用 `-AttachmentsOnly` 跳过本机目录和个人资料。分发文件始终取自干净目录。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/sync-local-release.ps1 -Stage .work/package-current/LLRemote-Portable-x64-0.1.28 -MigrateFrom LLRemote-Portable-x64-0.1.27-v2
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/clean-delivery.ps1 -TemporaryPaths .work/package-current
```

核对 release 附件和清理预览后，在最后一条命令加 `-Execute`。改动安装脚本时可在现有干净目录上用 `python scripts/build-delivery.py --installer-only` 重新验证并编译安装包。程序、内核或交付清单变动需要重建干净包。

用 `scripts/smoke-installer.ps1 -TestCopy` 增测安装后的普通权限副本。便携版可用 `node scripts/smoke-system-webview2.mjs <便携目录> --as-invoker`。两者先创建独立测试副本，隔离单实例标识、用户资料和 WebView2 缓存，在测试副本中禁用系统配置脚本。检查本机运行时、三项资源、运行方式和设置页路径，不启动远控。需要测试未改动的管理员主程序时，在已提升权限的隔离环境中运行 `scripts/smoke-installer.ps1 -Launch`，单独记录结果。

隐私屏壁纸输入由 python scripts/prepare-privacy-wallpapers.py --source <图片目录> 导入，需安装 Pillow。输入为 1 至 13 的 PNG、WebP 或 JPEG，原分辨率转换为现有内核支持的 PNG，并同步生成界面 JPEG 预览；未指定 --source 时使用当前壁纸重新生成预览。修改后需重建主程序以更新嵌入的前端资源。

确需重建内核时，先准备原资源，再应用 LL 修改，顺序为：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-engines.ps1 -NativeRoot E:\kongping
python scripts/prepare-sunshine-unicode.py
node scripts/build-engine-host.mjs
node scripts/build-moonlight.mjs
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-runtime.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-virtual-display.ps1
python scripts/prepare-sources.py
```

资源准备会覆盖现有内核，只在需要时执行；`E:\kongping` 可替换为本机来源。扩展变更须更新对应源码包和清单。Sunshine 的 UTF-8 修改不再由原上游签名覆盖，旧固定 WebView2 不打入当前包。

版本变化同步 npm、Rust、Tauri、锁文件、README、CHANGELOG 和验证记录。交付／上传完成后按 AGENTS 使用 `clean-delivery.ps1` 清理 `.work/package-current`。报告明确触发问题、最终行为、执行验证及未验边界；不再向本指南追加逐版本流水账。
