# 架构文档

本目录存放经过代码核验的系统架构说明，不替代 `docs/proposals/` 的待确认设计草案。

- `system-architecture.md`：LineToIO 系统架构（主体基于 `b35119d` 基线核验，并已同步反向吸附实现注记），包含 crate 职责、依赖关系、启动与每帧流程、UI/Engine/Document 数据流、命令/历史/事务机制、渲染边界、现状与建议对照及历史文档审计建议。该文保留 `b35119d` 基线快照的历史对照内容；反向吸附第一版已完成 Doc `outline_proximity`、Engine `TranslateShapeAndSnap`/规划校验、UI `ShapeDragDraft` 及真实 GUI 验收，当前实现见 [设计提案](../proposals/2026-12-20-arrow-reverse-snap.md) 与 [变更记录](../changes/2026-12-20-arrow-reverse-snap.md)。
- 架构图中的约定：实线表示当前代码已存在的结构；`b35119d` 基线保留的虚线或「建议·未实现」标注仅代表当时快照，不适用于已完成的反向吸附实现；对应现状段落已注明已实现。
- 本目录文档随架构变更同步维护；新增架构图或文档时在本 README 登记。
