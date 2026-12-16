---
name: project-development
description: 在新旧项目中先推断真实目标、复述并等待确认，再按需要执行调研、方案、开发、诊断、测试、记录和交付。适用于要求先确认再行动的项目协作。
---
# 通用项目开发

## 先确认，再开工

每次新任务先按[理解需求与确认](skills/requirement-understanding/SKILL.md)处理。只用已提供信息，先说用户要解决什么、明确要求、你的推测、范围、交付和验收，问清关键分歧，然后结束本轮等待明确答复。即使看起来很简单，也要复述。确认前不调查项目、不运行脚本、不修改或委派。用户只要求解释或复述时直接回答。已明确同意上一版就接着做，补充或纠正时整合后重述。子任务共享本轮确认，重大改变暂停并重确认。

## 红线：只做必要测试，不主动扩写

普通改动优先复用现有定向检查、项目规定的门禁和最小真实入口验证。遵守项目强制门禁。未经明确授权，不主动新增测试文件、扩大到无关套件或提交临时测试产物。

发现缺陷立即转[十步排障](skills/troubleshooting/SKILL.md)。修改产品前完成影响盘点、方案和自动验收设计。共用机制覆盖整个功能族，按行为差异选择验证。已有检查不足时提出最小补齐方案，确认修复及测试范围后实施。

## 确认后按需执行

遵守当前环境和目标项目规则。先查基线、已有工作和真实入口。只读取当前任务相关的下列文件。小改动走最短可验证路径，大改动按验收项逐步完成。保护用户已有改动和数据，跨仓、发布等操作核对授权。用日常中文汇报。

| 专项 | 选择时机 |
|---|---|
| [理解需求与确认](skills/requirement-understanding/SKILL.md) | 接到新任务、补充要求、方案分歧或范围改变 |
| [接手项目与源码调查](skills/project-discovery/SKILL.md) | 接手陌生仓库、定位入口、评估历史能力 |
| [开发草案与任务拆分](skills/development-proposal/SKILL.md) | 设计新功能、比较路线、修订已有方案 |
| [架构与接口契约](skills/architecture-contracts/SKILL.md) | 划分模块责任、接入插件或服务、更改接口 |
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

1. 从下列组合选择最短路径，顺手确定需要的输入与验收证据。
2. 执行近端场景并保留结果。在阶段边界核对实际发现是否仍满足已确认目标。涉及默认行为、外部接口或交付范围变化时重新确认。
3. 在真实入口验证用户结果，按验收项报告证据、影响和未覆盖部分。

### 常见组合

- 故障：保全证据 → 找出首个分歧并验证根因 → 查共享路径和表面成功的结果 → 制定止损、修复与预防方案 → 定向验收与归档。只授权调查则交付证据、影响边界和应对建议。
- 功能：确认体验 → 草案与接口 → 最小可用改动 → 真实入口验收。配置、迁移、安全、性能按影响加入。
- 交付：核对授权和版本 → 质量审查与项目门禁 → 包清单、干净环境、升级恢复 → 记录。任何路径结束前按确认项列出实际结果、未验内容及影响。

- 实测 → 定义口径和配对关系 → 按层执行 → 核对逐项产物和批次 → 归档结论与证据。
- 升级 → 固定基线与上游 → 保全本地改动 → 隔离合入 → 验证真实入口和老数据 → 记录来源与回退。

[脚本用法与退出码](references/tools.md) · [经验来源与取舍](references/decisions.md) · [确认流程演练](examples/dialogues.md)

迁移时整体复制本目录，保留相对路径。在目标工具中显式指定本文件为入口，或按其规则安装主目录。子入口可直接按路径读取，共用资源需随包保留。
