# 多人协作、离线交换与灾备

在 Skill 根目录运行。示例中 A、B 是同一项目的两份工作目录，vault 是项目外的私有备份目录。已有记忆库跳过 init。由项目负责人分配稳定的项目编号和唯一设备编号，记录谁能发布、裁决和接管。身份参数由可信调用方提供，工具没有登录认证。全员使用支持认领的脚本。

## 先分工

```sh
python scripts/memory.py A/.ai init
python scripts/memory.py B/.ai init
python scripts/exchange.py A bind demo desk
python scripts/exchange.py B bind demo laptop
python scripts/memory.py A/.ai put assets/memory/task.json
python scripts/exchange.py A claim export-v1 --expected 1 --actor dev --reason R1
```

示例从空库开始。实际操作使用当前任务事件号作为 expected。所有人通过同一个协调库认领，分派后再离线。两个断开的库无法实时互斥。保留认领号，更新前重读任务，核对范围和未决项。修改任务副本后执行以下操作，编号取自上一步输出。

```sh
python scripts/memory.py A/.ai put updated.json --expected 1 --claim 1 --actor dev
python scripts/exchange.py A release 1 --actor dev --reason checked
```

归档也要带认领号和持有人。发生中断时先查 history --stream claims，联系持有人核实在途操作、真实产物和检查点，再由持有人释放。禁止靠过期时间猜测操作结束。释放只代表交还任务，完成仍按原验收清单判断。

## 发布与裁决

只选获准共享的项目任务、规则、决策、事实和普通经验。逐项检查正文、来源、作者、理由和历史页中的隐私。学习审批记录、个人偏好、在途任务留在原库。暂停期间先处理经验风险。以下假定更新后序号是 2。

```sh
python scripts/exchange.py A share 2 --actor dev --reason reviewed
python scripts/exchange.py A export page.json --after 0 --limit 100
python scripts/exchange.py B import page.json
python scripts/exchange.py B pending
python scripts/exchange.py B resolve 1 accept --expected 0 --actor lead --reason verified
python scripts/exchange.py B show 1
```

- 每个发送设备单独登记已确认连续收到的发布号。核对发送方 history --stream shares、页起点、条数和摘要。缺页时从最后连续号重新导出到新文件，允许重复导入。发布历史可重发旧内容，发出前检查最新撤销和更正。通过可信渠道核对来源，摘要只能检查内容一致性。
- 导入只进入待审队列。逐条对照 local、record、原始确认和代码现场。expected 取 local_seq，无本地记录时为 0。冲突时由负责人选择 accept 采用整条或 keep 保留本地。需要合并时先 keep，再按最新版本写入经确认的合并记录。旧页标为 superseded 时保留本地。发现同号异文时停下核对设备来源。
- 翻页用 pending --after 上页末尾编号，处理后从头复查。用 history --stream reviews 追查裁决。采用后重读任务包和对应产物，缺失证据保持待验。反向同步需重新授权发布。

## 恢复演练

```sh
python scripts/recovery.py A stamp
python scripts/recovery.py A backup vault/snapshot1
python scripts/recovery.py A verify vault/snapshot1
python scripts/recovery.py replacement restore vault/snapshot1 --stamp TRUSTED_DIGEST
python scripts/recovery.py replacement stamp
```

暂停写入，核对源库、快照及复验返回的 stamp，把最新可信摘要独立保管，替换示例中的 TRUSTED_DIGEST。重要状态变化后滚动备份到新目录。撤销、暂停或裁决可能不增加任务事件号。仅凭旧备份自带摘要无法判断新旧。摘要缺失或不符时先找最新可信副本并人工核对后续变更。

备份含记忆数据库和策略，包含检查点、学习历史、暂停、认领和收发记录，按私有资料保管。源码、工作总账、外部证据和个人设置分别恢复。只恢复到没有 .ai 的目录。先停用原设备写入，接管沿用原设备编号。新增设备从空库绑定新编号。

恢复后核对摘要，按[记忆手册](memory.md)重建任务包，逐项核对依赖文件、撤销、暂停、未释放认领、待审项和真实产物，补齐缺页与证据后继续。可用 `python -B scripts/collaboration_test.py` 在临时目录演练。
