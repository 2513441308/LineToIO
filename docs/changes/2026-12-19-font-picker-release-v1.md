# 字体选择器、多字体与文件入口归档

- 日期：2026-12-19
- 关联草案：[UI 统一规范](../proposals/2026-12-18-ui-consistency.md)（本节为 2026-12-19 修订）
- 状态：自动验证与六项门禁通过，桌面交互待用户确认

## 用户要求

1. 顶栏文字图标 `T` 偏大，与其他矢量图标不一致。
2. 属性面板里不能直接选字体，必须经过 `…` 菜单，绕。
3. 字体列表没有样式预览，看不到字体长什么样，要参考 Word。
4. 删掉顶栏 `…` 按钮，入口并入左上三横杠主菜单。
5. 保存、另存为等新加的文件操作应放进主菜单。
6. 至少九种字体，大小和粗细都能调。

## 改动

### 文档模型（`crates/doc`）

- `FontFamily` 从 3 种扩到 11 种：微软雅黑、黑体、宋体、楷体、仿宋、隶书、幼圆、华文楷体、华文中宋、华文细黑、等线；新增 `FontFamily::ALL` 固定顺序。
- 新增 `FontWeight { Normal, Bold }`，`Style` 增加 `font_weight` 字段，默认 `Normal`。

### 序列化（`crates/io`）

- `font_family` 扩到 11 个稳定字符串标识；新增 `font_weight`（`"normal"`/`"bold"`）。
- 旧文件没有 `font_weight` 字段时按 `Normal` 读入，**不提升格式版本**：旧文件仍能无损打开。

### 字体加载（`crates/ui/src/fonts.rs`）

- `choices` 由系统实际存在的文件决定，缺哪个就少哪个，不出现死项。
- 首屏仍只读一份 CJK 字库（优先 `msyhl.ttc`），并替换原来的「单文件预算」写法；启动时把 11 个文档字族全部登记为命名 family，未加载时绑定回退链，避免访问不存在的 family。
- 后台读取改为**单任务 + 队列**：候选列表悬停会连续请求，若同时读全部字体，内存和磁盘都会抖。现在一次只读一个，完成即启动下一个，已加载/失败均去重。
- TTC 序号从 `font_file()` 单点返回，`FontData { index, .. }` 生效。
- 新增 `paint_galley` / `paint_bold_overlay`：粗体用同色微偏移叠画模拟。原因：11 种中文字体里只有雅黑、宋体、等线有系统粗体文件，其余字族会静默回退成常规体，用户看不出区别。

### 属性面板（`crates/ui/src/style_controls.rs`、`style_editor.rs`）

- 字体区常驻面板：当前字体名用**该字体本身**渲染，点开候选列表每行也是所见即所得，与 Word 一致。
- 新增「字号」区内的字重按钮（常规 / 粗体），与字号、对齐、文字色共用同一草稿。
- 悬停候选即请求后台预热；点选只改草稿，仍须「应用」才写历史。
- 删除 `show_more` 与 `MorePage`，`…` 弹层整块移除。

### 顶栏与主菜单（`app.rs`、`main_menu.rs`、`workspace_dialogs.rs`、`ui_icons.rs`）

- 删除顶栏 `…` 按钮；`T` 图标视域从 20 点收到 16 点，与其余 1.5 线宽矢量图标视觉一致。
- 主菜单新增文件组：新建画布（Ctrl+N）、打开…（Ctrl+O）、保存（Ctrl+S）、另存为…（Ctrl+Shift+S），与命令查找之间加分隔线。
- `Action` 增加 `New/Open/Save/SaveAs`；命令查找同步收录四条文件命令。
- 新增 `File/Open/Save` 三个 16 点矢量图标。
- **菜单遮挡**：属性面板从 `Order::Foreground` 降到 `Order::Middle`，菜单保持前景层。此前菜单下半截被面板盖住。

### 顺带修掉的一处抖动

字体「加载中…」提示原先放在滚动区顶部，读完就消失，导致下面的应用/取消整体上移、点击落空。现在状态行固定在页脚、单行截断，按钮位置不随加载状态变化。

## 验证

- `cargo test --offline -p lineto-ui --lib`：63 项通过，其中新增/改写：
  - `every_document_font_resolves_to_real_chinese_glyphs`：可用候选 ≥ 9 种、名称不重复、每种都有中文回退字形。
  - `picker_queue_loads_fonts_one_at_a_time_and_skips_loaded`：连续请求两种字体时一次只跑一个任务，已加载再请求不重复读。
  - `toolbar_has_no_more_button_and_keeps_uniform_icon_sizes`：顶栏无省略号圆点、`T` 横杠 ≤ 16.5 点。
  - `font_picker_lives_in_panel_and_applies_only_the_selected_target`：面板常驻字体区与字重按钮；候选点选是草稿，应用后才写文档，撤销可回。
  - `inline_editing_keeps_font_picker_reachable`：原位编辑期间字体选择器仍可选。
  - `main_menu_offers_file_commands_and_has_no_font_entry`：主菜单出现四条文件命令。
- `CARGO_NET_OFFLINE=true bash scripts/check-all.sh`：六项全部通过（fmt / clippy / test / 分层 / docs / 流程）。
- `cargo build -p lineto`（debug 9.70 MB）与 `cargo build --release -p lineto`（7.44 MB）均成功。

## 未验证 / 待确认

- 真实窗口里的字体预览观感、候选列表滚动与悬停加载手感。
- 11 种字体全部加载后的内存峰值未实测；既有探针只覆盖单字体切换口径。
- 高 DPI 与原位编辑期间展开候选列表的实机表现。
