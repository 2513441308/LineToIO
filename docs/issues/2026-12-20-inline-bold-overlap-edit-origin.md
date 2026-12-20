# 问题登记 · 内联编辑降级粗体错位重叠

- 日期：2026-12-20
- 严重程度：高（9 个无独立粗体字族在编辑态文字错位重叠）
- 确认程度：**已确认**（调用链 + 形状坐标 + 像素掩码反向验证 + 真实窗口复现）
- 状态：**已解决**
- 关联草案：[内联编辑降级粗体错位重叠根因修复](../proposals/2026-12-20-inline-bold-overlap-edit-origin.md)
- 关联变更：[内联编辑降级粗体错位重叠根因修复](../changes/2026-12-20-inline-bold-overlap-edit-origin.md)
- 实测数据：[修复前后真实窗口像素对比](../data/2026-12-20-inline-bold-overlap-edit-origin/README.md)

## 现象与正常对照

- 用户可见错误：矩形内原位编辑「我是一个矮是啊啊好人啊啊」，黑体、粗体、24px、居中时，文本明显出现重影/错位重叠，字符像被两套文字叠在一起，并超出形状左侧；用户截图见会话附件。
- 正常对照：
  - 同一文本在同字号的常规字重下正常；
  - 同一文本在微软雅黑、等线（有真实粗体字库）粗体下正常；
  - 同文本完成后画布成品态正常（旧版 release 成品截图与新版成品一致）。

## 统一根因与调用链证据

### 1. 三个尺寸概念的实际取值

| 指标 | 本实现中的来源 | 检查结论 |
|---|---|---|
| Advance | `layout_canvas` 对降级粗体 span 设置 `extra_letter_spacing = fake_bold_tracking(px)`；黑体 24px 时偏移强度 `r=0.72`、字距 `1.07` 逻辑点 | 排版步进已正确加宽；测试断言 `step ≈ px×zoom + tracking` |
| Glyph bounds | 字体图集中的单字形 alpha 掩码外框 | 测试统计相邻字形外框相接对数，仅作自然接触记录，不机械判失败 |
| Ink bounds | 实际绘制形状（正文 + 3 份叠画）合成后的像素覆盖率掩码 | 修复前编辑态因叠画原点错误整体向左多出一套墨迹；修复后 strong 实际覆盖与正常字重持平 |

### 2. 排版、成品、编辑三阶段代码链

1. **排版阶段**：`crates/ui/src/fonts.rs` `layout_canvas`（约 242 行）对所有降级粗体 span 应用 `fake_bold_tracking(px)`（`bold_strength = (px×0.03).clamp(0.4,1.6)`，`fake_bold_tracking = bold_strength + 0.35`，`bold_offsets = [(r,0),(0,0.7r),(0,-0.7r)]`），排版阶段字距补偿本身没有问题。
2. **画布成品阶段**：`crates/ui/src/fonts.rs` `CanvasText::paint_runs`（约 79 行）先按对齐算出一个 `pos`，正文 `painter.galley(pos, galley)` 与 `paint_bold_runs(pos, ...)`（约 110 行）共用同一个 `pos`；居中时 `galley.rect.min.x` 为负，对齐公式已把它计入 `pos`，因此正文与叠画原点一致，成品态没有错位。
3. **原位编辑阶段**：
   - egui `TextEdit` 内部绘制正文的 `TextShape` 原点是 `galley_pos - vec2(galley.rect.left(), 0.0)`（egui 0.36.2 builder）。
   - `crates/ui/src/text_editor.rs` `show_at` 修复前把 `out.galley_pos` 直接传给 `CanvasText::paint_bold_runs`。
   - 黑体 24px 居中样本的运行时诊断：正文 `TextShape.pos≈(250.5,153)`、`galley.rect=[-138,0..137,54]`，叠画 `TextShape.pos≈(112.5/113.2,153/152.5/153.5)`；叠画实际视觉左缘比正文左移约 `-galley.rect.left()≈138` 逻辑点，产生第二套错位字形。左对齐时 `rect.left=0` 不暴露，居中/右对齐必现。
   - 微软雅黑、等线走真实粗体面（`bold_font_file` 返回 `msyhbd.ttc`/`Dengb.ttf`，`real_bold_ready` 为真），`paint_bold_runs` 不叠加偏移层，因此只有其余 9 个降级加粗字族出现该问题，与用户观察完全一致。
4. **其它链路检查**：
   - 多行行距：测试用两行样本在 14/24/36/48px、粗体下相邻行 strong 覆盖 0，行距处理后未出现上下叠压。
   - 缩放/DPI：`bold_offsets` 与 `fake_bold_tracking` 都以 `size×zoom` 逻辑点计算，像素化由 egui 按 ppp 栅格化；在 ppp 1.0/1.25/1.5 与 zoom 1.0/2.0 下编辑/成品像素一致、无异常覆盖。
   - 暂停态：`paint_suspended` 原先只传样式不传 `text_runs`，与编辑/成品不是同一入口；本次一并改为 `paint_runs(..., &d.text_runs, ...)`，统一到同一渲染路径（整段纯粗体时偏移/字距与原路径一致）。

### 3. 修复前后像素级证据

- 自动化反向验证：临时把 `galley_origin` 恢复为旧 `out.galley_pos` 后运行新增矩阵测试，首个用例 `Hei 14 Center ppp=1.25` 即失败：
  - `iou=0.5083`、`diff=0.4327`、`bbox_close=false`；
  - 成品墨迹 bbox `(427,142,573,179)`，编辑态 bbox `(354,142,573,179)`（编辑态向左多出 73 像素）；
  - 失败渲染图保存在 `.tmp/text-ink-fail/Hei_14_Center_1.00_1.25_fake-bold-edit.bmp` 等，日志 `.tmp/pixel-matrix-old-behavior.log`。恢复修复后同一测试通过。
- 真实窗口 Release 对比（同一脚本、同一操作、同一裁剪区域 `(345,240,1150,560)`）：
  - 修复前（`fac6c67` 旁路旧 release）：编辑态与成品差异像素 **7571 / 257600**，差异集中在文字带 `y=373..403`、`x=345..862`，编辑态深色像素 7758 vs 成品 6757（多出 1001 像素，约 +14.8%）。
  - 修复后：编辑态与成品差异像素 **0 / 257600**；编辑态深色像素 6757 = 成品 6757；stderr 中 `[ui-layout]` 告警 0 行。
  - 对比图见 [compare.png](../data/2026-12-20-inline-bold-overlap-edit-origin/compare.png)，数据说明见该目录 [README.md](../data/2026-12-20-inline-bold-overlap-edit-origin/README.md)。

## 为什么前几轮没有解决

- `fac6c67` 及前序测试只断言排版 `Glyph.pos`/advance 与绘制份数，或只比较编辑态首个正文 `TextShape` 与成品基线是否一致，没有检查“同一帧里所有 TextShape（正文 + 叠画）的墨迹合成结果”。
- 没有像素级 Ink bounds 测试；旧测试在左对齐或只查步进的条件下无法暴露居中/右对齐的原点差异。
- 没有区分“成品态已正确”和“编辑态叠画错位”；真实窗口也长期未覆盖居中的降级粗体编辑场景。
- 真实粗体对照（微软雅黑/等线）不经过叠画路径，不能替代对降级加粗字族编辑态的验证。

## 修复、测试与预防措施

- 修复：`text_editor.rs` `show_at` 用 `out.galley_pos - vec2(out.galley.rect.left(), 0.0)` 作为叠画原点；`paint_suspended` 传入 `text_runs` 并复用 `paint_runs`。
- 测试（`crates/ui/src/text_ink.rs`，仅测试代码）：
  - 从 `TextShape` + 字体图集 alpha 生成物理像素墨迹掩码，支持邻字/邻行 weak 接触与 strong 实际覆盖统计、Glyph bounds 接触记录、编辑/成品 IoU 与 bbox 比较、失败 BMP 留图。
  - `bold_overlap_matrix_all_fonts_sizes_alignments_and_states`：11 字族（9 降级 + 微软雅黑/等线）× 14/24/36/48px × 左/中/右对齐 × 常规/粗体 × 编辑/成品，共 132 例 / 528 个渲染状态；逐例断言编辑/成品一致、降级粗体不增加 strong 覆盖、粗体墨迹不减少。输出：`families=11 fake_bold=9 cases=132 ...`，通过。
  - `bold_layout_and_edit_final_match_scale_with_zoom_and_dpi`：ppp 1.0/1.25/1.5 × zoom 1/2 × 字号 14/24 × 黑体/宋体/华文楷体/微软雅黑，全部通过。
  - `inline_bold_overlay_origin_offsets_and_advance_scale`：9 字族 × 3 对齐 × 字号/缩放组合，断言 3 个叠画偏移与 `bold_offsets(size×zoom)` 完全一致、相邻字形步进包含缩放后的字距补偿、常规字重不追加叠画。
- 全量 UI 测试：`98 passed, 0 failed`（含新增 3 项）。
- 预防：以后同类问题必须同时验证 Advance、Glyph bounds 与 Ink bounds，并覆盖编辑/成品两状态和居中/右对齐；失败留存渲染图，不能只凭绘制份数或单坐标断言判定完成。
