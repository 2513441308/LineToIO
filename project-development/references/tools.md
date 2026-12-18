# 脚本用法

以下工具均可选。若项目有自己的盘点、追踪或验收工具，优先复用等价结果。无 Git 时用源码搜索、版本清单和历史样本代替 Git 专用查询。CSV 仅用于对应脚本，其他流程可复用项目原有记录格式。

使用 Python 3.12 或更高版本的标准库。从整套 Skill 根目录执行下列示例，替换项目路径与验收编号。也可以用脚本绝对路径。文本输入使用 UTF-8。先取得任务确认，检查输出中的路径、标识、文件名和命令输出后再分享。

| 命令示例 | 使用时机与结果 |
|---|---|
| `python scripts/inspect_project.py ../project --depth 2` | 盘点系统、解释器、清单位置和选定根的 Git 状态。可重复传入 `--marker 文件名` 补充自定义标记，按完整文件名匹配。默认扫描所选目录两层，排除隐藏目录和常见构建目录。仅根目录存在 .git 时尝试读取 Git 状态。无命中时手查实际入口和被排除的目录。 |
| `python scripts/document.py proposal plan.md --topic 导出` | 从 assets 新建草案，父目录须存在，已有文件拒绝覆盖。另可选 intent、incident、change、handoff、experiment，coverage 使用 .csv。将目标指定到项目规定位置。 |
| `python scripts/trace.py demo examples/trace.jsonl` | 追加多个文件路径可合并轮转文件。每行一条 JSON，按 trace_id 精确匹配。每阶段一对 start/end，详见[字段约定](logging.md)。按耗时降序输出父子标识、状态统计和异常。单根完整返回 0，业务拒绝仍可完整。缺链、重复、坏行或无匹配返回 1，坏行会影响整次读取。仅用于完整采集的阶段数据。 |
| `python scripts/run_check.py --cwd ../project -- python -m unittest discover` | 仅在项目已采用该测试入口时用这个例子。将双横线后替换成项目认可的单条命令和参数。继承终端输出，末行给原始退出码和秒数。检查测试数量和失败详情。子命令具有当前用户权限。 |
| `python scripts/coverage_check.py checks.csv R1 R2` | 传入全部已确认编号。逐行填写操作、预期、状态与证据定位。状态可记 pending、blocked、fail 或 pass。缺项、重复、空值、未通过会失败。证据内容仍需人工复核。 |
| `python scripts/manifest.py package` | 输出解包目录相对路径与 SHA-256 摘要。审阅后将 JSON 以 UTF-8 保存在包外。链接路径会报错。 |
| `python scripts/manifest.py candidate --compare approved.json` | 对照可信清单列出缺失、多余和改变的文件。对比文件内容，不检查权限、空目录和签名。 |
| `python scripts/check_skill.py` | 检查本包相对链接、主入口索引、元数据格式和 Python 语法。另用[对话样例](../examples/dialogues.md)检查行为。 |

退出码 0 表示该项检查通过或完成生成，1 表示发现问题或子命令失败，2 通常表示参数或输入错误。遇到异常先核对路径、编码、字段和执行权限。脚本不会替用户确认需求。

## 十步排障的证据工具

在 Skill 根目录运行。先用 `python scripts/document.py cause cause.md --topic 批次异常` 生成[根因报告](../assets/cause.md)。下列 CSV 以文件名去掉扩展名作为模板名，例如 `python scripts/document.py impact impact.csv`。保留表头，用带引号的 CSV 字段保存含逗号的值。按问题规模选用，已有等价记录可直接映射。

1. `python scripts/diagnose.py scan ../repo resolve '*.py' '*.rs'` 盘点指定 Git 目录内当前已跟踪的 UTF-8 文本，给出标识符后接左括号的位置（含跨行）、跳过文件及连续三行的相似结构候选。先限定源码目录，检查未跟踪文件和生成入口。定义、注释、同名函数可能误中，别名、动态分派、泛型和不同写法可能漏掉。相似度只看忽略空白和单词差异后的符号结构。对照语言引用和注册表人工核实，填[调用表](../assets/calls.csv)，再按每个入口的每项风险分配唯一 id 填[影响表](../assets/impact.csv)。
2. `python scripts/diagnose.py history ../repo resolve` 列出当前分支可达历史中该字面量出现次数改变的提交。等量替换和旧名需另查差异，实际部署另核对。填[历史表](../assets/history.csv)。
3. `python scripts/diagnose.py outcomes outcomes.csv` 读取[结果表](../assets/outcomes.csv)。从日志和读回结果整理，每个单项用唯一 operation，每次尝试用 attempt，status 用 success 或 failure，expected 填契约预期影响数，affected 填实测非负整数。未知数量单列待证。目标用一致排序的脱敏文本，保留重复次数。输出按尝试行统计的状态及重复尝试、成功数量或目标差异、失败有写入的异常项，非法状态作为输入错误处理。两目标均留空只比数量。人工核对读回内容、跨尝试副作用及缺失记录。
4. 以[方案表](../assets/remedies.csv)比较责任层和兼容成本，用[预防表](../assets/prevention.csv)记录拦截规则、自动触发与反例。用[功能族矩阵](../assets/family.csv)逐项填写影响表的 id、操作、预期、状态和证据。每个独立验收条件一行，状态沿用 coverage_check.py。
5. `python scripts/diagnose.py family entries.txt impact.csv family.csv` 从当前注册表独立导出 entries.txt，每行一个唯一入口名，对应影响表 entry。先比入口，再按风险 id 检查遗漏、重复、残留及未通过项。仅核对表格一致性，证据真实性需另验。自动化时每次重新导出入口，检查失败阻止验收通过。

诊断工具退出码 1 表示存在待查差异、跳过文件或覆盖缺口，2 表示输入或运行错误。退出码 0 仅说明该工具完成了限定检查。检索结果为空时复查范围与检索词。

## 组件来源与交付反例

复制[组件来源表](../assets/provenance.csv)到项目记录位置，按[交付检查表](release-evidence.md)填写。先在基准目录外保存可信清单，再运行 `python scripts/manifest.py candidate --compare approved.json`。退出 1 看 missing、extra、changed 三组，退出 2 核查输入或权限。[混合交付演练](../examples/mixed-release.md)展示文件一致后仍需检查的运行条件。

## 统一机制与多维差异

在 Skill 根目录使用 `python scripts/document.py mechanism design.md` 和 `python scripts/document.py readiness report.md` 生成设计与评估。链路、契约、双向核查和多维证据分别用 chain、contract、bidirectional、governance，输出扩展名为 .csv。

1. 从当前构建或运行环境独立导出 entries.txt，每行一个唯一标识。复用 diagnose.py family 的入口清单。检查字段遗漏时改从真实字段读取和动态访问记录导出，每行用入口加字段路径，单独运行。保留版本、单位和提取条件。
2. 运行 `python scripts/document.py governance matrix.csv`，按[维度定义](../skills/coverage-governance/SKILL.md)填满每个对象的 11 行。unit 同一次只能用一种单位，id 与清单一致。status 为 pass、fail、unknown 或 na。evidence 分别填证据位置、失败样本、缺口或排除依据。例如下列节选。

```csv
unit,id,dimension,status,evidence
entry,timer,declared,pass,registry-v2
entry,timer,enforced,fail,empty-list-run-3
entry,timer,trace,unknown,missing-request-id
```

3. 运行 `python scripts/governance.py entries.txt matrix.csv --unit entry`。脚本按维度输出通过数与适用数。missing 计入 unknown，extra 不进入分母。退出 1 表示缺失、失败、未知、残留或整项均被排除，2 表示重复、单位混用、证据为空等输入错误。0 表示清单对照通过。脚本依赖外部导出和人工或项目测试提供的结论，须另核实清单完整性、证据真实性与版本一致性。
4. 对每个差异回到对应样本。字段漏报查反向读取，防护失败查真实拒绝路径，效果与回执冲突查独立产物，追踪失败查事件对账。将导出和比对放在同一候选版本的检查流程中，新增、删除或重命名入口时重新生成清单。

## AI 执行检查

用 [执行治理手册](execution.md)检查阶段、实际改动、原始验收条件与证据版本。阶段卡和偏差单分别使用 document.py 的 stage-card 和 drift。

[host_gate.py](../scripts/host_gate.py) 为受控写入、验证、结案和 Git 提交检查当前会话与独立证据。按[宿主接入手册](host.md)配置，在临时仓库用 [host_gate_test.py](../scripts/host_gate_test.py) 验证拦截和放行。

[evaluate.py](../scripts/evaluate.py) 按[适配评估手册](evaluation.md)比较两组观察，记录项目暂停及恢复决定。用 [evaluation_test.py](../scripts/evaluation_test.py) 复测。

## 长期任务

按[记忆工具手册](memory.md)组装任务包、检索与恢复。用[隔离演练](../examples/memory.md)验证历史增长和故障处理。

按[协作手册](collaboration.md)用 [exchange.py](../scripts/exchange.py) 认领与交换，用 [recovery.py](../scripts/recovery.py) 备份并核验恢复结果。

## 跨批交付

单条或整包超限时用[分页与全局总账](ledger.md)保留原件并续读。局部检查通过后核对完整来源、依赖与独立报告。

## 项目与用户适配

用 [adapt.py](../scripts/adapt.py) 从任务特征选择专项，并管理个人沟通设置。[参数、绑定与恢复](adaptation.md)

## 反馈与经验

[learning.py](../scripts/learning.py) 登记项目反馈、补交提案、审核发布可选经验，并记录依赖、复核、撤销、替换和恢复。[命令与证据要求](learning.md)

## 修复任务

修复前按[修复验收手册](repair.md)绑定场景、对照及判据，finish 时提供独立构建清单。用户反馈无效时通过 feedback 重开。
