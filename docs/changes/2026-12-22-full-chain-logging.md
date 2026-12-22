# 实际变更 · 全链路日志实施

## 日期、版本、基线和原有改动

- 日期：2026-12-22
- 分支：`feat/font-picker`
- 基线提交：`e132d81`
- 关联草案：[全链路日志方案](../proposals/2026-12-22-full-chain-logging.md)
- 原有未提交改动：`docs/README.md` 的 `2026-12-22-hardcoded-values-audit.md` 索引行与未跟踪的 `docs/proposals/2026-12-22-hardcoded-values-audit.md` 属用户已有内容，本次未改动，也不纳入本次提交。

## 关联问题、方案与确认范围

- 用户确认按《LineToIO 全链路日志方案》实施：用 `tracing` 统一记录事件，由桌面程序筛选、写入本机轮转日志；第一批打通「拖动箭头 → 释放 → 文档变更 → 画布绘制 → 保存」；日志只留本机，详细模式也不记录操作轨迹或文档内容。
- 新增依赖：工作区声明 `tracing = "0.1"`（复用 `Cargo.lock` 已锁定的 0.1.44）、`tracing-subscriber = "0.3"`（关闭默认特性，仅 `std` + `registry`，实际解析 0.3.24，仅桌面程序使用）；新增内部 crate `lineto-log`。未采用 `tracing-appender`。
- 业务行为、界面交互、图纸格式保持不变；日志编号不写入图纸。

## 实际文件、行为前后和原因

1. 新增 `crates/log/`（`lineto-log`）
   - 会话号 `session_id`（时间与进程号混合的 12 位十六进制，不含用户名、机器名、路径）、操作号与后台任务号（同进程共享序列）、事件序号 `seq`。
   - 线程本地操作上下文：`with_op` / `with_new_op` / `with_parent`，事件自动补入 `op` / `parent_op`。不提供“最近一次操作号”的线程状态，绘制等阶段从会话或草稿显式取归属。
   - `capture_event`：按字段允许清单提取，字符串值只接受程序构造的枚举/编号/固定摘要，含路径分隔符、控制字符或超长时替换为 `[redacted]`；Debug 对象、错误、浮点、字节一律丢弃。
   - `format_text` / `format_json`：公共字段 `v`、UTC 时间、`seq`、`session`、`level`、`target`、`event`；`doc` / `doc_before` 在文本中合并为 `doc=2/7→2/8`，JSON 中为 `"2/7"`、`"2/8"`；`op` 紧跟公共字段。
   - `capture`：测试用内存收集器。首次调用时进程级安装“始终感兴趣”的收集器，事件按线程投递到当前 capture 的收集槽，非 capture 线程事件丢弃；capture 之间用全局互斥串行，避免调用点兴趣缓存随测试线程变化导致漏收（已通过连续 6 次全套 UI 测试验证稳定）。
2. `apps/lineto/src/log.rs`（新增）与 `main.rs`
   - 正式日志目录 `%LOCALAPPDATA%\LineToIO\logs`，可用 `LINETO_LOG_DIR` 覆盖；`LINETO_LOG_FORMAT=json` 切换逐行 JSON 并写入独立的 `lineto-<slot>.jsonl`（文本为 `lineto-<slot>.log`，轮转旧档为 `.1`、`.2`），切换格式不会混写同一文件；`LINETO_LOG` 设置模块级别（`off`、`debug`、`ui=debug,engine=info`），默认 INFO。
   - 每文件 4 MiB，保留当前文件与两份旧档；旧档保留 7 天；最多 4 个实例槽位，各持 `lineto-<slot>.lock` 写自己的文件；启动时清理空闲槽位的过期旧档，运行中轮转时清理自己的过期旧档；槽位用尽时只降级日志，应用照常启动。
   - 有界队列：普通容量 1024，告警/错误预留 64；普通事件超限直接丢弃并计数，下一次成功写入前补报 `WARN app log.dropped count=N`；写入长期失败时待写缓冲同样有界并丢弃最旧记录。文件写入失败或轮转改名失败时限速 1 秒重试，等待队列最多等到下一个重试时刻，因此没有新事件入队也会按时重试；终端只输出一条不含路径的提示；正常退出时排空等待以 500 ms 为硬上限（到时限即分离线程，不阻塞退出），已结束的线程才回收句柄。
   - `main` 记录 `app.startup`、`app.icon_fallback`（WARN，并移除原错误原文里的系统详情）与 `app.window_failed`（ERROR）。
3. `crates/engine`
   - `Command::name()` 稳定命令标识；`History::revision()` 改为公开；`Session::doc_version()` 返回 `(generation, revision)`。
   - `Session::execute`：先分类再应用，应用完成后记录 `command.finished`：生效 INFO（`doc_before`/`doc`），合并拖动与拒绝 DEBUG（拒绝带固定 `reason`：`unchanged`、`missing_target`、`wrong_kind`、`invalid_geometry`、`invalid_arrow`、`invalid_parameters`、`empty_text`、`empty_selection`、`duplicate_id`、`invalid_plan`、`apply_failed`）。无当前操作时自动分配操作号。
   - `undo` / `redo` 记录 `history.undo.finished` / `history.redo.finished`（`applied` 或 `empty`）；`load` 记录 `session.loaded`；`mark_saved` 记录 `session.mark_saved`。
4. `crates/io`
   - `json::decode` 返回带固定 `FailureKind`（`syntax`、`unsupported_version`、`structure`、`element`、`arrow`）的失败；`from_str` 行为与错误串不变。
   - `open` 记录 `document.read_result`（阶段 `read` 失败原因 `not_found`/`permission_denied`/`read_failed`）、`document.decode_result`（失败类别）与 `document.open_result`；`save` 记录 `document.encode_result`（失败 ERROR）与 `document.write_result`（成功 INFO / 失败 WARN，含耗时），均不含路径与原始错误串。
   - `SettingsFile::load` / `save` 记录 `settings.load_result`（`ok`/`defaults`+`missing_file`/`failed`+`invalid_settings`/`read_failed`）与 `settings.save_result`（成功或各阶段固定原因：`invalid_settings`、`invalid_existing`、`external_change`、`locked`、`io_failed`、`encode_failed`、`backup_failed`、`write_failed`、`no_directory`），不记录配置内容或值。
5. `crates/ui`
   - `CanvasView`：箭头线身拖动、端点拖动、连线各自在开始时分配操作号并随草稿跨帧保留（`BodyDraft::op`、`EndpointDraft::op`、`connect_op`），释放时记录 `arrow.drag.begin` / `arrow.drag.finished`（`committed`、`cancelled`、`no_change`、`rejected`，带固定 `reason`），取消只记一次终态；切换工具、平移开始、遮挡、文字输入、失焦、Esc、PointerGone 等路径走同一收尾。实时平移（文字/箭头逐帧 `Translate`）记录 `translate.drag.begin` / `translate.drag.finished`，取消时若文档已变记 `aborted_kept_changes`。
   - `draw_elements` 记录 `render.queued`：新文档版本或触发操作变化为 INFO，仅预览态变化为 DEBUG；同版本、同预览状态、同触发操作的重绘不重复记录；记录的是实际提交绘制的文档版本。
   - `TextEditor` 记录 `text.edit.begin` 与 `text.edit.finished`（`committed` / `no_change` / `cancelled`）。
   - `app.rs`：`save_with_picker` 记录 `document.save_finished`（`saved` / `failed` / `cancelled`+`no_path_returned`）；`apply_document_change` 记录 `document.open_finished`、`document.new_finished`、`document.close_finished`，打开失败保留旧图并记 WARN；未保存对话框取消记 `document.change_cancelled`，保存后继续打开时打开操作带 `parent_op`；应用设置记 `settings.apply_result`。
   - `settings_editor.rs` 记录 `settings.apply_result`（回退默认值时 WARN，带 `load_failed`/`no_user_directory`）与 `settings.save_finished`。
   - `fonts.rs`：`LoadTask` 增加 `task_id`，只在真正入队时分配；缓存命中、失败、读取中或排队中的重复请求不入队也不分配；记录 `font.task.enqueued`（DEBUG）、`font.task.finished`（DEBUG 成功 / WARN 失败：`read_failed`、`spawn_failed`、`channel_disconnected`，带耗时）、`font.discovery.begin` / `font.discovery.finished`；原始错误可能含字体路径，不进入日志。
   - `ui_diagnostics.rs`：`audit_layout` 与 `check_layout` 共用 `ui_layout_last_log` 去重，经 tracing 输出 `layout.issue`（WARN，`tag=ui-layout`，固定 `problem` 问题码 + `subject` 控件标识 + 可选 `other`）、`layout.issue_summary`（WARN，`count`）与恢复时的 `layout.recovered`（INFO）；不再直接写 stderr，日志不含自由文本、几何数值或文字标识。问题码：`node_actual_exceeds_allocated`、`node_content_exceeds_allocated`、`node_clip_exceeds_allocated`、`text_exceeds_content`、`panel_width_exceeded`、`scroll_viewport_overlaps_fixed`、`scrollbar_overlaps_content`、`sibling_overlap`、`duplicate_text_paint`、`region_width_exceeded`、`region_overlap`；控件标识为节点 id（如 `property_panel`、`font_list`）或区域码（`toolbar`、`property_panel`、`bottom_controls`）。`check_layout` 告警文案与 `ui_layout_warning` 行为不变。
   - `canvas.rs` 的 `trace_arrow_frame` 保留 `LINETO_ARROW_TRACE=1` 与 `[arrow-trace]` 标签，改为结构化 `arrow.trace` 事件，只记录安全状态（帧、阶段、工具、焦点、Ctrl、遮挡、计数、是否有箭头选中、连线/线身/端点草稿布尔值），移除指针坐标、端点和 Debug 草稿详情。
   - `Tool::label()` 提供稳定工具标识。
6. 脚本与门禁
   - `scripts/check-layers.sh`：登记 `lineto-log` 为底层 crate，允许 io/engine/ui/app 依赖它，并对它做 egui 隔离检查；`scripts/check-all.sh` 补充 `lineto-log` 的下游关系。
   - `scripts/run-desktop.py`：探针给子进程设置 `LINETO_LOG_DIR=<临时目录>/logs` 并在结果中返回 `log_dir`；`startup.log` 仍是子进程输出，与正式日志分离。
7. 行为前后
   - 之前：只有 `[ui-layout]` 与 `LINETO_ARROW_TRACE=1` 的零散 stderr 输出，文档/命令/保存/字体/设置无日志，无级别、时间、会话与操作编号。
   - 之后：上述事件写入本机轮转日志或内存收集器；同一次拖动箭头的开始、命令生效、手势终态、绘制入队与随后的保存共享可对账的操作号与文档版本；隐私字段不落盘。

## 核查后修正（2026-12-22）

针对只读核查指出的三处问题与一处隐私收紧，实际修正如下：

1. 操作编号归属：
   - 删除 `lineto_log::last_op` 线程最近操作号；`CanvasView::log_render` 对正式文档取 `Session::last_command_op()`（只在命令、粘贴或撤销重做真正改变文档时更新，加载时清空），对预览取当前操作上下文或对应箭头草稿的操作号，不再借用上一条操作的编号。拖动预览事件现在与拖动操作号一致。
   - `save_with_picker` 在保存成功路径用 `with_op(op, || self.session.mark_saved())` 更新保存点，`session.mark_saved` 带保存操作号；应用另存 `last_save_op` 供“保存后继续打开/新建”作为 `parent_op`。
2. 写入线程与退出：
   - 等待队列改为按下一个重试时刻或排空截止时刻计算超时，没有新事件入队也会在重试间隔后重试；退出时按 500 ms 硬上限等待完成标志，未结束则分离线程，不阻塞退出。
3. 轮转与格式：
   - 轮转改名失败返回错误并交给限速重试，不再继续向已满的当前文件追加；替换旧档时先移除已存在目标再改名（兼容 Windows）。
   - JSON 输出写入 `lineto-<slot>.jsonl`，文本保持 `lineto-<slot>.log`；过期清理同时覆盖两族文件。
4. 布局诊断：
   - 移除字段 `detail` 与 `bounded_text`；`layout.issue` 只记录固定 `problem` 码、`subject` 控件标识和可选 `other`，去重键为问题码与控件标识。`ui_layout_warning` 提示文案保持不变。

新增与更新的定向测试：

- `apps/lineto`：`failed_write_retries_without_new_events_until_deadline`（无新事件时按时重试并落盘）、`json_format_uses_separate_file_and_does_not_mix_with_text`（两种格式分文件、各只含自己的行）、`rotation_failure_returns_error_and_does_not_grow_current_file`（轮转失败返回错误且当前文件不增长）、`exit_drain_has_bounded_wait_when_writer_is_stuck`（排空等待有界）。
- `lineto-ui`：`full_chain_logging_links_arrow_drag_render_and_save` 增加断言——拖动预览的 `render.queued` 归属本次拖动操作号，`session.mark_saved` 带保存操作号；`layout_issues_log_fixed_problem_codes_without_free_text` 断言布局日志为固定问题码与控件标识，不含自由描述和文字标识。

修正后验证（2026-12-22）：

- `cargo test -p lineto`：12 passed（含新增 4 项）。
- `cargo test --quiet -p lineto-log -p lineto-io -p lineto-engine -p lineto-ui -p lineto`：全部通过（ui 150 passed）。
- `cargo clippy --quiet --all-targets -p lineto-log -p lineto-io -p lineto-engine -p lineto-ui -p lineto` 退出码 0。
- 修正后的真实链路输出（`.tmp/log-check/chain.log`）：预览绘制 `render.queued op=3 ... preview=true` 与拖动开始/命令/终态同为 `op=3`；`session.mark_saved` 带 `op=4` 与 `document.write_result`、`document.save_finished` 一致。
- 仍未验证：真实 Windows 默认目录目视复验、双实例真实进程并行写入、启用前后拖动开销对比。

## 兼容、升级及恢复

- 不改变 `.lto` 格式、设置文件格式、界面提示文案与业务结果；`json::from_str` 返回的错误消息与之前一致。
- 旧诊断兼容：`[ui-layout]` 与 `[arrow-trace]` 标签保留在日志字段 `tag` 中；`LINETO_ARROW_TRACE=1` 开关保留，但内容改为安全状态；`FONT_READY` 等测试输出不并入正式日志。
- 回退：移除各层 `tracing::event!` 与 `lineto-log` 依赖、删除 `apps/lineto/src/log.rs` 调用即可恢复旧行为；新增 crate 不影响其他 crate 的公开接口（`History::revision` 由 `pub(crate)` 放宽为 `pub`）。

## 验收编号、环境、命令、实测与结果

环境：Windows 10 Pro 10.0.19045，rustc/cargo 1.100.0，分支 `feat/font-picker`。

1. 日志基础与桌面运行单元测试：`cargo test -p lineto-log -p lineto`（8 passed，含轮转上限、过期清理、写入失败重试、槽位互斥与降级、队列满丢弃与补报、退出排空、筛选解析、文本/JSON 格式化与脱敏）。
2. 引擎与 IO 测试：`cargo test -p lineto-engine -p lineto-io`（17+16+10+9+4 passed）。
3. UI 回归与全链路测试：`cargo test -p lineto-ui --lib`（149 passed，含新增 5 个全链路测试与 1 个字体任务日志测试；连续运行 6 次全部通过）：
   - `full_chain_logging_links_arrow_drag_render_and_save`：实际拖动后修订号 +1、保存点更新、读回文件与内存文档一致；断言一次开始、一次终态、一次命令、一次绘制入队、一次写盘与一次保存完成，操作号一致、`doc_before`/`doc` 与实际修订一致、保存有独立操作号。
   - 真实链路输出（`LINETO_DUMP_CHAIN=1 cargo test -p lineto-ui --lib full_chain_logging_links_arrow_drag_render_and_save -- --nocapture`，保存到 `.tmp/log-check/chain.log`，时间戳由测试固定为占位）：

     ```
     INFO ui arrow.drag.begin op=3 kind=body_drag tool=select
     DEBUG ui render.queued op=2 frame=4 doc=0/2 preview=true
     INFO engine command.finished op=3 command=set_arrow_endpoints result=applied doc=0/2→0/3
     INFO ui arrow.drag.finished op=3 kind=body_drag result=committed
     INFO ui render.queued op=3 frame=5 doc=0/3 preview=false
     INFO io document.write_result op=4 result=ok duration_us=300011
     INFO engine session.mark_saved doc=0/3
     INFO ui document.save_finished op=4 result=saved doc=0/3
     ```

   - `full_chain_logging_records_cancelled_arrow_drag_once`：Esc 取消只记一次 `cancelled`，无生效命令，文档版本不变。
   - `full_chain_logging_records_no_change_and_save_failure`：拖回原位记 `no_change`+`unchanged` 且不提交命令；直接提交同值 `SetArrowEndpoints` 时引擎记 `rejected`+`unchanged` 且不消耗历史；保存到被目录占用的路径时 `document.write_result` 与 `document.save_finished` 均为失败且共享操作号、保存点不更新、文本日志不含路径。
   - `full_chain_logging_never_records_document_text_paths_or_clipboard`：文档文字、含“机密”的文件名、临时目录路径和剪贴板内容在文本与 JSON 两种格式中均不出现；撤销/重做记录 `applied`。
   - `full_chain_logging_open_failure_keeps_old_document`：打开缺失文件记 `document.read_result` `not_found` 与 `document.open_finished` `failed`，旧图与文档版本保持不变，日志不含路径。
   - `fonts::tests::font_task_logging_assigns_one_id_per_enqueue_and_keeps_it_through_failure`：读取失败时只入队一次、任务号在入队与回执一致、失败原因 `read_failed`，字体路径不进入文本与 JSON 日志；重复请求不重复入队。
4. 静态检查：`cargo clippy --quiet --all-targets -p lineto-log -p lineto-io -p lineto-engine -p lineto-ui -p lineto` 退出码 0；`bash scripts/check-layers.sh` 0 处分层问题；`bash scripts/check-layers-test.sh` 4 项通过。
5. 真实进程验证：
   - `LINETO_LOG_DIR=.tmp/log-check LINETO_LOG=debug target/debug/lineto.exe`：目录内生成 `lineto-0.lock`～`lineto-3.lock` 与 `lineto-0.log`，日志含 `app.startup`、`settings.load_result`、`font.discovery.begin/finished`、`render.queued`，stderr 为空。
   - `python -I scripts/run-desktop.py --exe target/debug/lineto.exe --timeout 8`：窗口 `ready`，`logs/lineto-0.log` 含启动、设置加载与首帧绘制记录，`startup.log` 为空；`python -I scripts/run-desktop-tests.py` 5 项通过。

## 未验证项、原批失败与补跑、影响和后续动作

- 尚未在真实 Windows 桌面用鼠标完成拖动、取消、保存失败与双击启动后默认 `%LOCALAPPDATA%\LineToIO\logs` 位置的目视复验；当前只验证了测试进程内的真实 egui 输入与探针启动。待后续批次或用户授权前台操作时补齐。
- 尚未实测启用前后拖动与重绘开销对比（草案第三批项）；当前只在 UI 线程做字段提取与入队，写盘在后台线程。
- 双实例并行写入只通过槽位锁与降级单元测试覆盖，未启动两个真实进程同时写入验证。
- 第二批的打开、设置、字体事件已随本批一并接入并有单元测试覆盖（`settings.load_result`/`save_result`、`font.task.*`/`font.discovery.*`、`document.open_finished`），真实桌面复验仍待补。
- 历史文档（架构说明等）未同步更新日志设施说明；后续可补入 `docs/architecture/system-architecture.md`。
