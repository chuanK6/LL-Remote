# 第三方组件说明

| 组件 | 固定版本 | 许可与源码 |
| --- | --- | --- |
| Moonlight | v6.2.0 + LL 管理扩展 | GPLv3；`Moonlight-GPLv3.txt`；独立源码附件中的 `sources/Moonlight-v6.2.0-LLRemote.zip` |
| Sunshine | v2026.1214.917 | GPLv3；`Sunshine-GPLv3.txt`；独立源码附件中的 `sources/Sunshine-v2026.1214.917.zip` |
| Virtual Display Driver（可选） | 26.12.3 x64 | MIT；`VirtualDisplayDriver-LICENSE.txt`；源码 https://github.com/VirtualDrivers/Virtual-Display-Driver/tree/26.12.3 。随包签名驱动由用户明确安装，输入及哈希见 `component-tools/virtual-display-package.json` |
| 皎月连 | natpierce-win-v1.06 | 专有软件；官网 https://www.natpierce.cn/ ，本机开发产物不得被视为供应商的公开再分发授权 |
| Qt | 6.12.0 | Moonlight 原 Qt 内核，GPL/LGPL；保留 SDK 随附许可，源码 https://download.qt.io/archive/qt/6.12/6.12.0/ |
| Microsoft WebView2 | 系统 Evergreen WebView2，便携包不含运行时 | 微软 WebView2 分发条款；下载来源 https://developer.microsoft.com/en-us/microsoft-edge/webview2 |
| Microsoft Visual C++ Runtime | 本机 MSVC 14.52 x64 | Visual Studio 随附 app-local 可再分发运行库；随包提供 DLL，不注册独立启动入口 |

Moonlight 的修改包括管理入口、会话 IPC、输入处理、音量、性能监测、标注、隐私屏和远控共享。对应修改文件和构建脚本包含在源码包中；原串流协议、编解码及设置界面沿用上游。

运行包的 README 和组件清单标明匹配的 LLRemote-Sources-<版本>[-vN].zip 文件名。公开分发时，在程序下载处同时提供该源码附件，并保持可访问。许可证及版权声明位于运行包的 licenses 目录。

上游依赖构建脚本与版本来源：https://github.com/moonlight-stream/moonlight-qt-deps/tree/v19 。FFmpeg、SDL、Opus、OpenSSL、libplacebo 等仍受各自许可约束。本轮交付为本机开发验证产物；公开发布前，需核对专有内核的再分发授权及全部依赖的对应源码提供要求。
