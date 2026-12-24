# LL远程开发与接手指南

当前正式版 0.1.27，发布与使用见 [README](../README.md)；有效工作区规则见 [AGENTS](../AGENTS.md)，主题资料见[文档索引](README.md)。本指南只维护代码入口、开发步骤和约束。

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
| 规则、打包与资源 | `component-tools/Configure*.ps1`、`scripts/package.ps1`、`engines/manifest.json`、Tauri 配置 |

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

- 便携版通过 `portable.flag` 或 `--portable` 使用 EXE 旁的 Data；非便携版使用 `%LOCALAPPDATA%/LLRemote`。WebView2 缓存跟随应用数据目录。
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

只改 LL 时沿用现有内核和宿主：

```powershell
node scripts/tauri.mjs build --no-bundle --config src-tauri/tauri.release.conf.json
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -Portable -OutputRoot .work/package-current
python scripts/verify-bundle.py .work/package-current/LLRemote-Portable-x64-0.1.27 --reference . --require-clean-data
```

目录版本由 package.json 读取，试用包通过 package.ps1 -TrialSuffix vN 指定目录后缀。运行包不含 docs 和 notices；许可证放在 licenses，对应源码单独生成同版本的 LLRemote-Sources ZIP 及校验文件。公开分发时在程序下载处同时提供匹配源码。脚本不自动刷新运行 ZIP，另行压缩后需解压并校验 CRC／哈希及实际内容；verify-bundle.py --sources 可校验源码附件。sync-local-release.ps1 使用相同 -TrialSuffix 同步试用目录和旁边的交付附件。含 Data 的本机目录不能作为干净打包目标。同步 release 时保留整份个人资料，上传包检查空 Data、无根目录 config、私钥和缓存。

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
