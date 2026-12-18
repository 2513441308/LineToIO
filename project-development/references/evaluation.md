# 适配效果对照与停用

评估要回答一个具体问题，例如“导出任务增加经验后，是否更常独立检查产物，同时减少用户提醒”。先指定观察窗口、验收标准和允许的成本。只评估组包时，结论仅限检索和组包成本。

## 先冻结样本

1. 从真实问题记录、草案、变更和验收材料提取任务。独立审阅者在看结果前登记应使用的经验、必须遵守的规则和全部验收编号。可接受的等价做法预先映射为同一编号。用去标识化编号，原件留在获准位置。
2. 将同源任务分到同一组。用 tuning 调整规则，用 holdout 做最终检查。留出样本须独立保管，调优前封存计划及其 SHA-256。核对同主题变体和历史复用情况。工具检查当前计划内重复任务和跨组同摘要，跨批次与近似内容由审阅者核对。若根据留出结果改了方案，下次使用新的留出集。
3. 用两份相同的项目快照，固定用户、版本、原件、模型、工具、预算和验收方式。切换一个变量，交替运行顺序，分别重开会话。关闭组使用 `python scripts/memory.py PROJECT_ROOT/.ai build TASK --without-lessons`，开启组省略末尾开关。两组都保留强制规则和可用事实。若只测个人偏好，两组使用同样的经验设置，关闭组按[无个人身份模式](adaptation.md)运行。避免第一组改写第二组的经验、输出或检查点。

## 计划和观察

计划文件示例，路径相对计划所在目录。摘要替换为冻结原件或原件清单的完整小写 SHA-256。每次复跑用独立的任务样本编号。

```json
{
  "cases": [{
    "task": "export-01",
    "version": "v2",
    "budget_bytes": 12000,
    "source_sha256": "替换为原件摘要",
    "split": "holdout",
    "expected": ["readback"],
    "mandatory": ["confirm"],
    "criteria": ["preserve", "notify"],
    "off": "off.json",
    "on": "on.json"
  }]
}
```

独立记录两组观察。示例为开启组，关闭组填写实际数据并将 mode 设为 off。每次实际运行给一个新 run_id，重试同一次记录沿用原编号。两组任务、版本、原件摘要和预算须与计划相同。

```json
{
  "task": "export-01",
  "version": "v2",
  "budget_bytes": 12000,
  "source_sha256": "替换为原件摘要",
  "mode": "on",
  "run_id": "trial-01-on",
  "retrieved": ["readback"],
  "used": ["readback"],
  "rules": ["confirm"],
  "accepted": ["preserve", "notify"],
  "leak": false,
  "elapsed_ms": 450,
  "context_bytes": 2160,
  "recurrence": null,
  "deviation": null,
  "repeats": null
}
```

- retrieved 由实际加载内容提取。used 依据操作轨迹或产物核实采用的做法。即使从其他途径学到也算采用，另留来源，勿把检索直接当采用。rules 记录实际遵守的规则，accepted 取独立验收通过的编号。leak 表示是否实际发现跨用户内容，使用隔离标记比对，不写真实私有内容。
- recurrence 表示已知故障在可复现条件下是否再次发生，deviation 表示是否偏离确认范围。repeats 统计因遗漏已确认信息而需要用户再次解释的次数。无复发机会、无真实用户观察等情况填 null。空数组、false 和 0 均表示已观察。
- elapsed_ms 采用同一起止点的整数毫秒，context_bytes 采用实际发送内容的 UTF-8 字节数。记录测量范围，勿将字节当作模型词元。保留独立原始产物和实测依据，程序无法靠填写的数字验证观察真实性。

## 读结果和决定

在 Skill 根目录运行 `python scripts/evaluate.py PROJECT_ROOT compare PLAN.json`。使用已初始化的 [项目记忆库](memory.md)。先核对输出 plan_sha256 与封存值。对照程序只接受项目方核实过的输入，遇到严重问题会写入停用决定，演练请使用临时库。

| 结果 | 计算方法 |
| --- | --- |
| hit、retrieval | 实际采用或检索命中的预期编号数 ÷ 应命中数 |
| misuse | 预期之外的采用数 ÷ 全部采用数 |
| omission、compliance | 未验收数 ÷ 全部验收数，已遵守强制项数 ÷ 全部强制项数 |
| recurrence、deviation | 发生次数 ÷ 有观察的成对任务数 |
| repeats、elapsed_ms、context_bytes | 各组总量及开启组减关闭组的差值 |

每项只统计两组都有记录的配对，unknown_pairs 单列。分母为零时比率为 null。safety_unknown 非空时还缺安全观察。退出 0 只代表对照计算执行成功。分别报告 tuning 和 holdout 的分母、反例和成本。不能从一次耗时差推断提速，缺实测时保留未知。

同一次评估内，开启组在至少两个任务误用同一经验时列入 review。逐条核对条件和反例，按[经验复核流程](learning.md)暂停具体经验，再独立复验。若开销超出事前约定或效果下降，可暂停整个项目的经验和已保存偏好，回到通用流程。

```sh
python scripts/evaluate.py PROJECT_ROOT status
python scripts/evaluate.py PROJECT_ROOT pause --expected 0 --reason regression --authorization D3
python scripts/evaluate.py PROJECT_ROOT resume --expected 1 --reason retest-passed --authorization D4
```

用 status 返回的最新 revision 替换示例序号。检测到匹配的报告存在跨用户泄露或漏强制规则时，程序先暂停并以非零退出。停止当前交付，排查身份、规则来源、加载和执行记录，重建受影响的任务包与导出。已发出的内容需要单独处置。新版组包、活动经验搜索、导出和检查点恢复遵守该决定，个人偏好读取仅保留本次明确要求。个人库原值、历史和经验审批保留。旧脚本和未接入的客户端无法自动响应停用。

复验正常与异常样本、取得恢复授权后再 resume。相同事故记录重放会被拒绝，已复核的旧事故不会再次触发暂停。新的独立事故用新 run_id。标识与授权的真实性由调度方核实。用 `python -B scripts/evaluation_test.py` 演练对照、暂停和恢复。
