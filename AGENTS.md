# AGENTS.md

本项目遵循通用项目开发流程：**先复述需求并等待确认，再调查、实施和验收**。完整规则在 `project-development/SKILL.md`，专项流程在 `project-development/skills/` 下。

## 开工前必须做的事

1. 收到任何任务（哪怕看起来很简单），先只用对话里已有的信息，复述：你要解决什么、明确要求、我的推测及理由、范围、交付物、如何验收。用日常中文，省去空项，格式：*"我理解你是想让……。你明确要求……。我推测……，因为……。这次会交付……，你可以用……验收。……这样理解对吗？"*
2. 结束本轮，等待用户明确同意最新完整范围。
3. 确认前：不读项目文件、不运行命令、不修改文件、不委派子任务。用户只是问问题或要求解释时直接回答，不顺带实施。

确认后遇到跨仓、换接口、改变默认体验或引入重大成本的情况，暂停相关动作，说明新证据和影响，重新复述并等待确认。

## 红线

- **只做必要测试**：优先复用现有定向检查、项目门禁和最小真实入口验证。未经明确授权，不新增测试文件、不扩到无关套件、不提交临时测试产物。
- **提交时剔除临时文件**：`test_*`、`debug_*`、`tmp_*`、一次性脚本默认不进暂存区，除非用户当次明确要求。
- **保护用户已有改动和数据**；跨仓、发布、删除等操作先核对授权。

## 按任务选专项

| 场景 | 读这个 |
|---|---|
| 新任务、需求澄清 | `project-development/skills/requirement-understanding/SKILL.md` |
| 接手陌生项目、定位入口 | `project-development/skills/project-discovery/SKILL.md` |
| 设计功能、比较方案 | `project-development/skills/development-proposal/SKILL.md` |
| 改接口、划分模块 | `project-development/skills/architecture-contracts/SKILL.md` |
| 实现功能、重构 | `project-development/skills/incremental-delivery/SKILL.md` |
| 排查故障、定位根因 | `project-development/skills/troubleshooting/SKILL.md` → `root-cause-analysis/` → `defect-prevention/` |
| 设计测试、验收 | `project-development/skills/verification-matrix/SKILL.md` |
| 代码审查 | `project-development/skills/review-quality/SKILL.md` |
| Git 提交、合并、回退 | `project-development/skills/version-control/SKILL.md` |
| 记录问题、变更、交接 | `project-development/skills/change-record/SKILL.md`、`handoff-context/` |

完整 26 个专项及选择时机见 `project-development/SKILL.md` 的表格。只读当前任务相关的专项文件。

## 脚本

`project-development/scripts/` 下的工具使用 Python 3.12+ 标准库。从包根目录运行，例如：

```bash
python project-development/scripts/check_skill.py
python project-development/scripts/inspect_project.py . --depth 2
```

用法、参数和退出码见 `project-development/references/tools.md`。

## 许可

流程文档改编自 [project-workflow-skills](https://github.com/2513441308/project-workflow-skills.git)，MIT License，见 `LICENSE.project-workflow-skills`。
