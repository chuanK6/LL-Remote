# LL远程工作区约定

## 当前基线

- Windows x64；Tauri 2、Vue 3、TypeScript、Rust。皎月连负责组网，Sunshine 负责被控端，带 LL 扩展的 Moonlight 负责控制端；皎月连 C++ 宿主为 x86。
- 主分支 `main`；仓库 https://github.com/chuanK6/LL-Remote.git。修改前检查 `git status`，保留已有用户变更。
- 最新正式版 **0.1.28 同版本修订**（北京时间 2027-01-02），支持升级详情、安装版在线更新和重启应用。首发用户需手动覆盖一次。原标签保留，修订主程序源码见发布说明。
- 本机入口 `release/LLRemote-Portable-x64-0.1.28/LLRemote.exe` 保留首发及其 Data 与 config，修订安装包为 `release/LLRemote-Setup-x64-0.1.28.exe`，修订便携包为 `release/LLRemote-Portable-x64-0.1.28.zip`。
- 本版[发布说明](docs/releases/0.1.28.md)、[验证记录](docs/validation/0.1.28.json)、[修订回执](docs/releases/0.1.28-publication-r1.json)和[试用记录](docs/validation/0.1.28-history.json)分别维护。历史验收不能代替本次验证。

## 开发入口

先读 [README](README.md) 和 [AI 接手指南](docs/AI接手指南.md)，按任务查阅[文档索引](docs/README.md)。主要入口：`src/bridge.ts`、`src/stores/app.ts`、`src-tauri/src/commands.rs`、`src-tauri/src/runtime.rs`。

- 按改动选择 `npm run check`、`npm run build`、`npm test`、`npm run test:ui`、`npm run rust:check`、`npm run rust:test`；不因接手而重建全部内核或升级依赖。
- 网页预览、模拟协议、Qt 离屏、本机原生和双机实测分别记录；进程启动或通道就绪不能证明桌面可用。管理员主程序、Win10／4060 Ti、多屏及真实双机的未验场景继续按对应记录保留。
- 修改接口时同步前端类型、bridge、Rust 模型、命令注册与窗口权限。状态以原生端确认为准，保留取消、超时、重试和账号切换隔离。

## 必须保留的行为

- 保留用户 Data、根目录 config、DPAPI 凭据、配对、已有服务和原始诊断证据；忽略文件不能通过 Git 恢复。不输出密码、PIN、令牌或私钥。
- 组网成功与 Sunshine 授权分开处理，保留 UUID／证书校验。同名或编号复用不能直接认定为同一主机；单一同名在线项优先使用最近成功配置，多项同名分别显示。每账号最多保留 60 条历史。
- 默认开启剪贴板与文件传输；观看模式和断线停止共享。隐私屏、虚拟显示器默认关闭；壁纸模式保留光标，实体屏可能显示开始菜单和任务栏。
- 主程序请求管理员权限，使用系统 Evergreen WebView2。只管理准确属于 LL 的进程、网卡、驱动和规则；不按名称批量结束内核，不批量重置网络。
- 防火墙修改按程序、接口、地址、端口匹配并回读，保留事务恢复和用户后续编辑；恢复冲突不阻止退出。显示恢复保留最后可用输出，不接管其他显示设备。

## 构建、交付与清理

- 便携目录及 ZIP 基名为 `LLRemote-Portable-x64-<版本>`，安装 EXE 基名为 `LLRemote-Setup-x64-<版本>`。试用包依次用 `v1`、`v2` 等，程序版本独立。保留旧正式包和公开标签。
- `npm run package:windows` 先构建，再在 `.work/package-current/` 生成干净包。用 `npm run test:installer` 独立验证后同步到 `release/`。本机升级保留整份 Data、config 和配对。分发 ZIP 仅有空 Data，安装 EXE 不带便携标记或个人资料。安装版资料在 `%LOCALAPPDATA%\LLRemote`，卸载默认保留。
- 运行包不含仓库 `docs` 和 `notices`；许可证与版权声明保留在 `licenses`，对应源码单独交付 `LLRemote-Sources-<版本>[-vN].zip`。公开分发在程序下载处同时提供匹配源码；仓库文档与原源码归档继续保留。
- 临时交付目录、ZIP、替换前程序备份在同步 release 后清理，无需等待功能验收；专用上传材料在上传成功后清理。使用 `scripts/clean-delivery.ps1`，不向早期 `fix-*`、`history-*` 等目录写新包。
- 删除前核对绝对路径、目录联接、用户资料与运行进程；不删除整个 `.work/`、`src-tauri/target/`、源码、SDK、依赖或内核输入来代替清理副本。
- 源码、文档、脚本、锁文件和许可证可入 Git；数据、SDK、内核、缓存和生成包留在本机，不用 `git add -f` 绕过排除规则。详见 [Git 与环境恢复](docs/Git上传清单.md)。

## 文档维护

本文件只保留有效约定与当前基线，不追加版本流水账。产品变化写 [CHANGELOG](CHANGELOG.md)，正式验证写 `docs/validation/<版本>.json`，发布回执写 `docs/releases/`；同版本试用记录合并为 `<版本>-history.json`。架构和操作说明更新对应主题文档，避免多份交接材料重复维护。
