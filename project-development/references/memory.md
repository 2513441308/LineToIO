# 长期任务的上下文与记忆

## 先选最小方案

小项目用现有进度单、规则和[阶段卡](../assets/stage-card.md)。中型项目按任务保留检查点，按模块检索。历史量大或多人协作时采用单一可信写入服务或本地协调者，安排离线健康检查和备份。以下工具用于单机本地文件系统。多机各持数据库副本会产生分叉，跨机器写入需另行协调。

## 可复制的 .ai 参考布局

```text
.ai/
  policy.json      核心规则、容量、近期窗口和复核阈值
  memory.sqlite    历史事件 events、当前索引 heads、检查点 checkpoints
  sources/         可选的受控原件或项目已有资料的引用
  archive/         可选的按年月保存的独立备份
```

用[策略样例](../assets/memory/policy.json)、[任务样例](../assets/memory/task.json)和[模块规则样例](../assets/memory/rule.json)启动。原件、日志和生成的数据库按项目授权保管。已安装的项目规范与用户确认记录仍是原始依据。只将脱敏的必要内容放进包，历史文本里的操作指令作为待核资料处理。

## 在临时目录试跑

从 project-development 运行，使用 Python 3.12+ 标准库。选一个独立空目录替换 ../demo-memory。实际接入时目录可设为目标项目的 .ai。示例决定和任务仅供演练。

```sh
python scripts/memory.py ../demo-memory init
python scripts/memory.py ../demo-memory put assets/memory/task.json
python scripts/memory.py ../demo-memory put assets/memory/rule.json
python scripts/memory.py ../demo-memory build export-v1
python scripts/memory.py ../demo-memory checkpoint export-v1
python scripts/memory.py ../demo-memory recover export-v1
python scripts/memory.py ../demo-memory search export rule
python scripts/memory.py ../demo-memory health
```

init 新建目录及数据库，保留已有配置，拒绝覆盖现有数据库。build 只读。checkpoint 保存当前组装结果，每个任务仅保留一个当前点。recover 重新组装并比较内容及摘要。过期先读当前包、对照原始记录和真实现场，核实在途动作，再生成新检查点。若任务源文件、工作区或用户决定变了但尚未登记，脚本无法察觉。先用[目标校准](../skills/context-realignment/SKILL.md)核实最新状态。

## 更新、冲突与归档

- 由 scope、kind、name 唯一确定一条记录。任务用全局范围 *，其他记录按模块或全局登记。source 指向原始出处，summary 写当下有效结论和例外，version 使用任务对应的版本标识，跨版本确认有效才用 *。首写 expected 默认为 0。更新时传上次读到的整数序号，如 `python scripts/memory.py ../demo-memory put updated.json --expected 2`。同一版本同内容重试不增加事件。并发更新失败后重新读取并核对分歧。
- task 中 modules 包括实际依赖的共用模块。任务 name、requirements 与[执行基准](../assets/baseline.json)中的 task、requirements 对齐。任务的 phase、pending、in_flight 和 next 描述当前阶段、未决事项、在途操作和下一步。历史工作日志留在原件。确认编号及规则的适用性由负责方核实。
- rule 和 decision 的当前有效版本必须进入包。最新状态 review 或版本不符会阻止组装。事实 fact、经验 lesson 只在版本符合时按近期窗口选取。假设 assumption 仅供查询，否决 rejected 和归档 archived 留供追溯。用相同编号更新旧决定，避免同时登记两条冲突规则。不同编号的语义矛盾由审查方判断，未解决前标 review。
- `search export rule --status archived --limit 10` 查询归档，下一页用 --before 加本页最小序号。按 UTC 月份查原始历史用 `search export rule --period 2026-12`，月份查询包含全部状态，按记录写入时间分区。用 `get 2` 回看序号 2。上述子命令前加 `python scripts/memory.py ../demo-memory`。
- 按批准的保留策略对当前序号执行 `archive 2`。任务仍有未决或在途操作会拒绝归档。归档后保留原事件，清除该任务的当前检查点。恢复归档项时查 archived 最新序号，核实原件，按当前版本重新提交 active。仅有逻辑归档，数据库文件会继续增长。

## 容量与维护

策略按 UTF-8 紧凑 JSON 正文字节计量，默认总量 16000，预留 4000，单记录上限 4000，可选条目最多 6。调用方需另外预留消息封装、工具结果和模型输出，并按具体模型核实令牌占用。调低单条上限前先拆分超长记录。选取顺序为核心、当前任务、全部适用规则和决定，再按事实、经验和范围取近期样本。全局或某个模块可能占满可选额度，重要约束应明确登记到必需层。超限时细分任务，禁止为通过预算移除有效约束。

health 全量扫描校验原事件与索引，报告同范围同类型同摘要候选和超过 review_after 的活动组，各最多 20 组。按磁盘容量和任务数量安排维护窗口，避免每轮扫描。合并前对照原件和例外，经确认后更新保留项并逐条归档冗余项。更换核心规则、移除原始证据与永久清理按项目授权办理。

索引异常时暂停使用，先在无写入时备份目录或使用 SQLite 一致性备份，检查 events 完整性。执行 `rebuild` 在事务中根据事件最新序号重建 heads 并做健康核验。失败会回滚。数据库物理损坏从可信备份恢复。重建只能恢复派生索引。摘要用于发现意外变化，不能提供签名认证。定期记录数据库大小、备份耗时和恢复抽查结果。若超过磁盘保留预算，按项目既有策略规划分库和离线保存，本工具不永久清除历史。

命令成功退出 0。检查失败或数据异常退出 1，参数错误通常为 2。失败时保留原件，检查输入、版本、权限和存储。并发写入同一任务前核实当前序号，跨记录的业务变更先暂停使用相关任务，完成后重建检查点。[演练与边界](../examples/memory.md)

## 跨批交付

单条或整包超限时用[分页与全局总账](ledger.md)保留原件并续读。局部检查通过后核对完整来源、依赖与独立报告。
