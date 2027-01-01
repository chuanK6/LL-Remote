# Moonlight 管理扩展

`--ll-audio-outputs` 在创建 Qt 窗口前通过 SDL 枚举本机播放设备，输出 UTF-8 JSON 名称列表。空的 `LLREMOTE_AUDIO_DEVICE` 跟随系统，指定设备时按原名打开。

「被控端静音运行」默认开启，对应 `--no-audio-on-host`。关闭时沿用 `--audio-on-host`，控制端还会在已认证辅助通道的 hello 中传递 `hostAudio`。只有一个活动串流和唯一就绪的控制端明确请求播放时，被控端 LL 才会解除自己施加的额外静音。切换该选项需要短暂重连。

`LLREMOTE_SHORTCUTS` 和已认证的 `shortcuts` 更新使用相同的按键映射。SDL 会话线程处理鼠标捕获，其他已绑定操作通过 `LLREMOTE_SHORTCUT` 事件交给 LL 校验并执行。观看模式下仍可使用本地快捷键，键盘输入继续隔离。运行 `node scripts/test-annotation.mjs engines/Moonlight/Moonlight.exe` 可验证快捷键重绑定及被控端播放请求的生效与撤销。

2026-12-15 控制端 v10 在已认证的 `status` 请求中接收 `payload.performance`。开关变化和指标更新触发 SDL 事件，在会话线程生成独立的 `OverlayPerformance` 纹理。D3D11、DXVA2 和 SDL 将它绘制在画面右下角。关闭时只清空此纹理。性能监测不创建 Windows 顶层窗口。运行 `node scripts/test-annotation.mjs` 可检查开关、透明边缘、指标更新及与标注的隔离。

2026-12-10 窗口比例可通过 `windowAspect` 请求在 SDL 会话线程调整。所选比例由 LL 保存并在启动时通过 `LLREMOTE_WINDOW_ASPECT` 传入。窗口模式继续使用原 Window/Fullscreen 路径，返回窗口时按已有比例和屏幕工作区域调整大小。

2026-12-10 `annotationToolbar` 管理观看工具开关，`status.annotation.toolbarOpen` 返回实际状态。打开后按选定工具处理左键画笔或平移、滚轮缩放和右键撤销。Esc 清空当前笔迹。关闭时释放指针并停用工具，笔迹与缩放继续随本次观看会话显示。SDL dummy 与隔离 TLS 回归覆盖快捷键、关闭及模式切换。

2026-12-02 标注选路：`LLREMOTE_ANNOTATION_ENDPOINT` 为 Rust 校验后传入的 JSON（address/httpPort），客户端优先沿用 LL 本次目标，即使 NvComputer 自动发现另一 LAN 地址。非法显式值拒绝，缺少该变量时保留原生发现地址；证书 DER 与 UUID 校验保持，服务端绑定/防火墙及普通视频路由不改变。隔离生产 client 测试使用不同发现/指定地址验证认证、笔迹回显和错证书拒绝。

2026-12-02 增加 `llannotation*` 双方标注模块、`--ll-annotation-host` 被控端助手及 `OverlayAnnotation` 原生叠加。复用 Sunshine/Moonlight 证书双向 TLS，监听串流 HTTP+31 TCP 端口；服务端分配笔迹所有者并校验主机 UUID、启用配对及递增序号。标注不是 `LiSendPenEvent` 操作输入，观看发送器继续阻断所有 OS 输入。三个 Windows 渲染路径共用缩放/裁剪状态，QImage笔迹纹理限制尺寸及更新频率。`node scripts/test-annotation.mjs` 运行临时证书/回环 TLS、所有者隔离、撤销/清空、撤销配对和几何测试，不运行个人内核或桌面窗口。使用与待验见 [说明](../../docs/观看模式与标注方案.md)。

固定上游：v6.2.0，提交 `de2467e433821664cdd2224aad8c89a625be1ad9`。使用原 Qt 6 / C++ 工具链，原串流协议与编解码不作替换。

运行 `node scripts/build-moonlight.mjs` 会应用版本检查补丁、构建并将完整程序与 Qt 资源部署到 `engines/Moonlight`。构建使用 `no_batch` 与正确的清单路径转义，支持当前包含空格的工作区。

新增 `--ll-settings` 直达原 SettingsView。`LLREMOTE_MOONLIGHT_DATA_DIR` 可指定独立内核数据目录；不设置时继续使用原注册表 / 原便携配置。LL 检测到已有 Moonlight 主机时复用其现有配置和配对。

命名管道名称由 `LLREMOTE_PIPE_NAME` 指定，访问 ACL 使用 `QLocalServer::UserAccessOption`，每个请求校验随机会话令牌，Rust 再核对服务端 PID。主界面管理命令与悬浮窗口命令另由 Rust 检查窗口标签。

画质变化由 Rust 传递完整快照并短暂重连，退出本次串流不结束主机应用。鼠标及窗口变化通过 SDL 自定义事件交给原会话线程；音量作用于本次 Moonlight 进程的 Windows 音频会话。

`LLREMOTE_VIEWING=1` 在启动前禁用向主机的操作输入；`apply` 的 `viewing` patch 即时切换，状态回执包含 `viewingSupported` 和 `viewing`。`llremoteinputgate.h` 用共享锁覆盖 SDL 事件和触摸/手柄计时器的最终发送，`input-viewing.cpp.inc` 在切换时释放旧输入、停用计时器并解除捕获。`node scripts/test-moonlight-input.mjs` 使用替身发送器验证普通/观看/恢复和并发发送隔离，不启动真实内核。

2026-12-02 标注连接状态增加 `phase`（preparing/tcp/tls/hello/ready/failed/idle），10 秒超时显示固定原因，自动尝试保留上次失败；annotation/retry 只重连标注。`node scripts/test-annotation.mjs` 除认证/序号/所有者等服务端验证，还包含生产 client 与 LLRemoteBridge 状态管道、主 Qt 事件循环暂停、笔迹回显、模式/连接循环、拒绝端口和 TLS 超时。只在临时 TLS 与 SDL dummy 中运行，不使用个人身份、真实 Sunshine/皎月连或桌面。client loop 退出和 Server 析构均先断开 socket 回调，防止访问已析构捕获状态。真实双机仍需验收。

性能数据来自原 VIDEO_STATS，约一秒发布。只有收到实际渲染帧，才向 LL 返回会话已就绪；未串流时不会产生模拟指标。独占全屏叠加、多屏拖动、输入隔离等仍需后续双端验收。
