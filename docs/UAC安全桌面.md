# UAC 安全桌面采集

LL 管理的 Sunshine 通过临时 LocalSystem 服务在当前用户会话采集，使用 Desktop Duplication；目标是支持 Windows UAC 安全桌面。原 Data、配对与虚拟屏配置保留。

服务由主程序按会话生命周期创建和清理，确认 SYSTEM SID、会话与所有者；主程序异常退出时清理本轮进程。仅管理准确属于 LL 的服务，不批量结束外部 Sunshine。

启动 Sunshine 前规整盘符／UNC／Windows 扩展资源路径，避免 `D3DCompileFromFile` 的相对 include 失败。主程序入口在 `src-tauri/src/capture_service.rs`，与 Sunshine 适配和退出恢复一起维护。

用户于 2026-12-13 确认 v6 修复完成，同版本 0.1.19 沿用该 EXE 更新源码与附件，未重编或重跑功能测试。临时服务、SID、会话、异常退出和路径检查有本机记录；实际 UAC 画面、点击、双机恢复与完整 Win10／11 矩阵不能扩展为全部通过。

详见 [0.1.19 说明](releases/0.1.19.md)、[v5／v6 与修订记录](validation/0.1.19-history.json)、[发布回执](releases/0.1.19-uac-publication.json)。这些历史候选中的待验项与后续用户确认分别保留。
