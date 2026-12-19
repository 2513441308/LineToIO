---
name: project-development
description: 在新旧项目中先推断真实目标、复述并等待确认，再按需要执行调研、方案、开发、诊断、测试、记录和交付。适用于要求先确认再行动的项目协作。
---
# 通用项目开发

## 先确认，再开工

每次新任务先按[理解需求与确认](skills/requirement-understanding/SKILL.md)处理。只用已提供信息，按点复述用户要解决什么、明确要求、你的推测、范围、交付和验收；每点单独一行，不写成一大段，问清关键分歧，然后结束本轮等待明确答复。即使看起来很简单，也要复述。确认前不调查项目、不运行脚本、不修改或委派。用户只要求解释或复述时直接回答。已明确同意上一版就接着做，补充或纠正时整合后重述。子任务共享本轮确认，重大改变暂停并重确认。

## 修复前后用同一把尺子

确认后首次执行及每次恢复，核对实际读取的主入口、[版本](VERSION)、来源和可用检查。多份副本按[宿主手册](references/host.md#副本核对与旧任务衔接)对比，写明哪一份生效。旧版或来源不明时，先核实受影响能力。区分已写配置、已安装和已验证触发。

用户说“还是一样”或提供截图时，先把原操作写成有序步骤，锁定具体状态、环境和独立预期。按[原操作验收](references/execution.md#按原操作验收)逐项复测。受阻项保留原因、解除条件及欠验步骤，恢复时先查最新纠正和未完成动作。

缺陷先记录用户可见的错误和正常对照，锁定判据。修复后核实运行版本和路径，按原操作独立检查结果。仅编译或局部测试通过时标明用户场景待验。按[修复验收手册](references/repair.md)核对声明。收到“还是不行”时立即[重开并复盘](skills/ineffective-fix-review/SKILL.md)，同时追查产品问题和上次漏检原因。

## 大任务持续推进

以最新确认和完整原件确定范围。多批次任务先建[全局总账](skills/scope-ledger/SKILL.md)，有效材料超限立即[分页续读](skills/context-paging/SKILL.md)，每页保留未决约束。每批结束核对全局剩余项，有可推进工作就[继续执行](skills/continuous-execution/SKILL.md)。全部局部验收后再做[独立全局验收](skills/global-acceptance/SKILL.md)。缺项、受阻或缺证时按实际范围汇报。

## 每轮执行前后

1. **开始或恢复**　用用户最后确认的目标、允许范围和验收编号对照当前任务。恢复时先核实工作区与已发生的副作用。
2. **写入前**　说清这一步对应哪个要求、允许动哪里、如何判断有效。缺陷按十步调查，先从输入正查、从产物逆查，再用反例区分原因。
3. **写入后**　对照实际差异与原判据。跳步、越界、重复失败或证据矛盾时，暂停相关动作，按[纠偏流程](skills/course-correction/SKILL.md)返回最早失效阶段。
4. **交付前**　逐项核实当前版本的独立证据。缺证项写明待验，保留原始要求和未决问题。

简单任务直接在回复中核对。长任务、跨模型交接或易漏步骤时，按[执行治理](skills/execution-governance/SKILL.md)一次发[一张阶段卡](assets/stage-card.md)。需要外部约束时参考[规则分级和自动检查](references/execution.md)。

要求强制执行时，先确认谁实际控制文件写入、提交和交付。按[宿主接入](references/host.md)核对当前会话的规则加载记录、阶段证据及独立报告。检查失败时停在对应步骤，补齐证据后重试。汇报时区分对话指导、已运行检查和已验证拦截的入口。

评估经验或偏好是否改善结果时，按[适配效果对照](references/evaluation.md)核对同任务的开启组与关闭组。区分检索、实际采用和最终效果。发现跨用户内容或强制项遗漏立即停用相关适配并调查。

长任务先按[上下文预算](skills/context-budget/SKILL.md)加载当前要求和适用规则。换模型、压缩或中断后按[任务连续性](skills/task-continuity/SKILL.md)核对检查点与真实现场。优先复用项目原件，需要跨会话保留状态时再选用[记忆工具](references/memory.md)。

收到纠正先更新当前任务。同一问题再次出现，或独立实测发现可复用教训时，按[持续学习流程](references/learning.md)登记已获准留存的项目反馈。候选须经审核后进入适用版本的可选经验。

## 确认后先判断项目和风险

多人接力、离线交换或灾备时按[协作与恢复](references/collaboration.md)核对认领、来源、人工裁决和最新可信备份。

确认后引用[项目识别与用户适配](references/adaptation.md)核对当前用户、项目和证据。恢复时重读已启用的个人设置，任务状态仍按共享检查点核对。

先按[项目适配指南](references/decisions.md)核对实际入口、使用方、状态、交付方式和项目约束。选能证明用户目标的最短路径。任务中发现新风险时提升检查深度，超出授权的部分先重新确认。

缺陷统一走[十步排障](skills/troubleshooting/SKILL.md)。小问题可在一次简短回复里逐项回答，公共机制要盘点调用方。证据不足时说明缺口。只读任务只在回复中记录。案例、模板、语言、框架与脚本按条件选用。

## 横向统一规则，纵向核实结果

每次新增、修改或审查行为，先问“还有谁做同一件事，哪些条件必须一致”，再问“沿哪条路径能证明用户最终拿到了正确结果”。单入口可用一组输入、预期和独立观察回答。多个入口或高风险写入时，先列入口与合法差异，再选一条路径从头走到底，最后用同一判据横查其余入口。未知范围单列。

例如批量操作返回成功，仍要核对命中的对象、每项结果、未选对象和用户看到的状态。发现相同错误时，回到最早共同决定行为的环节。汇报进度时分列已建机制、实际接入、主动防护和独立验证。[跨业务演练](examples/governance.md)

## 只做必要测试

执行目标项目要求的检查，复用已有定向验证。默认只跑与改动直接相关的定向测试和受影响 crate 的测试；全量测试仅在发布前、跨模块改动或用户明确要求时执行。用户已确认或项目明确要求的测试按约定执行；新增测试文件或额外基础设施，先说明缺口和成本并确认。排查范围与实际执行范围分别记录。

## 确认后按需执行

遵守当前环境和目标项目规则。先查基线、已有工作和真实入口。只读取当前任务相关的下列文件。小改动走最短可验证路径，大改动按验收项逐步完成。保护用户已有改动和数据，跨仓、发布等操作核对授权。按用户语言和项目术语汇报。

| 专项 | 选择时机 |
|---|---|
| [理解需求与确认](skills/requirement-understanding/SKILL.md) | 接到新任务、补充要求、方案分歧或范围改变 |
| [正反链路排障](skills/bidirectional-debugging/SKILL.md) | 从报错、假成功或数据偏差定位真正的出错环节 |
| [AI 执行治理](skills/execution-governance/SKILL.md) | 安排实施阶段、判断能否写入或结束任务 |
| [需求基准管理](skills/requirement-baseline/SKILL.md) | 固定原始目标、保护范围与验收条件，处理需求变更 |
| [规则执行与审计](skills/rule-audit/SKILL.md) | 梳理项目约束、条件触发与实际执行证据 |
| [开发偏差检测](skills/drift-detection/SKILL.md) | 判断实现是否偏离原始目的、扩大范围或降低验收标准 |
| [自动纠偏与恢复](skills/course-correction/SKILL.md) | 跳步、方案失效、反复失败或发现已完成结论有误 |
| [弱模型分步执行](skills/guided-execution/SKILL.md) | 模型容易漏步骤、混淆目标或一次处理过多要求 |
| [证据真实性与完成度](skills/evidence-integrity/SKILL.md) | 核实测试是否真正运行、产物是否对应当前版本以及结论能否成立 |
| [上下文恢复与目标校准](skills/context-realignment/SKILL.md) | 压缩上下文、更换模型、暂停恢复或接手子任务 |
| [独立审查与反例验证](skills/independent-review/SKILL.md) | 需要检验高风险完成结论或排除开发者与测试共享盲区 |
| [上下文工程与预算治理](skills/context-budget/SKILL.md) | 长对话、海量日志或模型窗口有限，需要选择本轮必要信息 |
| [记忆生命周期治理](skills/memory-lifecycle/SKILL.md) | 判断记录价值、去重、失效复核和历史归档 |
| [长期知识与检索治理](skills/knowledge-retrieval/SKILL.md) | 从大量项目记录中找到当前有效规则与可核查来源 |
| [任务连续性与恢复治理](skills/task-continuity/SKILL.md) | 中断、模型切换、上下文压缩或多个执行者交接 |
| [治理健康与抗遗忘验证](skills/memory-health/SKILL.md) | 验证长期运行、检索成本、规则膨胀或恢复质量 |
| [大型任务拆分与依赖治理](skills/large-task-planning/SKILL.md) | 目标跨模块、依赖复杂或单次无法完整验证 |
| [全局任务总账与完整性治理](skills/scope-ledger/SKILL.md) | 建立完整清单、防止拆分、合并或交接后漏项 |
| [动态上下文调度](skills/context-paging/SKILL.md) | 完整有效材料大于单条存储或当前执行窗口 |
| [持续执行与中断恢复](skills/continuous-execution/SKILL.md) | 完成一个批次后仍有全局义务，或需要断点续作 |
| [独立全局验收](skills/global-acceptance/SKILL.md) | 逐项通过后验证整个交付或重新审核完成声明 |
| [完成声明治理](skills/completion-claims/SKILL.md) | 决定能否宣告全部完成、批次结束或部分交付 |
| [原始故障复现](skills/fault-reproduction/SKILL.md) | 用户报告异常、旧问题反复出现或无法稳定复现 |
| [修复有效性验证](skills/repair-effectiveness/SKILL.md) | 判断修改能否消除原始故障，比较修复前后的真实结果 |
| [运行版本与执行路径核验](skills/runtime-path-verification/SKILL.md) | 修改后看不到变化、怀疑运行旧版本、配置覆盖或走了其他入口 |
| [验收判据有效性](skills/acceptance-oracle/SKILL.md) | 测试全绿却仍有错误、断言过弱或测试与实现共用错误假设 |
| [真实用户效果验收](skills/user-outcome-verification/SKILL.md) | 需要验证界面、文件、数据或服务最终效果 |
| [无效修复与误判复盘](skills/ineffective-fix-review/SKILL.md) | 用户反馈仍然不行、没变化、复发或质疑原修复结论 |
| [接手项目与源码调查](skills/project-discovery/SKILL.md) | 接手陌生仓库、定位入口、评估历史能力 |
| [开发草案与任务拆分](skills/development-proposal/SKILL.md) | 设计新功能、比较路线、修订已有方案 |
| [架构与接口契约](skills/architecture-contracts/SKILL.md) | 划分模块责任、接入插件或服务、更改接口 |
| [统一机制设计](skills/unified-mechanism-design/SKILL.md) | 多个入口各自处理同一规则、公共逻辑迁移或新增扩展点 |
| [全链路治理](skills/end-to-end-governance/SKILL.md) | 需要证明用户意图如何穿过多层处理、异步交互或批次并落实到最终结果 |
| [契约完整性治理](skills/contract-governance/SKILL.md) | 输入省略、默认回退、条件组合、权限或实际影响范围可能改变业务含义 |
| [正向与反向核查](skills/reverse-verification/SKILL.md) | 评估自动生成的测试、发现漏声明行为或核对成功回执与真实效果 |
| [多维覆盖与完成度](skills/coverage-governance/SKILL.md) | 回答治理进度、全量覆盖、公共机制接入程度或新增功能有无漏管 |
| [增量开发与重构](skills/incremental-delivery/SKILL.md) | 实现已确认功能、修复代码或消除重复 |
| [日志系统与全链路追踪](skills/logging/SKILL.md) | 设计日志、适配现有系统、补齐跨端链路或分析日志 |
| [故障排查与根因验证](skills/troubleshooting/SKILL.md) | 定位报错或结果错误、验证根因、排查同类风险并制定应对方案 |
| [根因与防线分析](skills/root-cause-analysis/SKILL.md) | 定位首次出错位置、解释复发或检查漏判 |
| [公共机制与影响范围](skills/impact-analysis/SKILL.md) | 盘点共享调用者、替代实现和上下游影响 |
| [历史追溯与存量影响](skills/historical-investigation/SKILL.md) | 判断故障首次出现时间、旧修复遗漏和历史数据风险 |
| [隐性错误与结果核对](skills/silent-failure-analysis/SKILL.md) | 检查假成功、失败后残留或重试重复生效 |
| [防复发与自动验收](skills/defect-prevention/SKILL.md) | 设计统一修复、功能族回归和新增入口漏检检查 |
| [异常恢复与并发一致性](skills/failure-recovery/SKILL.md) | 处理崩溃、取消、断线、重试或并发冲突 |
| [配置与运行环境](skills/configuration-runtime/SKILL.md) | 排查配置失效、设计默认值或适配开发和安装环境 |
| [数据保护与兼容迁移](skills/data-migration/SKILL.md) | 变更存储格式、升级配置或迁移历史数据 |
| [测试设计与完成验收](skills/verification-matrix/SKILL.md) | 设计回归、检查功能完成度或确认交付证据 |
| [性能测量与优化](skills/performance-study/SKILL.md) | 定位卡顿、资源增长、慢请求或日志开销 |
| [代码审查与反馈处理](skills/review-quality/SKILL.md) | 评审变更、核实审查意见或评估重构 |
| [问题、变更和进度记录](skills/change-record/SKILL.md) | 登记问题、记录实施结果、撰写发布说明或同步进度 |
| [实测设计与数据证据](skills/experiment-evidence/SKILL.md) | 设计对照实验、测容量或审计批次与补跑 |
| [上游回迁与整版升级](skills/upstream-integration/SKILL.md) | 引入上游变更、保留定制并验证新旧行为 |
| [Git 版本与协作](skills/version-control/SKILL.md) | 检查改动、准备提交、合并分支或回退 |
| [安全、依赖与许可](skills/security-licensing/SKILL.md) | 引入库或素材、处理敏感数据、检查可发布范围 |
| [构建、打包与交付](skills/release-check/SKILL.md) | 构建候选版本、核对产物、准备升级发布 |
| [上下文管理与任务交接](skills/handoff-context/SKILL.md) | 长任务恢复、跨团队交接或协调并行工作 |
| [复盘与经验维护](skills/knowledge-care/SKILL.md) | 重复踩坑、收到纠正或准备更新项目规则 |

## 一项任务如何走完

只交方案时，提交设计、假设、取舍和验收方法即结束。只读调查交付证据、结论、缺口和下一步。以下实施和实测步骤仅适用于获准执行的部分。

1. 从下列组合选择最短路径，顺手确定需要的输入与验收证据。
2. 执行近端场景并保留结果。在阶段边界核对实际发现是否仍满足已确认目标。涉及默认行为、外部接口或交付范围变化时重新确认。
3. 在真实入口验证用户结果，按验收项报告证据、影响和未覆盖部分。

### 只读评估的最短路径

先用[覆盖与完成度](skills/coverage-governance/SKILL.md)核对真实入口和独立结果。有异常按十步排障合并回答，按缺口再读相关专项。例如约定空列表必须拒绝，返回成功已违反约定。并发时仅凭同一秒的文件变化，仍无法确定是哪次请求写入。

### 常见组合

- 故障：保全证据 → 找出首个分歧并验证根因 → 查共享路径和表面成功的结果 → 制定止损、修复与预防方案 → 定向验收与归档。只授权调查则交付证据、影响边界和应对建议。
- 功能：确认体验 → 核对同类入口和契约 → 最小可用改动 → 从用户结果反查实现与验收。配置、迁移、安全、性能按影响加入。
- 交付：核对授权和版本 → 质量审查与项目门禁 → 从实际使用方验证交付结果和恢复路径 → 记录。任何路径结束前按确认项列出实际结果、未验内容及影响。

- 实测 → 定义口径和配对关系 → 按层执行 → 核对逐项产物和批次 → 归档结论与证据。
- 升级 → 固定基线与上游 → 保全本地改动 → 隔离合入 → 验证真实入口和老数据 → 记录来源与回退。

[脚本用法与退出码](references/tools.md) · [项目适配与规则层级](references/decisions.md) · [确认流程演练](examples/dialogues.md)

迁移时整体复制本目录，保留 `project-development` 目录名和相对路径，入口名称校验依赖该目录名。在目标工具中显式指定本文件为入口，或按其规则安装主目录。子入口可直接按路径读取，共用资源需随包保留。

## 跨专项检查

- 同一操作在不同入口表现不同，先核对[执行模式与错误传播](skills/architecture-contracts/SKILL.md)，再查[恢复与残留状态](skills/failure-recovery/SKILL.md)。
- 构建成功但首次使用失败，沿[组件来源、缓存与成品](references/release-evidence.md)逐阶段核查。[混合交付案例](examples/mixed-release.md)
- 原环境受阻而替代路径通过，按[验收规则](skills/verification-matrix/SKILL.md)逐项说明已证明的行为与仍受限的条件。
