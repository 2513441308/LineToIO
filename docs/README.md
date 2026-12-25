# docs 目录规范

按 `project-development` v9 的文档体系组织，所有文档为 UTF-8 Markdown。

## 使用说明

- [命令行 API](API.md) · 无窗口与桌面命令、参数、返回值、错误码和日志。
- [MCP 使用说明](MCP.md) · AI 客户端配置、工具参数、调用示例和排错。

| 目录 | 放什么 | 命名 | 对应模板 |
|---|---|---|---|
| `proposals/` | 开发草案、需求确认单 | `YYYY-MM-DD-<主题>.md` | `assets/proposal.md`、`assets/intent.md` |
| `changes/` | 实际变更记录：改了什么、为什么、验收证据 | `YYYY-MM-DD-<主题>.md` | `assets/change.md` |
| `issues/` | 问题登记与根因报告 | `YYYY-MM-DD-<主题>.md` | `assets/incident.md`、`assets/cause.md` |
| `handoff/` | 任务交接：当前状态、已完成、下一步 | `YYYY-MM-DD-<主题>.md` | `assets/handoff.md` |
| `data/` | 实测数据、调研原始结果、CSV 表格 | `YYYY-MM-DD-<批次>/` 每批一个目录，内含 `README.md` | 无固定模板 |
| `architecture/` | 经过代码核验的系统架构说明 | `system-architecture.md` 等 | 无固定模板 |

## 规则

1. **草案先写、变更后写**：每份变更记录必须能指回它依据的草案。没有草案的一次性维护性改动，在变更记录里注明"维护性同步，无关联草案"。
2. **状态标注**：草案在文首标注 `草稿` / `部分确认` / `已确认` / `已废弃`。只有标为 `已确认` 的草案才能进入实施。
3. **原始数据可追溯**：调研与实测的原始输出放 `data/<批次>/`，结论提炼进正文，批次目录附 `README.md` 说明采集时间、工具、命令和产物清单。
4. **问题闭环**：`issues/` 里的每一条都要有状态（已解决 / 已绕过 / 未解决）和预防措施，不能只记现象。
5. **交接更新**：`handoff/` 保留最新一份即可，旧文件不删除但要在新文件里注明"替代哪一份"。
6. **不替代确认流程**：本文档只是记录，不替代 `AGENTS.md` 规定的开工前需求确认。

## 当前索引

| 目录 | 文件 | 状态 |
|---|---|---|
| `proposals/` | `2026-12-16-initial-vision.md` 初创设想草案 | 部分确认 |
| `proposals/` | `2026-12-17-intent-confirmation.md` 需求确认单 | 部分确认，D1–D6 待答 |
| `proposals/` | `2026-12-18-drawing-capabilities.md` | 模块地图已确认 |
| `proposals/` | `2026-12-18-ui-consistency.md` UI 统一及渐进字体规范 | 已确认，原生交互待验 |
| `proposals/` | [`2026-12-18-ai-drawing.md`](proposals/2026-12-18-ai-drawing.md) 旧智能绘图草案 | 已并入画布工具扩展草案 |
| `proposals/` | [`2026-12-23-canvas-tools.md`](proposals/2026-12-23-canvas-tools.md) 画布工具扩展草案 | 草稿，首版细节待评审 |
| `proposals/` | `2026-12-18-shape-style.md` | 规格已确认，实施计划待审 |
| `proposals/` | `2026-12-18-shape-transform.md` | 规格已确认，实施计划待审 |
| `proposals/` | `2026-12-18-text-editing.md` | 规格已确认，实施计划待审 |
| `proposals/` | `2026-12-18-connectors.md` | 规格已确认，实施计划待审 |
| `proposals/` | `2026-12-18-desktop-verification.md` | 规格已确认，实施计划待审 |
| `proposals/` | `2026-12-19-ui-foundation-stage.md` UI 基础层改造阶段草案 | 已实施，现行待验项见合入前验收记录 |
| `proposals/` | `2026-12-20-bold-overlap-and-layout-alert-loop.md` 粗体重叠与布局告警循环修复 | 已被追补草案部分替代 |
| `proposals/` | `2026-12-20-bold-and-overflow-followup.md` 粗体防重叠与文字溢出处理（复审追补） | 已完成（release 目视待验） |
| `proposals/` | `2026-12-20-font-list-width-feedback.md` 字体候选展开时的面板宽度反馈根因修复 | 已确认并已执行 |
| `proposals/` | `2026-12-20-inline-bold-overlap-edit-origin.md` 内联编辑降级粗体错位重叠根因修复与像素级回归 | 已确认并已执行 |
| `proposals/` | `2026-12-20-arrow-reverse-snap.md` 图形拖动反向吸附自由箭头端点（第一版） | 已实施，自动化与真实 GUI 验收完成 |
| `proposals/` | [`2026-12-22-hardcoded-values-audit.md`](proposals/2026-12-22-hardcoded-values-audit.md) 全项目硬编码盘点 | 盘点已完成，按阶段推进改造 |
| `proposals/` | [`2026-12-22-full-chain-logging.md`](proposals/2026-12-22-full-chain-logging.md) 全链路日志方案 | 已确认并实施第一批，真实桌面复验待补 |
| `proposals/` | [`2026-12-23-architecture-optimization.md`](proposals/2026-12-23-architecture-optimization.md) 编辑器架构诊断、优化方案与变更记录 | 第 1–6 阶段已实施，自动化与 Windows 桌面启动通过 |
| `proposals/` | [`2026-12-24-foundation-completion.md`](proposals/2026-12-24-foundation-completion.md) 基础设施补齐草案 | 草案已确认，B0 已验，B1 已实施 |
| `proposals/` | [`2026-12-24-mcp-cli.md`](proposals/2026-12-24-mcp-cli.md) MCP、CLI 与全链路日志 | 首批实现与使用方式 |
| `changes/` | `2026-12-25-audit-repairs.md` 项目审查修复与自动化补充 | 分批实施，详见逐项证据 |
| `changes/` | `2026-12-25-property-card-top-clipping.md` 属性卡片上拖裁切补修 | 定向验收通过，原生手动拖动待验 |
| `changes/` | `2026-12-16-docs-scaffold.md` docs 体系搭建 | 已完成 |
| `changes/` | `2026-12-16-env-and-skeleton.md` 环境、骨架与参考项目 | 已完成 |
| `changes/` | `2026-12-16-workspace-split.md` workspace 多 crate 改造 | 已完成 |
| `changes/` | `2026-12-17-upstream-sync.md` 上游规范同步至 v9 | 已完成 |
| `changes/` | `2026-12-17-record-system.md` 按 v9 规范补齐记录体系 | 已完成 |
| `changes/` | `2026-12-17-docs-check.md` 新增 docs 检查脚本与提交前门禁 | 已完成 |
| `changes/` | `2026-12-17-pre-commit-hook.md` 新增提交前钩子 | 已完成 |
| `changes/` | `2026-12-17-stage0-egui-canvas.md` 阶段 0：egui 画布 | 部分完成 |
| `changes/` | `2026-12-17-foundation-theme-grid.md` 地基：主题、网格、缩放、内存 | 已完成 |
| `changes/` | `2026-12-17-ui-polish-round2.md` 界面打磨第二轮 | 已完成，视觉项待确认 |
| `changes/` | `2026-12-18-audit-eight-defects.md` 八项审查缺陷修复 | 六项门禁通过，桌面验收受阻 |
| `changes/` | `2026-12-18-drawing-v1.md` 绘图体验增量 | 实施中，用户效果待验 |
| `changes/` | `2026-12-18-version-policy.md` 归档规则与规格基线 | 脚本验证通过，钩子安装受阻 |
| `changes/` | `2026-12-18-upstream-v16-sync.md` 合并远端分支并同步规范至 v16 | 已完成，运行时行为待验 |
| `changes/` | `2026-12-18-hook-policy.md` 钩子策略定为 A：只启用提交门禁 | 已完成 |
| `changes/` | `2026-12-18-panel-layout.md` 属性面板与底部工具条自适应布局 | 已完成，视觉待确认 |
| `changes/` | `2026-12-18-save-open-clipboard.md` 保存/打开与复制粘贴、框选 | 已完成，桌面交互待确认 |
| `changes/` | `2026-12-19-font-picker-release-v1.md` 字体选择器、11 种字体与文件入口 | 已完成，桌面观感待确认 |
| `changes/` | `2026-12-19-panel-fixes-icon-tool-groups.md` 面板浮层遮挡修复、应用图标与形状分组工具栏 | 已完成，桌面观感待确认 |
| `changes/` | `2026-12-19-ui-foundation-in-progress.md` UI 基础层改造历史变更记录 | 实现已提交（`530b2fa`），后续证据见交接 |
| `changes/` | `2026-12-20-bold-overlap-and-layout-alert-loop.md` 粗体重叠与布局告警循环修复 | 已被追补批次部分替代 |
| `changes/` | `2026-12-20-bold-and-overflow-followup.md` 粗体防重叠与文字溢出处理（复审追补） | 已实施，待 release 目视复验 |
| `changes/` | `2026-12-20-font-list-width-feedback.md` 字体候选展开时的面板宽度反馈根因修复 | 已验证，已提交（`a1b0976`） |
| `changes/` | `2026-12-20-inline-bold-overlap-edit-origin.md` 内联编辑降级粗体错位重叠根因修复 | 已验证，已提交（`b35119d`） |
| `changes/` | `2026-12-20-arrow-reverse-snap.md` 图形拖动反向吸附自由箭头端点（第一版）实施与回归修复 | 已完成，自动化与真实 GUI 验收通过 |
| `changes/` | `2026-12-21-pre-merge-verification.md` 合入前验收与 PR 草稿 | P14/K1–K5 仍开放 |
| `changes/` | `2026-12-21-taskbar-arrow-drag.md` Windows 任务栏图标与箭头线身拖动 | Release 已构建，底栏实机可见性待验 |
| `changes/` | `2026-12-21-bundled-fonts.md` 系统字体与随包保底、旧图映射、候选滚轮 | 全量门禁通过，Debug/Release 已验证启动 |
| `changes/` | [`2026-12-22-full-chain-logging.md`](changes/2026-12-22-full-chain-logging.md) 全链路日志实施 | 自动化与进程验证通过，真实桌面复验待补 |
| `changes/` | [`2026-12-22-dynamic-shared-arrow-start.md`](changes/2026-12-22-dynamic-shared-arrow-start.md) 箭头动态共享起点与普通 Fixed 身份隔离 | 自动化验证通过，未提交待人工确认 |
| `issues/` | `2026-12-17-env-incidents.md` 环境与工具链的三个问题 | 全部已解决或已绕过 |
| `issues/` | `2026-12-20-font-list-width-feedback.md` 字体候选展开时的面板宽度反馈（含文件写入错误独立调查） | 字体宽度已解决；写文件错误已定位为外部输入法 |
| `issues/` | `2026-12-20-inline-bold-overlap-edit-origin.md` 内联编辑降级粗体错位重叠 | 已解决 |
| `issues/` | `2026-12-21-document-and-canvas-review.md` 构建、文档与画布交互正反链路追查及修复记录 | 9 项已修复，桌面交互待验 |
| `handoff/` | `2026-12-17-current-state.md` 旧状态交接 | 已被替代 |
| `handoff/` | `2026-12-19-ui-foundation-current-state.md` UI 基础层改造当前状态 | 最新 |
| `data/` | `2026-12-16-research/` 知乎调研批次 | 已归档 |
| `data/` | `2026-12-17-stage0-egui/` 阶段 0 验证批次 | 待补验证结果 |
| `data/` | `2026-12-20-inline-bold-overlap-edit-origin/` 修复前后真实窗口像素对比数据 | 已归档 |

## 架构文档

- [系统架构现状](architecture/system-architecture.md)：基于 `b35119d` 基线核验并更新反向吸附实现注记的 workspace/crate 职责、依赖图、启动与每帧流程、UI/Engine/Document 数据流、Command/History/事务机制、Render/UI 边界、历史提交核验与文档状态审计建议；反向吸附实施详见 [2026-12-20-arrow-reverse-snap.md](changes/2026-12-20-arrow-reverse-snap.md)。
- 说明见 [architecture/README.md](architecture/README.md)。架构图中实线为现状；`b35119d` 基线保留的“建议·未实现”标注仅代表当时快照，反向吸附相关现状已按实现注记更新。
