# 按项目和用户适配

初次使用按通用流程复述需求，等待明确确认。确认后先辨认当前项目和实际入口，再选最短可验证的流程。沟通偏好可根据已得到的用户明确要求应用。有授权需要长期保存时，使用独立的个人偏好库。

## 确认后识别项目

1. 从用户点名的目录、入口和目标交付定位真实工作根。同一目录有多个项目时，查父级约定和实际子项目。空目录或无 Git 时记录现场和待确认入口。若项目边界会改变授权，按[需求确认](../skills/requirement-understanding/SKILL.md)处理。
2. 可用 `python scripts/inspect_project.py PROJECT_ROOT --depth 2` 找规则、包清单和 Git 线索。扫描深度、隐藏目录或扫描错误都可能造成遗漏。打开项目规范和实际调用处，逐条核对入口、使用方、测试方式及版本。多语言项目以本次影响的路径为准。首次或架构变化时，复用项目现有笔记记录「模块、入口、源码或实测位置、适用版本、核对结果」。相关入口或配置改动后只复核受影响的记录。
3. 依据[风险选择表](decisions.md)选流程和验证深度。有明确项目规则时一并带入。可以用命令为已核实的特征选择专项。结果给出专项名称及触发理由，由主入口按实际阶段调用。

   ```sh
   python scripts/adapt.py route change
   python scripts/adapt.py route defect --trigger shared-mechanism --trigger persistent-data
   ```

第一个例子可用于仅调整局部可逆行为的任务。第二个例子要沿共用入口定位影响，检查真实数据的保存与回读，并对照修复前后。项目门禁、十步排障和已确认验收始终适用。

## 可选的个人偏好

| 设置 | 可保存的值 |
|---|---|
| `language` | 简短语言标签，如 `zh-CN` |
| `detail` | `brief`、`standard`、`detailed` |
| `report_order` | `conclusion-first`、`evidence-first`、`risks-first` |

用户明说“这次简短一点”时只应用到本次。明确要求跨会话保留且适用范围已清楚时才运行 set。同一要求反复出现时可询问是否保存，沉默不会生效。对本任务有明确要求时优先使用本任务值，随后是同一用户对本项目的设置，最后使用该用户的个人默认。项目规则、权限、确认方式、验收和操作命令由当前任务及项目决定。

调用方从可信会话或操作系统账户取得用户标识，并为每个项目分配稳定标识。同名项目、复制件和分叉按调用方登记的边界区分。每位用户使用自己有访问权限的库。路径由调用方指定为项目外的私有绝对路径。使用操作系统文件权限隔离账号。命令检查传入标识与数据库绑定是否一致。应用接入时须自行验证身份并限制路径来源，禁止项目文件选择用户或私有库位置。

以下命令中的目录和标识均为示意。init 初始化，set 首次写入用版本 0，随后以 list 中对应范围的实际 revision 为准。source 填用户明确要求的引用编号，不粘贴原文。

```sh
python scripts/adapt.py init PROJECT_ROOT --private-dir PRIVATE_DIR --user developer-a
python scripts/adapt.py set PROJECT_ROOT report_order conclusion-first --private-dir PRIVATE_DIR --user developer-a --expected 0 --source D1
python scripts/adapt.py set PROJECT_ROOT report_order risks-first --private-dir PRIVATE_DIR --user developer-a --project project-a --expected 0 --source D2
python scripts/adapt.py list PROJECT_ROOT --private-dir PRIVATE_DIR --user developer-a --project project-a
python scripts/adapt.py resolve PROJECT_ROOT --private-dir PRIVATE_DIR --user developer-a --project project-a --session detail=detailed
python scripts/adapt.py withdraw PROJECT_ROOT report_order --private-dir PRIVATE_DIR --user developer-a --project project-a --expected 1 --source D3
```

resolve 会标明设置来自本次会话、本项目或个人默认。项目值撤回后可回退到个人默认。暂时停用时由调用方省略用户和私有目录，返回 `unavailable`，仍可通过 `--session` 使用本次明确的表达要求。已配置但身份不符、路径错误或格式不受支持时返回错误。自行检查后可按已批准的通用流程继续。

## 执行、恢复与纠正

实际效果按[成对评估与停用流程](evaluation.md)核实。resolve 返回 paused 时只应用本次明确的沟通要求。暂停期间先核对事故记录与原始规则，完成独立复测后再依据授权恢复。

- 每次恢复先按[任务连续性](../skills/task-continuity/SKILL.md)校验共享检查点，再使用可信的当前用户和项目标识运行 resolve。这样用户切换、撤回或更新后可读取最新值。共享任务包和导出使用[记忆工具](memory.md)。私有设置只在当前会话内组合使用，不写入共享检查点、交接包、原件或项目日志。
- “又忘了”先逐项核对有无保存、适用范围、当前查询结果、实际理解及执行。纠正已验证的问题，保留原有确认和验收。长期经验的来源与失效条件由[复盘入口](../skills/knowledge-care/SKILL.md)维护。
- 个人库有独立格式版本。撤回清除当前值，留下修订号及撤回引用。备份和 SQLite 旧页需要依照存储维护要求另行处理。并发改写被拒绝时重读当前修订再作决定。对未知格式先保留原库，使用支持该格式的版本读取。
- 用 `python -B scripts/adaptation_test.py` 运行隔离演练，确认用户、项目和临时要求分开，检查共享记忆输出的边界。

## 样例中的跨项目结果

项目甲复用个人中文与结论优先偏好，但报告明确要求风险先讲。项目乙使用结论优先。当前任务要求详细只覆盖本轮。另一用户打开甲时读到自己的值。退出现有会话后用新会话重跑 resolve，可以看到撤回后的回退结果。
