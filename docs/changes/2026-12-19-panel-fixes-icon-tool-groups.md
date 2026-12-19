# 属性面板修复、应用图标与形状分组工具栏

- 日期：2026-12-19
- 关联草案：[UI 统一规范](../proposals/2026-12-18-ui-consistency.md)（2026-12-19 修订）
- 状态：自动验证与六项门禁通过，桌面观感待用户确认

## 用户反馈与根因

### 1. 「应用/取消」完全不起作用（截图 3）

**复现**：选中图形 → 改填充色 → 打开字体候选 → 点「应用」。日志显示字体草稿变成楷体，但文档未被修改。

**根因**：字体候选弹层从属性面板底部向下展开，直接盖住页脚。点「应用」的那一下实际落在弹层里的字体行上：改了字体草稿，应用没被触发。面板本身没问题，是浮层遮挡。

**修复**：
- 字体候选改为在面板右侧展开（`RectAlign::RIGHT_START`，间隔 8 点），永不覆盖页脚。
- 色盘同因同修：同样向下展开，改为右侧展开。
- 回归测试 `apply_commits_fill_while_font_popup_was_open`，按上述操作路径断言填充真正写入文档。

### 2. 字体名巨大并越出面板（截图 1、2）

**根因**：面板里的字体名用文档字号（示例里 36px）渲染，最大可到 96px，撑破面板并压住标题。

**修复**：界面文字固定 UI 字号（14）并单行截断；文档字号只影响画布文字。回归测试 `font_name_stays_small_and_inside_panel_at_large_document_size` 用 96px 字号断言面板内字体名仍是 12–18 点且不越出面板。

### 3. 字号区标题与内容不符

「字号」区里放的是常规/粗体按钮，标题改为「字重」；文档字号控件保留在「文字大小」。

### 4. 应用图标

- 新增 `tools/make_icon.py`：圆角渐变方块（品牌紫）+ 两个流程节点 + 连接箭头，4 倍超采样。
- 产物 `assets/icon.png`（512，窗口图标）与 `assets/icon.ico`（9 个尺寸）。
- `apps/lineto/build.rs` 用 `winresource` 把 ico 编进 exe 资源；失败只告警，不阻断构建。
- `main.rs` 用 `with_icon` 设置窗口/任务栏图标，与 exe 图标同源。

### 5. 工具栏形状分组

- 五个形状按钮合并为三个槽位：矩形类（直角/圆角/起止框）、圆形类（椭圆）、多边形类（菱形）。
- 左键点槽位用当前变体；右键展开变体菜单选择，选择后槽位图标同步更新。
- 各组独立记住变体，切换组不丢。
- `Tool`/`Toolbar` 公共结构未变，分组状态放在 app 的 `ShapeVariants`，画布与命令查找不受影响。

## 验证

- `cargo test --offline -p lineto-ui --lib`：66 项通过。
- `CARGO_NET_OFFLINE=true bash scripts/check-all.sh`：六项全部通过。
- `cargo build -p lineto`（debug 9.77 MB）与 `--release`（7.51 MB）成功，exe 含 `.rsrc` 资源段。
- 新增/改写回归：
  - `apply_commits_fill_while_font_popup_was_open`
  - `font_name_stays_small_and_inside_panel_at_large_document_size`
  - `toolbar_groups_shapes_into_three_vector_slots`
  - `real_toolbar_to_drag_create_select_and_resize_workflow`（改为三槽位）
  - `right_click_picks_group_variant_and_left_click_uses_it`

## 未验证 / 待确认

- 真实窗口里图标在任务栏、资源管理器、标题栏的显示效果（只核对了 exe 资源段存在）。
- 右键变体菜单的原生观感与候选右侧展开在窄窗口下的自适应。
- 「卡片估计都有类似的问题」：本轮只修了字体与色盘两个浮层，其余浮层未逐一实机排查。
