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

## 后续验收

R2 编组/解组、R3 多图层排序、R4 恢复副本清理、R5 自动化背景选项仍在实施队列，不能据 R1 通过认定整体完成。
