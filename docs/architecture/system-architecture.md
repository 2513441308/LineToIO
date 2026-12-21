# LineToIO 系统架构现状

- 状态：系统架构基线快照（主体基于 `b35119d` 核验）并包含反向吸附实现注记
- 日期：2026-12-20
- 分支：`feat/font-picker`
- 核验基线：`b35119d92e333b19e57b8a9d862f13fe2b29d9e5`（主体结构核验；反向吸附为基线后新增，见实现注记）
- 关联设计草案：[图形拖动反向吸附自由箭头端点](../proposals/2026-12-20-arrow-reverse-snap.md)
- 关联变更记录：[图形拖动反向吸附自由箭头端点（第一版）](../changes/2026-12-20-arrow-reverse-snap.md)
- 阅读约定：本文主体保留 `b35119d` 基线核验时的结构说明（实线为基线现状，虚线或「建议·未实现」为当时设计建议，不可当时视为已实现）；反向吸附已完成实施，涉及该功能的段落已标注“已实现”并以变更记录为准。历史文档状态问题只在本文章节 8 给审计建议，本轮不改写其他历史文档。

## 1. Workspace 与 crate 职责

当前 workspace 成员为 `apps/*` 和 `crates/*`，共 1 个应用入口 + 7 个库 crate。各 crate 职责按 `Cargo.toml` 与 `src/lib.rs` 核验如下：

| 路径 / crate | 当前职责（代码事实） | egui 依赖 |
|---|---|---|
| `apps/lineto` | 桌面程序入口。`src/main.rs` 设置窗口默认 1100×720、最小 640×400、标题和图标，通过 `eframe::run_native` 启动 `LineToIoApp::new()`；自身不承载业务状态 | 是（eframe/egui） |
| `crates/ui` (`lineto-ui`) | 唯一的前端库。`app.rs` 的 `LineToIoApp` 是应用协调层；`canvas.rs` 是画布视图；`style_editor.rs`/`style_controls.rs`/`property_context.rs`/`color_picker.rs` 是属性面板；`toolbar.rs`/`main_menu.rs`/`workspace_dialogs.rs`/`titlebar.rs` 是外壳控件；`fonts.rs`/`text_editor.rs`/`shape_paint.rs` 负责文字、字体与形状绘制；`ui_style.rs`/`ui_icons.rs`/`ui_diagnostics.rs` 负责样式、图标与布局诊断；`arrow_canvas.rs`/`arrow_edit.rs`/`placement.rs`/`resize.rs` 负责具体交互 | 是 |
| `crates/engine` (`lineto-engine`) | 编辑会话：`Session`（持有 `Document`、`History`、`Selection` 和拖动平移状态）、`Command` 命令枚举、`History` 快照式撤销重做、粘贴重映射。所有文档修改意图经这里进入 | 否 |
| `crates/doc` (`lineto-doc`) | 文档数据模型：`Document`、`ElementStore`、`Element`、`ElementKind`（Shape/Text/Arrow）、`ArrowEndpoint`、`Style`、`TextRun`、`ShapeKind` 等；`arrow.rs` 解析箭头端点，`outline.rs` 提供真实轮廓交点 `boundary_point`；`Document::delete` 做级联删除 | 否 |
| `crates/geom` (`lineto-geom`) | 纯 f64 几何基础：`Point`/`Vec2`、`Rect`、`Segment`（含 `Segment::distance_to_point`）；不依赖其他业务 crate | 否 |
| `crates/render` (`lineto-render`) | 与渲染后端无关的显示列表：`Display`、`DisplayItem`（Shape/Arrow/Text）、`build(doc, selection)`；箭头在构建显示列表时调用 `doc.elements().arrow_points` | 否 |
| `crates/io` (`lineto-io`) | `.lto` 文件读写与格式版本（`FORMAT_VERSION = 1`）；`json.rs` 负责文档 JSON 编解码，`save` 先写临时文件再改名；Windows 上 `dialog` 提供原生文件选择器 | 否 |
| `crates/theme` (`lineto-theme`) | 纯设计令牌：明暗调色板、字体字号、圆角、间距、线宽等；不依赖 egui | 否 |

补充事实：

- `ElementStore` 目前是 `Vec<Element>` + `HashMap<ElementId, usize>` 索引（源码注释说明 v0.1 先用简单实现，接口为将来分块存储保留），支持按插入/绘制顺序 `iter()` 和反向 `iter_rev()`。
- `Document` 克隆包含 id 分配器状态，因此撤销快照回退后不会复用旧 id（`crates/doc/src/id.rs` 注释与实现）。
- `lineto-render` 当前只有显示列表构建，没有 SVG/PNG 导出后端；`lineto-io` 注释也标明 PNG/SVG 尚未实现。
- `lineto-engine` 的 `Cargo.toml` 声明了 `lineto-render` 依赖，但当前 `crates/engine/src` 未检索到 `lineto_render` 调用；这是依赖清单层的既有事实，阶段 5 质量检查时可评估保留还是清理。

## 2. Crate 依赖关系

### 2.1 当前真实依赖（来自各 `Cargo.toml`）

```mermaid
flowchart TD
  subgraph app["[现状] 应用与前端（允许依赖 egui）"]
    APP["apps/lineto<br/>main.rs / eframe 启动"]
    UI["lineto-ui<br/>LineToIoApp / CanvasView / 面板 / 字体 / 诊断"]
  end
  subgraph domain["[现状] 领域与引擎（不允许依赖 egui）"]
    ENGINE["lineto-engine<br/>Session / Command / History"]
    DOC["lineto-doc<br/>Document / Element / ArrowEndpoint / outline"]
    GEOM["lineto-geom<br/>Point / Vec2 / Rect / Segment"]
    RENDER["lineto-render<br/>Display 显示列表"]
    IO["lineto-io<br/>.lto JSON / 文件对话框"]
    THEME["lineto-theme<br/>设计令牌"]
  end
  subgraph implemented["[现状·已实现] 反向吸附模块（b35119d 基线之后加入）"]
    SNAP["lineto-engine::snap<br/>候选规划 / 绑定校验 / 原子复合命令"]
    OUTLINE["lineto-doc::outline_proximity<br/>六种形状真实轮廓距离"]
  end
  APP --> UI
  UI --> ENGINE
  UI --> DOC
  UI --> GEOM
  UI --> RENDER
  UI --> IO
  UI --> THEME
  ENGINE --> DOC
  ENGINE --> GEOM
  ENGINE --> RENDER
  DOC --> GEOM
  RENDER --> DOC
  RENDER --> GEOM
  IO --> DOC
  IO --> GEOM
  IO --> RENDER
  ENGINE --> SNAP
  DOC --> OUTLINE
```

- 实线关系均可在 crate 清单核验：`doc→geom`；`render→geom/doc`；`io→doc/geom/render`；`engine→doc/geom/render`；`ui→doc/engine/geom/io/render/theme`；`app→doc/engine/geom/render/ui`。
- `lineto-theme`、`lineto-geom` 无内部依赖；`lineto-ui` 及 `apps/lineto` 是唯一允许 egui/eframe 的位置。
- 现有门禁 `scripts/check-layers.sh` 按显式允许表检查 crate 依赖方向，并逐个检查 `lineto-theme/geom/doc/render/io/engine` 的 `cargo tree` 不含 `egui`；`scripts/check-layers-test.sh` 用注入方式覆盖 `clean`、`resolution-error`、`forbidden-layer`、`forbidden-egui` 四个回归。后续反向吸附不需要新建另一套门禁，只需继续扩展这套既有检查。
- 已实现边界（b35119d 基线后新增）：吸附候选与决策放在 `lineto-engine::snap`，文档绑定/轮廓距离放在 `lineto-doc::outline_proximity`，基础距离原语由 `lineto-geom` 提供；`lineto-ui` 的 `ShapeDragDraft` 只做草稿、输入、预览和 `14.0/locked_zoom` 阈值换算，释放时调用一次 `Command::TranslateShapeAndSnap`。没有把屏幕坐标或 UI 状态写进 `doc`，Render 未参与绑定决策。

## 3. 应用启动和每帧执行流程

### 3.1 启动

1. `apps/lineto/src/main.rs` 构建 `egui::ViewportBuilder`（1100×720、最小 640×400、标题 `LineToIO`、内嵌 PNG 图标），通过 `eframe::run_native` 启动。
2. 创建 `LineToIoApp::new()`：建立 `Session`（含 `Document`、`History`、`Selection`）、`CanvasView`、`Toolbar`、`MainMenu`、`WorkspaceDialogs`、`StyleEditor`、`Theme::light()`，带子状态包括 `shape_variants`、`tool_styles`、`clipboard`、`file_path`、`file_notice`、`layout_warning_shown` 和字体加载器状态。
3. 首帧 `eframe::App::ui` 调用 `ensure_fonts`：`fonts::FontLoader::install(ctx)` 安装随包 CJK 基础字体并启动 Windows 系统目录元数据发现；Windows 上首帧调用 `tint_titlebar` 给系统标题栏着色。

### 3.2 每帧实际顺序（`crates/ui/src/app.rs::show_contents`）

```mermaid
flowchart LR
  subgraph actual["[现状] 每帧执行顺序（已实现）"]
    A["eframe::App::ui()"] --> B["ensure_fonts / tint_titlebar"]
    B --> C["show_contents()"]
    C --> D["ui_style::install + ui_diagnostics::begin_frame"]
    D --> E["字体加载器 poll；扫描文档文字请求常规/粗体"]
    E --> F["对话框焦点的恢复；全局快捷键处理"]
    F --> G["top_toolbar / menu_button"]
    G --> H["style_editor.sync_context + style_editor.show"]
    H --> I["收集 regions；audit_frame 生成布局告警并去重"]
    I --> J["CentralPanel::no_frame → canvas.show(ui, session, toolbar)"]
    J --> K["CanvasView：指针输入 → 命令或草稿；draw_elements 绘制"]
    K --> L["空画布提示 / zoom_pill / history_controls / file_notice"]
    L --> M["workspace_dialogs.show；字体草稿延迟请求"]
  end
  subgraph snap["[现状·已实现] 反向吸附接入点（b35119d 基线后）"]
    R["ShapeDragDraft 释放：UI 按 14.0/锁定 zoom 换算文档阈值"] -.-> T["Command::TranslateShapeAndSnap 原子提交"]
    T -.-> J
  end
```

逐项说明（对应代码事实）：

1. **样式与诊断初始化**：`ui_style::install(&ctx)`；`ui_diagnostics::begin_frame(&ctx)` 清空/准备本帧诊断。
2. **字体维护**：`FontLoader::poll` 合并系统与随包候选并接收按需读取的字面；遍历文档文字的基础样式和行内覆盖，请求常规或独立粗体；同步 `font_warning`。
3. **焦点与快捷键**：`dialogs.restore_focus`；无对话框时处理命令查找快捷键（Ctrl/Cmd+K）；在无对话框、无原位文字编辑且 egui 不抢占键盘输入时，处理 `T`/`V`、撤销重做、删除、新建、打开、保存、复制、粘贴、全选等快捷键。
4. **顶部与菜单**：`top_toolbar` 绘制选择/形状槽位/箭头/文字按钮，`menu_button` 绘制左上主菜单并执行 `Action`。
5. **属性面板同步与显示**：按当前工具 `tool_styles.get` 设置 `canvas.new_style`；`style_editor.sync_context` 跟随当前工具/选择；`style_editor.show` 渲染面板并返回可能的 `TextAction`（完成/取消原地文字编辑），同时写入 `style_preview`。
6. **布局诊断**：读取 `top_tools_rect`、`object_properties_rect`、`zoom_rect` 三个区域，调用 `ui_diagnostics::audit_frame`；告警内容变化时才更新提示条，避免同内容每帧刷新时间触发提示条重绘循环。
7. **画布**：`CentralPanel::no_frame().show` 调用 `CanvasView::show`。非交互/文字编辑/浮层阻挡时走仅绘制分支；否则处理缩放、平移、放置、选择、框选、拉伸、箭头创建与端点编辑、形状拖动、文字编辑入口。草稿在 UI 本地，提交时调用 `Session::execute`。
8. **叠加层与对话框**：空画布提示、缩放胶囊、紧贴其右侧的撤销/重做条、文件提示条、`workspace_dialogs.show`（帮助/命令查找等）。
9. **字体草稿延迟请求**：本帧属性面板选择或文字编辑草稿变化后，向加载器请求对应常规/粗体字体。

注意：当前不存在独立于 `apps/lineto` 的纯应用逻辑 crate；`LineToIoApp` 位于 `lineto-ui` 的 `app.rs`，承担应用协调职责，`apps/lineto` 只做进程/窗口入口。

## 4. UI、Engine、Document 的数据流

### 4.1 状态归属

| 层 | 持有状态（代码事实） | 不持有 |
|---|---|---|
| `apps/lineto` | eframe 启动参数/图标 | 文档、历史、UI 业务状态 |
| `LineToIoApp`（`lineto-ui/app.rs`） | `Session`、`CanvasView`、`Toolbar`、`ShapeVariants`、`ToolStyles`、`MainMenu`、`WorkspaceDialogs`、`StyleEditor`、`Theme`、字体加载器/字体列表/告警、当前文件路径、剪贴板元素快照、文件提示、`layout_warning_shown` | 直接修改 `Document` 内部字段 |
| `CanvasView`（`lineto-ui/canvas.rs`） | 视口平移/缩放状态与缩放动画锚点、`new_style`、`style_preview`、`placement`、`resizing`、`arrow_edit`、`dragging`、`marquee`、`text_editor`、输入阻挡标志 | 正式文档状态；交互草稿需经 `Session` 提交 |
| `Session`（`lineto-engine`） | `Document`、`History`、`Selection`、当前单个元素的 `Translation { id, recorded }` | egui 类型、像素/屏幕阈值、字体文件 |
| `Document`（`lineto-doc`） | 元素集合（形状、文字、箭头及其 `ArrowEndpoint` 绑定）、id 分配器 | 渲染状态、选择状态、历史栈、UI 状态 |

### 4.2 主要数据流

```mermaid
flowchart LR
  subgraph actual["[现状] 实际数据流"]
    IN["egui 指针/键盘事件"] --> CV["CanvasView::show()"]
    CV --> DRAFT["UI 本地草稿<br/>placement / resizing / arrow_edit / text_editor / marquee"]
    DRAFT -->|"释放或确认：构造 Command"| EXEC["Session::execute(cmd)"]
    EXEC --> CHECK{"changes_document 校验"}
    CHECK -->|"无效/无变化"| DROP["直接返回；不记历史、不清重做"]
    CHECK -->|"有效"| SNAP["History.record(旧 Document 克隆)"]
    SNAP --> MUT["按命令修改 Session.doc"]
    MUT --> BUILD["lineto_render::build(doc, selection)"]
    BUILD --> DISP["DisplayItem：Shape / Arrow / Text"]
    DISP --> PAINT["CanvasView::draw_elements → egui::Painter"]
    PAINT --> SCREEN["窗口画面"]
    CV -->|"每帧 draw_elements"| BUILD
  end
  subgraph suggested["[现状·已实现] 反向吸附的数据流（b35119d 基线后）"]
    RELEASE["ShapeDragDraft 释放（UI 文档坐标 + 14/锁定 zoom）"] -.-> DECISION["Engine plan_reverse_snap 候选与绑定校验"]
    DECISION -.-> TX["execute_translate_shape_and_snap 同一快照提交位置与绑定"]
    TX -.-> MUT
  end
```

关键入口：

- 新建形状：`CanvasView` 放置工具/单击 `Command::AddShape`；`LineToIoApp` 的属性面板修改通过命令/预览路径进入（`style_preview` 仅用于本帧预览，提交时由 `Session` 记录）。
- 形状拖动（反向吸附已实现）：`CanvasView` 命中形状后创建本地 `ShapeDragDraft`（不修改文档、不逐帧发命令）；拖动期间克隆预览文档并锁定 zoom；释放时非零位移只执行一次 `Command::TranslateShapeAndSnap`，零位移不提交；文字/箭头等非形状对象仍走既有 `begin_translation` + `Command::Translate` 路径。
- 拉伸：UI 维护 `ResizeDraft` 预览，松手由 `finish_resize` 提交 `Command::Resize`，一次一步。
- 箭头创建与端点编辑：`arrow_canvas.rs` 的 `arrow_endpoint_at`/`snap_shape_at` 只对箭头端点做屏幕 14 像素形状吸附；释放时提交 `Command::AddArrow` 或 `Command::SetArrowEndpoints`。
- 文字编辑：`text_editor.rs` 草稿保存在 UI；确认时已有目标发 `Command::EditText`，新建发 `Command::AddText`；取消直接丢弃草稿。
- 文件操作：`LineToIoApp::save` 调用 `lineto_io::save`；打开调用 `lineto_io::open` 后 `Session::load(doc)`（清空历史和选择）。
- 复制粘贴：`LineToIoApp::copy_selection` 保存选中元素克隆；粘贴发 `Command::Paste`，`Session::paste` 重映射 id 并对绑定做集合内重绑/集合外退化。
- 撤销/重做：`Session::undo/redo` 直接替换文档快照并清空选择。

## 5. Command、History、Transaction 的工作机制

### 5.1 Command 与执行顺序（当前实现）

`crates/engine/src/command.rs` 当前命令集合：

`AddShape`、`AddText`、`Resize`、`SetStyle`、`SetText`、`EditText`、`Connect`、`AddArrow`、`SetArrowEndpoints`、`Delete`、`Translate`、`Paste`。

`Session::execute` 顺序：

1. 检查是否属于当前拖动合并：只有 `translation` 存在且命令为 `Command::Translate { ids, .. }` 且 `ids == [translation.id]` 时 `grouped = true`；否则调用 `end_translation()` 结束当前平移分组。
2. 调用 `changes_document(&command)` 做题面/几何校验（有限数、尺寸、目标存在、真正发生改变等）；返回 `false` 直接返回，不记录历史，也不清空 redo。
3. 若当前 `translation` 还没有记录过快照（`recorded == false`），执行 `history.record(self.doc.clone())`；随后标记 `recorded = true`。这一步是“同一拖动只撤销一步”的实现方式。
4. 执行命令分支修改 `Document`/`Selection`。
5. 没有通用 `Batch`/复合命令；除上述同 id `Translate` 外，任何新命令都会结束当前平移分组并各自触发一次快照记录。

### 5.2 拖动事务现状与限制

- `begin_translation(id)` 仅对形状、文字或含 `Free` 端的箭头设置 `Translation { id, recorded: false }`；`end_translation` 清空。
- `translate` 本身只改变形状/文字的 `bounds` 和箭头自由端点；`ArrowEndpoint::Bound` 经 `translated` 保持绑定。
- 因此“形状拖动后自动吸附自由箭头”不能靠现有连续命令直接完成：若 UI 松手后再发 `SetArrowEndpoints`，第 1 步会因命令不是 `Translate` 而结束平移，第 3 步会再记录一份快照，造成两步撤销；若绕过 `Session` 直接改 `doc`，则绕过分层、校验和撤销。
- 反向吸附已采用方案 B 实现（b35119d 基线后）：新增 `Command::TranslateShapeAndSnap` 与 `Session::execute_translate_shape_and_snap`，在临时文档上完成候选规划、位移应用、绑定校验后只记录一次 History 并替换正式 Document；UI 使用本地 `ShapeDragDraft`，拖动中不修改正式文档，释放时只提交一次该复合命令。失败时文档、History 与 Redo 均保持不变。

### 5.3 撤销重做流程（当前 `History`）

`History` 使用整份 `Document` 克隆快照：`undo: Vec<Document>`、`redo: Vec<Document>`，默认容量 200；`record` 压入 undo 并清空 redo。`Session::undo/redo` 先 `end_translation`，再替换 `doc` 并清空 `selection`。

```mermaid
flowchart TD
  A["拖动开始：begin_translation(id)"] --> B["Session.translation = Some{id, recorded:false}"]
  B --> C{"首次有效 Translate?"}
  C -->|"是：recorded=false"| D["History.record(doc.clone())<br/>压入 undo；清空 redo；recorded=true"]
  C -->|"后续同 id Translate"| E["不重复记录快照"]
  D --> E
  E --> F["修改 Document 的平移字段（逐帧合并）"]
  F --> G["松手 / 取消 / 切换：end_translation()"]
  G --> H["undo()：end_translation；弹出 undo 快照；当前 doc 压入 redo；替换 doc；selection.clear"]
  H --> I["redo()：end_translation；弹出 redo 快照；当前 doc 压入 undo；替换 doc；selection.clear"]
  I --> J["下一次有效 record 清空 redo（新历史分支）"]
  F -.->|已实现：反向吸附释放（独立复合命令，非 Translate 分组）| K["execute_translate_shape_and_snap：同一快照内应用位移 + 绑定<br/>一次 History 记录；撤销/重做同时恢复位置与绑定；取消恢复起始文档"]
```

## 6. Render 与 UI 的边界

### 6.1 现状

- `lineto-render::build(doc, selection)` 从 `Document` 和选择集生成抽象 `Display`，不接触 egui：
  - Shape → `DisplayItem::Shape { bounds, style, kind, text, text_runs, selected, corner_radius }`
  - Text → `DisplayItem::Text { bounds, text, text_runs, style, selected }`
  - Arrow → 调用 `doc.elements().arrow_points(*start, *end)` 解析两端（绑定端取当前形状的真实轮廓），生成 `DisplayItem::Arrow { start, end, style, selected, arrow_head, stroke_style, label }`；解析失败则跳过该箭头。
  - `Display.bounds` 汇总所有元素包围盒，供“适应画布”等使用。
- `CanvasView::draw_elements` 消费 `DisplayItem` 并翻译为 `egui::Painter` 调用：形状经 `shape_paint::paint`（与工具栏图标、创建预览共用轮廓实现）、文字经 `text_editor::paint_runs` → `CanvasText::paint_runs`、箭头由画布按屏幕坐标画线/头/选择高亮；网格、选择框、控制点、拖动草稿、吸附标记等也属于 UI 绘制层。
- 字体相关（`fonts.rs`：`UiText`/`CanvasText`、系统字体加载、粗体真实字库加载与降级偏移叠画、字距补偿、像素墨迹测试模块 `text_ink.rs`）全部在 `lineto-ui`；`lineto-doc` 只保存 `FontFamily`/`FontWeight` 等数据字段。
- UI 布局诊断（`ui_diagnostics.rs`、`ui_style.rs`）在 UI 层收集 `LayoutNode` 并在每帧审计，不改变几何；它只判断已产生的布局并报告越界/重叠/滚动冲突/重复文字绘制。
- `lineto-render` 没有后端状态，也没有导出实现；将来增加 SVG/PNG 后端时读取同一份 `Display`，无需改文档模型。

### 6.2 边界结论

- 只有 `lineto-ui` 和 `apps/lineto` 依赖 egui；`doc`/`engine`/`geom`/`render`/`io`/`theme` 保持无 egui 依赖，由 `scripts/check-layers.sh` 强制。
- 渲染显示与命中/边界/箭头解析共享文档几何（箭头显示来自 `arrow_points`），UI 不另写一套箭头端点公式。
- 形状轮廓绘制目前在 `lineto-ui/shape_paint.rs` 与 `lineto-doc/outline.rs` 各司其职：前者负责屏幕绘制，后者负责文档几何交点；两者不是同一份代码，但都按 `ShapeKind` 语义实现，修改形状轮廓时需要同步核对测试（本项为现状事实，不是本轮改动）。

## 7. 阶段 1 核验记录：仓库与历史提交

### 7.1 当前仓库状态（核验时）

- 分支：`feat/font-picker`
- HEAD：`b35119d92e333b19e57b8a9d862f13fe2b29d9e5`（提交 `修复内联编辑降级粗体叠画原点错位并补充像素级回归`）
- 工作区：核验开始时仅有原有未跟踪 `debug.log`（外部搜狗输入法日志，不读取、不修改、不提交）；本轮新增/修改仅限文档文件，生产代码与测试代码零改动，未执行 Git commit。
- 核验命令与证据：`git status --short`、`git branch --show-current`、`git rev-parse HEAD`、`git log --oneline -8`、`git show --stat`/`git show` 对 `530b2fa`、`a1b0976`、`b35119d`（以及失败尝试 `fac6c67`）逐项查看实际 diff；依赖关系对照各 crate `Cargo.toml` 与 `scripts/check-layers.sh`。

### 7.2 历史提交实际内容（不是仅依据 handoff 描述）

| 提交 | 实际统计（`git show --stat`） | 核验到的实际改动 | 与文档/结论的关系 |
|---|---|---|---|
| `530b2fa` | 20 files changed, +1960/-452 | `crates/ui/src/fonts.rs` 拆分 `UiText`/`CanvasText`、真实粗体按需加载与降级偏移、`paint_runs`/`paint_bold_runs`；`text_editor.rs` 去重；`ui_style.rs` 增加 `CardGeometry`/`show_geometry`；`ui_diagnostics.rs` 扩展节点/告警规则；`app.rs` 布局告警去重与粗体请求；`style_editor.rs`/`style_controls.rs`/`color_picker.rs` 面板与控件调整；`.gitignore`、`AGENTS.md`；新增 UI 基础层与粗体重叠草案/变更文档 | 该提交**不是**只修粗体，而是 UI 基础层改造 + 粗体重叠/布局告警修复合并入库；`docs/changes/2026-12-19-ui-foundation-in-progress.md` 仍写“实施中，未提交”已过时 |
| `a1b0976` | 13 files changed, +488/-46 | `ui_style.rs` 新增 `scroll_bar_width`；`style_editor.rs` 滚动视口使用 `auto_shrink([true,false])` 并扣除滚动条宽度；`style_controls.rs` 字体列表按 `可用宽度 - scrollbar` 约束、`auto_shrink([true,false])`、记录 `font_list` 诊断节点、候选名省略号及测试；`app_tests.rs` 新增 11 字族×多字号×反复展开收起测试；文档新增字体宽度根因报告与变更 | 提交信息对应“字体候选展开导致面板宽度逐帧膨胀”，`docs/changes/2026-12-20-font-list-width-feedback.md` 状态仍标“待提交”，实际已入库 |
| `b35119d` | 15 files changed, +1083/-2 | 生产代码实际只有 `text_editor.rs` 9 行变化：`paint_suspended` 改为传 `text_runs`、`show_at` 使用 `galley_origin = out.galley_pos - vec2(out.galley.rect.left(), 0.0)`、`paint` 加 `#[cfg(test)]`；`fonts.rs` 仅增加 4 个测试读取辅助；`lib.rs` 仅 test 构建声明 `text_ink`；新增 781 行测试专用 `text_ink.rs`；`.gitignore` 增加 `!docs/data/**/*.png`；新增 inline-bold 草案/变更/问题报告和 `docs/data/2026-12-20-inline-bold-overlap-edit-origin/` 对比图与 README | 本轮修复是编辑态叠画原点对齐，不是再次调整字距/偏移；大量新增是像素级测试与证据。文档当前仍标“待提交”，实际已入库 |
| `fac6c67`（历史尝试，保留） | 8 files changed, +328/-32 | `fonts.rs` 将旧 4 向偏移改为 3 向受控偏移、`bold_strength` 上限 1.6、`fake_bold_tracking = bold_strength + 0.35`；`CanvasText::paint_runs` 去掉裁到形状内容区、改为中心对齐；`text_editor.rs` 改用 `pivot(LEFT_CENTER)` 并加溢出测试；文档新增 bold-and-overflow followup | 该提交修好了排版字距/溢出，但未发现编辑态叠画原点错位问题；`fac6c67` 是曾尝试但未解决编辑态重叠的历史记录，**不把它改写成成功**，后续由 `a1b0976`/`b35119d` 补充处理其他根因 |

### 7.3 当前代码事实与文档描述的差异（核验结论）

1. `b35119d` 基线核验时：`ArrowEndpoint`、`Translate`、`History` 中 `Translate` 不产生绑定；`History` 是快照式；`Session` 只有单元素 `Translate` 分组，没有通用事务/复合命令。反向吸附完成后（b35119d 之后）新增 `Command::TranslateShapeAndSnap` 与 `execute_translate_shape_and_snap`，由专用原子路径一次提交位移和多箭头绑定；`docs/proposals/2026-12-18-connectors.md` 的 V2 描述仍为旧箭头连接规格，反向吸附由 [2026-12-20-arrow-reverse-snap.md](../proposals/2026-12-20-arrow-reverse-snap.md) 与 [对应变更记录](../changes/2026-12-20-arrow-reverse-snap.md) 说明。
2. `docs/proposals/2026-12-19-ui-foundation-stage.md` 和 `docs/changes/2026-12-19-ui-foundation-in-progress.md` 把 UI 基础层和粗体修复写成“实施中/未提交”，与 `530b2fa` 实际入库不一致；其中“粗体不再带额外字距”的描述也被 `fac6c67` 的 `fake_bold_tracking` 取代，只能作为历史记录保留。
3. `b35119d` 基线核验时 `lineto-engine` 的 `Cargo.toml` 声明 `lineto-render` 但源码未使用（阶段 5 可核对清理）；`lineto-geom` 尚无形状轮廓距离；`lineto-doc` 的 `boundary_point` 是径向交点而非最近距离。反向吸附第一版已实现 `Command::TranslateShapeAndSnap` + UI `ShapeDragDraft`（`crates/ui/src/shape_drag.rs`）、`doc::outline_proximity` 真实轮廓距离和 `engine::snap` 候选规划/校验；`SnapCandidate`/`SnapConfig`/`SnapResult` 及统一交互状态机仍是后续待评估方向，未在第一版实现，详见变更记录。

## 8. 文档状态审计建议

以下保留 `b35119d` 基线核验时的历史文档审计建议；按范围要求**不删除、不大范围重写历史文档**，保留失败尝试与证据。反向吸附相关的提案、README、架构说明和对应变更记录已在 2026-12-20 实现完成后同步；表中其他历史文档状态仍留待后续阶段 4 审计。

| 文档 | 当前问题（核验时） | 建议处理 |
|---|---|---|
| `docs/proposals/2026-12-19-ui-foundation-stage.md` | 状态“已确认，实施中”；正文写工作区未提交，列出的四项待完成 | 标记为已实施/部分被后续批次替代，关联 `530b2fa`、`a1b0976`、`b35119d`；保留原实施记录 |
| `docs/changes/2026-12-19-ui-foundation-in-progress.md` | 写“实施中，未提交”；粗体策略描述与当前 `fake_bold_tracking` 不一致 | 保留历史内容，追加被 `530b2fa`/`fac6c67` 后续修正的说明，不删除旧失败描述 |
| `docs/proposals/2026-12-20-bold-overlap-and-layout-alert-loop.md`、对应 change | 标记 release 窗口目视复验待补做；未反映后续 release 实测 | 关联 `a1b0976`/`b35119d` 及真实窗口证据；保留“当时未验”的事实 |
| `docs/proposals/2026-12-20-bold-and-overflow-followup.md`、对应 change | 状态“已完成（release 目视待验）”，与后续验证脱节 | 补充后续验证入口与仍待确认项，不把后续修复混写成本提交已完成 |
| `docs/changes/2026-12-20-font-list-width-feedback.md` | 状态末尾“待提交” | 补记已提交 `a1b0976`，保留原根因与测试证据 |
| `docs/changes/2026-12-20-inline-bold-overlap-edit-origin.md` | 状态末尾“待提交” | 补记已提交 `b35119d`，保留原像素对比与失败尝试 |
| `docs/proposals/README.md` | 原先列表缺少 `2026-12-20-inline-bold-overlap-edit-origin.md`；多个绘图规格仍标“未实施”，与已入库提交（如 `403b4dc`、`f050182`、`ccb45c3`）不一致 | 已补登 inline-bold 与反向吸附草案，并将反向吸附状态同步为已实施；其余状态留待阶段 4 统一审计，保留原条目 |
| `docs/changes/README.md`、`docs/issues/README.md` | 列表缺少部分 12-20 新增记录（如 `2026-12-20-inline-bold-overlap-edit-origin.md` 变更/问题） | 统一补登记；不改历史文件正文 |
| `docs/README.md` | 索引存在但部分状态滞后（如“待提交/待验证”）；新增反向吸附草案、实现变更记录和架构目录 | 已同步反向吸附状态与实现变更记录条目；阶段 4 统一刷新其余旧条目状态 |
| `docs/handoff/2026-12-19-ui-foundation-current-state.md` | 已追加最新进展，但标题/基线仍是 `f098d57`，下一步待办与 12-20 之后事实混排 | 在下一批次开始时按最新 HEAD 更新交接单，旧条目仅追加不改写 |

## 9. 当前实现与建议设计对照及后续优先级

说明：下表左栏为 `b35119d` 基线核验事实，右栏记录设计基线在后续反向吸附第一版中的实际落地状态；未完成项已明确标注为后续/未实现。

| 能力/项 | `b35119d` 基线代码（已核验） | 反向吸附第一版当前实现状态 |
|---|---|---|
| 箭头绑定 | `ArrowEndpoint::Free/Bound`；`arrow_points` 解析绑定轮廓并跟随形状 | **已实现**：保持模型和文件格式不变，只处理 Free 端点的释放期自动绑定，不抢占 Bound |
| 吸附方向 | UI `arrow_canvas.rs` 只在箭头创建/端点编辑时吸附形状，阈值 14 个 egui 逻辑点 | **已实现**：Shape 拖动释放时通过 `Command::TranslateShapeAndSnap` 吸附自由箭头端点；拖动期间锁定 zoom，UI 按 `14.0/locked_zoom` 换算文档阈值；旧箭头创建/端点编辑吸附保持原行为 |
| 事务/历史 | `History` 快照；`Session` 仅同 id `Translate` 分组；无 Batch/复合命令 | **已实现**：方案 B，`Command::TranslateShapeAndSnap` + UI 本地 `ShapeDragDraft`，释放时一次原子提交；一次拖动一步撤销/重做；取消丢弃草稿，不改文档/历史/redo；失败不写入 History/不破坏 Redo |
| 决策/几何 | `doc::boundary_point` 径向交点；`geom::Segment::distance_to_point`；无引擎候选查找 | **已实现**：`lineto-doc::outline_proximity` 真实轮廓距离（内部/边界/外部）；`lineto-engine::snap` 负责候选规划与绑定决策；`SnapCandidate/SnapConfig/SnapResult` 仍仅为后续待评估方向，未实现 |
| 端点解析与格式 | `Bound(ElementId)` + 径向 `boundary_point`/`arrow_points`；`.lto` 已支持 Free/Bound | **已保持约束**：不改 `ArrowEndpoint`/`.lto`；不承诺绑定瞬间端点位置不变，但要求轮廓有效、无 NaN/Inf、`valid_arrow` 合法、无自连接、无方向反转；无法满足时跳过该绑定或整体拒绝 |
| 统一连接点/空间索引/交互状态机 | 无统一连接点；元素遍历为简单 `Vec` 遍历；交互草稿分散在 `CanvasView` | **未实现（长期预留）**：不引入 R-tree 或新框架；旧箭头创建吸附与反向吸附决策统一仍列为后续事项 |
| 测试体系 | `cargo test` 单元/集成测试 + `text_ink.rs` 像素回归；门禁含分层、docs、流程文档 | **已实现**：反向吸附补齐 Doc/Engine/UI 测试与六种形状 Go/No-Go；完整命令与真实 GUI 验收见变更记录；未引入新门禁 |
| 交付状态 | 已完成仓库、历史提交和代码核验，产出系统架构与设计文档 | 反向吸附第一版已完成实现、Save/SaveAs 与真实 Ctrl+C/V 边界修复、形状预览/选中框/控制点同步、自动化与真实 Windows GUI 验收；文档已同步（尚未执行 Git commit） |

后续顺序：阶段 1 现状核验（已完成）→ 阶段 2 设计评审并修订为设计基线（已完成）→ 阶段 3 反向吸附第一版实施与真实 GUI 验收（已完成）→ 阶段 4 历史文档状态审计与架构维护（反向吸附相关同步已完成，其余历史文档待后续审计）→ 阶段 5 依赖方向、重复逻辑、UI/Engine 边界与完整发布检查（待后续批次）。
