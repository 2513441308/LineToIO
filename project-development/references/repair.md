# 修复验收与反馈重开

从用户描述提取能观察到的结果，用 `python scripts/document.py repair comparison.md` 生成[对照单](../assets/repair.md)。原始重放和根因调查按[十步排障](../skills/troubleshooting/SKILL.md)执行。只读咨询在回复里给出待证项。修复任务在修改前锁定原始要求、故障反例与正常对照，保留测试和运行器的独立来源。

## 哪些结论有依据

| 等级 | 当前可证事实 |
|---|---|
| F0 | 已收到现象，原因待查 |
| F1 | 对照实验或等效现场证据支持具体原因 |
| F2 | 已实施差异 |
| F3 | 指定基础检查通过 |
| F4 | 在明确版本和入口重放，原始故障消失 |
| F5 | 独立核实了用户预期结果和保护对象 |
| F6 | 同类入口、回归、恢复及防复发措施通过适用验收 |

各项按实证分别记录。原问题只在某个入口通过时点名该入口。无条件声明修复完成需要 F5 和全部约定的验收；公共机制的系统性结案还需 F6。环境受阻、结果相互矛盾或问题仍在时保持待验或重开。间歇问题使用足够样本和预先定义的统计判据，保留仍可能复发的条件。

## 接入现有检查

在[执行基准](execution.md)或[总账计划](ledger.md)顶层设置 `"kind": "repair"` 并用 repairs 覆盖除 GLOBAL 外全部编号。混合任务只添加 repairs，列出其中全部修复编号。按确认范围为每个修复编号列全适用入口和至少一个原故障、一个正常对照。混合任务其余编号沿用普通证据。使用独立方保管的计划，修复前核对范围和判据，保护其版本。先核实本次数据快照、筛选条件、权限和用户约定。旧文件的行数只能作为线索。下面字段为结构示例，替换摘要与条件后使用。

```json
{
  "kind": "repair",
  "repairs": {
    "R1": {
      "basis": "用户确认空结果保留旧内容，正常导出写入指定内容",
      "old_runtime": "旧版实际运行文件的 SHA-256",
      "cases": {
        "empty": {
          "role": "defect", "entry": "export", "environment": "profile-A",
          "input_sha256": "包含初态和请求的输入文件摘要",
          "before_route": "write", "after_route": "check-empty",
          "mode": "sha256", "before": "空文件摘要", "expected": "原内容摘要"
        },
        "normal": {
          "role": "control", "entry": "export", "environment": "profile-A",
          "input_sha256": "正常输入文件摘要",
          "before_route": "write", "after_route": "write",
          "mode": "json", "before": {"rows": 2, "ids": ["A", "B"]},
          "expected": {"rows": 2, "ids": ["A", "B"]}
        }
      }
    }
  }
}
```

每个修复编号的报告 artifact 指向一份 UTF-8 JSON 对照记录，用实际案例名作键。下列为 empty 的结构，normal 也要用相同结构完整填写。所有文件相对报告目录，分别存放两轮原始输出。

```json
{
  "empty": {
    "before": {
      "entry": "export", "environment": "profile-A",
      "input": "empty-request.json", "input_sha256": "输入摘要",
      "runtime": "old/app", "trace": ["export", "write"], "output": "old/file"
    },
    "after": {
      "entry": "export", "environment": "profile-A",
      "input": "empty-request.json", "input_sha256": "同一输入摘要",
      "runtime": "new/app", "trace": ["export", "check-empty"], "output": "new/file"
    }
  }
}
```

- sha256 重新读取输出字节，可核实空文件和原件保留。json 精确比较独立观察器输出的完整对象。将易变时间戳等字段分开保留。拒绝时核实新增文件数、原件摘要和错误说明。界面要用真实截图和交互证据，检查工具只能比对提供的观察值。
- build.json 由独立构建端提供，形如 `{"candidate":"当前候选摘要","runtime":"新版实际运行文件的 SHA-256"}`。验证器重读运行文件、输入和输出。运行文件应是实际加载的应用、脚本包或版本化部署清单。路径跟踪来自实际请求，保留操作号及原始记录。检查器无法从文字推断进程实际加载了什么。
- 对确定性重放，在原有 finish 命令后追加 `--build build.json`。缺少对照、错误未复现、未经过目标路径、效果不符或正常功能退化均应拒绝。无 kind 且无 repairs 的旧基准仍使用通用检查。宿主应根据已确认的任务类型选择并保护基准，不能允许执行者删去修复规则。
- 用 `python -B scripts/repair_test.py` 运行[反例检查](../scripts/repair_test.py)。它保持通过标志不变，替换底层证据以验证拒绝行为。实际业务判据和证据采集仍须独立复核。

## 再次反馈

收到“没变化”时按[误判复盘](../skills/ineffective-fix-review/SKILL.md)执行。记录权限已确认时，调用 `python scripts/ledger.py scope.json feedback work.db R1 "用户复测仍为空，待查实际运行版本"`。命令重开 R1 以及依赖 R1 的已通过下游项。例如验收顺序为 A → R1 → B，反馈 R1 会同时重开 B，A 仍需根据新证据判断是否受影响。工具保留历史并更新审阅摘要。复验后重新生成证据和报告。没有总账时使用项目原问题单并更新执行状态 open。聊天反馈需要宿主或执行者转交工具。
