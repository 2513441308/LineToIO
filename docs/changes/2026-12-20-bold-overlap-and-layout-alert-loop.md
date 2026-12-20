# 实际变更 · 粗体重叠与布局告警循环修复

## 日期、版本、基线和原有改动

- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`f098d57`
- 关联草案：[粗体重叠与布局告警循环修复草案](../proposals/2026-12-20-bold-overlap-and-layout-alert-loop.md)
- 原有未提交改动：UI 基础层改造批次（`crates/ui/src` 多个文件、`.gitignore`、`AGENTS.md`、docs）继续保持，不重置。

## 关联问题、方案与确认范围

- 问题一：粗体通过整段文字 4 向偏移叠画实现，偏移相对 14px 细笔画过大且无字距补偿，出现平行重影和邻字重叠。
- 问题二：布局告警每帧打印且每帧刷新 `file_notice` 时间戳，与 `file_notice_bar` 的 100ms 定时重绘形成无限循环；另有两处横向固定宽度把滚动内容撑出面板，以及页脚按态缓存高度。
- 用户确认范围：先草案并记录错误 → 修复两项 → 补充 `.tmp` 临时数据与日志规范 → 定向测试与 release 复验。

## 实际文件、行为前后和原因

1. 粗体字库按需加载（`crates/ui/src/fonts.rs`）
   - 新增 `bold_font_file`（微软雅黑 → `msyhbd.ttc`，等线 → `Dengb.ttf`）、`bold_family_key`、`real_bold_ready`、`font_id_for_weight`。
   - `FontLoader` 新增 `bold_choices/loaded_bold/failed_bold` 与 `request_bold`；粗体面不作为首屏读取，只有请求粗体时排队后台加载，复用原有「一次一个任务」队列。
   - `CanvasText::paint_runs`、`paint_bold_runs`、`layout_canvas`、`UiText::layout/paint` 在真实粗体就绪后切到粗体 family 且不再叠画；未就绪或该字族无粗体文件时走降级叠画。
   - 降级叠画强度从 `px×0.09`（下限 1.2）降为 `px×0.05`（下限 0.5，上限 2.2），并加 `extra_letter_spacing = 强度×0.6` 的字距补偿，消除细笔画分裂成多条平行重影与邻字压边。
   - 调用方适配：`style_controls.rs` 传字重与字族；`style_editor.rs` 的 `draft_font` 返回 `(FontFamily, FontWeight)`；`app.rs` 对元素、草稿、原位编辑样式在粗体时调用 `request_bold`。
2. 布局告警循环（`crates/ui/src/ui_diagnostics.rs`、`crates/ui/src/app.rs`）
   - `audit_layout` 收集本帧告警内容，与 `ctx.data` 中上次打印签名比对，只在变化时 `eprintln!`。
   - `app.rs` 新增 `layout_warning_shown`，仅当告警内容变化时才写入 `file_notice` 时间戳；同告警不再每帧续期，`file_notice_bar` 的 100ms 定时重绘会随 3 秒过期自然停止。
3. 面板横向溢出（`crates/ui/src/style_controls.rs`、`crates/ui/src/color_picker.rs`）
   - 字号快捷按钮、对齐按钮改为按 `ui.available_width()` 平分宽度；颜色行 5 个预设色块 + 自定义色块按可用宽度计算边长（`color_picker::swatch` 增加 `size` 参数）。此前固定 40/66 宽和固定 28 色块使滚动内容宽 214/208，大于视口宽（216 − 滚动条宽），把面板撑宽 1~9pt。
4. 临时数据与日志规范（`AGENTS.md`、`.gitignore`）
   - 新增「临时数据与日志规范」章节：统一写入 `h:\LineToIO\.tmp`，不散落、不提交；`.gitignore` 保留 `.tmp/` 并补齐换行。

## 兼容、升级及恢复

- 不改文档数据模型与文件格式；粗体字库按需加载，加载失败或无粗体字库时回退受控偏移叠画；首屏读取字体与内存口径不变（仍只读 `msyhl.ttc`）。
- 回退：去掉粗体 family 映射即可回到降级叠画；告警去重与提示条解耦可独立回退。

## 验收编号、环境、命令、实测与结果

1. 字体与粗体定向测试：`cargo test --locked -p lineto-ui fonts::tests -- --nocapture`
   - 结果：11 passed；新增 `bold_face_loads_on_demand_and_skips_fake_overlay` 确认首屏不加载粗体、加载后粗体只画 1 份基础字形不再叠 4 份偏移；`fake_bold_strength_scales_with_glyph_size` 确认新强度与字距补偿。
2. 完整 UI 测试：`cargo test --locked -p lineto-ui -- --nocapture`
   - 结果：89 passed, 0 failed；日志保存于 `h:\LineToIO\.tmp\ui-tests.log`。
   - 新增 `bold_inline_editing_keeps_layout_clean_without_sticky_notice`：编辑态粗体 6 帧后 `ui_layout_warning` 为空且 `file_notice` 未常驻。
   - 编辑态、形状态与按钮按下/回弹测试均未再出现 `property_footer` / `property_panel` 越界告警。
3. 文档门禁：`python -I scripts/check-docs.py`
   - 结果：49 个 Markdown，0 个问题。
4. release 构建：`cargo build --locked --release`
   - 结果：35.57s 构建成功，仅既有 dead_code 警告；构建日志 `h:\LineToIO\.tmp\release-build.log`。窗口级目视复验待运行 release 窗口时补做。

## 适用时记录批次、产物摘要与数据位置

- 临时裁剪图、测试日志统一放 `h:\LineToIO\.tmp`（`ui-tests.log`、`ui-tests-seq.log`、`bold-edit-test.log`），不进入暂存区。
- 仓库根的 `debug.log` 为原有未跟踪文件，未修改、未纳入本次提交。

## 未验证项、原批失败与补跑、影响和后续动作

- 字体下拉弹层打开时（`apply_button_reports_applied_state_and_font_list_stays_inside_panel`、`apply_commits_fill_while_font_popup_was_open`）仍存在 `property_panel` 宽度告警；属于前序批次遗留的弹层参与面板布局问题，本次未扩大范围处理，已按内容去重只打印一次，不再形成重绘循环，留待后续专门处理。
- release 产物上的窗口级目视复验（14px 粗体截图场景）需在运行 release 窗口时补做；本次先用自动化测试确认绘制份数与布局告警。

## 交付状态与适用的构建或发布记录

- 状态：代码、定向测试、文档门禁与 release 构建完成；release 窗口目视复验待补做。
