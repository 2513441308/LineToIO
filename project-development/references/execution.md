# 执行治理接入手册

## 先选择约束强度

简单咨询在回复里对照原话和证据。模型经常遗漏时，由调度方保管[基准](../assets/baseline.json)，每轮只发[一张卡](../assets/stage-card.md)。项目需要常驻规则时，按实际安装路径调整[项目规则片段](../assets/AGENTS.md.template)，经授权合入现有规则并检查冲突。

| 等级 | 触发与要求 | 失败和恢复 |
|---|---|---|
| P0 强制 | 写入前核实授权、边界、保护对象 | 暂停相关动作，核实原件或取得新决定 |
| P1 阶段 | 开始修改前查调查与方案，交付前查当前结果 | 返回缺失阶段，补证后复查 |
| P2 条件 | 共享规则变化查同类入口，状态写入查独立效果 | 条件成立就执行，记录不适用理由 |
| P3 建议 | 复杂任务可拆卡，证据可按项目格式归档 | 有等效办法就复用 |

按规则编号记录出处、触发条件、检查动作、结果、证据、恢复依据。目标项目已有更严格要求时沿用。仅安装 Skill 提供行为指导。外部阻断需要项目接入检查，并由执行者权限之外的控制方决定放行。

## 三个检查点

[execution_check.py](../scripts/execution_check.py) 适用于以独立、干净的 Git 候选为起点的实施任务，使用 Python 3.12+ 和 Git。只读调查、纯方案和无 Git 项目用[偏差单](../assets/drift.md)对照原始快照。共享脏工作区先确认既有改动归属，不能为通过检查删除他人工作。

示例从 Skill 根目录执行。目标仓库位于 ../repo，基准、状态、报告与证据均在仓库外 ../audit。把[基准](../assets/baseline.json)与[状态](../assets/state.json)复制到该目录。基准由可信方填入用户原始要求、确认出处 confirmation、起始完整提交号 base、精确相对文件名 paths 和逐条验收 requirements。状态保留相同任务号和要求，open 仅列阻塞当前阶段的问题。先解决阻塞再置为空数组。状态缺失时从真实记录恢复，禁止凭计划勾选完成。

1. **写入前**　调查和方案确有证据后，completed 为 `["investigate","design"]`。用调用方实际提供的目标，每个文件一个 --target。改名时包含旧名与新名。
2. **验证前**　完成实施后追加 `"implement"`。核对工作区、暂存区、相对基准的已提交变化和未忽略的新文件。保存标准输出的候选摘要。
3. **交付前**　外部运行器在该候选执行逐项检查，完成后追加 `"verify"`。核对摘要、所有要求编号、每项退出码、实际检查数量、判定和证据文件摘要。发生修改或重新暂存后按新候选重新取证。

```sh
python scripts/execution_check.py write ../audit/baseline.json ../audit/state.json --repo ../repo --target src/export.py
python scripts/execution_check.py verify ../audit/baseline.json ../audit/state.json --repo ../repo
python scripts/execution_check.py finish ../audit/baseline.json ../audit/state.json --repo ../repo --report ../audit/report.json
```

## 按原操作验收

实施前在基准 outcomes 中给每个普通编号固定 steps、environment、mode、expected。每个独立状态单列编号。下例用切换工具说明，实际使用时与 requirements 同步。涉及总账时把判据放在 scope.json，另加 GLOBAL 的跨项场景；带 scope_sha256 的基准统一经[宿主入口](host.md)检查。修复编号仍用[前后对照](repair.md)。

```json
{"outcomes":{"R1":{"steps":["选中椭圆","切换箭头","查看侧栏"],"environment":"桌面窗口 100%","mode":"json","expected":{"panel":"arrow","fill_visible":false}}}}
```

独立运行器从实际入口记录操作和原始输出。每个普通编号的 artifact 指向一份观察 JSON。output 相对报告目录，记录原始输出文件；output_sha256 是其字节摘要。总账观察还须在顶层写入当前 review。先完成逐项核验，取得最新总账摘要后，以该轮为准采集结案证据。发生重开时复核受影响项，禁止给旧证据直接改号。

```json
{"id":"R1","candidate":"当前候选摘要","status":"observed","steps":["选中椭圆","切换箭头","查看侧栏"],"environment":"桌面窗口 100%","output":"sidebar.json","output_sha256":"原始输出摘要"}
```

json 模式逐字段比对非空对象并区分类型。sha256 模式的 expected 填写预先独立取得的目标文件摘要。权限受阻、仅看首屏或仅模拟输入时保留原欠验项。观察器应与待测实现独立，真实操作和视觉判断仍需人工或可信运行器复核。运行 `python -B scripts/outcome_test.py` 可在临时项目回放错误侧栏、遗漏步骤和受阻场景。

报告由独立运行器生成。以下沿用导出示例，artifact 相对报告目录，sha256 为观察文件的 SHA-256 十六进制摘要。测试框架提供实际执行数量和判定，跳过或未采集时保留未验。

```json
{
  "candidate": "验证前取得的摘要",
  "results": {
    "R1": {"passed": true, "exit_code": 0, "checked": 1, "artifact": "readback.json", "sha256": "读回记录摘要"},
    "R2": {"passed": true, "exit_code": 0, "checked": 1, "artifact": "feedback.json", "sha256": "提示记录摘要"}
  }
}
```

退出 0 表示限定检查通过，1 表示条件未满足，2 表示输入或环境错误。外部调用只在 0 时放行。confirm 回确认记录，stage 回缺失阶段，scope 查范围与归属，recover 查阻塞项，verify 回验收。按[演练](../examples/execution.md)检查纠正前后行为。

## 外部接入与信任边界

- 工具执行前由宿主从真实操作提取全部写入目标，并使用受保护的脚本和规则版本。目标无法确定的任意命令需由宿主隔离、限制写权限或另行核查。对只读动作使用只读权限。阶段推进由调度方核验实际证据，不能让执行模型自行改写受保护的基准和报告。
- 本地提交前可调用 verify 核对范围。提交会改变摘要，持续集成环境应在实际候选重新运行 verify、项目测试和 finish，由仓库设置要求检查成功才允许合入。保证基准提交可用，测试运行前后候选稳定，避免并发改写。用独立来源的脚本和只读基准，避免候选同时修改裁判。
- 摘要覆盖基准内容、当前提交、Git 索引和差异文件。检查依赖 Git 可见变化，忽略文件、子模块内部、运行环境、外部副作用和检查后发生的改动需另外约束。脚本未监视每次工具调用，也无法鉴别虚构的确认、日志或被同时改写的报告与证据。用可信运行器留存原始结果，人工或独立判据核实业务语义。
- 实际启用前试一次正常变更和一次越界操作，确认入口确实执行检查并拒绝失败结果。记录仍可绕过的工具与路径。需要受控文件写入、Git 提交拦截或总账联动时，按[宿主接入手册](host.md)接线。

## 跨批交付

单条或整包超限时用[分页与全局总账](ledger.md)保留原件并续读。局部检查通过后核对完整来源、依赖与独立报告。

## 修复任务

修复前按[修复验收手册](repair.md)绑定场景、对照及判据，finish 时提供独立构建清单。用户反馈无效时通过 feedback 重开。
