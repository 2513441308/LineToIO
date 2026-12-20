# 实际变更 · 字体候选展开时的面板宽度反馈根因修复

## 日期、版本、基线和原有改动

- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`fac6c67`
- 关联草案：[字体候选展开时的面板宽度反馈根因修复](../proposals/2026-12-20-font-list-width-feedback.md)
- 根因报告：[字体候选展开时的面板宽度反馈](../issues/2026-12-20-font-list-width-feedback.md)
- 原有未提交改动：无（仅原有未跟踪 `debug.log` 及 `target/release/debug.log`，为搜狗输入法在运行目录写出的日志，不读取为项目数据、不修改、不提交）。

## 关联问题、方案与确认范围

- 字体候选展开时属性面板宽度逐帧膨胀并持续输出 `[ui-layout]`；用户确认按统一根因修复，覆盖数据/弹层/布局约束/面板/动画/告警链路，记录修复前后量化指标，禁止用关告警、放宽阈值、限制名称长度或固定面板宽度伪装。
- `can't open file for write !` 纳入独立调查，不预设与字体面板有关。
- 同时从 Git 历史取证说明前几次只修到局部的原因。

## 实际文件、行为前后和原因

1. `crates/ui/src/ui_style.rs`
   - 新增 `scroll_bar_width(ctx)`，集中读取 `ScrollStyle::allocated_width()`，供面板和弹层统一扣除滚动条横向占用。
2. `crates/ui/src/style_editor.rs`
   - 属性面板滚动视口宽度改用 `scroll_bar_width`；
   - `object_properties_scroll` 由 `auto_shrink([false, false])` 改为 `auto_shrink([true, false])`，禁止纵向滚动区沿横向随内容扩张。
3. `crates/ui/src/style_controls.rs`
   - 字体候选列表内容宽度 = `可用宽度 - scroll_bar_width`，行宽与内容宽度一致，列表滚动区改为 `auto_shrink([true, false])`；
   - 记录 `font_list` 布局节点（allocated=列表分配区域，actual=实际占用）供诊断按统一规则检查；
   - `font_row` 候选名使用既有 `truncate_to_width` 在行内省略号收尾（不改变布局宽度，不作为根因修复）。
4. `crates/ui/src/app_tests.rs`
   - 新增 `font_list_open_close_keeps_panel_within_allocated_width_for_all_families_and_sizes`：覆盖安装的 11 个字族 × 字号 14/36/96，每组合反复展开 2 次、收起 2 次，逐帧断言无 `ui_layout_warning`/`ui_layout_last_log`、`property_panel` 与 `font_list` 实际不超过分配宽度、面板宽度不随帧变化且收起后恢复。
   - 新增辅助函数 `assert_font_list_layout_clean`、`topmost_text_position`。
5. `crates/ui/src/style_controls.rs` 测试模块
   - 新增 `long_font_candidate_name_is_ellipsized_within_row_width`，验证长候选名渲染宽度不超过行宽。
6. 行为前后：
   - 修复前：字体列表内层纵向滚动区在 `auto_shrink([false,false])` 下把内容宽度设为完整可用宽度，egui `ScrollArea` 再叠加纵向滚动条占用，外框超过分配宽度；外层滚动区和 Card 再逐级放大，随滚动条渐显每帧增长。
   - 修复后：两层纵向滚动区的禁用横向不再随内容扩张，内容宽度预先扣除滚动条占用，外框始终在分配宽度内；面板宽度恒定，告警为 0。

## 兼容、升级及恢复

- 不改文档格式、字体数据、面板固定宽度常量、诊断阈值或告警开关；语义上仅修正纵向滚动区的横向约束传播。
- 回退：恢复两处 `auto_shrink([false, false])` 及列表内容宽度为 `width` 即可回到旧行为，但会重新触发逐帧超宽。

## 验收编号、环境、命令、实测与结果

1. 修复前基线（测试日志 `h:\LineToIO\.tmp\diag-before.log`、`h:\LineToIO\.tmp\diag-growth4.log`）
   - 展开前 `property_panel` 宽度 250.0。
   - 展开后 0~11 帧宽度：254.2、255.8、257.1、258.0、258.8、259.3、259.6、259.9、260.0、260.0、260.0、260.0；横向溢出 +4.2 → +10.0。
   - 字体列表实际宽 216.0 / 分配 206.0；父级 `scroll_rect` 分配宽 216.0、外层视口 206.0，内容 `content_size.x` 被撑到 216.0。
   - `[ui-layout]` 告警 18 行。
2. 修复后自动化回归（`cargo test --locked -p lineto-ui font_list_open_close_keeps_panel_within_allocated_width_for_all_families_and_sizes -- --nocapture`，日志 `h:\LineToIO\.tmp\regression-font-list.log`）
   - 输出：`[font-list-metrics] cases=33 opened_panel_width=250.0..=250.1 list_actual=206.0 list_allocated=206.0 warnings=0`；测试通过。
   - 33 个组合均完成 2 次展开 + 2 次收起，逐帧无告警、无横向溢出、收起恢复。
3. 完整 UI 测试：`cargo test --locked -p lineto-ui`（日志 `h:\LineToIO\.tmp\ui-tests-after.log`）
   - **95 passed, 0 failed**，无 `[ui-layout]` 输出。
4. 文档门禁：`python -I scripts/check-docs.py`
   - 54 个 Markdown，0 个问题。
5. Release 构建与窗口实测
   - `cargo build --locked --release` 成功（24.27s，日志 `h:\LineToIO\.tmp\release-build-rootcause.log`）。
   - 启动 `target/release/lineto.exe`，真实窗口点击文字工具「T」打开属性面板，再点击字体选择器展开候选列表并收起；截图 `release_stage_text.png`、`release_stage_open1/2/3.png`、`release_stage_closed.png`（均在 `.tmp`）。面板宽度目视稳定，候选列表在面板内显示。
   - 该进程 stdout/stderr 重定向文件 `.tmp/release-gui-out.log`、`.tmp/release-gui-err.log` 均为 0 字节，`[ui-layout]` 告警 0 行。
6. `can't open file for write !` 独立调查
   - 全仓源码、`lineto.exe` 与 `target/release` 全部二进制扫描均无该字符串；
   - 仅搜狗输入法组件 `SGTool.exe`、`userNetSchedule.exe`、`PicFace.dll`、`PicFace64.dll`、`SGPicFaceTool.exe` 中存在该串及相邻 `save file is error`/`write configsize failed` 等保存错误；运行目录同时出现搜狗写入的 `debug.log`。
   - 结论：来源为搜狗输入法组件，非本项目/字体库/图形库输出，与字体面板布局无因果关系，不修改项目代码。具体进程与尝试写入文件因闭源组件未做文件跟踪未能确定；不影响字体加载、缓存和本项目的 UI 布局。
7. 历史漏检取证
   - `e2fe054` 引入字体选择器与 11 字族；`59e086d`、`42a1c29` 修复浮层遮挡与入口形态，测试只断言候选位置/存在性；`530b2fa` 改为内嵌嵌套滚动结构并加入诊断去重，但只断言单帧候选可见/位置，没有断言告警或面板宽；`f098d57`、`fac6c67` 改字体渲染与溢出，未触及滚动宽度传播。此前针对固定按钮/色块宽度的调整是局部补丁，未覆盖嵌套滚动区的约束传播；debug/release 几何一致，差异在于测试未断言告警且未做真实窗口验证。

## 适用时记录批次、产物摘要与数据位置

- 所有探针脚本、日志、截图均位于 `h:\LineToIO\.tmp`，不进入提交。
- 修复前/后日志：`diag-before.log`、`diag-growth4.log`、`diag-after.log`、`regression-font-list.log`、`ui-tests-after.log`、`release-build-rootcause.log`、`release-gui-out.log`、`release-gui-err.log`。
- 真实窗口截图：`release_stage_text.png`、`release_stage_open1.png`、`release_stage_open2.png`、`release_stage_open3.png`、`release_stage_closed.png`。

## 未验证项、原批失败与补跑、影响和后续动作

- `can't open file for write !` 的精确进程与写入文件路径未确定（闭源输入法组件，需内核级文件跟踪才能进一步定位）；已确认不属项目代码，不阻塞本次修复。
- 其他纵向 `ScrollArea`（主菜单、命令查找弹窗）使用均带显式宽度或默认 `auto_shrink`，本轮未改；后续若出现同源越界，按同一规则检查。
- release 窗口实测只验证了文字工具与字体候选展开/收起；粗体像素级目视复验仍按上一份变更待用户确认。

## 交付状态与适用的构建或发布记录

- 状态：根因已确认并修复，自动化回归、文档门禁、release 构建与 release 窗口实测完成；待提交。
