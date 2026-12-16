# 实际变更 · 建立 docs 结构、接入知乎搜索、撰写初创设想草案

- 状态：已完成
- 日期：2026-12-16

## 日期、版本、基线和原有改动

- 基线：仓库初始状态（仅有空 `README.md`）。
- 本次变更前已有改动（非本任务产生）：`AGENTS.md`、`project-development/`、`LICENSE.project-workflow-skills`，来自 project-workflow-skills 的引入。
- 本次不触碰 `project-development/` 内容。

## 关联问题、方案与确认范围

- 用户要求：安装知乎搜索 MCP 并配置秘钥，用它联网调研；按 `project-development` 规范建立 docs 的草案、数据、变更记录、问题目录；把调研结论写入第一份「初创设想草案」，重点是网上可借鉴的开源资源、项目，以及产品功能和样式设想。
- 已确认：用户在会话中直接给出秘钥并要求代设，随后要求按要求建目录写草案。

## 实际文件、行为前后和原因

| 文件 / 目录 | 变更 |
|---|---|
| `docs/README.md` | 新增：docs 目录规范（proposals / changes / issues / data 的用途与命名） |
| `docs/proposals/2026-12-16-initial-vision.md` | 新增：初创设想草案，含调研结论、参考项目与许可证初查、功能清单、界面样式、技术路线比较、实施阶段、待决定项 |
| `docs/changes/2026-12-16-docs-scaffold.md` | 新增：本文件 |
| `docs/issues/` | 新增空目录，用于后续问题登记与根因报告 |
| `docs/data/2026-12-16-research/` | 新增：5 份知乎搜索/直答原始结果归档 |
| MCP 配置 | `claude mcp add zhihu-search -- uvx --from zhihu-search zhihu-search serve`，写入本地项目配置 |
| 凭证 | 知乎 Access Secret 已保存到 `C:\Users\25134\.config\zhihu-search\credentials.json`（明文 JSON，未写入仓库） |

行为前后：

- 变更前：无文档体系，无调研资料，无法通过 MCP 搜索。
- 变更后：docs 四级结构就位；知乎搜索 CLI 可正常调用；草案可作为下一步讨论的基础。

## 兼容、升级及恢复

- 不影响已有代码（项目尚无代码）。
- MCP 配置在 `~/.claude.json` 的 `H:/LineToIO` 项目节点下；删除该节点即移除。
- 凭证删除方式：`uvx --from zhihu-search zhihu-search --clear-token`。
- 恢复：docs 全部为新增文件，直接删除对应目录即可回退，不涉及数据迁移。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| MCP 连接 | `claude mcp list` | `zhihu-search ... ✔ Connected` |
| 凭证校验 | `uvx --from zhihu-search zhihu-search --check-token` | `OK Access Secret 已配置（来源：file）` |
| 端到端调用 | `uvx --from zhihu-search zhihu-search --probe` | 成功返回热榜一条 |
| 额度查询 | `uvx --from zhihu-search zhihu-search quota` | 知乎搜索 / 全网搜索各 0/5000；热榜 0/100 |
| 搜索归档 | 见 `docs/data/2026-12-16-research/` | 5 个文件，UTF-8 |
| 直接问答复用 | `zhihu-search ask --model thinking` | 1 次成功，1 次被上游 504（未重试成功，见下） |

环境：Windows 11，Git Bash，Python 3.12+，uv 0.13.9，zhihu-search 3.2.0。

## 实测批次、产物摘要与数据位置

- 批次：`2026-12-16-research`
- 位置：`docs/data/2026-12-16-research/`
- 产物：
  - `zhihu-search-01-flowchart-tools.md`：流程图工具推荐、draw.io / Excalidraw / Drawnix 线索
  - `zhihu-search-02-rust-gui.md`：Rust GUI 框架讨论、Rust 创意软件重写案例
  - `zhihu-search-03-canvas-implementation.md`：无限画布、节点编辑器、Excalidraw 架构
  - `zhihu-search-04-routing-and-lessons.md`：正交连线、吸附设计、选型与踩坑
  - `zhihu-ask-01-open-source-tools.md`：开源工具的优缺点与许可证提示（含模型推理过程原文）

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：草案中所有项目许可证均为初查，其中 draw.io、Excalidraw、egui_node_graph、egui_graphs、D2、Graphviz 等未在本次资料中确认具体许可证，实施前必须逐项核对官方仓库 `LICENSE`。
- **原批失败**：一次 `ask`（Rust GUI 框架选型）上游返回 504，未重试；该问题在草案中以"待验证"处理，不构成结论依据。
- **未验证**：egui 中文输入法体验、SVG 导出链路、大画布性能，均需在阶段 0 技术验证中确认。
- **后续动作**：等待用户回答草案中的 6 个待决定项后再进入实施；实施前按 `AGENTS.md` 再次确认范围。

## 构建、交付及发布状态

- 无构建产物。
- 文档已落盘，未提交 Git（本目录当前不是 Git 仓库）。
