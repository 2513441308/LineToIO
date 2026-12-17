# 实际变更 · 同步上游 project-workflow-skills 至 v9

- 状态：已完成
- 日期：2026-12-17
- 关联草案：无（维护性同步，不改变产品设计）

## 日期、版本、基线和原有改动

- 基线：提交 `3c5d359`（workspace 多 crate 架构），其中 `project-development/` 来自上游 2026-12-16 的版本（26 个专项，224K）。
- 同步目标：上游 `2513441308/project-workflow-skills` 的 `b5953f5`，提交日期 2026-12-17，标题 `feat: verify repair outcomes and reopen ineffective fixes (v9)`。
- 同步前确认：本地 `project-development/` 自导入后无任何提交或未提交修改，可安全整体替换。

## 关联问题、方案与确认范围

- 用户要求：`project-development/` 已更新，拉取最新。
- 已确认：整体替换，并检查 `AGENTS.md` 路由表是否需要同步。

## 实际文件、行为前后和原因

### 规模变化

| 指标 | 同步前 | 同步后 |
|---|---|---|
| 专项 Skill | 26 | 58 |
| 文件总数（md/py/csv/json/yaml） | 57 | 121 |
| 目录体积 | 224K | 545K |

### 新增的 32 个专项

`acceptance-oracle`、`bidirectional-debugging`、`completion-claims`、`context-budget`、`context-paging`、`context-realignment`、`continuous-execution`、`contract-governance`、`course-correction`、`coverage-governance`、`drift-detection`、`end-to-end-governance`、`evidence-integrity`、`execution-governance`、`fault-reproduction`、`global-acceptance`、`guided-execution`、`independent-review`、`ineffective-fix-review`、`knowledge-retrieval`、`large-task-planning`、`memory-health`、`memory-lifecycle`、`repair-effectiveness`、`requirement-baseline`、`reverse-verification`、`rule-audit`、`runtime-path-verification`、`scope-ledger`、`task-continuity`、`unified-mechanism-design`、`user-outcome-verification`

原有 26 个专项全部保留，无删除、无改名。

### 新增的脚本与资源

- 脚本：`context_test.py`、`execution_check.py`、`governance.py`、`ledger.py`、`ledger_test.py`、`memory.py`、`repair_test.py`
- 模板：`AGENTS.md.template`、`baseline.json`、`bidirectional.csv`、`chain.csv`、`contract.csv`、`drift.md`、`governance.csv`、`mechanism.md`、`memory/`、`provenance.csv`、`readiness.md`、`repair.md`、`stage-card.md`、`state.json`
- 参考：`execution.md`、`ledger.md`、`memory.md`、`release-evidence.md`、`repair.md`
- 案例：`adaptation.md`、`execution.md`、`governance.md`、`memory.md`、`mixed-release.md`

### 主入口规则变化

`SKILL.md` 新增章节：

- **修复前后用同一把尺子**：替代原来的"红线"小节位置，强调修复前后用同一判据验证，收到"还是不行"立即复盘。
- **大任务持续推进**：全局总账、分页续读、持续执行、独立全局验收。
- **每轮执行前后**：开始/写入前/写入后/交付前四步核对。
- **确认后先判断项目和风险**：先查项目入口、使用方、状态。
- **横向统一规则，纵向核实结果**：同一行为的多入口一致性 + 用户结果端到端验证。
- **只做必要测试**：保留原红线，表述更细化。

### `AGENTS.md` 变更

路由表从 10 行扩展到 22 行，覆盖新增的修复验证、证据真实性、纠偏、上下文、大任务、性能等专项；补充"每轮执行前后""修复前后用同一把尺子""大任务持续推进""横向统一规则"四个章节。专项计数从 26 更新为 58。

## 兼容、升级及恢复

- `project-development/` 为纯文档与只读脚本，不影响 Rust 工程构建。
- 旧版文件被整体替换，无本地定制丢失（已核对无修改）。
- 回退：`git checkout 3c5d359 -- project-development AGENTS.md`。
- 注意：上游 `SKILL.md` 末尾要求目录名必须保持 `project-development`，本次未改名。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| 内容一致 | `diff -rq project-development .tmp-pws/project-development` | 0 处差异 |
| 完整性自检 | `python project-development/scripts/check_skill.py` | `59 skill entries, 0 issues` |
| 专项清单 | 对比新旧 `SKILL.md` 的路由表 | 26 项全保留，新增 32 项 |
| 本地改动核实 | `git log --all -- project-development`、`git status` | 仅导入时一次提交，工作区干净 |

环境：Windows 11，Git Bash，Python 3.14.3。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：新增的 7 个脚本本次只做了语法检查（`check_skill.py` 的 `ast.parse`），未实际运行 `ledger.py`、`governance.py`、`execution_check.py`、`memory.py` 等；需要时按 `references/tools.md` 单独验证。
- **原批失败**：首次克隆失败，原因是全局 git 配置的代理 `127.0.0.1:12450` 未运行；改为 `git -c http.proxy= -c https.proxy= clone` 绕过代理后成功。全局配置未改动。
- **一处未解决**：`rm -rf project-development` 报 `Device or resource busy`，目录内容已清空但目录本身无法删除；改用 `cp -r .../. ./project-development/` 覆盖，结果与上游完全一致。
- **后续动作**：`.tmp-pws/` 临时克隆目录需清理，并加入忽略规则或确认已被 `.gitignore` 排除。

## 构建、交付及发布状态

- 不影响构建，`cargo check` 等 Rust 门禁与本次变更无关。
- 待提交。
