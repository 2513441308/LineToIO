# 大型任务分页与全局总账

## 谁负责确定范围

保留用户原始确认、现行任务表、修订和独立验收材料。先核准当前目标属于只读评估、局部交付还是整体实施。由独立复核者或受保护的调度端保管计划、总账、候选标识和原始报告。工作者按获准范围执行。小任务复用现有清单，复杂任务可用 [ledger.py](../scripts/ledger.py)。

## 建立计划

以下命令在 project-development 执行，所有生成文件放进独立工作目录。准备一份带标题和表格的 UTF-8 Markdown 文件，例如 plan.md 的内容如下。

```text
## 当前任务
|ID|前置|验收|
|---|---|---|
|A1|无|导入时保留原始文件|
|A2|A1|重复导入后独立核对无重复记录|
## 最新决策
空文件需要向用户提示。
```

```sh
python scripts/ledger.py scope.json extract plan.md --heading "## 当前任务" --pattern "A[0-9]+" --column 3 --dependency 2 --bytes 800
```

- 默认读取第一份文件内指定标题前缀下到下一标题之间的简单表格，首列为编号，列号从 1 起。依赖列可省略。正则仅匹配显式编号，范围缩写、条件依赖、复杂表格需人工展开。没有标准表格时先从原件制作独立清单并把原件一并作为附加来源。提取时在 plan.md 后列出其余文件，所有文件全文分页。
- 原件过长直接传入，无需塞进单条记忆。若项目使用记忆工具，运行 `python scripts/memory.py ../demo-memory export export-v1 context.jsonl` 导出当前任务、核心、全局和关联模块的适用规则、决定、事实与经验，作为附加来源。导出绕过近期数量和组装容量限制，保留冲突检查。状态或决定更新后先重新导出并核对内容。
- 在 scope.json 中复核 selector、sources 和 items，按原件补全遗漏条件。保持原始 criterion、line 和 needs，补充子项时使用独立编号。例如给 A1 增加 `"A1.empty":{"source":"plan.md 最新决策","parent":"A1","needs":[],"criterion":"空文件时显示提示"}`。父项要等子项完成，子项继承祖先的前置依赖。将独立整体验收判据填入 global_check，approval 填真实确认来源及适用范围。
- 分页审阅才发现新义务时，保留旧账，新建修订计划、重新核对来源与编号映射，重新登记仍有效的结果。工具采用保守的重建流程。原件路径会写入本地计划，敏感资料和运行数据库按项目规则保管。

## 逐页读取和续作

```sh
python scripts/ledger.py scope.json start work.db
python scripts/ledger.py scope.json next work.db
python scripts/ledger.py scope.json ack work.db PAGE_TOKEN "A1 原件保护，续读下一页"
python scripts/ledger.py scope.json page work.db 1
python scripts/ledger.py scope.json list work.db --offset 0
python scripts/ledger.py scope.json mark work.db A1.empty VERIFIED "运行编号和独立提示证据"
```

启动后按返回的 token 替换 PAGE_TOKEN。读完一页核对有效义务、例外及历史段落，写明编号和依据后 ack，直接取得下一页，循环到返回 counts。next 恢复当前进度。page 可复查指定页正文和已登记的说明。超长行会跨页，结合两侧内容判读。page_bytes 限制每页正文的 UTF-8 字节，需给消息封装和回答留出空间。工具在本机重读并核对完整来源，单次模型输入分页，本地内存和扫描耗时仍随原件规模增长。

读完后 list 每次最多 25 项。mark 记录一个编号、状态和证据位置或阻塞解除条件。可用 NOT_STARTED、IN_PROGRESS、PARTIALLY_IMPLEMENTED、IMPLEMENTED、PENDING_VERIFICATION、PARTIALLY_VERIFIED、VERIFIED、BLOCKED、REOPENED。初始状态只是本账尚未登记，按可信记录逐条回填。counts 包含父子项，不能据此推算整体进度。

每次 mark 后跟进 next 指定编号。任务未做完就继续，受阻时登记 BLOCKED 并选其他可行项。解除后显式重开。重开前置会连带重开已通过的依赖项。没有可执行项时检查剩余阻塞与外部决定，不能据空队列判定完成。由调用方持续调度，脚本本身只返回下一项。

## 中断与权限恢复

执行 `python scripts/ledger.py scope.json resume work.db`。原件尚未读完时返回下一页，按原流程 ack。读完后核对 approval、pending、corrections、next；有 next_offset 就带 `--offset 数字` 继续，分页时 review 变化需从头重读。pending 是当前未验项，corrections 是最近优先的重开和阻塞历史。对照最新用户原话、在途动作和真实产物，核实原授权是否适用。

受阻时 mark 为 BLOCKED，备注写明原因、欠验步骤、负责人和解除条件。新反馈追加到历史且保留阻塞，解除后用 mark 显式设为 REOPENED 并写明依据。禁止跳过重开直接标为 VERIFIED。状态与历史或页码不一致时先恢复可信记录。

## 全局结案检查

计划在 start 前按[原操作验收](execution.md#按原操作验收)填写 outcomes，包含所有普通编号和 GLOBAL。普通观察须绑定当前 review，修复编号的每个 after 也须带相同 review。全局检查独立采集跨项结果，与各项使用不同的观察文件和输出内容。

全部局部项处于 VERIFIED 时返回 GLOBAL_REVIEW。按[执行检查](execution.md)从可信运行器取得实际候选的 SHA-256 标识，单独运行跨项验收。使用与执行检查相同的证据结构，在报告顶层加上最新返回的 baseline 和 review。results 必须恰好包含所有任务、子项及额外的 GLOBAL，整体验收证据须独立。示意结构如下，省略的编号必须按实际补齐。

```json
{
  "candidate": "运行器的候选摘要",
  "baseline": "总账返回的范围摘要",
  "review": "总账返回的审阅摘要",
  "results": {
    "A1": {"passed":true,"exit_code":0,"checked":1,"artifact":"a1.json","sha256":"观察文件摘要"},
    "GLOBAL": {"passed":true,"exit_code":0,"checked":1,"artifact":"all.json","sha256":"整体观察摘要"}
  }
}
```

```sh
python scripts/ledger.py scope.json finish work.db report.json CANDIDATE_SHA256
```

只有 finish 返回 COMPLETED 才表示程序检查通过。其他命令的退出 0 只说明该操作成功。退出 1 核查证据或状态，2 检查参数。重新登记或变更候选后重新核验报告。页回执证明登记，无法证明理解；提取器不能自动识别所有自然语言义务。独立审查方仍需从原件反查漏项、权限、证据真实性和语义。实际阻断交付需宿主调用 finish 并检查状态。

## 真实资料回放

普通计划使用 `python -B scripts/ledger_test.py scope.json` 在临时目录读取实际计划和原件，每页重新打开数据库并校对原始字节。依赖排序后模拟局部通过，测试未读、漏项、完整报告、任务重开和旧报告。包含修复项的计划使用 `python -B scripts/repair_test.py` 演练修复判据，再用实际计划和独立证据运行 finish。模拟证据只用于检查程序，不写回业务总账。另按实际进度运行正式工具，复核后续修订、重开项和真实待验项。

## 修复任务

修复前按[修复验收手册](repair.md)绑定场景、对照及判据，finish 时提供独立构建清单。用户反馈无效时通过 feedback 重开。
