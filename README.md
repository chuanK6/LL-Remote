# LL远程

本机 0.1.18 最新候选增加虚拟屏自动沿用实体屏配置、四类设置分页和 Moonlight 垂直同步，优化共享界面与短动画；[本轮验证及交付](docs/validation/0.1.18-settings-auto-mode.json)。GitHub 公开下载附件仍为原版，实际 Win10 关屏串流仍待复测。

2026-12-12 最新 0.1.18 同版本候选改为实体屏优先，原屏可用时沿用原连接方法，中途确认关屏或输出失效后使用虚拟屏；同时优化 Sunshine 规则查询／超时恢复及标注屏幕匹配。定向、模拟和本机只读检查通过，原 Win10 台式机实际切换与串流待复测。GitHub 附件保持原样。[最新验证及交付](docs/validation/0.1.18-adaptive-display.json)

2026-12-12 0.1.18 Windows 10 兼容候选：为仍报 `monitor-not-ready` 的 Windows 10 被控端内置旧版签名驱动，按系统构建自动选择并处理原 LL 安装；Windows 11 保留现有输入，用户仍通过一个开关启用。代码／模拟及签名验证通过，Windows 10 原机虚拟屏创建和熄屏串流待复测。[最新验证及交付](docs/validation/0.1.18-win10-virtual-display.json)

2026-12-12 本机 0.1.18 同版本修正：实体显示器关闭时，虚拟屏准备不再卡在 `original-monitor-unavailable`；安装可延后原屏恢复，停止接受控制后保留可用虚拟屏并允许重连。代码与模拟验证通过，原台式机熄屏串流待复测，公开附件保持原样。[最新验证](docs/validation/0.1.18-monitor-off-fix.json)

2026-12-12 本机 0.1.18 已修正虚拟显示器首次安装记录写入、自动镜像和混合显卡候选路径问题；实际安装、四种画质、恢复及移除通过，原台式机熄屏串流仍待复测。[修正验证](docs/validation/0.1.18-virtual-display-operation-fix.json)

Windows x64 远程桌面工具，使用 Tauri 2、Vue 3、Rust，集成皎月连组网、Sunshine 被控端和带 LL 扩展的 Moonlight 控制端。

当前公开版 **0.1.17**，包含观看模式、双方标注及相关修正。[发布说明](docs/releases/0.1.17.md) · [验证记录](docs/validation/0.1.17.json)

[下载完整便携包](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.17/LLRemote-Portable-x64-0.1.17.zip) · [SHA-256 校验文件](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.17/LLRemote-Portable-x64-0.1.17.zip.sha256.txt) · [发布页](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.17)

2026-12-10 候选源码包含七项悬浮球菜单、单行标注工具栏、后台接受控制和启动升级提示。2026-12-12 仅同步 `main` 源码和文档，上方下载附件及 `v0.1.17` 标签仍为 2026-12-02 公开版。[菜单验证](docs/validation/0.1.17-session-menu.json) · [接入及升级验证](docs/validation/0.1.17-annotation-toolbar-update-check.json) · [收起及笔粗滑块验证](docs/validation/0.1.17-floating-dismiss-width-slider.json)

本机候选版本 **0.1.18**（2026-12-12），包含 12-10 的悬浮菜单、单行标注工具栏／笔粗滑块、后台接入和启动升级提示，以及新集成的虚拟显示器。在 `feature/virtual-display` 开发，尚未推送源码或更新公开下载。检查通过后交付 `release/LLRemote-Portable-x64-0.1.18` 及同名 ZIP／校验文件，本机新版复制原整份 Data／配置／配对，干净分发包 Data 为空；原 0.1.17 完整保留，开发失败可回退现有代码和程序。[候选验证](docs/validation/0.1.18.json) · [驱动集成评估](docs/虚拟显示器集成评估.md)

## 功能

- 通过皎月连访问同账号设备、识别码或已有连接；支持局域网和公网 IP 直连。
- 在设备详情「输入与声音」右侧进入观看模式；悬浮球切换正常/观看。观看保留实时画面和声音，禁止向被控端发送键盘、鼠标、触摸、手柄和粘贴输入。
- 观看模式下打开「工具 → 标注」，在远控窗口下方选择画笔、颜色、线宽、拖拽及缩放。笔粗滑块在工具栏上方展开，画面内右键撤销，Esc 清空本次笔迹。
- 标注沿用本次 LL 连接的地址，复用已有 Sunshine/Moonlight 配对身份；连接进度、超时提示和重连按钮帮助定位问题。
- 悬浮球菜单提供画质、窗口、声音、外设和工具。画质三项一起应用，窗口模式支持比例预设，性能监测显示实际接收码率。
- 收藏、按次连接记录和设备壁纸；同设备的在线详情、历史和收藏共用资料，单张壁纸上限 5 MB。
- 应用内皎月连签到、服务时长显示、自定义快捷键、关闭到托盘及可选自动切换角色。
- 防止休眠和保持显示器常亮；关闭常亮或退出时恢复临时调整的 Windows 显示超时。

本机候选在「设置 → 电源与屏幕」增加默认关闭的「虚拟显示器」。首次开启自动准备内置虚拟屏，支持 1080p／1440p、30／60 Hz。实体屏可用时按原方式采集；检测到显示关闭或输出不可用时切到虚拟屏，电脑本身需保持运行。切换后本轮接受控制保持虚拟，停止时处理原屏恢复；原屏仍不可用时保留最后可用虚拟输出。原 Sunshine 配置和配对保留。部分显示器保留 EDID 且不提供电源状态时无法保证自动识别硬件关屏，台式机实际切换与串流仍待复测。壁纸遮罩和本地输入隔离属于后续 [隐私屏方案](docs/隐私屏保护方案.md)。

## 使用与升级

1. 完整解压便携包，运行 `LLRemote.exe`，接受 Windows 管理员授权。界面使用系统 Evergreen WebView2，未安装时按提示安装微软官方运行时。
2. 被控端完成 Sunshine 账号设置，在「开始协助」开启接受控制。首次配对会唤起主界面确认 PIN。已有配对的设备接入时，主界面保持在后台。
3. 双方标注需要两端使用带标注功能的完整包，并在被控端运行 LL 接受控制。控制端进入观看模式，在悬浮球打开「工具 → 标注」。工具栏图标悬停显示操作提示。退出观看、断线或画质内部重连会清除本次笔迹。
4. **升级前保存旧版整个 Data 文件夹，并从托盘完全退出旧程序。** 将原 Data 复制到新版 EXE 同级目录，替换下载包的空 Data。同机同 Windows 用户可保留账号、配置、收藏和配对；跨电脑或 Windows 用户需重新认证 DPAPI 凭据。不要形成 Data/Data。

公网经路由器连接时，除串流端口外，双方标注还需转发 **TCP 48020**，即 Sunshine 串流 HTTP 端口 +31；自定义端口按相同偏移计算。Sunshine 管理网页保留在本机。[连接说明](docs/连接流程与组网地址.md) · [观看与标注说明](docs/观看模式与标注方案.md)

启动时检查 GitHub 最新正式版。发现较新版本后，皎月连账号名左侧显示「升级」按钮，点击打开发布页查看说明和下载。

默认快捷键为鼠标捕获/释放 `Ctrl+Alt+Shift+Z`、断开连接 `Ctrl+Alt+Shift+D`、显示器常亮 `Ctrl+Alt+Shift+L`，可在设置中修改。关闭窗口默认进入托盘，完全退出使用托盘菜单。

## 开发与构建

需要 Node.js 24、Rust MSVC、Visual Studio C++ Build Tools、Windows SDK，以及文档指定的固定内核/SDK 资源。源码仓库不包含用户 Data、SDK、内核、编译缓存和交付 ZIP。

```powershell
npm ci
npm run dev
npm run check
npm run build
npm run desktop
```

网页预览不会登录或连接真实设备。完整原生构建、资源恢复、验证及打包顺序见 [AI 接手指南](docs/AI接手指南.md) 和 [Git 上传清单](docs/Git上传清单.md)，不要在缺少固定内核资源的克隆中直接打包。

```powershell
node scripts/tauri.mjs build --no-bundle --config src-tauri/tauri.release.conf.json
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -Portable -OutputRoot .work/package-current
python scripts/verify-bundle.py .work/package-current/LLRemote-Portable-x64-0.1.18 --reference . --require-clean-data
```

用户确认、隔离协议/原生测试、构建和包校验分别记录。0.1.17 使用已验收功能代码更新版本后重建，不能宣称与验收的 0.1.16 EXE 字节相同；逐项网络、硬件及多屏测试矩阵仍未提供。

## 项目资料

[项目总结](docs/项目总结.md) · [AI 接手指南](docs/AI接手指南.md) · [版本演进记录](docs/版本演进记录.md) · [更新日志](CHANGELOG.md) · [第三方许可证与对应源码](notices/THIRD-PARTY-NOTICES.md)

第三方源码归档及许可证随完整包提供。当前未提供代码签名或自动升级，旧版公开发布及标签保留。

感谢 LINUX DO 社区的技术支持。[访问 LINUX DO 社区](https://linux.do/)
