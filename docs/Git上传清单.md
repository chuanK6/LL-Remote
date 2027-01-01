# Git 范围与开发环境恢复

仓库：https://github.com/chuanK6/LL-Remote.git，主分支 `main`。当前工程版本 0.1.28。文件规则以 [.gitignore](../.gitignore) 为准，忽略表示留在本机，不等于删除。

## 文件范围

| 入 Git | 留在本机 |
| --- | --- |
| `src/`、Rust 与 C++ 源码、LL Moonlight 扩展 | Data、config、凭据、私钥、本机环境配置 |
| 工程配置、capabilities、图标、锁文件 | node_modules、dist、target、gen、SDK、工具链 |
| 维护中的测试、构建／准备／校验脚本 | 实际内核、驱动输入、第三方大份源码、DLL／EXE |
| 文档、设计稿、截图、验证与发布回执 | release、生成 ZIP、日志、原始采样与本机全量盘点 |
| 许可证、固定 manifest 与资源说明 | notices/sources 中生成的源码 ZIP |

不使用 `git add -f` 绕过排除规则。安装 EXE、便携 ZIP 和每个附件的 SHA-256 文件通过 GitHub Releases 分发。许可证保留在运行包的 licenses，GPL 对应源码作为匹配版本的 LLRemote-Sources ZIP 在同一下载处提供。皎月连专有资源单独管理。

## 恢复顺序

1. 阅读 [AGENTS](../AGENTS.md) 和 [AI 接手指南](AI接手指南.md)。准备 Node.js 24、Rust MSVC、VS C++ Build Tools、Windows SDK、系统 WebView2；Python PE 工具需要 pefile。
2. `npm ci`，然后 `npm run check`、`npm run build`，可先开发网页。
3. 准备 Qt 6.12.0 MSVC x64、jom 和固定 Moonlight v6.2.0 上游／依赖到 `third-party/sources/moonlight`；准备 Sunshine 与皎月连资源。`prepare-engines.ps1 -NativeRoot` 指向自己的资源目录，默认 `E:\kongping`。
4. 按接手指南准备内核、应用 Sunshine UTF-8 修改、编译 x86 宿主及 LL Moonlight 扩展，准备 MSVC 运行库、驱动输入和对应源码归档。
5. 准备 NSIS 3 Unicode 以及 Python 3.11+、Pillow 和 pefile。运行 `npm run package:windows` 在 `.work/package-current` 打包，在独立的测试环境执行 `npm run test:installer`，校验后同步 release。

`prepare-engines.ps1` 不下载完整 Moonlight 上游，`prepare-sources.py` 只生成已准备源码的归档。只克隆源码不能直接打包完整桌面应用。

`prepare-virtual-display.ps1` 按两份固定 manifest 校验并准备 Windows 11 26.12.3、Windows 10 24.12.24 驱动，不安装或改布局。实际资源写入被忽略的 `component-tools/VirtualDisplayDriver/`，由 LL 集成开关自动准备系统设备。

## 提交检查

```powershell
git status --short --untracked-files=all
git status --short --ignored
git add --dry-run .
git diff --stat
```

以实时 Git 清单为准，不维护逐文件上传快照。检查源码、文档、锁文件和许可证，同时排除数据、内核、SDK 与生成包；已跟踪文件不会因新增 .gitignore 自动取消跟踪。

本机历史诊断及清理原始资料保存在 `.work/documentation-evidence/`，不入 Git；正式验证和发布回执留在 docs。变更资源来源、恢复顺序或交付方式时同步本文件及 .gitignore。
