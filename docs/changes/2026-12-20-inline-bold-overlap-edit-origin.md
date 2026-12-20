# 实际变更 · 内联编辑降级粗体错位重叠根因修复

## 日期、版本、基线和原有改动

- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`a1b0976`
- 关联草案：[内联编辑降级粗体错位重叠根因修复](../proposals/2026-12-20-inline-bold-overlap-edit-origin.md)
- 根因报告：[内联编辑降级粗体错位重叠](../issues/2026-12-20-inline-bold-overlap-edit-origin.md)
- 实测数据：[修复前后真实窗口像素对比](../data/2026-12-20-inline-bold-overlap-edit-origin/README.md)
- 原有未提交改动：无（仅原有未跟踪 `debug.log`，为搜狗输入法在运行目录写出的日志，不读取为项目数据、不修改、不提交）。

## 关联问题、方案与确认范围

- 用户截图：矩形内原位编辑「我是一个矮是啊啊好人啊啊」，黑体、粗体、24px、居中时出现严重错位重叠；除微软雅黑、等线外其余字族均受影响。
- 用户确认执行并补充四项要求：区分 Advance / Glyph bounds / Ink bounds；检查排版-成品-编辑完整调用链并统一渲染机制；像素级墨迹掩码测试（区分自然接触与实际覆盖、含真实粗体对照）；9 字族 × 多字号 × 2 字重 × 2 状态系统矩阵，失败保留渲染图。
- 约束：不增加依赖、不修改字体映射数据、不针对单个字体打补丁；最终验收以 Release 实际窗口渲染为准。

## 实际文件、行为前后和原因

1. `crates/ui/src/text_editor.rs`
   - `show_at`：叠画原点由 `out.galley_pos` 改为 `out.galley_pos - egui::vec2(out.galley.rect.left(), 0.0)`，与 egui `TextEdit` 绘制正文的 `TextShape` 原点一致。修复前居中/右对齐时叠画向左偏移约 `-galley.rect.left()`（黑体 24px 样本约 138 逻辑点），形成两套错位文字；修复后正文与 3 份叠画共用同一原点，编辑态与成品一致。
   - `paint_suspended`：由丢弃 `text_runs` 的 `paint(...)` 改为 `paint_runs(..., &d.text_runs, ...)`，使暂停预览与成品/编辑正文复用同一入口；`paint` 仅在测试中使用，标记 `#[cfg(test)]` 避免新增 release 警告。
2. `crates/ui/src/text_ink.rs`（新增，仅测试）
   - 直接从 `epaint::TextShape` 的 `PlacedRow` / `Glyph` 与字体图集 alpha 生成物理像素墨迹掩码（支持同字符被叠画多次时取最大覆盖率合并），对应 Ink bounds。
   - 提供相邻字/相邻行 weak（双阈值均≥32，边缘接触）与 strong（均≥128，实际墨迹覆盖）统计、Glyph bounds 外框相接对数、编辑/成品 IoU 与 bbox 比较、失败保存 BMP 到 `.tmp/text-ink-fail`。
   - 新增三项测试：
     - `bold_overlap_matrix_all_fonts_sizes_alignments_and_states`：11 字族（9 降级粗体 + 微软雅黑/等线真实粗体对照）× 14/24/36/48px × 左/中/右对齐 × 常规/粗体 × 编辑/成品 = 132 例 / 528 渲染状态。
     - `bold_layout_and_edit_final_match_scale_with_zoom_and_dpi`：ppp 1.0/1.25/1.5 × zoom 1.0/2.0 × 字号 14/24 × 黑体/宋体/华文楷体/微软雅黑。
     - `inline_bold_overlay_origin_offsets_and_advance_scale`：9 个降级字族 × 3 对齐 × 字号/缩放组合，断言偏移集合精确等于 `bold_offsets(size×zoom)`、排版步进包含缩放后字距补偿、常规字重不追加叠画。
3. `crates/ui/src/fonts.rs`（仅测试辅助）
   - 新增 `has_bold_file_for_test`、`bold_strength_for_test`、`fake_bold_tracking_for_test`、`bold_offsets_for_test`，测试读取现有生产公式；不改变生产粗体算法或字体映射。
4. `crates/ui/src/lib.rs`
   - 仅在测试构建声明 `text_ink` 模块。
5. `docs/data/2026-12-20-inline-bold-overlap-edit-origin/`
   - 保存真实窗口修复前/后截图裁剪、最终成品裁剪、对比图 `compare.png` 及数据说明。

行为前后：

- 修复前：编辑态居中/右对齐降级粗体出现正文 + 向左错位的叠画两套字形，墨迹相互覆盖并溢出形状；成品态正常，二者像素显著不一致。
- 修复后：编辑态正文与叠画对齐同一点，单份清晰粗体；编辑态与成品态画布区域逐像素一致；真实窗口与自动化像素掩码均无新增 strong 墨迹覆盖。

## 兼容、升级及恢复

- 不改文档数据模型、字体映射、字号/偏移/字距公式、形状几何和撤销历史；不增加依赖。
- 回退：`show_at` 的 `galley_origin` 恢复为 `out.galley_pos` 即回到旧错位行为（会重新触发像素测试失败）；`paint_suspended` 为独立小改动，可单独恢复。

## 验收编号、环境、命令、实测与结果

1. 修复前反向验证（测试灵敏度）
   - 临时恢复旧 `out.galley_pos` 运行矩阵测试，首例即失败：
     - `[Hei_14_Center_1.00_1.25_fake] bold 编辑态/成品态像素不一致: iou=0.5083 diff=0.4327 bbox_close=false final_bbox=Some((427,142,573,179)) edit_bbox=Some((354,142,573,179))`
     - 失败图保存至 `.tmp/text-ink-fail/`，日志 `.tmp/pixel-matrix-old-behavior.log`；保留样本 `.tmp/before-fix-ink/Hei_14_Center_1.00_1.25_fake-bold-edit.bmp`。
   - 恢复修复后同测试通过，证明测试能区分旧/新行为。
2. 新增像素/矩阵测试（`cargo test --locked -p lineto-ui text_ink -- --nocapture`，日志 `.tmp/text-ink-tests.log` / `.tmp/text-ink-tests-fixed.log`）
   - 结果：**3 passed, 0 failed**。
   - 矩阵摘要：`[ink-matrix] families=11 fake_bold=9 cases=132 (每例 normal/bold × final/edit = 4 状态), 粗体字形外框相接但无实墨覆盖的例数=11`。
   - 说明：11 例存在字形外框自然相接（Glyph bounds），但编辑/成品 strong 实际覆盖未超过常规字重；按用户要求未把自然接触一律判为失败。
3. 完整 UI 测试：`cargo test --locked -p lineto-ui`（日志 `.tmp/ui-tests-pixel.log`）
   - **98 passed, 0 failed**。
4. 文档门禁：`python -I scripts/check-docs.py`
   - **58 个 Markdown，0 个问题**；新增文档与图片均已登记/链接。
5. Release 构建与真实窗口实测
   - `cargo build --locked --release -p lineto` 成功，日志 `.tmp/release-build-fix-final.log`。
   - 真实窗口自动化脚本 `.tmp/release_verify_fixed.py`：启动 release → 矩形工具拖拽 → 双击编辑 → 粘贴「我是一个矮是啊啊好人啊啊」→ 字体黑体 / 粗体 / 24px / 居中 → 截图编辑态 → Ctrl+Enter 完成 → 截图成品态。
   - 修复前旧 release（保存的 `fac6c67` 版本，`.tmp/beforefix_*.png`）与修复后 release（`.tmp/afterfix_*.png`）在同一脚本、同一窗口尺寸下对比：
     - 画布裁剪区域 `(345,240,1150,560)`：编辑态 vs 成品差异像素 **7571 / 257600 → 0 / 257600**。
     - 画布深色像素：编辑态 **7758** vs 成品 **6757** → 编辑态 **6757** = 成品 **6757**。
     - 修复后编辑态深色像素 bbox 与成品相同，文字位于矩形内；stderr `[ui-layout]` 告警 0 行。
   - 对比图：[compare.png](../data/2026-12-20-inline-bold-overlap-edit-origin/compare.png)。
6. 其它链路检查结论
   - 排版阶段字距补偿：`layout_canvas` 已对降级粗体 span 应用 `fake_bold_tracking(px)`；原点测试断言缩放后步进正确。
   - 成品阶段：`CanvasText::paint_runs` 正文与叠画共用对齐后的 `pos`，像素矩阵覆盖常规/粗体。
   - 多行行距：两行文本矩阵中相邻行 strong 覆盖 0，未见粗体上下叠压。
   - DPI/Zoom：ppp 1.0/1.25/1.5、zoom 1.0/2.0 矩阵通过，编辑/成品一致。

## 适用时记录批次、产物摘要与数据位置

- 提交内数据：`docs/data/2026-12-20-inline-bold-overlap-edit-origin/`（`compare.png`、`before_edit.png`、`after_edit.png`、`after_final.png`、`README.md`）。
- 临时脚本/日志/截图（不进入提交）：`.tmp/release_verify_fixed.py`、`.tmp/lineto-before-fix.exe`、`.tmp/beforefix_*.png`、`.tmp/afterfix_*.png`、`.tmp/pixel-matrix-old-behavior.log`、`.tmp/text-ink-tests*.log`、`.tmp/ui-tests-pixel.log`、`.tmp/release-build-fix-final.log`、`.tmp/before-fix-ink/`。

## 未验证项、原批失败与补跑、影响和后续动作

- 前序漏检复盘：旧测试只检查 advance/绘制份数/首个正文形状，未检查同一帧所有 TextShape 的墨迹合成，也未覆盖编辑态居中/右对齐像素一致性；本轮已补 Ink bounds 掩码、编辑/成品对比及 9 字族矩阵。
- 未验证项：无（用户场景已在真实 Release 窗口复现并确认修复；其余字体由自动化矩阵覆盖）。
- 后续：若新增降级粗体字族或修改偏移/字距公式，必须重新跑 `text_ink` 矩阵并关注失败留图。

## 交付状态与适用的构建或发布记录

- 状态：根因已确认并修复，自动化像素矩阵、完整 UI 测试、文档门禁、Release 构建与真实窗口实测完成；待提交。
