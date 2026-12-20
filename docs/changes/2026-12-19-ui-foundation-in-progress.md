# UI 基础层改造变更记录（进行中）

- 日期：2026-12-19
- 分支：`feat/font-picker`
- 基线提交：`f098d57`
- 关联草案：[UI 基础层改造草案（当前阶段）](../proposals/2026-12-19-ui-foundation-stage.md)
- 状态：实施中，未提交

## 当前工作区差异

当前未提交改动文件：

- `crates/ui/src/ui_diagnostics.rs`
- `crates/ui/src/style_editor.rs`
- `crates/ui/src/style_controls.rs`
- `crates/ui/src/fonts.rs`
- `crates/ui/src/text_editor.rs`
- `crates/ui/src/ui_style.rs`
- `crates/ui/src/app.rs`
- `.gitignore`

`.codex/` 仍为未跟踪目录，本记录不读取、不修改、不提交。

## 已完成内容

### 1. 布局诊断与负向测试

已在 `crates/ui/src/ui_diagnostics.rs` 建立：

- `NodeKind`：普通布局控件、文字内容、装饰、浮层、交互区域、滚动视口、滚动条。
- `LayoutNode`：记录 `allocated`、`content`、`actual`、`clip`，以及逻辑文字 ID、绘制所有者、绘制用途。
- 每帧 `begin_frame`、`record`、`audit_frame`。
- 越界、同级普通布局控件重叠、文字越界、滚动区与页脚重叠、滚动条覆盖内容、重复逻辑文字绘制等规则。
- 浮层、装饰和交互区域不参与普通同级重叠误报。

上一轮已记录的负向测试名称：

- `overlap_and_oversized_panel_are_reported`
- `child_actual_outside_allocated_is_reported`
- `sibling_layout_controls_overlap_is_reported`
- `text_actual_outside_content_is_reported`
- `scroll_viewport_overlapping_footer_is_reported`
- `scrollbar_overlapping_content_is_reported`
- `duplicate_logical_text_paint_is_reported`
- `floating_and_decoration_nodes_do_not_trigger_normal_overlap`

### 2. 属性面板统一布局与固定页脚

已完成：

- 全局滚动条改为非覆盖式 `ScrollStyle::solid()`。
- `Card` 增加高度、几何结果和 `show_geometry`。
- 属性面板固定宽度 `216`，标题区、滚动视口和页脚分区管理。
- 中间内容使用独立 `ScrollArea`，预留滚动条宽度。
- 应用/取消固定在滚动区之外。
- 字体候选列表使用独立最大矩形，避免被外层滚动内容截断。
- 多处控件宽度改为 `ui.available_width()`，减少硬编码面板宽度。

上一轮已记录的定向验证：

```powershell
cargo test --locked -p lineto-ui font_picker_lives_in_panel_and_applies_only_the_selected_target -- --nocapture
cargo test --locked -p lineto-ui property_footer_remains_visible_at_minimum_window_size -- --nocapture
cargo test --locked -p lineto-ui ui_diagnostics::tests -- --nocapture
cargo check --locked -p lineto-ui --tests
```

上一轮记录结果：上述定向测试通过，`cargo check` 通过，但仍有未使用项警告（`NodeKind::Interaction`、`LayoutAudit::clear`、`Card::max_height`、`Card::scrollable`）。

### 3. `Card::show_geometry` 绘制结束修复（本轮完成）

- `crates/ui/src/ui_style.rs` 的 `Card::show_geometry` 现在保留 `frame.begin(ui)` 返回的 `Prepared`，在 `prepared.content_ui` 上设置裁剪与尺寸后调用 `prepared.end(ui)`，再返回 `(InnerResponse, geometry)`。卡片背景、边框、阴影和占位由此真正绘制。
- 本轮定向验证：
  - `cargo test --locked -p lineto-ui font_picker_lives_in_panel_and_applies_only_the_selected_target -- --nocapture`：1 通过。
  - `cargo test --locked -p lineto-ui property_footer_remains_visible_at_minimum_window_size -- --nocapture`：1 通过。
  - `cargo test --locked -p lineto-ui ui_diagnostics::tests -- --nocapture`：8 通过。
- 测试日志中出现真实布局告警（尚未处理，待下一阶段定位）：属性面板实际宽 254.2、最大到 260.0，超过期望 248.0，并伴随 `property_panel` 实际区域超出分配区域。

### 4. 文字入口拆分、统一粗体与编辑态去重（本轮完成）

- `crates/ui/src/fonts.rs`：
  - 删除旧 `TextRenderer`，拆分为两个语义入口：`UiText`（字族、像素字号、颜色，不读取文档字号/画布缩放/对齐）与 `CanvasText`（文档 `Style`、`zoom`、`TextRun`、对齐与分段字体）。两者共用 `font_id_for`/`font_id` 与排版绘制核心。
  - 粗体只保留一套“同色微偏移叠画”策略，删除 `extra_letter_spacing` 字距合成；`bold_strength`、`bold_offsets` 改为只依赖像素字号。
  - 新增 `CanvasText::paint_runs`：基础字形只绘制一次，再对粗体区间补 4 个偏移；混合字重通过 `bold_mask` 布局把非目标区间设为透明，避免重复绘制正常文字。`CanvasText::paint_bold_runs` 供编辑器在 `TextEdit` 已画基础字形后只补粗体。
  - 测量与绘制使用同一 `layout_canvas` 结果。
- `crates/ui/src/style_controls.rs`：字体选择器当前字体名、候选行、常规/粗体按钮预览改用 `UiText`，不再构造文档 `Style` 复用文档入口；截断测量与绘制使用同一 galley。
- `crates/ui/src/text_editor.rs`：
  - `show_at` 的 layouter 改用 `CanvasText::layout_runs`，与成品文字排版一致。
  - 删除“仅粗体时调用 `TextRenderer::paint_overlay`”的旧路径，改为 `CanvasText::paint_bold_runs`：常规字重不追加任何绘制，粗体只补偏移，不重复绘制正文；分段粗体按区间遮罩补画。`paint_suspended` 现在也带 `text_runs` 绘制。
  - 保留 `paint`/`paint_runs` 薄封装委托 `CanvasText`，`canvas.rs` 调用点无需改签名。
- 行为差异：粗体不再带有额外字距；UI 字体预览不再随文档字号/缩放/对齐变化；编辑态常规文字不再有重复叠画，混合字体/字号的分段粗体在编辑态和成品态使用同一策略。
- 定向验证（全部通过）：
  - `cargo test --locked -p lineto-ui fonts::tests -- --nocapture`：9 通过（含新增 `assert_eq!(regular_count, 1)`、`mixed_text_runs_only_overlay_bold_spans`）。
  - `cargo test --locked -p lineto-ui text_editor::tests -- --nocapture`：11 通过（属 `canvas::text_editor::tests`，含 `inline_editor_bold_paint_adds_visible_overlay_compared_to_regular`、`editing_and_final_layout_match_at_multiple_zoom_and_alignment_values`）。
  - `cargo test --locked -p lineto-ui font_picker_lives_in_panel_and_applies_only_the_selected_target -- --nocapture`：1 通过。
  - `cargo test --locked -p lineto-ui property_footer_remains_visible_at_minimum_window_size -- --nocapture`：1 通过。
  - `cargo test --locked -p lineto-ui ui_diagnostics::tests -- --nocapture`：8 通过。
  - `cargo check --locked -p lineto-ui`：通过，仅剩既有未使用项警告（`NodeKind::Interaction`、`LayoutNode::text`、`LayoutAudit::clear`、`check_layout`、`Card::max_height`/`scrollable`）。
- 未关联发现：运行全量 `cargo test --locked -p lineto-ui` 时，`app_tests.rs:1337` 的 `shared_button_scales_down_on_press_and_returns_to_rest` 循环重复赋值 `workspace_frame` 输出，丢弃未处理的 `TexturesDelta`，触发 epaint 断言；该测试不经过本轮文字入口改动，尚未确认基线状态，本轮未修改该测试文件，待单独处理。其余 84 项通过。

## 尚未完成

### 5. 实际运行验收

尚未启动最新构建进行窗口级复测，尚未核对运行进程可执行文件路径和构建版本。

## 本轮记录边界

本轮仅更新文档和 `AGENTS.md`，未修改业务代码，未重新运行测试；以上测试结论来自上一轮已有记录，用户场景仍待验。
