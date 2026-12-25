# 项目审查问题修复与补充

审查基线：`20e4a7bd9b70f66d92bf5ecec5e29c221d44594d`。

维护性修复无关联草案；导出背景补充依据 `docs/proposals/2026-12-24-foundation-completion.md` 的自动化导出能力。

## R1：自动化试跑参数校验

- 修改前：桌面入口把字符串 `"true"`、数字和 `null` 当作正式执行，可能意外修改文档。
- 修改后：桌面和无窗口入口共用严格参数定义；`dry_run` 只接受布尔值，省略仍按原规则正式执行。未知字段在写入前拒绝。
- 代码：`crates/automation/src/{edit,desktop,lib}.rs`、`apps/lineto-cli/src/mcp/tools.rs`。
- 定向验证：`cargo test --offline --locked -p lineto-automation --lib desktop::tests`，3 项通过；覆盖参数错误、未知字段、试跑/正式执行/默认值、重复请求，以及文档、版本、历史、保存状态。
- 测试有效性：临时把试跑强制改为正式执行，上述行为测试失败；已恢复正确实现。
- 边界：验证通过公开桌面请求处理入口和内存文档，未向正在运行的编辑器窗口发送请求。

## R2：编组关系与批量操作

- 修改前：变更清单漏算编组关系，批量编组/解组被当成无变化而丢弃；单条操作的关系变更清单也为空。
- 修改后：比较编组成员关系，将受影响对象记录到关系和重绘清单，批量提交与试跑使用相同判据。
- 代码：`crates/engine/src/changes.rs`、`crates/engine/src/session/batch.rs`。
- 回归：新增 3 项测试，修复前 2 项失败；覆盖单条/批量编组解组、关系清单、试跑保留重做、整批撤销重做、净零变化及错误整批回滚。

## R3：多图层内排序

- 修改前：面板把全图索引交给要求层内索引的命令，多图层下排序无效或被拒绝。
- 修改后：面板按选中对象所属图层计算索引和上限；命令文档明确层内含义。
- 代码：`crates/ui/src/style_editor.rs`、`crates/engine/src/command.rs`。
- 验证：`cargo test --offline --locked -p lineto-ui --lib layer_buttons_reorder` 通过。在无窗口 egui 中实际点击四按钮，同层五对象和另一层四对象交错，分别核对置底/下移/上移/置顶的不同顺序、另一层不变、层归属、保存状态、撤销重做；并检查单对象层及不存在对象。
- 对照：临时恢复旧全图索引公式，测试失败，已恢复修复版本。未操作原生前台窗口。

## R4：已放弃内容的恢复副本清理

- 实证：临时恢复目录中，生成副本后选择“不保存”新建，再创建应用实例执行启动扫描，旧实现仍发现已放弃的副本。
- 修改后：切换成功、明确放弃关闭、撤销回保存状态时排队清理所属恢复组；恢复预览同时清理来源组。任务串行，先等在途写入结束再清理，关闭等待清理确认，其他文档的副本保留。
- 打开失败或取消切换不清理；清理失败会取消关闭、提示错误并保留重试信息，修复存储条件后可重试。自动备份间隔和清理重试分别计时。
- 代码：`crates/ui/src/app.rs`、`app/document_storage.rs`、`app/recovery_cleanup.rs`、`app/lifecycle.rs`。
- 验证：`cargo test --offline --locked -p lineto-ui --lib document_storage::tests` 6 项通过；`cargo test --offline --locked -p lineto-ui --lib failed_cleanup` 1 项通过。包括已完成/受控延迟的首次写入 × 新建/打开/关闭/撤销八种情形、重启扫描、其他组保留、恢复预览放弃、撤销/重做再次生成副本、清理失败后重试，以及既有保存/外部修改/旧图往返回归。
- 边界：真实文件读写和后台任务，使用 `.tmp` 下隔离目录和无窗口应用实例模拟重启；未关闭或重启用户正在使用的编辑器窗口。

## R5：自动化导出背景

- `render --background white|document|transparent`；MCP `render_view` 对应 `background` 字段。默认 `white` 保留旧行为；`document` 读取文档背景及透明度，未设置背景时按普通桌面导出规则回退白色；`transparent` 使用透明底。
- CLI、MCP、桌面快照共用 `View` 和渲染实现，返回 `background` RGBA 元数据。帮助、能力声明和两种后端的 MCP 工具目录同步补齐；未知模式和错误类型拒绝。
- 代码：`crates/automation/src/{view,desktop,lib}.rs`；`apps/lineto-cli/src/{command,main}.rs`、`mcp/{tools,catalog}.rs`。
- 定向测试：`cargo test --offline --locked -p lineto-automation -p lineto-cli background`；覆盖 PNG 实际像素、SVG 背景、半透明文档背景、默认值、非法参数、CLI 参数、MCP 调用、桌面快照及工具目录。无新增依赖或测试框架。
- 进程验收：重新构建当前 CLI，实际 CLI 导出默认/白色/文档/透明 × PNG/SVG 共 8 份；实际 MCP stdio 初始化、发现工具、打开文档并导出 4 份 PNG。Python 标准库独立解码 PNG、解析 SVG，逐像素核对；非法背景不发布文件，源文档 SHA-256 不变。MCP 同时复核 R1：字符串、数字、`null` 试跑参数拒绝，布尔试跑成功，版本和干净状态不变。
- 证据：`.tmp/r5-integration-latest.txt` 指向本次进程验收目录，内含 `results.json`、导出文件及日志；不提交临时数据。

## 全局验收边界

R1–R5 均已实现并有定向行为证据，逐批项目门禁记录在 `.tmp/r1-finish-final.txt` 至 `.tmp/r5-finish.txt`。原生编辑器窗口点击、实际关闭/重启仍待人工验收；本轮未占用前台输入、未触碰用户恢复目录。保留仓库已有 `lineto.local-only` 设置，仅做本地提交，不访问远端。
