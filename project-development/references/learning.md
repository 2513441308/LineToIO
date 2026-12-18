# 从纠正与实测中积累经验

用户纠正本次任务时，先修正当前目标、判断或做法。涉及范围变化时重新复述确认。长期沟通偏好由[个人偏好工具](adaptation.md)处理。项目反馈只有获准保留时才登记，摘录已脱敏的现象及可追溯编号。没有可复用做法时也可只登记反馈。

## 什么时候提炼候选

- 同一个问题再次出现，或一次实测发现此前的判断方法容易误报。先说明实际发生了什么，再写一条能在类似场景使用的做法。
- 写明模块、适用版本、使用条件和一个能推翻结论的反例。把“接口成功就完成”改为“对有结果要求的操作，独立读取实际产物”。合法空操作可作为反例，避免把所有零结果都判为错误。
- 在原件中保留授权与来源。聊天中的一次性表达、私人偏好、凭据和长日志留在各自授权范围。对同一次反馈，继续用原来的任务编号和来源编号。

## 登记、查看和审核

工具复用项目内 `.ai/memory.sqlite`。已使用记忆工具的项目可直接使用。首次启用时按[记忆工具说明](memory.md)初始化 .ai，再登记反馈。数据表随首次有效登记创建。

```sh
python scripts/learning.py PROJECT_ROOT record feedback.json
python scripts/learning.py PROJECT_ROOT propose export-readback supplement.json
python scripts/learning.py PROJECT_ROOT list --status candidate
python scripts/learning.py PROJECT_ROOT show export-readback
python scripts/learning.py PROJECT_ROOT approve export-readback review.json
```

从 Skill 根目录运行，PROJECT_ROOT 指获准保留记录的项目根。参照[反馈样例](../assets/learning/feedback.json)填写真实字段。已整理好提案时可直接随 `record` 提交。只留存反馈时将 `proposal` 填为 null，以后按[补交样例](../assets/learning/supplement.json)填写补交人、授权和提案，用原反馈 ID 执行 `propose`。`show` 中的 `event` 和 `feedback_sha256` 保留原始反馈和摘要，`supplement` 显示补交内容。`list` 默认列最近 10 条，可按状态筛选，使用 `--before` 和上一页最小 seq 继续。

重复提交同一份反馈或补交内容会返回当前记录。同 ID 改内容、同一任务来源换 ID，或给已有提案的反馈提交另一个提案，都会拒绝。`record` 和 `propose` 都按最终写入的 UTF-8 JSON 与项目当前的 `record_bytes` 检查容量。超限时可先保留原件和引用，缩短候选后重试。审批再次检查容量，以项目届时生效的设置为准。旧学习库的首次有效补交会升级学习表，旧学习工具需要更新后才能继续读写该表。

审核者查看原始需求、反例及当次实际产物，确认哪些证据能支持候选。文件路径相对于目标项目，用正斜线。证据可用用户复测、独立检查或实际运行产物。使用[审核样例](../assets/learning/review.json)，将候选状态下 `record`、`propose` 或 `show` 返回的 `sha256` 填入 `candidate_sha256`，并记录每个证据文件的 SHA-256、生产方与批准引用。审核者和证据生产方须独立于原反馈人及补交人。执行者的总结或通过标记不足以支撑审核。调用方须把各角色与真实身份和原件对上。脚本检查标识差异、引用和文件摘要，证据含义由审核者判断。

审核与发布在同一事务。通过后作为本模块和版本的 `lesson` 供任务包和导出选用，必需规则、权限与原验收条件继续按项目和用户确认执行。`learning.` 是学习工具保留的经验名称前缀。任务包、检查点、导出和活动经验搜索仅选用关联到审批的活动版本。旧库中同名但无审批关联的内容留供核查，正式审核可发布新版本。

## 复核、替换、撤销和恢复

先用 `show ID` 读状态、原审批及最近一次决定。用 `history ID --limit 10` 查历次决定，往前翻页时把上一页最小的 `revision` 传给 `--before`。除历史审批查询外，复核前要读取真实输入、产物及反例，确认问题来自哪条经验、影响哪些任务和版本。

| 情况 | 做法 |
| --- | --- |
| 经验依赖特定文件 | 在审批输入中添加 `"dependencies": [{"file": "config/export.json", "sha256": "文件摘要"}]`。最多 8 个项目内文件，填写相对路径和当前完整 SHA-256。只有明确声明的文件参与持续检查。文件变更、缺失或不可读时，组包、导出和活动搜索排除该条，依赖它的检查点会拒绝恢复。文件恢复到原字节时可重新匹配。需要在此期间持续停用时用 `flag` 或 `revoke`。 |
| 两条经验产生矛盾结果 | 用 `flag ID decision.json` 暂停待复核。可在决定里加 `"related": [{"id": "another-lesson", "expected_revision": 3}]`，同一事务暂停相关经验。最多填 8 条关联。对照受影响的结果及适用条件后，由维护者决定撤销、替换或申请独立复核恢复。 |
| 新经验可以取代旧经验 | 登记新候选并独立审查。在新候选的审核输入中添加 `"replaces": {"id": "old-lesson", "expected_revision": 3}`，用 `approve NEW_ID review.json` 发布。新旧经验须同模块，内容须有区别。新经验写入失败时旧经验状态保持原样。 |
| 已确认经验有错或不应再用 | 用 `revoke ID decision.json` 撤销。旧批准和决定可追溯。相同模块、版本和经验正文的提案即使换编号、换来源重提，也无法经普通审批重新启用。相同正文包括适用条件和反例。不同措辞以及业务上等价的做法由复核者识别。 |
| 有新证据支持恢复 | 用 `restore ID decision.json`。在决定内添加 `review` 对象，字段与普通审批相同，填本次审核授权、独立审核人员及证据。同一条经验的原审批授权和已用过的恢复审核授权不可再次使用。已有依赖时在新审核中明确填入复核过的依赖。恢复替换关系中的任何条目之前，先暂停或撤销同一替换链上其他仍可启用的条目。 |

执行 `flag`、`revoke` 和 `restore` 时，从 Skill 根目录运行 `python scripts/learning.py PROJECT_ROOT ACTION ID decision.json`。决定共用以下字段。发生并发修改时，重新用 `show` 对照新决定，再由维护者确认下一步。

```json
{
  "expected_revision": 0,
  "authorization": "decision-17",
  "actor": "project-maintainer",
  "reason": "在当前版本复测发现该经验与实际导出结果冲突。"
}
```

使用 `show` 返回的 `lifecycle_revision` 填写 `expected_revision`。尚无生命周期决定时为 0。关联项及被替换项各用自己的序号。授权与人员标识要对应真实决定。恢复里的 `review.authorization` 引用本次独立审核。

`status` 表示反馈的登记或审核历史，`lesson_seq` 是原发布序号。`lesson_status` 表示当前能否使用。只有 `active` 会返回 `current_lesson_seq`。恢复会产生新的活动发布序号。其他状态包括 `review`（待复核）、`dependency-stale`（依赖失效）、`replaced`（已替换）、`revoked`（已撤销）、`duplicate-blocked`（同内容已有停用决定）、`archived`（已归档）、`quarantined`（当前记录与审批未对应）及 `missing`（当前记录缺失）。无发布且无生命周期决定时状态为空。相同审批重试只返回当前状态。

普通归档使用 `memory.py PROJECT_ROOT/.ai archive CURRENT_LESSON_SEQ`。需要对同内容反复提交持续生效时，使用明确的停用决定。复核通过后重建任务包及其检查点。已经交给旧对话的内容需要主动换成新任务包。跨项目复用另行核对适用性及许可。

## 升级已有学习库

已使用早期 v12（学习格式 3）的项目，在重新使用旧客户端之前，先在 Skill 根目录执行以下命令。把 PROJECT_ROOT 换成目标项目根目录。新项目首次写入生命周期决定时自动启用格式 4。

```sh
python scripts/learning.py PROJECT_ROOT upgrade
```

返回的 `previous_format` 是升级前格式，`format` 为 4 表示已完成。重复运行可核对当前格式。格式 3 也会在下一次成功的学习写入时自动升级。只读查看和组包保留原格式，此时旧工具仍可能加载失效经验。升级中断时事务回滚，排除故障后可重试。

格式 4 保留审批和决定历史，单独存放新版审批记录。v11 记忆工具只选用普通记忆，跳过所有 `learning.*` 经验，包括当前有效的条目。含这些经验的检查点可能提示过期。使用配套的新版 `learning.py`、`learning_state.py` 和 `memory.py` 核对有效经验，重新组包并按需重建检查点。旧版学习工具会拒绝该格式。已导出的旧文件和对话内容需要重新生成或替换。

小修可直接应用当次纠正。批量回归或重复缺陷才有必要登记项目经验。用 `python -B scripts/learning_test.py` 验证登记、补交、证据审核、依赖变化、替换中断、冲突暂停、撤销、恢复及项目隔离。
