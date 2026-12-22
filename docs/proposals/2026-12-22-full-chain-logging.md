# 开发草案 · LineToIO 全链路日志方案

- 状态：已确认，实施中（按批次落地，验收证据见变更记录）
- 日期：2026-12-22
- 分支：`feat/font-picker`
- 基线提交：`e132d81`
- 关联变更记录：[全链路日志实施](../changes/2026-12-22-full-chain-logging.md)

## 现状与问题

项目没有统一日志设施，也没有直接声明 `log` / `tracing`。运行时诊断只有几处零散的 `eprintln!`：

- `crates/ui/src/ui_diagnostics.rs`：`[ui-layout]` 布局告警，只在内容变化时打印；
- `crates/ui/src/canvas.rs`：`[arrow-trace]` 箭头输入跟踪，需 `LINETO_ARROW_TRACE=1`；
- `apps/lineto/src/main.rs`：任务栏图标加载失败；
- `crates/ui/src/fonts.rs` 测试内 `FONT_READY` / `LINETO_FONT_PROBE` 探针。

这些输出只进终端 stderr，没有级别、时间、模块、事件序号和操作编号，无法把「界面输入 → 编辑会话 → 文档变更 → 画布绘制 → 保存」串成一条链路；文档读写、命令与撤销、设置、字体后台任务大多没有日志。`scripts/run-desktop.py` 的 `startup.log` 只是开发探针的子进程输出重定向。

## 方案选择

采用 `tracing` + `tracing-subscriber`：

- 记录事件的 crate 直接声明 `tracing`；只有桌面程序 `apps/lineto` 依赖 `tracing-subscriber`，由它接收、筛选并写盘。
- 复用 `Cargo.lock` 已锁定的 `tracing 0.1.44`；新增 `tracing-subscriber`（关闭默认特性，只用 `std` + `registry`）与内部小 crate `lineto-log`（`crates/log`）。
- 不采用 `tracing-appender`：轮转、实例槽位、有界队列和丢弃计数由桌面端自行实现，便于控制 4 MiB 轮转、实例上限和退出排空。
- `lineto-log` 负责：会话号 `session_id`、操作号 `op_id`、后台任务号 `task_id` 的分配与传递，文本 / JSON 行格式化和 UTC 时间戳，以及测试用内存收集器。它只依赖 `tracing` / `tracing-core`，不依赖 UI 或 egui。

```
桌面入口 main
  └─ 配置级别、隐私字段和输出
       └─ 有界队列 → 后台线程 → 本机轮转文件

界面手势 / 菜单 → 编辑会话 → 图纸状态
                      ├─ 画布绘制 → 记录实际使用的修订号
                      └─ 文件读写 → 记录读写结果和保存点

字体后台任务、设置读写、启动诊断也进入同一收集入口
```

分层边界：UI 记录用户选择和手势结果，engine 记录命令和文档是否真的改变，io 记录读写阶段；`doc`、`render` 继续负责数据与计算。`render::build` 只生成绘制数据，实际绘图指令由 `CanvasView::draw_elements` 提交，因此在画布入口记一次绘制结果，底层循环不逐对象记日志。引擎、文档和 IO 层不依赖 UI，也不选择日志目录。

## 关联字段与串联规则

公共字段：UTC 时间、级别、模块（target：`ui` / `engine` / `io` / `app`）、事件名、结果、事件序号 `seq`、日志格式版本 `v=1`。

- `session_id`：每次启动生成一个新编号，只由时间、进程号等混合得到，不含用户名、机器名或路径。
- `op_id`：箭头手势被画布接收时分配，随草稿跨帧保留；释放、明确取消或拒绝时只记一次终态。撤销、重做、保存、打开、删除、粘贴、文字编辑等各自分配操作号。有直接因果时带 `parent_op_id`（如保存后打开新图）。
- `doc_generation` + `revision`：复用 `Session::document_generation` 与 `History::revision`（补充公开只读访问）。新建或打开会换代，撤销会回到旧修订号，两者一起记录。渲染合并更新时只记实际使用的版本，不补写不存在的中间帧。文本格式中显示为 `doc=2/8`。
- `task_id`：字体任务在真正入队时分配，随队列、工作线程和回执传递；只有确实由某次操作触发时才带当时的 `op_id`。缓存命中与重复请求不记日志。
- `frame`：egui 累计帧号，用于核对界面时序。

预期输出示例（省略时间与公共字段，四列同属一个应用会话，`2/8` 表示第 2 代文档、修订 8）：

```
INFO ui       arrow.drag.begin        op=41  doc=2/7
INFO engine   command.finished        op=41  command=set_arrow_endpoints  result=applied  doc=2/7→2/8
INFO ui       arrow.drag.finished     op=41  result=committed
INFO ui       render.queued           op=41  frame=208  doc=2/8  preview=false
INFO engine   history.undo.finished   op=42  result=applied  doc=2/8→2/7
INFO ui       render.queued           op=42  frame=212  doc=2/7  preview=false
INFO io       document.write_result   op=43  result=ok  doc=2/7
INFO ui       document.save_finished  op=43  result=saved  doc=2/7
```

`render.queued` 只证明画布提交了该版本的绘图指令，不代表 GPU 已显示或像素正确。拖动预览最多记录进入或退出状态，不记录坐标和逐帧变化。进程崩溃时只有开始事件的操作结果未知。编号不写入图纸，重开文件会得到新编号，不能用两个编号断言文件内容相同。

## 事件接入清单

| 入口 | 事件与字段 | 级别与去重 |
|---|---|---|
| `CanvasView::show`、`cancel_drag_drafts`、`finish_arrow_drag`、`TextEditor::confirm/cancel` | 操作接收与终态：工具、操作类型、结果、固定原因码 | INFO。一次手势一次开始、一次终态；已有实时平移若已改文档，记「中止但保留修改」 |
| `Session::execute`、`undo/redo` | `command.finished`：命令类型、结果、前后修订号、固定拒绝原因；`history.undo/redo.finished` | 成功 INFO，拒绝或无变化 DEBUG。`execute` 返回结构化结果以区分同值、无目标、无效输入、非法箭头；合并拖动在操作末尾汇总一次 |
| `CanvasView::draw_elements` | `render.queued`：实际绘制版本、帧号、是否使用预览、触发该版本的最近操作号 | 新文档版本首次绘制 INFO；同版本普通重绘省略；预览状态变化与耗时 DEBUG |
| `save_with_picker`、`apply_document_change`、`resolve_document_change`；`io::open/save/write_atomic` | 保存 / 打开结果与读写阶段；只记阶段、版本、固定错误类别 | 成功 INFO，实际失败 WARN/ERROR；不记录路径、文件名与原始错误串 |
| `FontLoader::start_discovery/request_face/pump/poll` | 任务号、来源类别、入队与完成结果、耗时 | 入队与成功 DEBUG，失败 WARN；缓存命中与重复请求不刷日志 |
| `SettingsEditor::read/save`；`SettingsFile::load/save` | 默认值来源、校验失败、外部改动冲突、写入与应用结果 | 正常 INFO，无效配置或保存失败 WARN；不记录 TOML 内容或配置值 |
| `audit_frame/check_layout`；`trace_arrow_frame` | 布局问题类别、控件区域、首次出现、恢复；箭头仅安全状态转换 | 布局首次 WARN、恢复 INFO，共用去重；保留 `[ui-layout]`、`[arrow-trace]` 前缀和 `LINETO_ARROW_TRACE=1`，移除旧箭头输出中的指针坐标、端点和草稿详情 |
| `main`、`icon`；`run-desktop.py::probe` | 启动、图标回退、窗口启动失败；探针启动与响应结果 | 启动 INFO、图标回退 WARN、窗口启动失败 ERROR；`startup.log` 与 `FONT_READY` 等测试输出不并入正式日志 |

## 文件、轮转、性能与隐私

- 位置与开关：Windows 正式日志写到 `%LOCALAPPDATA%\LineToIO\logs`（测试与探针可用 `LINETO_LOG_DIR` 覆盖，开发探针写到项目约定的 `.tmp`）。默认 INFO、可读文本（`lineto-<slot>.log`）；`LINETO_LOG_FORMAT=json` 输出每行一个 JSON 对象并写入独立的 `lineto-<slot>.jsonl`，两种格式不混写同一文件；`LINETO_LOG` 指定模块级别（如 `off`、`debug`、`ui=debug,engine=info`）。
- 轮转与多实例：每文件 4 MiB，保留当前文件和两份旧文件（文本为 `lineto-<slot>.log`、`.1.log`、`.2.log`，JSON 为同名 `.jsonl`），旧日志保留 7 天；最多 4 个并行实例，各自持锁（`lineto-<slot>.lock`）写自己的槽位，总上限约 48 MiB。启动时清理可安全访问的过期文件，运行中的实例由后台写入线程清理自己的旧档；超过实例上限只降级日志，应用照常启动。
- 写入故障：UI 只尝试把事件放入有界队列（普通容量 1024、告警预留 64）。队列满时优先丢普通事件，恢复后补报丢弃数量。文件不可写或磁盘满时后台线程限速重试，终端可用时只给一条脱敏提示。程序正常退出时限时排空。强制终止、队列溢出或输出故障都可能丢末尾记录，本方案用于排障，不作为完整审计。
- 隐私：文本与 JSON 共用字段允许清单，只收固定事件名、枚举、布尔值、编号、计数和耗时；布局诊断只记固定问题码与控件标识，不记自由文本。禁止记录文本、剪贴板、AI 提示词、草稿轨迹、文档内容、文件名及完整路径、凭据，不直接输出 Debug 对象、第三方日志或整段错误字符串。错误在产生处提取固定类别和阶段；界面提示继续走原渠道。

## 修改位置与责任边界

- 新增 `crates/log`（`lineto-log`）：会话号 / 操作号 / 任务号、操作与文档上下文、记录格式化、内存收集器；同步更新 `Cargo.toml`、`scripts/check-layers.sh`、`scripts/check-all.sh`。
- `crates/io`：结构化读写阶段、错误类别、设置读写事件。
- `crates/engine`：命令执行结果、撤销重做与加载事件、修订号只读访问。
- `crates/ui`：箭头与其他手势、文字编辑、保存 / 打开、设置、字体任务、绘制入队、布局与箭头旧诊断迁移。
- `apps/lineto`：日志初始化、筛选、文本 / JSON 输出、有界队列、后台写入、轮转与槽位锁、退出排空。
- `scripts/run-desktop.py`：探针环境与日志位置说明（不并入正式日志）。

## 实施批次与验收

| 批次 | 改动与验收 |
|---|---|
| 一：设施和第一条链路 | 接入应用入口、箭头手势、会话、画布和保存。验证一次成功、一次取消、一次无变化和一次保存失败；用实际修订号、撤销栈、保存点及读回的测试图纸对账；用内存输出测字段，用受限目录和小文件上限测轮转、写入失败和双实例 |
| 二：扩展编辑和后台任务 | 接入撤销重做、打开、设置与字体。验证撤销后状态复原、打开失败时旧图留存、字体线程失败时任务号一致、重复请求不重复入队，以及防止漏记或假造中间绘制版本 |
| 三：迁移旧诊断并做桌面复验 | 合并布局去重，保留旧前缀和箭头开关，整理探针输出；用带敏感样例的图纸、配置、路径和剪贴板数据检查两种输出都没有泄漏；真实 Windows 下验证双击启动后能找到日志，以及拖动、取消、保存失败和退出时的实际表现；用同一份图对比启用前后拖动和重绘开销 |

## 风险与回退

- 新增依赖：`tracing`（已锁定）、`tracing-subscriber`（仅桌面程序）和内部 crate `lineto-log`；不引入异步运行时或第三方日志管道。
- 写入开销：记录在 UI 线程只做格式化与入队，写盘与轮转在后台线程；对比启用前后拖动与重绘开销，若开销异常优先降低 DEBUG 频率。
- 回退：移除 `lineto-log` 依赖与各层埋点即可恢复原有行为；原有 `[ui-layout]` 与 `LINETO_ARROW_TRACE=1` 开关在迁移后保持可用。

## 修订历史

- 2026-12-22：按用户提供的方案落为草案并确认实施。
