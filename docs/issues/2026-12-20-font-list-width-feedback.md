# 问题登记 · 字体候选展开时的面板宽度反馈（含文件写入错误独立调查）

- 日期：2026-12-20
- 严重程度：中（属性面板每帧超宽并刷 `[ui-layout]` 告警）
- 确认程度：字体面板宽度反馈**已确认**；`can't open file for write !` 来源**已确认为外部输入法组件，具体尝试写入文件未确认**
- 状态：字体面板宽度反馈**已解决**；文件写入错误**独立来源已定位，不属本项目问题，无需代码改动**
- 关联草案：[字体候选展开时的面板宽度反馈根因修复](../proposals/2026-12-20-font-list-width-feedback.md)
- 关联变更：[字体候选展开时的面板宽度反馈根因修复](../changes/2026-12-20-font-list-width-feedback.md)

## 一、字体候选展开时属性面板逐帧膨胀

### 现象与复现

- 用户提供 release 终端日志：展开字体后每帧输出 `[ui-layout] 布局控件超出分配区域：property_panel` 与 `[ui-layout] 属性面板宽度异常`，宽度从约 254 逐帧收敛到 260.0。
- 自动化测试复现：`cargo test --locked -p lineto-ui apply_button_reports_applied_state_and_font_list_stays_inside_panel -- --nocapture` 修复前即打印同样的告警。

### 完整布局链路证据

1. **字体候选数据/告警位置**：候选名称用各自字体排版；`ui_diagnostics::audit_frame` 每帧读取 `property_panel` 等节点；`property_panel` 的 `actual` 取 `Card::show_geometry` 返回的 `card.response.rect`，`allocated` 取 `CardGeometry.outer`。
2. **逐帧实测**（`.tmp/diag-growth4.log`，修复前）：
   - 展开前：`property_panel` actual 宽 250.0（内容宽 216.0）。
   - 展开后：0~11 帧宽度依次为 254.2 → 255.8 → 257.1 → 258.0 → 258.8 → 259.3 → 259.6 → 259.9 → 260.0（收敛），共 18 行 `[ui-layout]` 日志。
   - 字体列表 `list_rect` 分配宽度 206.0，实际 `ui.min_rect` 右缘从 235.0 扩到 245.0，实际宽度 216.0（+10.0）。
   - 外层属性滚动视口宽 206.0（`scroll_rect` 宽 216.0），其 `content_size.x` 仍被撑到 216.0；外层滚动区外框再叠加自己的滚动条占用 10.0，把父级内容 min_rect 推至 255.0，Card frame 响应矩形右缘到 272.0。
3. **根因机制（代码级）**：
   - 缺陷由两层嵌套的纵向 `ScrollArea` 触发，与字体名称长度、字族无关。
   - egui 0.36.2 `ScrollArea` 对禁用横向（`direction_enabled.x == false`）且 `auto_shrink([false, false])` 的情况，在 `Prepared::end` 把内层宽度取为 `max(初始内宽, content_size.x)`；内层内容经 `ui.set_width(width)` 设为完整可用宽度 206.0，随后 `outer_rect = inner_rect.size() + current_bar_use` 又加一次纵向滚动条宽度，于是内层滚动区外框 = 206 + 10 = 216，超过分配 206。
   - 内层滚动区调用 `ui.advance_cursor_after_rect(outer_rect)` 把外框写进父作用域 `min_rect`，但父级 `max_rect` 只是软约束，不会截断它。外层属性滚动区做同样计算后再次多出一个滚动条宽度，最终把 `Card::show_geometry` 的 `content_ui.min_rect` 撑大；`prepared.end(ui)` 的 frame 响应矩形随之变大，诊断记录到的 `property_panel.actual` 就大于 `allocated`。
   - 逐帧递增而不是一次到位，是因为滚动条可见性由 `ctx.animate_bool_responsive(id.with("v"), ...)` 渐显（0→1），每帧 `current_bar_use` 增大，`outer_rect` 随之收敛到 +10.0。
4. **回答关键问题**：是。子控件（嵌套字体列表滚动区）的内容/外框宽度通过 `min_rect` 反向参与了外层滚动内容宽度，再通过外层滚动区和 `Card` 的 `prepared.end(ui)` 反向撑大了父级属性面板宽度。修复点在尺寸约束传播与弹层滚动布局机制，不是限制字体名称。
5. **为何所有字体/字号都受影响**：候选行宽固定为列表内容宽度，11 个候选总高 11×30+间距 > `FONT_LIST_MAX`(168)，必然出现内层纵向滚动条；外层面板内容高度也因此出现纵向滚动条，两层滚动条各贡献 +10 的反馈，与具体字族或文档字号无关。

### 修复与量化对照

| 指标 | 修复前（测试日志） | 修复后（测试日志/回归） |
|---|---|---|
| 展开前属性面板宽度 | 250.0 | 250.0 |
| 展开后每帧面板宽度 | 254.2, 255.8, 257.1, 258.0, 258.8, 259.3, 259.6, 259.9, 260.0… | 250.0 ~ 250.1，全帧恒定 |
| 面板横向溢出 | +4.2 起，最终 +10.0 | 0 |
| 字体列表实际/分配宽度 | 216.0 / 206.0（+10.0） | 206.0 / 206.0 |
| 父级滚动分配宽度 | 206.0（`scroll_rect` 216.0） | 206.0（`scroll_rect` 216.0） |
| `[ui-layout]` 告警 | 18 行（9 个变化签名 × 2） | 0 行（33 字族×字号组合 × 2 次展开/收起） |
| 覆盖场景 | 单帧检查未断言 | 11 字族 × 字号 14/36/96 × 反复展开收起，全部通过 |

- 修复代码：`ui_style::scroll_bar_width`；属性面板滚动区与字体候选列表滚动区使用 `auto_shrink([true, false])`，内容宽度/行宽按 `可用宽度 - 滚动条占用` 计算；新增 `font_list` 布局节点记录，超宽会继续由诊断报告而不是被隐藏。
- 回归测试：`font_list_open_close_keeps_panel_within_allocated_width_for_all_families_and_sizes`、`long_font_candidate_name_is_ellipsized_within_row_width`。

### 前几次修复为什么只修到局部（Git/测试取证）

- `e2fe054` 引入属性面板字体选择器与 11 种字体；
- `59e086d`、`42a1c29` 主要修复字体浮层遮挡「应用」按钮与重复按钮，测试断言仅为候选位置/存在性；
- `530b2fa` 为让候选列表留在面板内部，改成 `scope_builder + max_width(width) + auto_shrink([false, false]) + ui.set_width(width)` 的嵌套滚动结构，同时把若干固定宽度按钮改为按可用宽度分配并加入布局诊断去重。该批只验证了单帧「宋体候选在面板内、候选可见至少 5 项」，没有断言 `ui_layout_warning`/`property_panel.actual`、没有多帧稳定性、没有多字族多字号，也没有真实窗口验证；告警只走 `eprintln!`，测试默认看不到也当成功。因此同一批引入的内层滚动宽度反馈没有被测试捕获。
- `f098d57`、`fac6c67` 分别改字体渲染入口/粗体与文字溢出，未触及滚动尺寸传播；此前针对面板宽度的修复只覆盖具体控件的固定宽度（如字号/对齐按钮、色块），属于局部宽度补丁，不是约束传播根因。
- Debug 与 release 的几何逻辑一致（debug 测试与 release 用户日志复现同一逐帧序列），差异不来自构建模式；问题是离线测试没有对真实打开状态做断言，也没有做 release 窗口实测。本轮已补真实 release 窗口实测。
- 防止复发：纵向滚动区统一遵守「滚动条占用独立宽度、禁用轴向不随内容扩张」规则；布局诊断新增 `font_list` 节点检查；回归测试覆盖多字族、多字号、长名称与反复展开/收起；任何告警断言必须进入测试，不接受只打印不失败。

## 二、`can't open file for write !` 独立调查

- **是否与字体面板有关**：无因果关系证据，按独立问题处理，未为它修改项目代码。
- **来源证据**：
  1. 全仓源码（`crates/`、`apps/`、`scripts/`）与 `git` 记录中无该字符串；
  2. `target/release/lineto.exe` 及 `target/release` 内所有 `.exe/.dll/.rlib` 二进制均不含该字符串（Python 字节扫描结果为 0 命中），说明不是本项目静态编译的代码或 Rust 依赖输出；
  3. 精确字符串只在搜狗输入法安装目录的组件中命中：
     - `C:\Program Files (x86)\SogouInput\16.10.0.6125\SGTool.exe`
     - `C:\Program Files (x86)\SogouInput\16.10.0.6125\userNetSchedule.exe`
     - `C:\Program Files (x86)\SogouInput\Components\PicFace\1.1.0.3184\PicFace.dll`
     - `C:\Program Files (x86)\SogouInput\Components\PicFace\1.1.0.3184\PicFace64.dll`
     - `C:\Program Files (x86)\SogouInput\Components\PicFace\1.1.0.3184\SGPicFaceTool.exe`
     其上下文是搜狗内部配置/词库保存错误串：`load file error | save file is error | can't open file for write ! | write checknum failed ! | write configsize failed ! ...`。
  4. 同一运行期间，当前目录（用户运行目录 `H:\LineToIO\target\release` 以及仓库根）出现 `debug.log`，内容为搜狗输入法日志（`SGRenderLog`、`imeconvertstate.cpp`、`Local\sgime_skin...`），证明搜狗输入法组件确实会把日志/临时文件写到前台进程的当前目录。
- **进程、写入文件与路径**：输出这条错误的是搜狗输入法组件（`SGTool.exe` / `userNetSchedule.exe` / `PicFace` 组件之一）；由于是闭源第三方组件且未做内核级文件跟踪，具体是哪一个进程、尝试写哪个配置/缓存文件、绝对路径，以及是权限、路径不存在还是文件被占用，本轮未能确定；可确认不是 LineToIO 打开或写入的文件（项目字体路径只读系统字体，下拉与布局阶段无文件写调用）。
- **是否影响字体加载、缓存或 UI 布局**：不影响。字体加载走本项目的只读字体读取与 egui 内存字体表；字体候选展开的宽度膨胀已由上述布局链路完整解释，并在不依赖搜狗输出的测试与 release 实测中消失。

## 预防措施

- 所有纵向滚动区按同一规则使用 `scroll_bar_width` 扣除横向占用，禁用横向扩张；新增嵌套滚动内容时检查外框是否超过分配宽度。
- 布局诊断节点覆盖弹层/列表等子控件（本次新增 `font_list`），测试直接断言 `ui_layout_warning`、`ui_layout_last_log` 与节点 `actual <= allocated`。
- 涉及面板/弹层的改动至少跑多字族、多字号、反复展开收起的回归，并在 release 窗口实测后再宣称完成。
- 外部输入法/终端噪声不混入产品告警；遇到来源不明的终端输出先用二进制字符串与运行目录产物定位归属。
