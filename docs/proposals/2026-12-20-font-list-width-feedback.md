# 开发草案 · 字体候选展开时的面板宽度反馈根因修复

- 状态：已确认，已按此范围执行
- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`fac6c67`
- 关联变更：[字体候选展开时的面板宽度反馈根因修复](../changes/2026-12-20-font-list-width-feedback.md)
- 根因报告：[字体候选展开时的面板宽度反馈](../issues/2026-12-20-font-list-width-feedback.md)

## 问题与用户确认范围

用户反馈：每次展开字体候选，属性面板宽度逐帧膨胀并持续打印 `[ui-layout]` 告警；终端同时出现 `can't open file for write !`；之前多次修复只覆盖局部，没有解决根因。

用户补充的三项要求：

1. `can't open file for write !` 纳入排查，但作为独立问题调查，不预设与字体面板问题存在关联；若无关，给出明确来源和证据，不为其扩大改动范围。
2. 根因调查覆盖完整布局链路：字体候选数据、下拉弹层、布局系统的 min/max/intrinsic 约束传播、属性面板宽度分配、动画系统逐帧尺寸更新、告警检测位置；重点验证「子控件内容宽度是否反向参与父级属性面板宽度计算」。
3. 记录修复前后量化证据：展开前宽度、展开后每帧宽度、弹层实际宽度、父级分配宽度、子级期望宽度、是否横向溢出、告警次数、文件写入错误来源及路径。

同时要求从 Git 历史、旧修改和测试记录取证说明前几次为什么只修到局部；最终验收标准：

| 验收项目 | 标准 |
|---|---|
| 统一根因 | 有代码证据和运行时证据 |
| 代码修复 | 不使用单字体特判 |
| 多字体测试 | 不同字族、不同名称长度 |
| 多字号测试 | 不同字号下布局稳定 |
| 展开状态 | 反复展开、收起均正常 |
| 面板尺寸 | 不随帧膨胀、不横向溢出 |
| 日志 | 不再出现相关 `[ui-layout]` 告警 |
| 文件写入 | 查明错误来源并验证 |
| 自动化测试 | 现有及新增 UI 测试通过 |
| 实际运行 | 重新生成 Release 并进行窗口实测 |
| 文档 | 更新草案、变更记录及根因分析 |

最终原则：不允许通过关闭告警、放宽检测阈值、限制字体名称长度或固定面板宽度来伪装修复成功。

## 方案与修改位置

- `crates/ui/src/ui_style.rs`：集中 `scroll_bar_width(ctx)`；纵向滚动区统一按「内容宽度 = 视口宽度 − 滚动条占用、禁用横向扩张」使用。
- `crates/ui/src/style_editor.rs`：属性面板滚动视口使用 `scroll_bar_width`，`ScrollArea::vertical().auto_shrink([true, false])`，禁止横向随内容扩张。
- `crates/ui/src/style_controls.rs`：字体候选列表内容宽度扣除滚动条占用，`auto_shrink([true, false])`，行宽与内容宽度一致；长候选名使用既有省略号截断；把 `font_list` 作为 `LayoutControl` 节点记录供诊断核对。
- `crates/ui/src/app_tests.rs`：新增 11 字族 × 3 字号 × 反复展开收起的回归测试；`crates/ui/src/style_controls.rs`：新增长候选名称宽度约束单元测试。

## 验收执行方式

1. 先复现并保存修复前指标（`.tmp/diag-before.log`、`.tmp/diag-growth4.log`）。
2. 修复后同一测量方式保存指标（`.tmp/diag-after.log`、`.tmp/regression-font-list.log`）。
3. 运行 `cargo test --locked -p lineto-ui`、`cargo fmt --all --check`、`python -I scripts/check-docs.py`、`cargo build --locked --release`。
4. 启动 `target/release/lineto.exe`，在真实窗口选择文字工具、展开字体候选并截图核对，确认 stderr 无 `[ui-layout]`。
5. 独立调查 `can't open file for write !` 来源并写入根因报告。
