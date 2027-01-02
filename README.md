# LL远程

Windows x64 远程桌面工具，使用 Tauri 2、Vue 3、Rust，集成皎月连组网、Sunshine 被控端和带 LL 扩展的 Moonlight 控制端。

**0.1.28 同版本修订已加入升级详情、安装版在线更新和升级后自动打开。** 已使用首发 0.1.28 的用户需要手动下载一次。打开「设置 → 组件与存储」，看到「检查更新」就说明已具备新功能。

## 下载 0.1.28

| Windows x64 | 用途 | 校验 |
| --- | --- | --- |
| [下载安装版 EXE](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Setup-x64-0.1.28.exe) | 安装向导、开始菜单、覆盖升级、系统卸载 | [SHA-256](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Setup-x64-0.1.28.exe.sha256.txt) |
| [下载便携版 ZIP](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Portable-x64-0.1.28.zip) | 完整解压后运行，资料保存在程序旁 | [SHA-256](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Portable-x64-0.1.28.zip.sha256.txt) |
| [下载对应源码 ZIP](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Sources-0.1.28.zip) | 两版共用的 Moonlight、Sunshine 源码、修改及许可证 | [SHA-256](https://github.com/chuanK6/LL-Remote/releases/download/v0.1.28/LLRemote-Sources-0.1.28.zip.sha256.txt) |

本版包含 0.1.27 之后两次试用的更新。v1 增加账号遮罩、本机播放设备选择、两端独立静音、全屏入口和 49 项可绑定操作。v2 统一程序、托盘和会话悬浮球等图标。建议两端直接升级到 0.1.28。

[GitHub 发布页](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.28) · [安装、迁移与升级说明](docs/releases/0.1.28.md) · [验证记录](docs/validation/0.1.28.json) · [附件校验与修订回执](docs/releases/0.1.28-publication-r1.json) · [所有版本](https://github.com/chuanK6/LL-Remote/releases)

**剪贴板与文件传输默认开启。** 普通远控时，新复制的文字和图片会自动同步。已配对的控制端可直接浏览被控端本地磁盘、上传和下载文件，无需逐次确认。请在连接前到「设置 → 通用 → 远控共享」检查或关闭相应权限。

![开始协助页面（0.1.22 网页预览）](docs/releases/0.1.22-assist.png)

## 功能

- 普通远控时双向同步文字和图片。打开悬浮球「文件传输」，在本地和远端之间发送文件或文件夹，支持暂停、继续和限速。有任务时，关闭窗口或取消全部任务前会先确认。确认关闭后，传输中断，剪贴板仍可同步。进入观看模式或断开远控时停止两项共享。
- 悬浮球「安全」可选择显示壁纸或请求支持 DDC/CI 的显示器待机。壁纸模式下被控端仍可能看到鼠标、开始菜单和任务栏。本机按 `Ctrl+Alt+Shift+F12` 可紧急解除。
- 通过皎月连访问同账号设备、访问码或已有连接；支持局域网和公网 IP 直连。
- 在设备详情「输入与声音」右侧进入观看模式；悬浮球切换正常/观看。观看保留实时画面和声音，禁止向被控端发送键盘、鼠标、触摸、手柄和粘贴输入。
- 观看模式下打开「工具 → 标注」，在远控窗口下方选择画笔、颜色、线宽、拖拽及缩放。笔粗滑块在工具栏上方展开，画面内右键撤销，Esc 清空本次笔迹。
- 标注沿用本次 LL 连接的地址，复用已有 Sunshine/Moonlight 配对身份；连接进度、超时提示和重连按钮帮助定位问题。
- 悬浮球菜单提供画质、窗口、声音、外设和工具，可用方向键选择、Esc 返回。「更多」展示会话信息。画质三项一起应用，窗口模式支持比例预设，性能监测显示实际接收码率。
- 收藏、按次连接记录和设备壁纸；同设备的在线详情、历史和收藏共用资料，单张壁纸上限 5 MB。删除连接记录只影响该条记录。在收藏列表删除设备会清除本机保存的设备资料和相关记录。只想取消收藏时，点设备详情页星标。
- 在「Moonlight → 常用设置 → 本机输出设备」选择耳机或音箱，默认跟随系统。悬浮球可切换全屏，也可分别控制本机、被控端静音。更改被控端静音时会短暂重连。
- 应用内皎月连签到、服务时长显示、账号遮罩、关闭到托盘及可选自动切换角色。在「设置 → 远控 → 添加快捷键」中按功能自定义按键。
- 防止休眠和保持显示器常亮；关闭常亮或退出时恢复临时调整的 Windows 显示超时。

在被控电脑的「设置 → 电源与屏幕」开启虚拟显示器，LL 自动准备随包签名驱动，自动沿用实体屏最近的分辨率与刷新率。实体屏可用时按原方式采集，确认关屏或输出不可用时切入虚拟屏；电脑本身需保持运行。超范围时使用兼容配置并提示原因。部分保留 EDID 且不提供电源状态的显示器无法保证识别硬件关屏。设置分为四个类别，Moonlight 提供垂直同步开关。[虚拟显示器集成说明](docs/虚拟显示器集成评估.md) · [隐私屏说明](docs/隐私屏保护方案.md)

## 使用与升级

### 安装版

运行 `LLRemote-Setup-x64-0.1.28.exe`，默认安装到当前用户的 `%LOCALAPPDATA%\Programs\LLRemote`。可选择其他空文件夹。安装后从开始菜单打开，主程序仍需管理员授权。[查看安装向导](docs/releases/0.1.28-setup.png)

首次安装时，可选择便携版中 `LLRemote.exe` 所在的**文件夹**。向导会复制 `Data` 内的资料和根目录 `config` 到 `%LOCALAPPDATA%\LLRemote`，保留原目录。请只导入本机可信资料。已有安装版资料时直接沿用。两个版本之后各自保存，不会自动同步。登录任务只指向一个版本，需要切换时在目标版本中开启自启动。

**从首发 0.1.28 升级到本次修订版**，先从托盘完全退出，再运行新版安装程序，沿用原位置。可从 Windows「设置 → 应用」卸载。默认保留资料，选择永久删除需要再次确认。使用虚拟屏时，建议先确认实体屏能显示桌面，再停止接受控制并退出。

**以后可在安装版中在线更新。** 启动时检查 GitHub 最新正式版，也可到「设置 → 组件与存储 → 检查更新」。发现更高版本后，点击顶部「升级」查看版本、发布日期、安装包大小和更新内容。

结束远控或被控连接后，点「在线更新并重启应用」。下载期间可以取消。通过校验后，LL远程会退出、在原目录升级并自动打开，保留账号、设置、配对和快捷方式。若 Windows 弹出管理员授权提示，请确认后继续。无法下载或核对安装包时，可重新检查或从发布页手动升级。

### 便携版

**请在需要升级的电脑上从托盘完全退出旧版，备份 Data 和 config，再将完整包解压到新目录。** 每台电脑将自己的 Data 和根目录 config 文件（如有）复制到新版 EXE 同级目录，替换下载包的空 Data。同机同 Windows 用户可保留账号、配置、收藏和配对；跨电脑或 Windows 用户需重新认证 DPAPI 凭据。不要形成 Data/Data。

### 开始远控

1. 从开始菜单打开安装版，或运行完整解压的便携版 `LLRemote.exe`，接受 Windows 管理员授权。界面使用系统 Evergreen WebView2，缺少时按提示安装微软官方运行时。
2. 被控端完成 Sunshine 账号设置，在「开始协助 → 让对方连接我」开启接受控制。首次配对会唤起主界面确认 PIN。已有配对的设备接入时，主界面保持在后台。
3. 双方标注需要两端使用带标注功能的完整包，并在被控端运行 LL 接受控制。控制端进入观看模式，在悬浮球打开「工具 → 标注」。工具栏图标悬停显示操作提示。退出观看、断线或画质内部重连会清除本次笔迹。

公网经路由器连接时，除串流端口外，剪贴板、文件传输、隐私屏和双方标注还需转发 **TCP 48020**，即 Sunshine 串流 HTTP 端口 +31；自定义端口按相同偏移计算。Sunshine 管理网页保留在本机。[连接说明](docs/连接流程与组网地址.md) · [观看与标注说明](docs/观看模式与标注方案.md)

便携版启动时也会检查新版，仍需从 GitHub 发布页下载 ZIP 手动更新。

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
npm run package:windows
npm run test:installer
```

Windows 打包需要 NSIS 3 Unicode、Python 3.11+、Pillow 和 pefile。一次构建在 `.work/package-current/` 生成安装 EXE、便携 ZIP、对应源码 ZIP 和校验文件。安装测试会临时注册当前用户安装项并验证卸载，请在没有安装版和运行中 LL 的环境执行。[打包、验证与本机升级流程](docs/AI接手指南.md#构建与交付) · [界面复查](docs/UI体验升级.md)

## 项目资料

[文档索引](docs/README.md) · [项目概览](docs/项目总结.md) · [开发与接手指南](docs/AI接手指南.md) · [更新日志](CHANGELOG.md) · [第三方许可证与对应源码](notices/THIRD-PARTY-NOTICES.md)

当前打包规则将第三方许可证保留在运行包的 licenses 目录，对应源码单独生成 LLRemote-Sources-<版本>[-vN].zip。公开分发时应在程序下载处同时提供匹配的源码附件。运行包不含仓库的 docs 和 notices 目录。安装包和主程序尚未进行代码签名。在线更新依赖本项目的 GitHub 发布权限和 HTTPS，核对 GitHub 记录的 SHA-256 与同版校验文件。旧版公开发布及标签保留。

感谢 LINUX DO 社区的技术支持。[访问 LINUX DO 社区](https://linux.do/)
