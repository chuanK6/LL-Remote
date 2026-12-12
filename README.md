# LL远程

本机 0.1.18 自动画质修正版保留原分辨率降刷新率，并沿用实体屏 Windows 缩放倍率。[验证及交付](docs/validation/0.1.18-display-profile-fix.json)。本机候选在修复分支，下面的 GitHub 下载仍为已发布版本。

Windows x64 远程桌面工具，使用 Tauri 2、Vue 3、Rust，集成皎月连组网、Sunshine 被控端和带 LL 扩展的 Moonlight 控制端。

当前公开版 **0.1.18**（2026-12-12）：内置虚拟显示器、实体屏优先与自动画质，设置分类分页、Moonlight 垂直同步及界面优化；包含悬浮菜单、单行标注工具栏、后台接入和启动升级提示。用户反馈当前功能「基本可用」，已合并 `main` 并公开发布。[发布说明](docs/releases/0.1.18.md) · [验证记录](docs/validation/0.1.18-settings-auto-mode.json)

[下载完整便携包](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.18/LLRemote-Portable-x64-0.1.18.zip) · [SHA-256 校验文件](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.18/LLRemote-Portable-x64-0.1.18.zip.sha256.txt) · [发布页](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.18)

## 功能

- 通过皎月连访问同账号设备、识别码或已有连接；支持局域网和公网 IP 直连。
- 在设备详情「输入与声音」右侧进入观看模式；悬浮球切换正常/观看。观看保留实时画面和声音，禁止向被控端发送键盘、鼠标、触摸、手柄和粘贴输入。
- 观看模式下打开「工具 → 标注」，在远控窗口下方选择画笔、颜色、线宽、拖拽及缩放。笔粗滑块在工具栏上方展开，画面内右键撤销，Esc 清空本次笔迹。
- 标注沿用本次 LL 连接的地址，复用已有 Sunshine/Moonlight 配对身份；连接进度、超时提示和重连按钮帮助定位问题。
- 悬浮球菜单提供画质、窗口、声音、外设和工具。画质三项一起应用，窗口模式支持比例预设，性能监测显示实际接收码率。
- 收藏、按次连接记录和设备壁纸；同设备的在线详情、历史和收藏共用资料，单张壁纸上限 5 MB。
- 应用内皎月连签到、服务时长显示、自定义快捷键、关闭到托盘及可选自动切换角色。
- 防止休眠和保持显示器常亮；关闭常亮或退出时恢复临时调整的 Windows 显示超时。

在被控电脑的「设置 → 电源与屏幕」开启虚拟显示器，LL 自动准备随包签名驱动，自动沿用实体屏最近的分辨率与刷新率。实体屏可用时按原方式采集，确认关屏或输出不可用时切入虚拟屏；电脑本身需保持运行。超范围时使用兼容配置并提示原因。部分保留 EDID 且不提供电源状态的显示器无法保证识别硬件关屏。设置分为四个类别，Moonlight 提供垂直同步开关。[虚拟显示器集成说明](docs/虚拟显示器集成评估.md) · [后续隐私屏方案](docs/隐私屏保护方案.md)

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

用户确认、隔离协议／原生测试、构建和包校验分别记录。0.1.18 发布沿用用户刚确认的 EXE，本轮不重新构建或升级内核／依赖。用户反馈当前功能「基本可用」，未提供逐项网络、硬件、多屏或长期使用矩阵；不能扩展为全部场景已验收。

## 项目资料

[项目总结](docs/项目总结.md) · [AI 接手指南](docs/AI接手指南.md) · [版本演进记录](docs/版本演进记录.md) · [更新日志](CHANGELOG.md) · [第三方许可证与对应源码](notices/THIRD-PARTY-NOTICES.md)

第三方源码归档及许可证随完整包提供。当前未提供代码签名或自动升级，旧版公开发布及标签保留。

感谢 LINUX DO 社区的技术支持。[访问 LINUX DO 社区](https://linux.do/)
