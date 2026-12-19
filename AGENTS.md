# AGENTS.md

本项目遵循通用项目开发流程：**先复述需求并等待确认，再调查、实施和验收**。完整规则在 `project-development/SKILL.md`，专项流程在 `project-development/skills/` 下。

## 开工前必须做的事

1. 收到任何任务（哪怕看起来很简单），先只用对话里已有的信息，按点复述：要解决什么、明确要求、推测及理由、范围、交付物、如何验收。每点单独一行，用日常中文，省去空项，不写成一大段；最后另起一行问“这样理解对吗？”。
2. 结束本轮，等待用户明确同意最新完整范围。
3. 确认前：不读项目文件、不运行命令、不修改文件、不委派子任务。用户只是问问题或要求解释时直接回答，不顺带实施。

确认后遇到跨仓、换接口、改变默认体验或引入重大成本的情况，暂停相关动作，说明新证据和影响，重新复述并等待确认。

## 每轮执行前后

1. **开始或恢复**：用最后确认的目标、允许范围和验收编号对照当前任务；恢复时先核实工作区和已发生的副作用。
2. **写入前**：说清这一步对应哪个要求、允许动哪里、如何判断有效。
3. **写入后**：对照实际差异与原判据；跳步、越界、重复失败或证据矛盾时，暂停并返回最早失效阶段。
4. **交付前**：逐项核实当前版本的独立证据；缺证项写明待验。

## 修复前后用同一把尺子

缺陷先记录用户可见的错误和正常对照，锁定判据。修复后核实运行版本和路径，按原操作独立检查结果。仅编译或局部测试通过时，标明用户场景待验。收到"还是不行"立即重开并复盘，同时追查产品问题和上次漏检原因。

## 大任务持续推进

多批次任务先建全局总账，有效材料超限时分页续读，每页保留未决约束。每批结束核对全局剩余项；全部局部验收后再做独立全局验收。

## 红线

- **只做必要测试**：每次改动只跑与改动直接相关的定向测试和受影响 crate 的测试，不默认跑全量回归；全量测试仅在发布前、跨模块改动或用户明确要求时执行。复用已有定向验证；新增测试文件或额外基础设施，先说明缺口和成本并确认。
- **提交时剔除临时文件**：`test_*`、`debug_*`、`tmp_*`、一次性脚本默认不进暂存区，除非用户当次明确要求。
- **保护用户已有改动和数据**；跨仓、发布、删除等操作先核对授权。
- **横向统一规则**：新增或修改行为时，先问"还有谁做同一件事、哪些条件必须一致"，再问"沿哪条路径能证明用户最终拿到了正确结果"。

## UI 与字体资源规范（用户已确认）

- **统一、美观、整齐**：新增和修改 UI 必须遵守 `docs/proposals/2026-12-18-ui-consistency.md`，复用 `ui_style` 与 `lineto-theme`。浮层、圆角、边框、阴影、字号、间距和交互状态必须同源，不混用系统灰底默认控件与自绘样式。
- **尺寸与居中**：顶栏按钮统一 40×40，图标视觉大小和线宽一致且居中；工具栏整体、按钮内容和形状文字居中；表单标签、数值按网格整齐对齐。顶栏不设 `…` 更多按钮；文件与视图入口都在左上主菜单。形状类工具按「矩形 / 圆形 / 多边形」各占一个槽位，右键展开选具体变体；槽位显示当前变体，各组独立记忆。
- **渐进披露**：左上主菜单与工具属性分离；菜单统一紧凑图标行、名称和右侧快捷键，32 点行高，不重复布局占位。视图侧向子菜单、操作说明独立对话框、命令查找居中搜索模态；不把所有功能套成返回列表。字体选择常驻属性面板（所见即所得，候选名用自身字体渲染），原位编辑时仍须可达；顶栏不再保留 `…` 更多按钮，文件操作用主菜单。不放没有实现的假入口。
- **界面文字**：正文/菜单 14、次级 12、标题 16，复用主题字号及文字颜色，不能用低对比度小字作为主要提示。保留原生 DPI 传递和单份 CJK 回退，不为 UI 清晰度批量修改文档字体。
- **历史与模态**：撤销/重做放在左下缩放组旁，主菜单不重复；禁用态明确，原位文字编辑不能操作画布历史。搜索/帮助模态须阻挡底层输入，关闭后恢复文字焦点；中文组字确认不能顺带执行命令。
- **上下文联动**：侧栏随当前工具或选择自动出现，不设“收起”。形状/箭头/文字工具优先于旧选择，各有独立新建默认值；只有选择工具编辑已有对象。箭头只显示描边等实际支持项；切换上下文放弃未应用的普通属性草稿，不偷偷提交或误改旧对象。文字编辑仍须明确完成/取消。
- **浮层不挡操作**：属性面板内的弹出层（字体候选、色盘等）一律向右侧展开，禁止向下覆盖页脚的「应用/取消」；曾因遮挡导致点击落在浮层上、应用看似失效。
- **颜色交互**：色盘采用二维饱和度/明度、色相、RGB、透明度及预览，外壳遵守统一浅色浮层；保留文字/描边/填充独立草稿与明确确认/取消。
- **字体按需加载**：首屏仅必要基础 CJK 字体，候选名称发现不读全量文件；候选悬停/选择时有界预热、后台读取，已加载数据复用，显示加载/失败状态。禁止以预加载名义在后台加载全部字体；内存结论必须有同口径前后实测。

## 自动归档与工具约束（用户已确认的持续授权）

- **不使用 Orca**：不调用、不启动、不安装 Orca、其 CLI 或 runtime。直接使用项目命令、Windows 原生诊断或获准的测试工具；占用前台鼠标键盘前另行确认。
- **每批验收后自动提交**：任务范围仍须先确认。每个完成且经过审查的独立批次运行 `python -I scripts/auto-version.py finish <明确文件列表> --message "说明"`，自动执行项目门禁（默认只跑受影响包的必要测试；发布前、跨模块改动或用户明确要求时加 `--full` 跑全量测试），再提交这些文件。无需逐次询问提交许可。
- **每两次成功提交自动推送一次**：自本轮启用起，按当前功能分支累计；首次不推送，第二次推送到已核对的 `origin` 同名分支。成功并读回远端 HEAD 后清零；失败保留计数，可执行 `python -I scripts/auto-version.py after-commit` 重试。第三次不提前推送，不为凑数拆空提交。
- **保护边界**：不直接操作 main/master，不强制推送、不跳过门禁、不提交密钥、本地设置、临时探针或无关用户改动；暂存区已有文件、远端地址变化、HEAD 或已验收内容变化时停止并核对。
- **实际机制**：先运行 `bash scripts/install-hooks.sh` 安装 pre-commit 和 post-commit。`.claude/settings.json` 的 Stop 钩子仅处理 `.git` 中明确的完成清单及待重试推送，绝不凭工作区有变化就擅自提交。未完成的批次不建立完成清单。
- **如实报告**：交付写清提交号、远端读回结果和当前累计数量。Git 的 post-commit 失败不会撤销已成功的本地提交，必须分别核对。

## 按任务选专项

| 场景 | 读这个 |
|---|---|
| 新任务、需求澄清 | `skills/requirement-understanding/SKILL.md` |
| 固定需求基准、处理变更 | `skills/requirement-baseline/SKILL.md` |
| 接手陌生项目、定位入口 | `skills/project-discovery/SKILL.md` |
| 设计功能、比较方案 | `skills/development-proposal/SKILL.md` |
| 改接口、划分模块 | `skills/architecture-contracts/SKILL.md` |
| 实现功能、重构 | `skills/incremental-delivery/SKILL.md` |
| 排查故障、定位根因 | `skills/troubleshooting/SKILL.md` → `root-cause-analysis/` → `defect-prevention/` |
| 正反链路排障 | `skills/bidirectional-debugging/SKILL.md` |
| 修复有效性、运行版本核验 | `skills/repair-effectiveness/SKILL.md`、`skills/runtime-path-verification/SKILL.md` |
| 用户说"还是不行" | `skills/ineffective-fix-review/SKILL.md` |
| 证据真实性、完成声明 | `skills/evidence-integrity/SKILL.md`、`skills/completion-claims/SKILL.md` |
| 设计测试、验收 | `skills/verification-matrix/SKILL.md`、`skills/acceptance-oracle/SKILL.md` |
| 代码审查 | `skills/review-quality/SKILL.md` |
| 实现偏离目的、扩大范围 | `skills/drift-detection/SKILL.md` |
| 执行跳步、反复失败 | `skills/course-correction/SKILL.md` |
| 长任务、上下文压缩、换模型 | `skills/context-budget/SKILL.md`、`skills/task-continuity/SKILL.md` |
| 大任务拆分、全局验收 | `skills/large-task-planning/SKILL.md`、`skills/scope-ledger/SKILL.md`、`skills/global-acceptance/SKILL.md` |
| Git 提交、合并、回退 | `skills/version-control/SKILL.md` |
| 记录问题、变更、交接 | `skills/change-record/SKILL.md`、`handoff-context/` |
| 性能、日志、并发恢复 | `skills/performance-study/SKILL.md`、`skills/logging/SKILL.md`、`skills/failure-recovery/SKILL.md` |
| 安全、依赖与许可 | `skills/security-licensing/SKILL.md` |
| 构建、交付、上游升级 | `skills/release-check/SKILL.md`、`skills/upstream-integration/SKILL.md` |

完整 58 个专项及选择时机见 `project-development/SKILL.md` 的表格。只读当前任务相关的专项文件。

## 脚本

`project-development/scripts/` 下的工具使用 Python 3.12+ 标准库。从包根目录运行，例如：

```bash
python project-development/scripts/check_skill.py
python project-development/scripts/inspect_project.py . --depth 2
```

用法、参数和退出码见 `project-development/references/tools.md`。

## 许可

流程文档改编自 [project-workflow-skills](https://github.com/2513441308/project-workflow-skills.git)，MIT License，见 `LICENSE.project-workflow-skills`。
