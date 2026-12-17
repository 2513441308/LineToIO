# 实际变更 · 按 v9 规范补齐项目记录体系

- 状态：已完成
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（更新状态）、`docs/proposals/2026-12-17-intent-confirmation.md`（新增）

## 日期、版本、基线和原有改动

- 基线：提交 `7869d2d`（上游规范同步至 v9）。
- 变更前已有：4 份变更记录、1 份草案、1 份问题目录占位、调研数据目录。
- 本次不涉及代码，仅文档。

## 关联问题、方案与确认范围

- 用户要求："按照规范要求补一下各种记录"。
- 已确认：更新草案状态、增加数据批次说明、补齐各类记录。
- 方案取舍：新增 `docs/handoff/` 目录（v9 模板有 handoff 类型，原目录规范未列）；其余沿用现有目录。

## 实际文件、行为前后和原因

| 文件 | 变更 | 原因 |
|---|---|---|
| `docs/proposals/2026-12-17-intent-confirmation.md` | 新增 | 把草案末尾的 6 个待决项正式登记为 D1–D6，区分已确认与待确认 |
| `docs/proposals/2026-12-16-initial-vision.md` | 修改 | 状态由"草稿"改为"部分确认"；修订历史加 v2；逐项状态表更新并附证据位置；后续定位补链接 |
| `docs/handoff/2026-12-17-current-state.md` | 新增 | 记录当前代码状态、已完成证据、失败尝试、下一步与通过条件，供换会话或换模型接手 |
| `docs/issues/2026-12-17-env-incidents.md` | 新增 | 将散落在变更记录里的三个环境问题（git 代理、目录占用、克隆工作区损坏）正式登记为问题记录，补原因验证程度与预防措施 |
| `docs/README.md` | 修改 | 增加 `handoff/` 目录、每类的模板对应、规则第 5 条、当前索引表 |
| `docs/proposals/README.md` | 新增 | 目录级索引 |
| `docs/changes/README.md` | 新增 | 目录级索引 |
| `docs/issues/README.md` | 修改 | 补充记录必须包含的字段与当前记录清单 |
| `docs/handoff/README.md` | 新增 | 目录说明与最新交接指引 |
| `docs/data/2026-12-16-research/README.md` | 新增 | 批次说明：采集日期、工具、命令、产物清单、已知问题 |
| `docs/changes/2026-12-17-record-system.md` | 新增 | 本文件 |

## 兼容、升级及恢复

- 纯文档新增，不改变代码与构建。
- 回退：`git checkout 7869d2d -- docs/`（会丢失本次新增文件，需一并删除未跟踪文件）。
- 草案原地更新状态（用户确认"更新状态"），旧内容保留，仅修订状态与索引。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| 文档自检 | `python project-development/scripts/check_skill.py` | 通过（该脚本检查的是 `project-development/` 内部链接，不覆盖 `docs/`） |
| 目录结构 | `ls -R docs` | proposals / changes / issues / handoff / data 齐全，每目录有 README |
| 记录可追溯 | 人工核对 | 每份变更记录有基线提交号与关联草案；问题记录指回对应变更 |
| 草案状态 | 人工核对 | 状态、修订历史、逐项状态三处一致 |

环境：Windows 11，Git Bash。

## 实测批次、产物摘要与数据位置

- 无新实验数据。
- 调研批次说明：`docs/data/2026-12-16-research/README.md`。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：`docs/` 内部相对链接未做自动检查（`check_skill.py` 只覆盖 `project-development/`）。后续可考虑扩展检查脚本或在 CI 中加入 Markdown 链接校验。
- **未验证**：问题记录中"目录占用根因"仍为未确认状态，已在记录中标注。
- **后续动作**：等待 D1–D6 回答后，进入阶段 0 技术验证，并把验证数据放入 `docs/data/2026-12-17-<主题>/`。

## 构建、交付及发布状态

- 不影响构建。
- 待提交。
