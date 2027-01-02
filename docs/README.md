# 文档索引

当前正式版 **0.1.28**，包含安装版和便携版。[下载和升级](../README.md) · [工作区规则](../AGENTS.md) · [更新日志](../CHANGELOG.md)

## 常用资料

| 资料 | 用途 |
| --- | --- |
| [项目概览](项目总结.md) | 产品、组件分工、核心流程与当前交付 |
| [开发与接手指南](AI接手指南.md) | 代码地图、命令、数据和生命周期约束 |
| [Git 与环境恢复](Git上传清单.md) | 文件范围、固定资源和新环境恢复 |
| [连接流程与地址](连接流程与组网地址.md) | 组网、IP 直连、配对与规则 |
| [Wintun 故障排查](虚拟网卡创建故障排查.md) | 已确认的网卡冲突、错误码与定向修复 |
| [观看与标注](观看模式与标注方案.md) | 输入隔离、画笔、缩放、TLS 与规则 |
| [虚拟显示器](虚拟显示器集成评估.md) | 驱动归属、自动画质、DPI、切换与恢复 |
| [隐私屏](隐私屏保护方案.md) | 壁纸／关屏、紧急解除与通道日志 |
| [UAC 安全桌面](UAC安全桌面.md) | 临时采集服务、路径及验证边界 |
| [界面规范](UI体验升级.md) | 窗口、键盘、长文本和历史视觉检查 |
| [设计说明](LL远程-软件方案.md) | 原产品目标与架构决策 |
| [V1.3 交互草图](LL远程-界面草图-V1.3.html)／[原始 DOCX](LL远程-软件方案-V1.3.docx) | 历史设计参考 |

## 正式版本与证据

| 版本 | 发布说明 | 正式验证 |
| --- | --- | --- |
| 0.1.28 | [安装版、便携版与在线更新](releases/0.1.28.md) | [验证](validation/0.1.28.json) · [此前试用记录](validation/0.1.27-history.json) · [首发回执](releases/0.1.28-publication.json) · [在线更新试用](validation/0.1.28-history.json) · [修订回执](releases/0.1.28-publication-r1.json) |
| 0.1.27 | [说明与 v1–v16 汇总](releases/0.1.27.md) | [验证](validation/0.1.27.json) · [发布回执](releases/0.1.27-publication.json) |
| 0.1.26 | [说明](releases/0.1.26.md) | [验证](validation/0.1.26.json) · [试用记录](validation/0.1.26-history.json) · [发布回执](releases/0.1.26-publication.json) |
| 0.1.25 | [说明](releases/0.1.25.md) | [验证](validation/0.1.25.json) · [试用记录](validation/0.1.25-history.json) · [修订回执](releases/0.1.25-publication-r1.json) |
| 0.1.24 | [说明](releases/0.1.24.md) | [验证](validation/0.1.24.json) |
| 0.1.23 | [说明](releases/0.1.23.md) | [验证](validation/0.1.23.json) |
| 0.1.22 | [说明](releases/0.1.22.md) | [验证](validation/0.1.22.json) |
| 0.1.21 | [说明](releases/0.1.21.md) | [验证](validation/0.1.21.json) |
| 0.1.20 | [说明](releases/0.1.20.md) | [验证](validation/0.1.20.json) |
| 0.1.19 | [说明](releases/0.1.19.md) | [验证](validation/0.1.19.json) |
| 0.1.18 | [说明](releases/0.1.18.md) | [验证](validation/0.1.18.json) |
| 0.1.17 | [说明](releases/0.1.17.md) | [验证](validation/0.1.17.json) |
| 0.1.16 | [说明](releases/0.1.16.md) | [验证](validation/0.1.16.json) |
| 0.1.15 | [说明](releases/0.1.15.md) | [验证](validation/0.1.15.json) |
| 0.1.14 | [说明](releases/0.1.14.md) | [验证](validation/0.1.14.json) |
| 0.1.13 | [说明](releases/0.1.13.md) | [验证](validation/0.1.13.json) |
| 0.1.12 | [说明](releases/0.1.12.md) | [验证](validation/0.1.12.json) |

正式发布回执保留在 `releases/*-publication*.json`，包含提交、附件和校验事实，原内容不改写。0.1.3–0.1.11 正式验证保留在 validation，早期变化见 CHANGELOG。

同版本修正、试用和交付记录按版本合并为 `validation/0.1.<版本>-history.json`；[早期验证与清理摘要](validation/legacy-history.json)、[历史发布准备](releases/preparation-history.json)单独合并。JSON 的 `records` 以原仓库路径为键，原对象内容、成功／失败和未验结论完整保留。旧路径在回执或原记录中属于当时的引用，现可按该键查合集，也可用 Git 历史恢复原文件。

## 维护方式

- AGENTS 只保留有效约定与当前基线；主题指南只描述操作和实现，不再重复追加版本日志。
- 新版本更新 CHANGELOG、对应发布说明、正式验证与发布回执；同版本细节加入 history，保留记录名和验证范围。
- 旧“当前任务”、版本演进、开发验收及逐文件上传清单已并入上述入口；过期候选说明不单独维护。
- 2026-12-19 整理时，本机旧清理快照和原始诊断移到 `.work/documentation-evidence/`，不随源码或软件分发。早期一次性排版、清理及重复测试脚本已移除；当前 tests 与原生回归继续保留。
- 本次仓库文档由 179 份整理为 86 份，81 份历史记录完整合并。71 项单元测试、类型检查、文档链接和打包文档复制校验通过；22 份正式验证与 18 份发布回执内容未变。
