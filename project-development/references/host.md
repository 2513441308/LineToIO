# 在工具执行前检查任务

先判断谁能阻止操作。对话助手按阶段卡复述、确认和汇报缺口。能运行脚本时可主动执行检查，记录返回值。需要实际阻断时，把检查接在调度程序调用写入工具、提交或交付之前。只有已接入且无法绕开检查的入口才具备强制约束能力。

## 副本核对与旧任务衔接

在 Claude CLI 等客户端，从当前会话实际读取的路径定位目录。确认任务后从可信 Skill 根目录运行，示例中的 A、B 为项目和用户各自安装的 Skill 目录，SOURCE 是本地源仓库根，REV 是已核准的提交。

```sh
python -B scripts/skill_identity.py A B
python -B scripts/skill_identity.py A --reference SOURCE --revision REV
```

第一条逐份对照工具所在目录，第二条核对本地提交中的 project-development。退出 0 表示一致，1 列出差异，2 表示无法核查。文本统一换行，忽略 Git 元数据和 Python 缓存。旧副本无版本标记时以整套比对为准。把实际路径、版本、内容摘要、已匹配的提交和生效入口记入执行卡。与自身比对只能取得本地身份。核对差异后保留本地定制，按授权更新；混装时暂停依赖缺失组件的操作。

旧任务保留原始资料和账库。旧会话回执需重新交付。旧普通报告可查历史，结案前补齐[原操作及观察](execution.md#按原操作验收)。若总账计划需补判据，另存修订计划、重核原件并在新库建账，按旧库 resume 清单逐项保留阻塞与纠正，复验后回填。切换前对照两份未完成清单。

客户端直接读取文件时由助手手工核对。启用受控宿主后，实际调用一次被拒操作和一次获准操作，核对拒绝时没有副作用，记录触发点。配置写入、安装、真实触发分别登记。权限拒绝时保存原动作、已完成步骤、欠验结果、解除条件和责任人。授权或环境变化后再重试。

## 可信记录由谁维护

沿用[执行检查的 Git 前提与基准](execution.md)。宿主是负责发送上下文和执行工具的程序。以下示例中的 AUDIT 是宿主在目标仓库外维护的单个任务目录。限制执行模型对检查程序、该目录和独立运行器的写权限。每个任务串行更新记录和调用工具，失败或中断时保持阻塞。

1. 维护者根据用户原话和确认记录生成 [baseline.json](../assets/baseline.json)。加上 `repo`（目标 Git 仓库根的绝对路径）、`rules`（必读规则文件的仓库相对路径列表）。将已确认的范围、受保护路径、验收条件和确认来源与用户原件核对。确认缺失时先复述并等待。
2. 在基准中把 `skill` 设为受信任安装目录的 `skill_identity.identity(skill_identity.ROOT)` 返回值（root、version、sha256）。调度程序维护 [state.json](../assets/state.json)。`session` 为本次上下文独立标识，`baseline_sha256` 为保存后基准文件的 SHA-256。把 `host_gate.load_rules(repo, rules, deliver, session=session, baseline_sha256=baseline_sha256)` 的返回值完整写入 `loaded`。回调依次收到主入口绝对路径、项目规则相对路径和对应字节，确认当前上下文收到完整内容才返回 True。大文件分段发送并核对完整性。回执只能证明交付。更换基准、会话或副本后重新交付。
3. 调度程序检查实际调查、方案、实施和验证记录。每完成一步，按顺序更新 `completed` 并把该步骤的文件引用和摘要写入 `stages`。例如 `"investigate": {"file":"investigation.md","sha256":"实际文件摘要"}`。证据路径相对 AUDIT。由独立人员或运行器判断内容是否满足阶段要求。发现矛盾写入 `open`，退回最早受影响步骤。
4. 验证前固定实际候选，独立运行器按[报告格式](execution.md)写入 `report.json`，由宿主从该次可信执行取得摘要保存在 `state.report_sha256`。修复任务同时保存 `build.json` 及 `state.build_sha256`。只接受可信来源的产物和判定。执行者同时控制状态、报告和证据时，摘要无法鉴别虚假结论。

## 绑定实际动作

从 Skill 根目录运行。SESSION 由调度程序从当前会话取得，不能通过抄录旧状态恢复。每次只接受退出 0 且返回动作匹配的结果，非零退出、超时或无输出时停止本次动作。

```sh
python scripts/host_gate.py AUDIT write --session SESSION --target src/export.py
python scripts/host_gate.py AUDIT verify --session SESSION
python scripts/host_gate.py AUDIT finish --session SESSION
```

- 写入前核对调查和方案。命令行的 write 只校验传入路径。Python 宿主可从 scripts 导入 `dispatch_write(audit, session, repository, edits, apply)`，由宿主从实际文件工具提取路径到内容的映射。检查通过后才调用 `apply(edits)`。回调须只操作映射中的文件。执行结果与失败回滚由原工具负责。无法列全目标的命令、忽略文件、外部服务及并发改动需另行隔离。
- 实施后执行 verify，把返回的 `candidate` 交独立运行器。若准备提交，先暂存实际交付文件再验证。验证通过后登记 verify 阶段，调用 finish 检查原始要求、当前候选、逐项证据及其摘要。提交会改变候选，提交后的交付需重新核验。
- 多批任务在基准添加 `scope_sha256`，绑定 AUDIT 下的 `scope.json` 和 `work.db`。按[总账手册](ledger.md)建账，requirements 逐项对应 items 的 criterion。写入及验证前检查原件和页回执。结案和提交还需全部任务通过、当前复核摘要和独立 GLOBAL 证据。未完成项用总账 next 查找，收到失败反馈先重开。
- 换模型、压缩上下文或重启时更换 session，清空旧加载回执，重新交付当前规则。核对原始确认、最新决策、在途动作、待办和实际工作区。仅复用仍有效的阶段证据。基准、规则或候选变化时复核影响，清除失效报告，重新验证。原确认仍适用时沿用。

## Git 提交拦截

[pre-commit 示例](../assets/hooks/pre-commit) 在 Git 创建提交前调用 commit 检查。使用独立、可信的 Skill 副本，保留目录布局，确保脚本使用 LF 换行并具备可执行权限。在受控仓库中由调用方设置以下 Git 参数。路径使用绝对路径。

| 参数 | 值 |
| --- | --- |
| core.hooksPath | Skill 的 assets/hooks 目录 |
| workflow.audit | 受保护的 AUDIT 目录 |
| workflow.session | 当前会话标识 |
| workflow.python | 可选 Python 解释器，默认 python |

已有钩子时把检查合入原流程并传递失败退出码。先在隔离仓库验证失败时提交号保持不变，再验证正常提交。仅本地钩子无法约束绕过该钩子的客户端。需要统一合入约束时由受保护的合入流程复查。安装 Skill 本身不会配置用户仓库。

运行 `python -B scripts/host_gate_test.py` 可在临时 Git 仓库演练受控写入、规则交付失败、漏页、证据改变和真实提交的拦截与放行。演练使用测试确认记录和受控文件，具体模型环境须单独验证。
