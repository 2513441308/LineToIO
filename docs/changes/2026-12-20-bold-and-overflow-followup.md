# 实际变更 · 粗体防重叠与文字溢出处理（复审追补）

## 日期、版本、基线和原有改动

- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`530b2fa`
- 关联草案：[粗体防重叠与文字溢出处理（复审追补）](../proposals/2026-12-20-bold-and-overflow-followup.md)
- 原有未提交改动：无（仅原有未跟踪 `debug.log`，不读取、不修改、不提交）。

## 关联问题、方案与确认范围

- 问题一：宋体等没有独立粗体字库的字族仍用整段 4 向偏移叠画，36px 下偏移（1.8 逻辑点）大于笔画宽度且字距补偿（1.08 逻辑点）不足，相邻字墨迹重叠；截图「大」墨迹像素 523 接近仿粗体 577、常规仅 211，「我/好」间低谷仅 1~2 像素。
- 问题二：文字高度超出形状时，成品绘制与编辑态都裁剪到形状内容区，第二行只露出顶部细条。
- 用户确认：文字超出时「允许溢出显示」；无粗体字库字族「受控加粗+防重叠」。

## 实际文件、行为前后和原因

1. 受控加粗防重叠（`crates/ui/src/fonts.rs`）
   - `bold_strength`：`(px×0.03).clamp(0.4, 1.6)`，36px 由 1.8 逻辑点降为 1.08 逻辑点，偏移不超过笔画宽度。
   - `fake_bold_tracking`：`bold_strength + 0.35`，字距始终不小于横向偏移并留保护间距。
   - `bold_offsets`：由 4 向对称偏移改为 3 个受控偏移（右 `+r`、上/下 `±0.7r`），不再向左侧扩张侵占上一字。
   - 真实粗体字库（微软雅黑、等线）仍优先按需加载，不走降级叠画。
2. 文字溢出显示（`crates/ui/src/fonts.rs`、`crates/ui/src/text_editor.rs`）
   - 成品：`CanvasText::paint_runs` 由「顶部对齐 + 裁到形状内容矩形」改为「以形状中心上下对称居中 + 沿用画布自身裁剪」，高度超出时完整显示在形状上下两侧。
   - 编辑态：`TextEditor::show_at` 的编辑 Area 改为 `pivot(LEFT_CENTER)` 锚定形状内容区中心，移除对形状内容矩形的裁剪，仅保留窗口/画布视口裁剪；文字超高时与成品同样对称溢出。
   - 仍按形状宽度换行；不改形状几何、不做字号自动缩放。
3. 回归测试（`fonts.rs`、`text_editor.rs` 测试模块）
   - 新增 `fake_bold_never_expands_into_next_glyph_cell`：多档字号断言横向偏移非负且不超过强度、字距 ≥ 强度 + 0.3。
   - 新增 `song_bold_glyphs_are_spaced_without_overlap`：宋体 36 粗体实际排版相邻字形步进满足防重叠约束。
   - 新增 `overflowing_text_is_centered_and_not_clipped_to_shape` 与 `overflowing_inline_text_is_centered_and_not_clipped_to_shape`：成品与编辑态在两行/三行超高时均围绕形状中心、绘制裁剪区不再小于文字高度。
   - 更新 `mixed_text_runs_only_overlay_bold_spans` 预期为 4 个绘制（基础 1 + 3 个受控偏移）。

## 兼容、升级及恢复

- 不改文档数据模型、形状几何和撤销历史；成品与编辑态共用同一溢出规则。
- 回退：恢复旧 `bold_offsets`/`bold_strength`/`fake_bold_tracking` 可回到旧粗体；恢复旧裁剪与 `content` 交集可回到旧溢出行为，两者互相独立。

## 验收编号、环境、命令、实测与结果

1. 完整 UI 测试：`cargo test --locked -p lineto-ui`
   - 结果：**93 passed, 0 failed**，日志 `h:\LineToIO\.tmp\recheck-tests.log`。
   - 含 4 项新增回归与更新后的混合粗体绘制份数断言。
2. 视觉模拟核对：`python .tmp/sim_new_bold.py` 生成 `h:\LineToIO\.tmp\song_new_bold.png`
   - 宋体 45px 物理尺寸（对应 36pt@125%）新受控加粗相对常规明显加粗，字符间留白清晰、无重影和重叠。
3. 文档门禁：`python -I scripts/check-docs.py`
   - 结果：51 个 Markdown，0 个问题；临时脚本与图片均在 `.tmp`。
4. release 构建：`cargo build --locked --release`
   - 构建成功，日志 `h:\LineToIO\.tmp\release-build.log`；窗口级目视复验待运行 release 窗口补做。

## 适用时记录批次、产物摘要与数据位置

- 临时脚本/裁剪图/日志在 `h:\LineToIO\.tmp`（`probe_fonts.py`、`sim_song_bold.py`、`sim_new_bold.py`、`song_new_bold.png`、`recheck_*.png`、`recheck-tests.log`、`release-build.log`），不进入提交。
- `debug.log` 为原有未跟踪文件，未修改、未纳入提交。

## 未验证项、原批失败与补跑、影响和后续动作

- 上次漏检纠正：新增了墨迹间距/防重叠规则断言与超高溢出断言，补上宋体大字号和超高场景；不再只检查绘制份数。
- 字体下拉弹层打开时的面板宽度告警已由 [字体候选展开时的面板宽度反馈根因修复](2026-12-20-font-list-width-feedback.md) 修复。
- 真实 release 窗口的粗体与溢出目视复验尚未执行（未占用前台窗口），待补做。

## 交付状态与适用的构建或发布记录

- 状态：代码、定向测试、文档门禁与 release 构建完成；release 窗口目视复验待补做。
