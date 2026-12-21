# 任务交接 · UI 基础层改造当前状态

- 日期：2026-12-19
- 替代：`docs/handoff/2026-12-17-current-state.md`
- 分支：`feat/font-picker`
- 历史基线：`f098d57`；续作以文末 2026-12-21 更新为准。
- 关联草案：`docs/proposals/2026-12-19-ui-foundation-stage.md`
- 关联变更记录：`docs/changes/2026-12-19-ui-foundation-in-progress.md`

## 已确认目标、用户原话与待决事项

当前继续执行已确认的“全局 UI 布局与绘制控制系统”方案，并按顺序完成：

1. 修复 `Card::show_geometry` 的绘制结束问题。
2. 拆分 UI 文字和 Canvas 文字入口。
3. 统一粗体渲染策略。
4. 消除编辑态文字重复绘制。

用户新增执行约束：每轮必须有实际代码、诊断证据或测试结果；不得反复检查已确认路径；分析不超过 5 分钟；15 分钟无实际进展立即止损并输出已确认事实、尝试方案、失败原因、最可能方案和下一步最小验证动作。

## 项目或交付单元、基线、改动归属与边界

- 当前工作区未提交改动：`crates/ui/src/ui_diagnostics.rs`、`crates/ui/src/style_editor.rs`、`crates/ui/src/style_controls.rs`、`crates/ui/src/ui_style.rs`、`crates/ui/src/app.rs`、`.gitignore`。
- `.codex/` 未跟踪，不读取、不修改、不提交。
- 不修改文档数据模型和文件格式，不修改无关画布功能，不重置工作区。
- 只做必要定向测试；不做默认全量回归。

## 已完成和证据位置

- 布局诊断及负向测试：`crates/ui/src/ui_diagnostics.rs`、`docs/changes/2026-12-19-ui-foundation-in-progress.md`。
- 属性面板固定分区、独立滚动视口、非覆盖式滚动条、固定页脚：`crates/ui/src/style_editor.rs`、`crates/ui/src/ui_style.rs`、`crates/ui/src/style_controls.rs`。
- 上一轮定向测试和 `cargo check` 已记录在变更记录中，但本轮未重复运行。
- 当前未提交，未建立完成清单，未执行自动提交或推送。

## 失败尝试与已排除原因

- 已确认不能仅用 `UiBuilder::max_rect` 声称硬边界；egui 中 `max_rect` 是软约束，因此当前以 `allocated/content/actual/clip` 诊断真实越界。
- 已确认滚动裁剪不能代替布局检查；当前诊断和布局分区分开处理。
- 已确认重复文字不能仅按单帧绘制次数判断；当前按逻辑文字 ID、绘制所有者和绘制用途记录。

## 下一步、负责人及通过条件

按顺序执行，不得并行展开：

1. 修改 `Card::show_geometry`，确保 `prepared.end(ui)` 完成卡片背景、边框、阴影绘制；运行属性面板、最小窗口和诊断定向测试。
2. 拆分 UI Text / Canvas Text 入口，保留共享字体加载与布局基础。
3. 统一粗体为单一策略，消除 `TextEdit` 正文与 `paint_overlay` 的重复叠画。
4. 运行最终 `cargo check --locked -p lineto-ui`、本次涉及模块定向测试、布局诊断负向测试；启动最新构建并核对进程路径、构建版本和用户场景。
5. 每完成一项立即更新变更记录，写清修改文件、修改内容、行为差异、测试命令和结果。

通过条件：四项代码问题均有实际修改和定向证据；运行版本与路径核验完成；未完成或未验证项明确列出，不能把编译通过当作功能完成。

## 2026-12-20 进展更新

- 上一批 UI 基础层改动已与粗体重叠/布局告警修复一起提交为 `530b2fa`。
- 已完成：`Card::show_geometry` 绘制收尾、UI/Canvas 文字入口拆分、属性面板固定分区/独立滚动区/固定页脚、布局诊断 8 项负向测试、编辑态文字去重、布局告警去重与提示条解耦、面板内固定宽度行横向溢出修复。
- 12-20 复审追补：没有粗体字库的字族（宋体等）改为受控单侧/上下偏移 + 字距补偿，保证不叠字；成品与编辑态文字高度超出形状时改为围绕形状中心对称溢出显示，不再裁到形状内容区。详见 `docs/changes/2026-12-20-bold-and-overflow-followup.md`。
- 验证：93 项 UI 测试通过，release 构建成功。
- 仍未完成：真实 release 窗口目视复验（粗体、超高溢出、面板交互）；字体下拉弹层打开时的面板宽度告警（前序遗留，已去重不循环）。

## 2026-12-20 字体候选宽度根因修复更新

- 已确认并修复字体候选展开时属性面板逐帧膨胀（254.2→260.0）的根因：嵌套纵向 ScrollArea 在横向禁用且 `auto_shrink([false,false])` 时把滚动条占用叠加到外框，经 `min_rect` 反向撑大外层滚动内容与 Card 面板；滚动条渐显动画导致逐帧增长。
- 修复：`ui_style::scroll_bar_width(ctx)` 统一扣除滚动条占用；面板与字体列表滚动区使用 `auto_shrink([true,false])`；新增 `font_list` 布局节点与 11 字族×3 字号×2 次展开收起回归测试；release 窗口实测无 `[ui-layout]`。
- `can't open file for write !` 独立调查结论：字符串只在搜狗输入法组件中存在，运行目录 `debug.log` 亦为搜狗输入法日志；与 LineToIO 字体/布局无因果关系，未为本项改代码。
- 根因报告见 `docs/issues/2026-12-20-font-list-width-feedback.md`，变更见 `docs/changes/2026-12-20-font-list-width-feedback.md`。
- 仍待完成：粗体与超高文字溢出的 release 像素级目视复验；本次 release 实测已覆盖文字工具与字体候选展开/收起。

## 2026-12-20 内联编辑降级粗体错位重叠修复更新

- 用户截图暴露除微软雅黑/等线外所有降级粗体字族编辑态重叠。根因：egui `TextEdit` 正文用 `galley_pos - galley.rect.left()` 作 `TextShape` 原点，而 `text_editor::show_at` 叠画直接使用 `out.galley_pos`，居中/右对齐时向左错开约半个/整个文本宽度；成品阶段正文与叠画共用 `pos`，所以成品正常、只有编辑态出错。
- 修复：`show_at` 叠画原点改为 `out.galley_pos - vec2(out.galley.rect.left(),0.0)`；`paint_suspended` 改为传入 `text_runs` 复用 `paint_runs`。未改字体映射、偏移/字距公式、依赖。
- 新增测试 `crates/ui/src/text_ink.rs`：由 TextShape + 字体图集 alpha 生成像素墨迹掩码，覆盖 11 字族（9 降级 + 微软雅黑/等线）× 14/24/36/48px × 左/中/右对齐 × 常规/粗体 × 编辑/成品，共 132 例 / 528 渲染状态；另覆盖 ppp 1.0/1.25/1.5、zoom 1/2、叠画偏移与字距缩放、失败 BMP 留图。临时恢复旧 `out.galley_pos` 时首例 `Hei 14 Center ppp1.25` 失败（iou=0.5083），证明测试有效。
- 验证：UI 测试 98 passed；Release 重新构建并真实窗口复现黑体 24px 粗体居中场景；编辑/成品画布区域像素差异由 7571/257600 降为 0/257600，编辑态深色像素 7758→6757 与成品一致，stderr 无 `[ui-layout]`。
- 文档：`docs/issues/2026-12-20-inline-bold-overlap-edit-origin.md`、`docs/changes/2026-12-20-inline-bold-overlap-edit-origin.md`、`docs/data/2026-12-20-inline-bold-overlap-edit-origin/`；真实窗口对比图 `compare.png`。

## 2026-12-21 合入前交接（当前）

- 首轮合入前验收候选为 `feat/font-picker@1ffc581`，基准 `main@033f837`。旧工作区和当时未提交的说明均为历史记录；续测以功能分支最新构建为准。
- UI 基础层已进入 `530b2fa`；字体候选列表撑宽已修于 `a1b0976`，内联粗体错位已修于 `b35119d`。内联粗体单场景的 Release 像素复验已有记录，不能代替高 DPI/超高文字的整条交互验证。
- 反向吸附第一版已进入 `522b151` 和 `1ffc581`，随分支推送，尚未合入；既有 Windows 实测及范围见[实施记录](../changes/2026-12-20-arrow-reverse-snap.md#15-测试结果)。无需重复开发。
- 下一步：从[合入前验收记录](../changes/2026-12-21-pre-merge-verification.md)补齐仍开放的项，先对齐当前 Release 的进程与产物身份，再验证真实中文 IME、高 DPI/超高文字、原生打开与框选；需占用前台鼠标键盘时另行确认。证据齐备再创建 PR，不把草稿当已创建或已获准合并。
