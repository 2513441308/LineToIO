# UI 基础层改造草案（当前阶段）

- 状态：已确认，实施中
- 日期：2026-12-19
- 分支：`feat/font-picker`
- 基线提交：`f098d57`
- 关联规范：`docs/proposals/2026-12-18-ui-consistency.md`

## 现状与证据

当前工作区已有未提交改动，涉及：

- `crates/ui/src/ui_diagnostics.rs`
- `crates/ui/src/style_editor.rs`
- `crates/ui/src/style_controls.rs`
- `crates/ui/src/ui_style.rs`
- `crates/ui/src/app.rs`
- `.gitignore`

已完成的阶段成果：

- 布局诊断基础：`NodeKind`、`LayoutNode`、每帧 `begin_frame`/`record`/`audit_frame`，覆盖越界、同级重叠、文字越界、滚动区与页脚重叠、滚动条覆盖内容、重复逻辑文字绘制等规则。
- 属性面板布局：外框固定宽度、标题固定、中间独立滚动、非覆盖式滚动条、应用/取消固定页脚。
- 字体候选列表与属性面板滚动视口的尺寸约束调整。

未完成项：

- `Card::show_geometry` 只调用了 `frame.begin(ui)`，尚未调用 `prepared.end(ui)`，卡片背景、边框和阴影可能没有真正绘制。
- UI Text 与 Canvas Text 仍共用 `TextRenderer`，没有独立语义入口。
- 粗体仍同时叠加字距和多方向偏移，存在重复合成。
- 文字编辑态由 `TextEdit` 绘制正文后，又调用 `TextRenderer::paint_overlay`，存在重复绘制。

## 已确认目标与顺序

1. 修复 `Card::show_geometry` 的绘制结束问题。
2. 拆分 UI 文字与 Canvas 文字入口。
3. 统一粗体渲染策略。
4. 消除编辑态文字重复绘制。

每项完成后立即记录修改文件、修改内容、行为差异、测试命令和结果。

## 范围与边界

- 不修改文档数据模型和文件格式。
- 不修改无关画布功能。
- 不删除、不重置已有工作区改动。
- 不读取、不修改、不提交 `.codex/`。
- 只运行必要定向测试；不做默认全量回归。

## 验收

- 属性面板、字体候选列表、固定页脚和最小窗口相关定向测试通过。
- 布局诊断负向测试通过。
- UI/Canvas 文字入口职责清晰，测量与绘制使用同一布局结果。
- 粗体只有一套明确策略，不重复合成。
- 编辑态没有正常文字与编辑器正文重复叠画。
- 实际启动最新构建并核对进程路径、构建版本和用户场景。
