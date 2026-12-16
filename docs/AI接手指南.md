# LL远程 AI 接手指南

2026-12-17 [v0.1.24](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.24) 已发布，标签对应 fdfeb90。已核对最新版本入口、三个附件和原版附件。本机沿用 v13 的 Data 与 config，分发包 Data 为空。见[发布回执](releases/0.1.24-publication.json)。本版基于用户验证通过的 v13 重编主程序，沿用 Moonlight、Sunshine 和配对校验。修复皎月连编号复用导致的主机身份误报，单一同名在线项优先使用最近成功的配置。删除本机资料后立即重读在线目录，侧栏支持手动刷新。从 0.1.23 升级只需更新控制端。见[发布说明](releases/0.1.24.md)和[验证记录](validation/0.1.24.json)。

2026-12-16 [v0.1.23](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.23) 已发布，标签对应 426fc06。已核对最新版本入口和三个附件。本机沿用 v12 的 Data 和 config，分发包 Data 为空。见[发布回执](releases/0.1.23-publication.json)。本版基于试用版 v12 重编主程序，沿用 Moonlight 和 Sunshine。改善签到、主机名识别、设备详情跳转和升级后的组网规则恢复。首次迁移自动合并同名配置，每账号保留最近 60 条记录。升级前备份 Data 与根目录 config。见[发布说明](releases/0.1.23.md)和[验证记录](validation/0.1.23.json)。

2026-12-15 [v0.1.22](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.22) 已发布，标签对应 `e9dfdc3`。三个附件和最新版本入口已核对。本机沿用 v11 的 Data 和 config，分发包 Data 为空。见[发布回执](releases/0.1.22-publication.json)。主程序按新版本号重编，沿用 v11 的 Moonlight 与 Sunshine 2026.1214.917。完整包基名为 `LLRemote-Portable-x64-0.1.22`。保留配对、配置格式、连接协议和默认共享权限。正式构建、70 项单元测试、46 项浏览器测试和 105 组 Edge 预览检查通过。管理员主程序和双机环境仍待实测。见[发布说明](releases/0.1.22.md)、[界面审查](UI体验升级.md)和[正式版验证](validation/0.1.22.json)。

2026-12-15 本机试用 v11 沿用 0.1.21。重排协助与直连、设备与记录、设置、应用、向导和配对。删除记录与删除整台设备分别确认。保留原权限与连接流程。会话菜单支持键盘操作，「更多」展示当前连接信息。重编控制端 Moonlight 的双栏文件窗口，传输中关闭或全部取消须确认。完整目录为 `release/v11`，干净分发包为 `release/v11.zip`，本机可打开 `release/v11-界面对照.html` 查看 71 张图。保留正式 0.1.21 和 GitHub 发布状态。前端、Qt 离屏和构建已通过，管理员桌面与双机实测待验。见[界面审查及复查](UI体验升级.md)和[验证记录](validation/0.1.21-ui-v11.json)。

2026-12-15 用户确认 v10 测试通过，已合并到 `main` 并发布 [v0.1.21](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.21)，标签对应 `977e771`。已核对三个附件及最新版本入口，见[发布回执](releases/0.1.21-publication.json)。开启「接受控制」从约半分钟缩短至约 3 秒，修复全屏性能监测弹出本地任务栏。主程序用新版本号重编，沿用 v10 的 Sunshine 2026.1214.917 与 Moonlight。正式包基名 `LLRemote-Portable-x64-0.1.21`，本机沿用 v10 的 Data 和 config。见[发布说明](releases/0.1.21.md)和[发布校验](validation/0.1.21.json)。

2026-12-15 控制端试用包 v10 继续使用 `perf/sunshine-startup` 和 0.1.20。用户反馈 v9 启动优化基本成功，v10 沿用 v9 的 Sunshine。性能监测改为 Moonlight 画面内绘制，移除独立性能窗口。收起悬浮菜单时仅在面板仍为前台且串流窗口可见、未最小化时尝试交还焦点。控制端需完整换包。构建及离屏回归已通过，双机全屏任务栏仍待实测。运行 `python scripts/package-performance-v10.py` 从干净 v9 ZIP 制作候选。见 `docs/validation/0.1.20-performance-v10.json`。

2026-12-14 启动优化试用包 v9 位于分支 `perf/sunshine-startup`。运行 `python scripts/package-sunshine-v9.py` 从已发布的 0.1.20 干净 ZIP 在 `.work/package-current/v9` 生成候选，保留原开发内核及正式包。只为候选更新随包 Sunshine 至预发布版 2026.1214.917。上游修正了 Windows 未安装 libvirtualhid_broker 时的重复等待。本机隔离四接口就绪从 27.55 秒降到平均 2.82 秒。管理员服务及双机待验。见 `docs/validation/0.1.20-sunshine-startup-v9.json`。

2026-12-14 已合并到 `main` 并发布 [v0.1.20](https://github.com/chuanK6/LL-Remote/releases/tag/v0.1.20)，标签对应 `0f92928`。三个附件及最新版本入口已核对，见[发布回执](releases/0.1.20-publication.json)。正式版 0.1.20 沿用用户实机测试通过的 v8 主程序与 Moonlight。两端均需完整升级。「设置 → 通用 → 远控共享」的剪贴板与文件传输默认开启，已配对控制端无需逐次确认。正式目录及 ZIP 基名为 `LLRemote-Portable-x64-0.1.20`。本机沿用 v8 的 Data 和 config，分发包的 Data 为空。见[发布说明](releases/0.1.20.md)、[发布校验](validation/0.1.20.json)和[构建记录](validation/0.1.20-v8.json)。

2026-12-14 本机试用 v8（0.1.20）沿用 v7 的 Data、config 和配对。两端更新完整包。通用设置默认开启剪贴板与文件传输，取代 v7 的逐次确认。悬浮球「文件传输」直接打开双栏文件窗口，可访问本地磁盘和常用目录。关闭文件窗口不影响独立的双向剪贴板。实机与双机验收由用户负责。见[正式版说明](releases/0.1.20.md)和[构建记录](validation/0.1.20-v8.json)。

2026-12-14 早期试用包为 `release/v7`（0.1.20）。两端使用完整包，普通远控时从悬浮球打开「剪贴板与文件」。本机沿用 0.1.19 的 Data 和 config，另一台使用干净的 v7.zip。实机和双机验证由用户负责，不阻塞本机交付。见 [正式版说明](releases/0.1.20.md) 和 [构建记录](validation/0.1.20-v7.json)。

2026-12-13 用户确认 UAC／Sunshine 启动修复完成，认为断流可能来自自身网络，并授权推送源码及更新 0.1.19 附件。正式包沿用已交付 v6 EXE，版本不变；本轮只整理、打包和校验，不重编或重跑功能测试。原 `v0.1.19` 标签保留，源码提交由发布说明链接。用户没有提供 Win10／Win11、实体／虚拟输出和双机 UAC 操作矩阵；不能把本次反馈扩展成全环境验收。[修订记录](validation/0.1.19-uac-release.json) · [发布回执](releases/0.1.19-uac-publication.json)

2026-12-13 v6 修正 Sunshine 启动路径。v5 正式包在着色器相对 include 处失败，工作目录含 `\\?\`。系统 D3DCompileFromFile 对照实验复现，`capture_service.rs` 在启动边界规整盘符／UNC 路径。路径回归和包资源校验已完成；Windows 管理员授权返回已取消，正式包启动实测未执行，不能沿用旧开发目录检查认定通过。v6 本机目录保留当前 Data／配对，分发 ZIP 的 Data 为空。见 [记录](validation/0.1.19-uac-v6.json)。

2026-12-13 UAC v5 候选。`src-tauri/src/capture_service.rs` 管理按需临时服务，服务入口先于 WebView／单实例初始化。接受控制通过 LocalSystem 令牌在 LL 用户会话内启动 Sunshine，命令行 `capture=ddx` 保留原配置与输出覆盖。服务标记删除并监听所有者句柄，作业对象清理准确采集进程。账号设置临时进程与已有 Sunshine 服务复用继续沿用原入口。调试构建 `LLRemote.exe --sunshine-capture-probe` 可用独立 Data 验证生命周期。原生 SYSTEM／会话／崩溃清理已通过，真实 UAC 画面与输入仍待双机验证。见 [说明](UAC安全桌面.md) 和 [记录](validation/0.1.19-uac-v5.json)。

2026-12-13 正式版 0.1.19 使用 `LLRemote-Portable-x64-0.1.19` 作为目录和 ZIP 基名。v1、v2、v3 等短名称仅用于测试。隐私屏保留系统光标，实体屏可能显示鼠标、开始菜单和任务栏。防火墙恢复冲突不再阻止退出。发布阶段不重跑功能测试。[发布说明](releases/0.1.19.md) · [构建记录](validation/0.1.19.json)

2026-12-13 已按用户要求退回 v3。用户确认 v4 会让控制端也看不到鼠标。不要沿用 v4 的系统光标隐藏和全屏遮挡逻辑。原包、程序及源码核对基准参见 [v3 记录](validation/0.1.18-v3.json)。

2026-12-13 v4 用户反馈 v3 壁纸能开启，但仍看到鼠标、开始菜单和任务栏。保持原双模式。用 `node scripts/probe-annotation-window.mjs` 验证普通窗口交叠和焦点，用 `node scripts/test-annotation.mjs engines/Moonlight/Moonlight.exe` 验证独立助手。两项均不操作系统光标或锁定本机输入。实测边界见 [记录](validation/0.1.18-v4.json)。

2026-12-13 v3 在本机使用 Windows CreateSyntheticPointerDevice 创建临时软件触控和笔，未发送输入。相同设备组合下 v2 报 touchScreen，v3 通过设备检查。真实被控端仍待确认。退出清理等待 25 秒，期间托盘「完全退出」变为「强制退出」。强制或超时后另给自有进程最多 2 秒尝试收尾。冲突记录保留，不覆盖用户规则。用 `node scripts/cargo.mjs test --manifest-path src-tauri/Cargo.toml exit_tests` 检查退出路径。详见 [验证记录](validation/0.1.18-v3.json)。

2026-12-13 v2 试用包。悬浮球使用 `src/assets/privacy-previews`，壁纸原图变更后执行 `scripts/prepare-privacy-previews.ps1` 同步 640 像素宽的预览图。被控端仍使用内置原图。设备判断改为逐台核对 Windows 指针设备与原始输入标识。本机复现虚拟设备误报，原被控端的具体设备仍未知。见 [记录](validation/0.1.18-v2.json)。

2026-12-13 本地试用包按 v1、v2、v3 顺序命名，目录和 ZIP 同名，程序版本独立。v1 修正 `llannotationhost.cpp` 处理 privacyLease 和 annotationOutput 时持有临时 QJsonObject 的字段引用。使用 `node scripts/test-annotation.mjs engines/Moonlight/Moonlight.exe` 跑独立助手测试，包含 30 次本地状态更新。见 [验证记录](validation/0.1.18-v1.json)。

2026-12-13 TCP 超时修正。被控端在协助页和直连页展示监听端点，设置内可打开日志。地址分配前不锁死启动，临时故障有限重试，手动刷新限当前访问规则。控制端记录连接阶段，见 [隐私屏保护方案](隐私屏保护方案.md)。原双机超时原因仍待确认。

2026-12-13 隐私屏连接排查。Windows Sunshine 的相对路径以 sunshine.exe 旁的 config 为基准。运行 `node scripts/test-annotation.mjs engines/Moonlight/Moonlight.exe` 可增加独立助手进程的回环测试，使用临时证书，无需个人配对。阶段日志见 [隐私屏保护方案](隐私屏保护方案.md)。

2026-12-13 隐私屏操作与连接修正复用标注的配对 TLS 和端口。控制端在悬浮球「安全」页内开关，隐私屏默认关闭，由已配对的当前接受控制连接申请。被控端的标注窗口不可用时可单独保留隐私屏通信。原生实现位于 `third-party/moonlight-extension/llprivacyscreen.cpp`，壁纸位于 `component-tools/privacy-wallpapers`。操作、硬件边界和待验项见 [隐私屏保护方案](隐私屏保护方案.md)。

2026-12-12 本机 0.1.18 自动屏幕配置修正版：用户报告原屏 2K／240 Hz 却分配为 1080p／60 Hz，并要求 Windows 显示缩放倍率一致。修正高刷新率被拒绝后直接跳到 1080p 的路径：优先保留原分辨率，在同分辨率内尝试 60／30 Hz；旧已加载模式也优先选同分辨率，安装前声明原模式及同分辨率兼容模式，驱动启动采用原分辨率的兼容刷新率。延后恢复时优先使用安装前布局，避免被临时镜像／1080p 缓存覆盖。读取并缓存实体屏有效 DPI，虚拟输出应用相同绝对缩放倍率并读回；仅修改准确虚拟输出，不写全局或实体屏 DPI，Windows 拒绝或无法读取时保留画面并显示未确认。修正在 `fix/virtual-display-profile`，公开 `main`／`v0.1.18` 和附件保持已发布版本；原公开代码回退点为 `5e5225242dcc0164bcd7832a2c81d4aab9f35dc7`，之前开发基线继续保留；本轮盘点未找到本机 0.1.17 目录，现有旧目录不改动。新代码通过模拟及本机只读检查，用户 Win10／4060 Ti 实际倍率和关屏仍需复测，不能沿用先前“基本可用”反馈宣称此修正版已验收。完整构建／本机交付见 `validation/0.1.18-display-profile-fix.json`，Data／配置／DPAPI／配对保留。

2026-12-12 0.1.18 已按用户「功能基本可用」的反馈合并到 `main` 并公开发布 GitHub。`v0.1.18` 标签对应 `314d392225c6259c3fccfb2445f0656945d0f7cf`；完整 ZIP、校验文件及英文附件名的中文说明已上传，GitHub 完整资产摘要、公开下载入口及最新版本入口已核对。沿用用户刚确认的 0.1.18 EXE（SHA-256 `caec3d7d6beb959e55eb470d0c964fea9929eedc485827664adcd3354255581a`），本轮不重编或升级内核／依赖，只整理文档和干净分发包。用户未提供逐项硬件／网络／多屏／长期使用矩阵，不扩大验收结论。新 ZIP 的 1650 个文件解压／CRC／哈希一致，Data 为空；本机 437 个原有文件及原 0.1.17 的 2052 个文件哈希保持不变。旧公开 0.1.17 和标签、开发回退基线 `df1ef83073e38b3c6e30ab1e961e8869f46fbbe3`、用户 Data／配置／DPAPI／配对保留。发布后按脚本清理 `.work/package-current`。本条覆盖较早「不更新 GitHub 附件」的限制，发布回执见 `releases/0.1.18-publication.json`，原构建记录见 `validation/0.1.18-settings-auto-mode.json`。

2026-12-12 0.1.18 同版本设置与自动画质候选：虚拟屏不再提供独立分辨率／刷新率选项，按 Sunshine 所选实体输出（无指定时主屏）的最近有效快照生成自有驱动 XML；保留竖屏和小数刷新率，原屏可用时仍优先使用原采集方式。单屏像素数上限为 3840×2160，单边不超过 7680，刷新率最高 240 Hz，像素吞吐上限为 4K120；高刷新率降低刷新率，超范围或无原屏参数使用 1080p60，并显示原因。这是兼容边界，不能保证任意显卡／控制端／网络下均流畅。已在用的虚拟输出不强制重启来重载模式；记录旧／新配置哈希以恢复中断写入，用户后续编辑保留。设置分为「通用／远控／电源与屏幕／组件与存储」四页，Moonlight 增加默认开启的垂直同步，原生 INI／注册表与每次启动参数一致，旧数据兼容。共享卡片、输入、导航与短动画优化，遵循减少动态效果偏好。最新验证／本机交付见 [记录](validation/0.1.18-settings-auto-mode.json)。版本、Data／配置／配对、原 0.1.17 和开发回退基线保留，GitHub 附件不更新；用户 Win10／4060 Ti 实际关屏串流仍待验。

2026-12-12 实体屏优先候选以 [最新记录](validation/0.1.18-adaptive-display.json) 为准。用户要求初始原屏可用时保留原方法，中途关屏也自动切换；`prepare_host_virtual_display` 先调用只读 probe，状态未知保留原采集。`platform/display_observer.rs` 的隐藏消息窗口接收 GUID_CONSOLE_DISPLAY_STATE；`VirtualDisplayTopology::ProbePhysical` 过滤准确自有屏，核对原 GDI 输出和可读取的 DDC/CI 电源模式，检测本身不改拓扑。后台每 2 秒检查，连续两次不可用后保存原布局并准备虚拟屏；本轮接受控制保持虚拟至停止，复用固定 Sunshine 的拓扑变化 reinit，不重启服务／组网。DDC 不支持或超时属于未知；保留 EDID 且无电源读数的硬件按钮无法保证检测。`adaptive_display` 仅临时关闭 Sunshine 自行改变拓扑的功能，原 output_name 和配对保留；切入虚拟后更新本轮有效输出供标注和后续启动使用。

明确关闭虚拟显示器并成功保存后清除临时采集输出和 adaptive 标记。未使用虚拟屏、无恢复记录的停止流程保持原来的兼容行为，不要求停止已有 Sunshine；Sunshine 已停止时清理临时标记。

`ConfigureSunshineVpn.ps1` 对空规则名直接返回空，普通规则 ID 按服务器查询，含通配字符时保留原字面匹配；活动阻止规则按 Enabled／Direction／Action 筛选，自有验证按 Group 查询。无匹配的 ObjectNotFound 返回空，其余提供者错误继续报告。互斥等待由 40 秒改为 5 秒；Data 的 .progress 只保存阶段、mutationStarted、当前 PID。Rust 超时后先 kill／wait 确认旧助手退出，再核对该 PID 进度和 .pending 决定恢复，避免未开始修改也声称原规则恢复失败。保留原事务、规则归属及用户后续编辑校验。本轮只读查询及 14 项模拟事务通过，原机 live 应用／恢复仍待验。

`LLAnnotation::hostScreen` 通过 QNativeInterface::QWindowsScreen 的 HMONITOR 对照真实 GDI 名称，不按尺寸或主屏猜测；等待显示更新最多 3 秒，Rust 就绪等待 8 秒。原生 4 项匹配检查及 Moonlight 发布编译通过，原机标注效果待验。未来隐私屏见 [方案](隐私屏保护方案.md)；需要保持实体输出绘制壁纸，同时让 Sunshine 采集虚拟输出，并另做本地输入与远端注入隔离。本轮没有壁纸遮罩、输入锁定或完全隔离承诺。

2026-12-12 Windows 10 兼容候选以 [最新记录](validation/0.1.18-win10-virtual-display.json) 为准。用户原机 Win10／RTX 4060 Ti 重启且亮屏仍报 `monitor-not-ready`；上游 #355 的 26.12.3 Windows 10 报告与此相符，尚未拿到原机 PnP／IddCx 日志证明根因。`ConfigureVirtualDisplay.ps1::SelectDisplayPackage` 根据注册表真实系统构建，为 17134–21999 选择 `virtual-display-win10-package.json`／`VirtualDisplayDriver/Windows10` 的签名 24.12.24；22000 以上保留 26.12.3。`prepare-virtual-display.ps1` 同时重建两份输入并验证签名／目录成员；全部二进制仍在已忽略的同一目录下。`SwitchManagedPackage` 只重绑准确自有设备，先确认原 LL 注册表和配置未被后续修改，保存原布局及旧自有 INF 的哈希／归属；绑定失败保留事务，明确关闭与下一次开启可继续。原设备缺失时可重建准确实例。`VirtualDisplayDevice.Install(publishedInf)` 使用 DI_ENUMSINGLEINF 构建该设备的兼容列表并明确安装选中驱动，不采用 NULL 指针的系统最佳排名，不批量更换相同硬件 ID。错误补充真实设备问题码／NTSTATUS、系统构建和已知驱动版本。20 项兼容模拟、10 项熄屏模拟、13 项 Rust、双包签名及本机只读指定 INF 候选验证通过，本轮未实际更改本机系统驱动，原机 Windows 10 创建虚拟屏和熄屏串流仍待验。

2026-12-12 熄屏修正以 [最新记录](validation/0.1.18-monitor-off-fix.json) 为准。用户确认故障主机是实体显示器已熄屏／关闭的被控台式机。`VirtualDisplayTopology.Restore(..., explicitRestore, allowDeferred)` 仅新路径接受有效空原布局；缺失原输出且准确自有屏活动可用时返回 deferred，不应用空布局。查询错误、损坏记录、外来或不确定身份仍失败；活动路径可补足 ALL 查询的过时元数据。`CaptureWithout` 排除自有屏并重排源模式。安装等待稳定设备身份后完成绑定；无活动输出时建立 1080p60 虚拟屏，已绑定的未完成安装可继续。`originalRestoreDeferred` 保存全局原布局，正常会话结束删除本地会话记录、释放租约并保留可用虚拟屏，不设置重试阻断；用户明确关闭功能时，经运行时无串流检查，传 `disableDevice=true` 禁用精确自有设备。12 项 Rust、67 项结构、2 次生产记录写入和 10 项模拟熄屏状态验证及 Release 构建通过，本轮未更改实际驱动／屏幕布局，原台式机实际串流仍待验。

2026-12-12 虚拟显示器实际安装失败已复现并修正：`ConfigureVirtualDisplay.ps1::WriteState` 的 File.Replace 备份路径必须用 `[System.Management.Automation.Language.NullString]::Value`，PowerShell `$null` 会变成空字符串并报 87。脚本保存安全阶段／错误码到 `Data/virtual-display-last-error.json`，Rust 保留负数 SetupAPI 数字与十六进制码。安装阶段可能自动镜像，新屏加入镜像组不能当作原屏幕关系冲突；QDC_ALL_PATHS 的候选数也不能沿用活动快照 64／256 限制。真实安装、四种模式、原布局恢复和测试设备移除已通过；记录见 [同版本修正](validation/0.1.18-virtual-display-operation-fix.json)，原台式机熄屏串流仍待验。

2026-12-12 用户要求本轮版本改为 0.1.18，将内置虚拟显示器与 12-10 的悬浮菜单、标注工具栏／笔粗滑块、后台接入和启动升级提示一起纳入新版。「可回滚」指开发失败回退原实现；开发分支 `feature/virtual-display` 和 `main` 的回滚基线 `df1ef83073e38b3c6e30ab1e961e8869f46fbbe3` 保持不变。本轮源码尚未推送，公开 0.1.17 Release／标签保持原样。原 `release/LLRemote-Portable-x64-0.1.17` 完整保留；检查成功后交付 `release/LLRemote-Portable-x64-0.1.18` 和同名 ZIP／校验文件，本机新版复制原整份 Data／配置／配对，干净分发包 Data 为空。源码回退不使用 Git 覆盖忽略的个人数据。[本轮验证及交付](validation/0.1.18.json) · [驱动集成评估](虚拟显示器集成评估.md)

设置页 `VirtualDisplaySettings.vue` 默认关闭，以专用 `setVirtualDisplay` 命令保存开关／1080p或1440p／30或60 Hz。首次开启由 LL 自动注册随包的已签名驱动，界面不提供独立安装、移除或手动恢复按钮；打开设置本身不执行驱动安装。准备前校验固定包哈希、签名和目录，仅管理 LL 自己创建的设备／配置，不接管其他软件的虚拟驱动。`virtual_display.rs` 在增加显示输出前持久化原布局，接受控制期间持有跨实例租约；内部恢复失败保留记录和最后可用输出。停止接受控制后通过同一开关关闭功能，即使仍有待清理直连记录，只要 Sunshine 已停止，关闭操作也可完成内部清理；画质修改和重新开启仍受会话限制。这些内部生命周期保护与开发失败回退源码／程序分别记录。

`runtime/virtual_display.rs` 将准备／恢复接到主接受控制、IP 直连、角色切换和退出。接受控制时临时切成仅虚拟屏，实体显示器可能没有画面，电脑本身须保持运行。Sunshine 以命令行 `output_name`／`dd_configuration_option` 临时覆盖采集输出，原配置、账号和配对不改；标注使用同一有效输出。签名、前端定向检查及此前管理员安装／四种模式／恢复验证见对应记录；本次熄屏修正的代码与模拟验证见最新记录。原台式机熄屏连接和真实串流仍待复测，不能用结构／模拟验证代替。

克隆后执行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-virtual-display.ps1`，按 `component-tools/virtual-display-package.json` 重建忽略的 `component-tools/VirtualDisplayDriver`。脚本复用 `.work/virtual-display-evaluation` 中已校验的固定 ZIP，只提取 INF／CAT／DLL，验证包大小／SHA-256、单文件哈希、签名和目录成员关系，不安装驱动。用户在 LL 设置打开集成开关时由运行时自动准备随包驱动；开发工具 `scripts/test-virtual-display-native.ps1` 默认输出只读计划，可选 `-Apply` 要求已管理员运行，只验证和移除本次新建的设备，不打入产品包。安装目录的 LOCAL SERVICE 只有读／执行权限，管理员和 SYSTEM 才可写。首次内部安装允许有效空原布局；安装后缓存不含自有虚拟屏的最近原布局，停止时若实体输出仍不可用则记录延后恢复并保留可用虚拟屏，不阻断下次接受控制。开发回滚以修改前源码提交和程序为基线，正常交付继续使用标准 LLRemote 程序目录及 ZIP，保留个人 Data／配置／配对。

2026-12-12 先前源码同步按用户要求将当时的候选源码、文档和验证摘要同步到 GitHub `main`，不重新构建或打包。版本保持 0.1.17，Release 附件、发布说明与 `v0.1.17` 标签保持 2026-12-02 公开版；候选功能不能按当前公开下载包的行为描述。

2026-12-10 悬浮菜单展开时由 `controls.rs` 检查当前鼠标按下位置，外部点击经同一收起流程处理。笔粗滑块使用标注工具栏自身的临时上方区域，Win32 窗口区域限定到工具栏和滑块。选择值沿用现有笔宽命令。构建和交付见 [本轮记录](validation/0.1.17-floating-dismiss-width-slider.json)。

2026-12-10 悬浮球菜单位于 `SessionPanel.vue`，画质子页使用 `StreamQuality.vue` 保存草稿，提交单个 `SessionPatch::Quality`。Rust 一次校验和重连，Moonlight 就绪后保存设备设置。窗口比例 `windowAspect` 属于设备串流偏好，旧记录默认跟随串流。实时大小调整由 Moonlight SDL 会话线程处理，启动和返回窗口模式沿用已保存比例。`SessionAnnotationToolbar.vue` 单行显示工具图标与重连入口，提示通过悬停查看。[本轮验证](validation/0.1.17-session-menu.json)

2026-12-10 本机 0.1.17 候选中，`SessionPanel.vue` 的「画笔工具」从当前观看会话打开 `SessionAnnotationToolbar.vue`。`controls.rs` 跟踪 Moonlight 窗口并定位工具栏，`runtime.rs` 以对应会话的 IPC 回执确认开关，SDL 在开关打开时处理画笔、拖拽、右键撤销和 Esc 清空。被控端的 `monitor_incoming_control` 继续更新接入和音频状态，只有新增待确认 PIN 时走配对唤起入口。`updates.rs` 启动时读取 GitHub Releases 最新正式版并按 SemVer 比较。候选交付和验收范围见 [本轮记录](validation/0.1.17-annotation-toolbar-update-check.json)。

当前交付为 0.1.17（2026-12-02）。用户确认最终标注路由修正后的当前功能可以使用，要求完成构建后公开发布 GitHub、更新资源/说明并清理临时产物，本机同步升级。0.1.17 仅统一项目版本并重建已验收功能代码，Moonlight 与依赖保留；新 EXE 与 0.1.16 验收 EXE 不同。验收为用户反馈，未提供逐项矩阵，本轮不增加桌面/跨机运行测试。README/CHANGELOG 已整理；验证见 [0.1.17](validation/0.1.17.json)，发布回执见 [0.1.17](releases/0.1.17-publication.json)。本机新版本目录保留旧 Data/配置/DPAPI/配对；运行后由已有配置重定位机制处理受管理绝对路径。下载包 Data 为空，临时材料遵循 `.work/package-current` 清理规则。以下 0.1.16 和更早条目是实施历史。

2026-12-02 标注路由根因已由实际连接确认：用户用皎月连，Moonlight 的 `NvComputer.activeAddress` 自动选 LAN，Sunshine 视频可用，但标注助手只绑定组网 IP/接口，LAN48020 无法连接。Rust `engines/moonlight.rs::annotation_endpoint` 复用 `validate_address`，去除 IPv6 URI 方括号，通过 `LLREMOTE_ANNOTATION_ENDPOINT` 传本次 HTTP地址/端口；C++ `annotationAddress` 优先使用显式 LL 目标，非法目标失败不回退 LAN，正常原生无此变量才沿用发现地址。此值不替代证书/UUID验证，不改视频选路、不扩展被控防火墙。`annotation-test.cpp` 的真实 client/network 测试刻意设置不可达发现地址而指定可达 LL 地址，覆盖认证、回显和错证书拒绝；Rust 覆盖 IPv4/IPv6/自定义端口。本机实际 TCP 探测与交付/待验见 [记录](validation/0.1.16-annotation-route-fix.json)。

2026-12-02 悬浮球连接进度修正：`llannotation.cpp` 在 attemptPhase 区分 TCP/TLS/hello，失败信息保留到显式重试或 ready；超时不再仅 abort，没有无限初始提示的正常连接路径。`SessionPatch::Annotation action=retry` 只重建标注通道，`SessionPanel.vue` 未就绪时提供「重连标注」。生产 `LLRemoteBridge::status` 与 client 网络循环加入真实隔离回归，主 Qt 事件循环暂停时仍完成认证/就绪和笔迹回显。`annotation-test.cpp` 的 Identity/renderer 是临时边界替身，Server/client/control-pipe 使用生产代码，无个人 Sunshine/皎月连/真实桌面；SDL dummy 无可见窗口。测试复现关闭连接 heap corruption，client loop 退出先断开 socket 回调，Server 析构先停止 heartbeat/listen 并断开子 socket 回调，避免捕获状态和成员已析构后访问。对应 Moonlight/主程序与源码包更新，实际皎月连连接问题仍待用户复测。[记录](validation/0.1.16-annotation-connection-progress.json)

2026-12-02 标注脚本入口修正：Tauri/current_exe 会产生 `\\?\` 扩展路径，PowerShell 5 的 Join-Path 无法识别其 drive；此前导入在 try 外，stdout 无 JSON，所以界面只显示通用「规则调整」。`ConfigureAnnotation.ps1` 将导入和路径准备移入 try，先规整脚本目录/StateFile，再用 System.IO.Path.Combine 导入依赖。模拟测试需要绕过 PSScriptRoot，无法覆盖入口；新增 `node scripts/test-annotation-script-paths.mjs` 调用真实 PowerShell -File，在中文空格目录验证普通/扩展路径，只执行 read-only plan。规则模拟测试新增扩展 Data 路径真实文件读写和恢复，共 12 组通过。当前程序脚本已更新，用户确认启动成功/错误消失，实际规则与恢复记录可读；本轮无需重编 EXE/内核。源码、ZIP 和待验范围见 [记录](validation/0.1.16-annotation-script-path-fix.json)，双端笔迹及真实停止恢复仍待验。

2026-12-02 标注防火墙与页面跳动修正：`ConfigureAnnotation.ps1` 按选中网卡的有效网络配置检查阻止，不再让 Public 阻止误拒 Private 接口；默认 Moonlight TCP Any 阻止仅临时排除标注端口，UDP/其他端口不变，自定义/GPO 阻止拒绝修改。`AnnotationFirewallRules.ps1` 用 Data/annotation-firewall.json 和 .pending 事务记录恢复，先恢复再重读规则，后续用户端口编辑保留。Rust `AttemptGate` 抑制同配置失败的自动启动，清理失败也停止周期重试；只有成功清空错误，显式 retry_annotation_host（主窗口+管理锁）只重试标注。`AnnotationHostNotice.vue` 为协助和直连页共用重试入口。`scripts/test-annotation-firewall.ps1` 使用完全模拟的 NetSecurity，禁止把结果当 live 规则验证。本机网卡 read-only plan 为 Public/1 个端口例外；验证与交付见 [记录](validation/0.1.16-annotation-firewall-fix.json)，真实双机和 live 应用恢复待验。

2026-12-02 标注采集修正：用户报告「Windows 未能排除标注层的画面采集，标注服务未启动」。本机 Qt 原生窗口探查可成功读回 0x11，无法据此确定用户环境拒绝的具体 Windows 错误；旧代码将 API 失败直接当作标注启动失败。`PenWindow` 改为小窗口设置及读回确认，失败后恢复普通采集并选择 `captured` 模式。TLS ready 回执和会话状态携带 `renderMode`，控制端在 captured 模式不再创建原生笔迹图片，改用串流中已有笔迹；撤销/清空、缩放和输入隔离继续有效。旧系统降级到监视器保护时必须清零，未恢复则拒绝并传递数字错误码；日志保留兼容启动原因。`probe-annotation-window.mjs` 只操作自身空透明窗口，协议测试使用临时 TLS 证书，均不等于真实串流验收。[修正记录](validation/0.1.16-annotation-capture-fix.json)

2026-12-02 标注实现追加：`src-tauri/src/annotation.rs` 管理专属 Moonlight 助手，`ConfigureAnnotation.ps1` 只调整自身程序/地址/端口访问。`llannotationhost.cpp` 复用 Sunshine 本机证书和 `root.named_devices` 配对，客户端 `llannotation.cpp` 复用 `IdentityManager`，在独立 Qt 线程处理双向 TLS；主机 UUID、严格序号与服务端生成的笔迹所有者避免跨身份、重放和清除他人笔迹。`OverlayAnnotation` 原生绘制和 D3D11/DXVA2/SDL 变换统一接入，悬浮球支持画笔/六色/线宽/撤销/清空及缩放/平移/还原。观看退出、断线、显示输出变化和内部重连清除本次笔迹；不写设备偏好，不重置用户配对。两端需新包，公网增加 HTTP+31 TCP 转发。见 [使用与实现](观看模式与标注方案.md) 和 [最新验证](validation/0.1.16-annotation.json)，真实桌面/双机待验，GitHub 未更新。下方可行性评估段落保留为前一阶段历史。

2026-12-02 新增本机会话观看模式。入口在 `DevicePage.vue`「输入与声音」右侧；`SessionPanel.vue` 提供正常/观看即时切换。Rust `ConnectRequest.viewing`、`SessionSnapshot.viewing` 与 `SessionPatch::Viewing` 只属于当前会话，不写入设备画质偏好；IP 直连、补填地址/密码、失败重试和内部画质重连延续标记。`LLREMOTE_VIEWING` 在 Moonlight 启动前生效，认证 IPC 回执校验实际模式；SDL 输入事件和最终 `LiSend*` 发包双重拦截，包含计时器与剪贴板文本。观看连接临时确保悬浮球存在。见 [实现与额外功能评估](观看模式与标注方案.md) 和 [本轮验证](validation/0.1.16-viewing-mode.json)；真实双端输入隔离与全屏悬浮球仍待验，GitHub 未更新。双方可见画笔和画面浏览工具尚未实现。

最新本机修正（2026-12-02）：修复「防止电脑自动休眠」及「保持显示器常亮」状态文案中的问号，以独立初始化标记处理首次状态；修复性能窗口实时码率始终为 0，改为传递 Moonlight 带宽追踪器的实际 Mbps。已更新本机 0.1.16 release，保留 Data/config；Rust 定向测试、Moonlight C++ Release、主程序 Release 构建和便携包校验通过。桌面真实串流待用户验收，GitHub 附件未更新；细节见 [修正验证记录](validation/0.1.16-power-status-bitrate-fix.json)。

最新交付（2026-11-28）：用户确认 0.1.16 显示超时修订版可以保持不熄屏，授权同版本更新 GitHub 源码、标签对应源码及发布附件。此次使用用户确认的原 EXE，只更新文档和干净 ZIP，不重新构建或运行单元、网页、桌面或内核测试。个人 Data、配置、凭据和配对保留；锁屏、超时恢复及首次串流未提供逐项结果。最新发布及公开下载复核见 [回执](releases/0.1.16-display-publication.json)，初次发布回执与以下旧版本段落保留为历史。

适用快照：2026-11-25，当前源码、本机及公开版本为 0.1.15，已发布 GitHub v0.1.15。用户确认上一轮缩略图定位修正版功能测试通过，本次沿用验收功能代码，统一更新 npm/Tauri/Rust 与锁文件中的版本号后重新构建，不升级依赖或内核，不重新运行单元、网页、桌面或内核测试。验收来自用户且未提供逐项环境矩阵；0.1.15 重建的 EXE 与验收 EXE 字节不同。本机 release 已改为 0.1.15，399 个原有 Data、配置及其他保留文件哈希不变。最新交付、下载复核与清理结果见 [0.1.15 记录](validation/0.1.15.json) 和 [发布回执](releases/0.1.15-publication.json)，升级与附件说明见 [发布说明](releases/0.1.15.md)。用户本轮明确不用核对旧版本，仅验证 v0.1.15 的附件与标签；附件继续保留原始文件名、空 label。

本次只修改 `SavedDeviceList.vue` 的两处缩略图定位样式：容器 `position: relative`，内部 `.cover-art` 重置为 `position: static; inset: auto`。共享详情页 `.cover-art` 原先的绝对定位以整个 `saved-device-item` 为范围，导致图片遮挡整行；不要只设置图片宽高而继续继承绝对定位。列表模板中的名称、方式、识别码、备注、时间、箭头和删除按钮沿用原布局。类型检查、生产构建及生成 CSS 检查通过，未启动网页、桌面或内核；运行效果待用户验收。

0.1.15 交付已完成：三个新版附件的公开下载字节数与 SHA-256 均匹配本机文件，`.work/package-current` 已按清理脚本删除。Data 保留哈希在目录改名/程序替换前后核对通过；发布期间后来观察到账号、内核资料及 WebView2 缓存变化，未恢复或覆盖这些后续文件。该观察不属于代理启动的运行测试，原候选的待验段落作为历史保留，用户已确认修正功能通过。

最新界面要求已明确：移除「全部设备」入口和页面，保留设备资料。`DevicesPage.vue` 删除，`FavoritesPage.vue` 只负责收藏筛选、排序、搜索和共用卡片；「我的设备」仍通过 `onlineAccountDevices` 显示在线主机。桌面默认首页、登录完成、详情设备移除后的跳转改为 `/assist`，旧 `/devices` 只作兼容重定向；store 的 `onboardingPath` 与 router 初次导航检查同步更新，首次设置/登录继续可达。`SavedDeviceList.vue` 左侧用 `DeviceWallpaper.vue` 读取 `item.device.wallpaper`，宽窗口 116×76，窄窗口 96×64/88×60，圆角裁剪；默认图和资源授权沿用详情页组件，删除按钮及记录引用不变。已有测试仅移除失效的全部设备表格场景、更新旧导航引用；用例未运行。详见 [本轮记录](validation/0.1.14-navigation-thumbnails.json)。

2026-11-25 壁纸修正：皎月连目录 ID 随主机离线重启变化，未取得 Sunshine UUID 的旧在线资料无法通过原身份规则衔接新 ID。本机只读数据检查发现旧条目仍有壁纸及图片、新已确认条目没有壁纸。`Runtime::refresh` 先构造完整在线目录，再调用 `Store::merge_account_directory`。独立保存 `Device.account_host_name`，避免 Sunshine 名称、昵称或 code 来源覆盖目录名称；旧 account 条目使用原 host_name 作迁移候选。仅在目录名称唯一、旧 ID 不属于另一在线行、已有身份没有指向其他目录名称且候选 UUID 无冲突时衔接，并交给原合并函数保留资料与重绑全部历史。已保存 UUID 始终保留为连接时的预期身份；目录名称用于资料连续性，不作为已确认主机身份。同名歧义/UUID 冲突保持独立。

壁纸只存在设备资料中。在线详情、历史详情和收藏详情均通过 `DevicePage.vue` / `DeviceEditor.vue` 按当前 deviceId 读写同一资料；历史不保存独立壁纸或创建设备。识别码连接确认同一 UUID 后继续共用该资料。新增五项回归用例覆盖未确认 ID 变化、历史/收藏共享修改及恢复默认、旧重复资料衔接、同名/UUID 冲突和目录名称独立性；只做编译，不运行用例、桌面或内核。用户随后自行测试并确认功能正常，未提供逐项矩阵，授权更新同版本 GitHub。详见 [壁纸重连修正记录](validation/0.1.14-wallpaper-reconnect.json)。保留个人 Data、配置、配对；不得将用户一般反馈扩展为自动化或全部环境通过。

0.1.14 角色切换位于 `src-tauri/src/runtime/role_switch.rs`，作为 runtime 子模块保存逻辑会话暂停记录及仅存在内存中的清零凭据。`automaticRoleSwitch` 默认 false。地址在连接前检查；同账号地址只能连接后确认时，结束本次客户端组网并在同一会话中重建一次。`resolve_role_switch` 仅允许主窗口针对当前待确认会话作决定，批准后持久化选项，拒绝不暂停本机服务。前端弹窗在 `RoleSwitchDialog.vue`，固定描述由 `src/role-switch.ts` 与设置页共用。

恢复仅从真实结束及清理完成处调度。至少等待 3 秒后核对相同会话 ID、终止阶段、`changing=false`、无 Moonlight 子进程和皎月连客户端连接、账号相同、手动操作代数未变化。画质等内部重连保持原 ID 和暂停记录，`update_session`/`kill_stream` 不调度恢复。停止失败保留进程句柄；恢复失败保留记录，8 秒后重试。手动停止、退出撤销恢复，始终接受控制的后台恢复也受暂停记录约束。性能卡片按 `controls.rs` 的原始客户区定位，悬浮球继续使用已有可见区域边界。见 [0.1.14 记录](validation/0.1.14.json)。

0.1.13：壁纸经 `wallpaper_path` 校验后按文件授予资源访问权限，解决 Windows 下保存后读取 403；`storage.rs::read_wallpaper` 对预览和保存统一限制 5 MB。设备编辑器验证成功才更新图片草稿，默认关闭到托盘（已有明确保存的选择不覆盖），共享画质组件数值步长 1 Mbps。新便携包单独输出，0.1.12 保留。用户指定后续运行测试自行完成，本次结果见 [0.1.13 记录](validation/0.1.13.json)。

用户确认原 0.1.13 功能测试通过后，要求恢复默认/更换图片并保存时删除旧自定义壁纸。`Store::edit_device` 先持久化新记录，再删除已无设备引用的旧副本；保存失败保留旧记录并清理未提交的新导入，删除失败尝试恢复原设置。仅处理 `Data/wallpapers` 下直接存放的 PNG/JPEG/WebP，检查实际路径，默认 SVG 和来源文件不删。用户要求保持 0.1.13 版本号；最终发布包使用 `package.ps1 -OutputRoot .work/github-release-0.1.13` 独立生成，保留本机已使用的同版本目录及 ZIP。

用户随后明确要求替换本机 0.1.13：更新程序和 ZIP，保留 Data、根目录 config 及其他本机配置；替换前程序文件与 ZIP 在 `.work` 单独备份，用户数据逐文件核对不变。0.1.12 继续原样保留。下载包从独立干净目录制作，不能把已运行的本机目录直接压缩上传。

源码仓库应包含哪些文件、哪些原生资源需要在克隆后补齐，见 [Git 上传清单](Git上传清单.md) 和 [当前上传文件列表](Git上传文件列表.txt)。

当前版本为 0.1.16，包含应用内签到、可自定义快捷键和 IP 直连。用户确认局域网直连可用，公网尚待实测，显示器熄屏及与 UU 同时控制的黑屏列为已知问题。此次公开交付沿用现有 Windows EXE，更新对应源码与发布资料。[0.1.16 说明](releases/0.1.16.md) · [构建记录](validation/0.1.16-shortcuts.json)

2026-11-28 用户复测确认 `SetThreadExecutionState` 定期刷新后仍会按时熄屏。`PowerManager` 保留持续系统与显示请求，`platform/display_power.rs` 将启用时活动计划的 `VIDEOIDLE`、`VIDEOCONLOCK` 的接电和电池超时临时设为零，重新应用并读回。关闭或退出时只恢复仍为零的原值，保留中途调整为其他时长的设置。机器注册表记录用于中断恢复。Windows 拒绝应用时显示错误码，组策略保持有效。单独开启防休眠时只使用系统电源请求。用户随后确认可以保持不熄屏并授权同版本发布；锁屏、恢复原超时及 Sunshine 首次画面尚无逐项实测结果。[显示超时修订记录](validation/0.1.16-display-timeouts.json)

2026-11-28 用户报告局域网直连在管理员运行时仍报防火墙操作失败。直连脚本按 Windows 规则所需格式处理 Sunshine 程序路径，检查当前网卡的入站与本机规则策略，读回独立的 TCP 和 UDP 规则。失败后只清理自身规则，提示保留失败步骤及 Windows 状态码。台式机熄屏后首次串流黑屏的根因待实机定位，先核对 Windows 用户会话、Sunshine 活动显示输出和「保持显示器常亮」设置。[本轮记录](validation/0.1.16-lan-fix.json)

同日将 `delete_history_entry` 与 `delete_device` 分开。历史页按记录 ID 单条删除，兼容旧资料生成的历史卡片，删除最后一条后也会隐藏该卡片。设备资料及 `last_connected_at` 保留，新连接会产生新记录。整台设备删除入口位于收藏页，旧文档中的历史页整机删除仅作为 0.1.14 实现记录。

快捷键设置保存在 `Preferences.shortcuts`。旧版偏好缺失此字段会采用默认组合。主界面通过 `trigger_shortcut` 执行动作，LL 管理的 Moonlight 会话由 SDL 键盘处理捕获组合。断开和本机常亮只上报固定动作，LL 按串流进程及会话 ID 核对来源。会话内更新通过原认证 IPC 应用，普通 Moonlight 窗口继续使用原生键位。[快捷键交付记录](validation/0.1.16-shortcuts.json)

## 1. 十分钟了解项目

2026-11-24 用户明确反馈「目前测试没有问题」并授权 GitHub 发布。保留各实现阶段的待验记录作为历史，当前用户结论见 `validation/0.1.14.json`；不要把用户一般反馈扩大为逐项测试矩阵全部通过。本次不改程序、不重测，用验收的同一 EXE 制作空 Data 发布包，附 [修复与 Data 升级说明](releases/0.1.14.md)。升级提醒面向下载用户：保存整个旧 Data 后复制到新版，同机同 Windows 用户无需重新配置；当前个人 Data 留在本机，不打入 Git 或 Release。

最新追加的收藏/历史列表由 `SavedDeviceList.vue` 共用卡片渲染，无主机状态，悬停/键盘聚焦出现删除按钮，按钮独立于详情链接，点击不进入详情或弹确认。`HistoryPage.vue` 仅展示能按 deviceId 找到当前资料的历史，失去资料的历史不计入列表/数量；收藏详情 `/favorites/device/:id` 可返回收藏并保留搜索。

`Store::remove_device` 现在硬删除目标设备、收藏及该 ID 的全部历史。私有 `write_atomic(..., false)` 先更新已清理的 devices.bak，再替换 devices.json，两处均不包含删除记录，其他正常保存仍沿用原备份规则。只清理确属本账号目标身份且无其他设备/账号引用的连接授权，以及 `obsolete_wallpaper` 已校验的无引用自定义图；不清理默认图、来源文件、其他设备或独立内核原生配对。用户 Data 本轮不实际执行删除，应用内点击才触发。

`delete_device` 保留主窗口及会话门闩权限，加管理锁，删除前仅在缓存连接确认匹配目标时断开其客户端组网。设置同步遇到已删除设备会撤销旧绑定，不再让后续 snapshot 失败。清理失败返回错误并刷新显示真实保存结果，不报虚假成功。仍不运行单测、桌面或内核测试，用户负责运行验收。
0.1.14 追加连接记录页面：`MainSidebar.vue` 与普通 `DevicesPage.vue` 共用 store 的 `onlineAccountDevices`，仅取后端 `accountOnline === true` 且已认证的当前账号设备。不能用历史 `source` 或 `networkConnected` 判断目录成员：同账号主机可能保存过识别码，合并后 `source` 为 code。`Runtime::refresh` 每次清除旧 `account_online`，仅对新 `pclist` 在线行的合并结果标记 true；刷新失败/未登录清除标记，`snapshot` 还核对登录状态。`Device.account_online` 跳过反序列化，磁盘旧在线状态不会在启动时生效。

`/history` 由 `HistoryPage.vue` 按时间解析值倒序显示现有历史，列表卡片显示名称、连接方式、识别码和时间，不显示主机状态。无详细历史条目的旧识别码/已有连接资料在内存中补充展示，不创建重复历史条目；没有连接时间时标记「时间未记录」并排在末尾，不使用导入时间代替连接时间。详情 `/history/record/:id` 按历史 ID 查记录，再按其当前 deviceId 查资料，保持合并后引用有效；旧资料详情为 `/history/device/:id`。历史引用的设备已删除时不在列表显示；直接打开旧详情链接仍可返回，不猜测或重新创建设备。旧 `/history/:deviceId` 重定向为全局列表的设备筛选。

`DevicePage.vue` 复用原桌面、设置、快速启动布局，记录详情隐藏主机状态，返回时保留列表搜索/筛选。星标收藏直接使用原受限 `edit_device` 保存，仅切换 favorite，保留名字、备注和壁纸；收藏成功变黄并提示，取消可撤销。编辑弹窗收藏项移除。`App.vue` 对历史详情解析实际设备 ID，保证画质/输入设置仍作用于该设备。运行测试由用户完成，不能将编译或资源校验写作列表、收藏或原回归已经实测通过。

0.1.14 原候选用户验收反馈失败：旧 Data 内 Sunshine 六个绝对路径指向 0.1.12，验证账号会创建旧目录；全屏连接看不到悬浮球，本机日志记录性能窗口和控制窗口创建失败，但旧日志没有底层错误。修正版 `SunshineAdapter::new` 在非外部服务模式下先执行 `rebase_managed_config`，仅更新上述 LL 管理路径到当前 Data，再解析账号/证书位置；不删除或移动账号、配对，不改外部 Sunshine 服务配置。现有旧目录可能含用户资料，不能擅自清理。

修正版 `controls.rs` 的会话窗口继承主窗口配置，通过 `with_webview` 在界面线程复用主窗口已有 WebView2 环境创建，保留实际 Tauri 错误。串流成功先恢复 Moonlight 前台并创建/定位悬浮球，随后按开关创建性能窗口；性能监测默认 false，关闭时不创建，开启时由命令延迟创建。悬浮窗口等最终版本已有用户当前测试无问题反馈，未提供全屏叠加的逐项结果，也未证明旧失败的底层原因。用户追加要求新连接默认窗口：`connect_attempt` 仅对新连接启动参数设置 `windowed`，不修改 `update_session` 的内部重连参数，因此会话内主动选全屏后调画质保持全屏。见同版本修正记录，未运行单测或应用/内核测试。

先阅读 [项目总结](项目总结.md)，了解产品和三个内核分工，再看 [版本演进记录](版本演进记录.md) 的版本总表与 0.1.9—0.1.12。然后打开 `package.json`、`src/bridge.ts`、`src/stores/app.ts`、`src-tauri/src/commands.rs` 和 `src-tauri/src/runtime.rs`，把“界面操作如何变成原生行为”串起来。

遇到连接问题，继续阅读 [连接流程与组网地址](连接流程与组网地址.md)；遇到 Wintun 错误，先读 [故障排查](虚拟网卡创建故障排查.md) 和当前错误日志。完整 V1.3 方案适合按修改主题查阅，不必首次接手就读取所有历史清理清单、SDK 文件和构建缓存。

理解当前行为时优先结合用户最新确认、当前代码与配置、对应版本验证记录。旧方案与历史文档帮助解释原因；同一个文档中的旧版本段落不能直接当作 0.1.12 的运行规则。

## 2. 代码地图

| 修改主题 | 首先查看 | 需要一起检查的部分 |
| --- | --- | --- |
| 主窗口、导航、首次 PIN 弹窗 | `src/App.vue`、`src/router.ts` | `src/pages/`、`src/components/`、路由和配对测试 |
| 接受控制与分享信息 | `src/pages/AssistPage.vue`、`src/local-share.ts` | `src/stores/app.ts`、`commands.rs`、`runtime.rs`、输入保持测试 |
| 前端状态和后台刷新 | `src/stores/app.ts` | `src/types.ts`、`src/bridge.ts`，账号切换和迟到结果 |
| 前后端接口 | `src/bridge.ts`、`src-tauri/src/commands.rs` | `src/types.ts`、Rust `model.rs`、`lib.rs` 的命令注册、窗口权限 |
| 连接、取消、重连、后台接受控制与退出 | `src-tauri/src/runtime.rs` | `engines/` 适配层、取消令牌、操作锁和组件生命周期 |
| 皎月连协议、地址、Wintun 状态 | `src-tauri/src/engines/nat.rs` | `component-tools/EngineHost.cpp`、`GetPeerAddress.ps1`、引擎清单 |
| IP 直连 | `src/pages/DirectPage.vue`、`src-tauri/src/runtime/direct.rs` | `runtime.rs` 的公共串流阶段、`ConfigureSunshineDirect.ps1`、历史和收藏重连 |
| 官网签到 | `src-tauri/src/signin.rs` | `signin_status.rs`、`signin-login.js`、`signin-submit.js`、`src/stores/app.ts` |
| Sunshine 账号、配置、配对、服务 | `src-tauri/src/engines/sunshine.rs` | `sunshine_service.rs`、`commands.rs`、中文路径与证书处理 |
| 防火墙 | `component-tools/ConfigureSunshineVpn.ps1` | Rust 调用及警告/错误分离、Apply/Reapply/Restore 原生证据 |
| Moonlight 配置和串流 | `engines/moonlight.rs`、`engines/moonlight_preferences.rs` | `third-party/moonlight-extension/`、`scripts/build-moonlight.mjs` |
| 悬浮球、DPI、窗口跟随 | `src-tauri/src/controls.rs` | `src/pages/SessionPanel.vue`、`SessionPerformance.vue`、Moonlight SDL 事件 |
| Windows 权限、自启动、防休眠、路径 | `src-tauri/src/platform.rs`、`main.rs` | `windows-app.manifest`、`lib.rs`、`runtime.rs` |
| 配置、设备去重、账号隔离、凭据 | `src-tauri/src/storage.rs`、`model.rs` | `domain.ts`、迁移/备份/DPAPI 测试 |
| 被控端声音处理 | `src-tauri/src/host_audio.rs` | 运行状态和退出恢复 |
| 打包与资源 | `scripts/package.ps1`、Tauri 配置 | `engines/manifest.json`、`runtimes/`、`notices/`、资源校验脚本 |

表中未写完整前缀的 Rust 文件均位于 `src-tauri/src/`。CSS 主要位于 `src/styles.css`、`src/app.css` 和组件内；参考设计在 `docs/LL远程-界面草图-V1.3.html` 及配套 CSS/JS 中。

网页预览使用 `src/preview.ts`，桌面通过 Tauri 调用真实后端。不要用预览设备或模拟指标去解释实际登录、组网和串流状态。

开发版的顶部栏、账号页和服务到期提示共用 `open_signin`。仅在用户点击后使用与当前已登录皎月连账号相符的凭据，通过官网表单的 HTTPS 端点登录。独立的无痕签到窗口没有应用命令权限，官网签到页加载后触发一次官方按钮，由官网处理滑块和显示结果。自动登录失败或凭据不可用时可以在同一窗口手动登录；LL 账号退出或重新登录后关闭原签到窗口。前端生产构建、Windows 调试构建及本地脚本模拟检查通过，真实账号签到待验收。

用户随后确认一键签到功能正常。2026-11-27 起由用户打开的官方签到窗口读取「服务到期时间」和「下次可签到时间」，按北京时间解析并在个人 Data 按账号保存 `signin.json`。`get_signin_status` 读取本机记录，启动和账号切换不发起官网登录。面板用到期时间减系统时间显示剩余服务时长；没有日期时按到期处理，黄色按钮可进入官网读取。已读取的服务到期时间提前两小时触发黄色提醒。成功续期后按官网页面更新本机日期。

同日修正「我的设备」与在线设备详情偶尔显示旧昵称或 Sunshine 名称的问题。目录刷新后显示 `account_host_name`，并在其下方单独显示备注。备注随已保存的设备身份保留，主机名或目录 ID 变化时继续按原有身份匹配规则衔接。历史、收藏及设备编辑器保留本机 `display_name`。主机名与目录 ID 同时变化且 Sunshine 身份未确认时，保留原设备备注，待身份确认后衔接。

0.1.16 包含 2026-11-26 加入的公网和局域网 IP 直连。直连会话通过 `connect_direct` 启动，仅对指定 IP 探测 Sunshine，随后复用配对与串流。取消、失败、会话结束和断开时跳过皎月连组网清理。直连资料按当前设备资料范围保存，使用独立的设备身份匹配，避免覆盖已有组网地址。被控端直连与皎月连接受控制需先关闭当前模式再切换。直连防火墙脚本只管理本功能创建的 Sunshine 规则，关闭和退出按标记清理。局域网、公网与原皎月连流程的运行验收由用户执行。[用法与边界](连接流程与组网地址.md#ip-直连)

## 3. 数据和运行模式

| 模式 | 数据位置 | 如何识别 |
| --- | --- | --- |
| 便携版 | EXE 旁的 `Data/` | `portable.flag` 或 `--portable` |
| 非便携版 | `%LOCALAPPDATA%/LLRemote` | 没有便携标记时按当前用户目录保存 |
| Debug 隔离测试 | `LLREMOTE_TEST_DATA` 指定的位置 | 只在 Debug 构建生效，Release 不能依赖它隔离数据 |
| WebView2 | 当前应用数据目录内的 `WebView2/` | 主程序设置浏览器缓存位置，使用系统共享运行时 |

便携 Data 内还包含各内核配置、设备/历史数据、日志、壁纸和加密凭据。具体文件路径以 `runtime.rs`、`storage.rs` 和运行日志为准。账号密码与历史连接密码由 Windows DPAPI 保存，普通 JSON 保存凭据引用；更换电脑或 Windows 用户后通常需要重新认证。

在读日志或制作报告时，不输出密码、PIN、令牌、私钥和完整账号配置。清理、升级或打包时保留用户 Data、根目录 `config` 和已有配对；程序/ZIP 的临时备份按 11-25 新规则在交付完成后删除。故障日志应保留数值错误码和时间线，避免把中文显示乱码误当成数值证据。

## 4. 开发环境与常用命令

需要 Windows x64、Node.js 24、Rust stable MSVC、Windows SDK、Visual Studio C++ Build Tools 和系统 WebView2。Moonlight 还依赖 `.tools/Qt/6.12.0/msvc2022_64` 与 jom；Python 脚本使用本机 Python，PE 处理/校验需要 `pefile`。

在项目根目录运行：

```powershell
npm run check
npm run build
npm test
```

现有工作区保留了 `node_modules`。在新环境缺少依赖时执行 `npm ci`；不要仅为接手项目升级 Node、Rust、Qt、第三方内核或依赖版本。

仅查看界面时：

```powershell
npm run dev
```

需要真实桌面功能时：

```powershell
npm run desktop
```

网页预览不执行真实远控。桌面进程涉及本机配置、登录及服务；调试前明确数据目录，尤其是“始终接受控制”可能在启动时使用已有凭据开启服务。Rust/Tauri 包装脚本会寻找当前用户 Cargo 与 VS 工具链，不需要手工修改全局 PATH。

按修改范围选择验证：

```powershell
npm run test:ui
npm run rust:check
npm run rust:test
```

Playwright 需要可用的浏览器依赖。Rust 原生测试中存在显式忽略的场景；标准 `rust:test` 不能证明这些场景已执行。编译缓存已清理，首次 Rust/Moonlight 构建耗时会增加。

## 5. 当前测试基线

2026-11-23 清理后的前端生产构建和 0.1.12 便携包资源校验通过。最近一次 `npm test` 是 **31 通过、3 失败，另有 7 次未处理异常**，不是全绿。

`tests/unit/device-order.test.ts` 与 `tests/unit/pairing.test.ts` 的 bridge 替身没有提供 `listenOperationError`，而 `app.init()` 已调用它；配对断言仍预期空名称，当前 `App.vue` 默认使用 `roth` 并要求设备名。相关文件在清理前后未变。先核对当前产品行为、同步测试，再区分新增修改造成的失败；不要为通过旧断言恢复过时的产品行为。

0.1.11 的 34/16/54 项测试通过记录是历史证据，不能写成 0.1.12 这次全部通过。清理后的原始结果见 [validation.json](cleanup-history/2026-11-23/validation.json)。

## 6. 修改后端和接口时的注意点

新增或改动命令时，同时检查前端类型、`bridge.ts`、Rust 参数/模型、`commands.rs`、`lib.rs` 命令注册及 `src-tauri/capabilities/`。主窗口、会话控制窗口和性能窗口权限不同；保持原生端的窗口标签校验，敏感操作不能仅依赖前端隐藏按钮。

状态由后端确认。组网已连接、Sunshine 可达、PIN 已确认、Moonlight 已配对和真实桌面已渲染是不同阶段。保留取消、超时、认证失效与重试分支，不把进程启动或 WebSocket 成功当作桌面已可用。

后台刷新、账号切换与接受控制涉及并发。操作取得锁后重新读取偏好；旧请求不能覆盖新账号或用户刚刚关闭的状态。停止未完成的启动必须真正请求内核停止并等待确认，不能只清除本地变量。停止失败要保留可再次处理的状态。

## 7. 网络、权限和内核中的关键约束

| 约束 | 修改时需要保留的行为 |
| --- | --- |
| 本机/对端 IP | `conpc` 第 4 项和部分设备回包尾部 IP 是客户端本机地址；同账号优先查询 `pcinfo`，识别码连接保留对方组网地址输入 |
| 主机身份 | 已保存地址重连时核对 Sunshine UUID；地址变化或 UUID 冲突不能误合并不同电脑 |
| PIN 与证书 | 首配必须完成真实握手和落盘；Qt OpenSSL TLS 插件与 Moonlight 退出前保存不可省略 |
| 账号状态 | Sunshine 账号已设置与 LL 持有可用于 PIN 管理的凭据分开处理，不因缺少管理凭据重新阻止皎月连登录 |
| 页面密码 | 皎月连页面访问密码与连接密码分别处理，格式错误不误报为对端认证失效，后台刷新不清空输入 |
| 防火墙 | 按实际 Sunshine 路径、接口、IP、端口匹配生效规则，写入后回读；退出/停止与后台写规则串行化 |
| 防火墙失败 | 当前版本单独提示警告，保持已启动服务；不能恢复 0.1.7/0.1.8 的关键启动门禁行为 |
| Windows 权限 | 主程序使用 `requireAdministrator`，网络宿主继承权限；旧文档中的“主程序普通权限”属于历史实现 |
| DLL 与 ABI | 主程序 x64，皎月连宿主 x86；原 `cdecl Run(int port)` 和原 Go DLL 参数解析须保持，路径使用规定环境变量 |
| Wintun 日志接入 | 宿主按固定 SDK 身份、哈希和内存布局校验后接入日志；升级内核必须重新验证，不直接沿用内存偏移 |
| 原生诊断 | Rust 核对 PID、操作开始时间和阶段；旧错误或清理阶段日志不能冒充本次网卡创建失败 |
| Moonlight 管理 | 管道限定当前用户，请求校验令牌和 PID；窗口/鼠标操作交给原 SDL 会话线程 |
| 会话指标 | 从真实 VIDEO_STATS 读取，有渲染帧才标为就绪；断开本次串流默认保留远端主机应用 |

Windows 自动 Block 规则可能覆盖 Allow 规则。不要用关闭整个防火墙、删除所有阻止规则或全网卡重置替代定位。0.1.6 的 Wintun 修复只针对已确认的旧离线设备冲突；遇到新故障时先收集证据，不能直接套用删除设备步骤。

组件退出需要区分 LL 创建、当前复用和其他程序拥有的进程及会话，遵守当前生命周期策略。不要凭进程名称批量结束 Sunshine、Moonlight 或皎月连，也不要卸载驱动来清理测试。

## 8. 正确构建和交付

日常运行入口为 `release/LLRemote-Portable-x64-0.1.18/LLRemote.exe`，11-25 壁纸修正的 EXE 和 ZIP 已同步到 release；用户无需从 `.work` 启动。release 的实际使用目录包含个人 Data，所以干净打包脚本拒绝直接覆盖该输出目录；这项检查只约束打包，不限制运行程序。用户 11-25 新规定：release 以外的临时交付目录、ZIP 和程序备份在编译/包校验完成并同步 release 后删除，GitHub 上传材料在上传后删除，不等待功能验收、不长期保留旧副本。旧目录不再写入，现状与本轮清理见 [目录与备份盘点](0.1.14目录与备份盘点.md)。

已保留内核和宿主、只改 LL 代码时，可执行：

```powershell
node scripts/tauri.mjs build --no-bundle --config src-tauri/tauri.release.conf.json
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -Portable -OutputRoot .work/package-current
python scripts/verify-bundle.py .work/package-current/LLRemote-Portable-x64-0.1.18 --reference . --require-clean-data
```

示例校验路径对应当前版本；升级后换成新版本目录。`package.ps1` 从 `package.json` 读取版本，直接使用 `src-tauri/target/release/LLRemote.exe` 等资源，要求扩展清单和 UTF-8 Sunshine 标记正确。先构建再打包，避免把旧 EXE 当作新改动交付。

同版本本机目录已经运行过时，使用 `-OutputRoot .work/package-current` 生成独立干净目录；不要复用早期任务目录。先校验并把最终 EXE/ZIP/校验文件同步回 release，保存验证及发布回执到当前 docs，然后运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/clean-delivery.ps1 -TemporaryPaths .work/package-current -Execute` 删除临时输出。需要 GitHub 上传时，在上传确认成功后执行该清理。最终包与源码提交对应；功能测试来自用户确认与定向文件回归，不能扩展为跨电脑或干净系统全部通过。

打包脚本生成完整便携目录，不会自动刷新同名 ZIP。需要压缩交付时，另行生成 ZIP，解压到隔离目录并验证；交付包 Data 必须为空，运行资源不能含用户配置、日志或私钥。同名输出已有用户 Data 时脚本会拒绝覆盖，应保留原目录并使用明确的新输出，不能删除用户数据绕过检查。

公开 ZIP 放在 GitHub Releases。已运行过的包可能重新包含 Data、根目录 config 和浏览器缓存，即使 component-manifest 仍写着 cleanData:true 也需要检查实际归档。本机原 0.1.12 ZIP 已保留，公开下载使用去除个人数据、修正中文文件名并完成校验的副本。

新版本同步 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 及相应锁文件中的项目版本、README、CHANGELOG 和该版本验收记录。检查生成 EXE、目录、ZIP、版本与校验记录属于同一次最终构建。

确实需要重新准备内核或重建扩展时，按以下顺序：

```powershell
# 从本机内核样本重新复制资源，会覆盖修改过的内核，应确认需要后执行。
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-engines.ps1 -NativeRoot E:\kongping
python scripts/prepare-sunshine-unicode.py
node scripts/build-engine-host.mjs
node scripts/build-moonlight.mjs
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/prepare-runtime.ps1
python scripts/prepare-sources.py
```

`E:\kongping` 是开发资源来源，可通过参数替换；正式应用不依赖这个本机路径。`prepare-engines.ps1` 应在扩展构建和 Sunshine UTF-8 修改之前执行。修改第三方扩展后更新对应源码包和清单，保持交付程序与源码材料一致。

当前使用系统 Evergreen WebView2。旧 `src-tauri/runtimes/WebView2` 仍在工作区，属于保留的历史资源，不需要再次打进当前便携包。Sunshine UTF-8 清单改动使其成为未签名修改版，不能宣称仍由上游原签名覆盖。

## 9. 实机验证与工作区保护

资源校验可直接读取现有包；启动类验证会创建进程、数据及服务，先查看脚本的测试范围、隔离方式和退出清理逻辑。Release 隔离不要依赖 `LLREMOTE_TEST_DATA`。在运行新包前，从托盘完全退出旧 LL 实例，单实例或旧宿主占用端口可能干扰结果。

常见脚本：

| 脚本 | 作用和范围 |
| --- | --- |
| `verify-bundle.py` | 依赖、清单和资源比对；不证明实际远控成功 |
| `smoke-packaged.mjs` | 隔离数据的完整包启动验证 |
| `smoke-onboarding.mjs` | 首用流程；部分皎月连行为使用本机协议测试服务 |
| `smoke-native.mjs` | 原生桌面探测，先阅读其目录和进程处理 |
| `probe-host.mjs`、`probe-moonlight.mjs` | 独立内核接口/扩展探测 |
| `workspace-inventory.py` | 工作区大小盘点，不跟随目录联接 |
| `clean-workspace.ps1` | 默认预览清理计划；旧计划必须重新审核后才能执行 |

保留 `release`、Data、配置、源码、依赖、`.tools`、`third-party`、`engines`、`runtimes`、`notices` 和原始诊断证据。删除目录前解析绝对路径并确认在目标工作区内，目录联接只删除联接本身，不递归访问目标。

当前工作区已初始化 Git，主分支为 `main`，远程仓库为 `https://github.com/chuanK6/LL-Remote.git`。修改前检查 `git status`、现有文件和用户变更，保持可审阅的差异；被忽略的用户 Data、内核及本机证据不由 Git 保护，需要另行保留。

## 10. 交付一次修改时应留下什么

说明具体触发问题、最终行为、改动入口、实际执行的验证和待验场景。按“源码检查、单元测试、网页交互、本机原生、真实环回、双电脑实机、干净系统”记录范围，并注明使用真实组件还是协议测试服务。

与版本有关的结果写到 `docs/validation/<版本>.json`，用户提供的实测结论写明其来源及环境，不补写未提供的成功场景。更新 CHANGELOG 和 [版本演进记录](版本演进记录.md)，涉及架构、数据或打包入口时同时更新本指南。

## 11. 可以直接发给其他 AI 的接手提示

```text
请接手当前工作区的 LL远程项目。当前源码/交付为 0.1.17，用户已确认标注路由修正后的功能可用并授权公开发布、本机升级和清理。最新构建、包校验、个人 Data 保留及发布结果见 docs/validation/0.1.17.json 和 docs/releases/0.1.17-publication.json。0.1.17 仅统一版本号重建已验收功能代码，内核/依赖保留，未补写未提供的逐项验收。旧版本记录保留为历史。
先阅读 AGENTS.md、docs/项目总结.md、docs/AI接手指南.md 和 docs/版本演进记录.md，
再查看 package.json、src/bridge.ts、src/stores/app.ts、src-tauri/src/commands.rs、
src-tauri/src/runtime.rs 和本次任务相关模块。

项目是 Windows x64 的 Tauri 2 + Vue 3 + TypeScript + Rust 应用，
集成皎月连 v1.06、Sunshine 和带 LL 扩展的 Moonlight，皎月连宿主为 x86。
请沿用现有架构，保护用户 Data、DPAPI 凭据、配对证书和正在使用的服务。
网页预览与真实桌面功能分别验证；当前使用系统 Evergreen WebView2。

最新前端单测有已记录的失败，先核对基线，不能引用历史通过数量当作当前测试结果。
修改完成后说明触发问题、最终行为、验证范围及待验事项；按需要更新版本和交接文档。

本次需要你完成的任务：<在这里填写具体功能、问题及复现步骤>。
```
