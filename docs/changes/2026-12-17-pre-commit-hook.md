# 实际变更 · 新增提交前钩子

- 状态：已完成
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（记录体系部分）

## 日期、版本、基线和原有改动

- 基线：提交 `c23cab4`（docs 检查脚本与总门禁）。
- 上一份变更记录 `2026-12-17-docs-check.md` 的后续动作已提出"可考虑加 pre-commit 钩子"，本次实施。

## 关联问题、方案与确认范围

- 用户确认："加 pre-commit 钩子自动跑 check-all.sh"，方案定为**只跑快检查**。
- 已确认的两点取舍：
  1. 钩子安装到 `.git/hooks/pre-commit`（立即生效、零配置），源码另存 `scripts/pre-commit`，通过 `scripts/install-hooks.sh` 安装。
  2. 钩子只跑三项快检查（`cargo fmt --check`、`check-docs.py`、`check_skill.py`），完整六项仍由 `check-all.sh` 手动执行。

## 实际文件、行为前后和原因

| 文件 | 变更 | 说明 |
|---|---|---|
| `scripts/pre-commit` | 新增 | 钩子源码，入库；运行三项快检查 |
| `scripts/install-hooks.sh` | 新增 | 把 `scripts/pre-commit` 复制到 `.git/hooks/` 并加执行权限 |
| `.git/hooks/pre-commit` | 已安装 | 本地生效，不入库 |

行为：

- 变更前：任何提交都直接通过，docs 错误需靠人工或手动跑 `check-all.sh` 发现。
- 变更后：提交时自动检查格式化、docs 结构、流程文档；失败则阻止提交并打印原因。

## 兼容、升级及恢复

- 不影响构建和运行。
- 新克隆仓库需手动运行一次 `bash scripts/install-hooks.sh`——`.git/hooks/` 不进版本库。
- 紧急跳过：`git commit --no-verify`。
- 卸载：删除 `.git/hooks/pre-commit`。

## 验收编号、环境、命令、实测与结果

### 反向验证（确认钩子真的会拦）

| 步骤 | 操作 | 结果 |
|---|---|---|
| 1 | 新建未登记的 `docs/changes/2026-12-17-hook-test.md` 并提交 | 提交被阻止，exit 1 |
| 2 | 查看输出 | `docs/README.md: 实际文件未登记进索引 -> 2026-12-17-hook-test.md` |
| 3 | 删除测试文件 | `git status` 恢复干净 |

### 运行中发现的缺陷与修复

- **缺陷**：首轮验证时钩子报告 `can't open file 'H:\LineToIO\.git\scripts\check-docs.py'`。
- **原因**：Git 执行钩子时工作目录是 `.git/`，脚本里用 `dirname "$0"/..` 推导仓库根目录，得到 `.git/`。
- **修复**：改用 `git rev-parse --show-toplevel` 获取工作树根目录。
- **复验**：修复后重跑反向验证，钩子正确报出真实的索引缺失问题，三项检查中两项通过、一项按实际原因阻止。

环境：Windows 11，Git Bash，Git 2.43.0，Python 3.14.3。

## 实测批次、产物摘要与数据位置

- 无实验数据。反向验证属脚本自检，测试文件已删除。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：钩子中的 `cargo fmt --check` 只检查已跟踪文件，未跟踪的新文件不参与（Rust 检查为 0 文件时仍通过）。
- **未验证**：`/tmp/pre-commit-check.log` 在 Windows 下是否始终可写；脚本已加 `2>/dev/null` 容错，但若 `/tmp` 不可写，失败输出会直接打到终端。
- **已知限制**：钩子不检查 `refs/`、根目录 `README.md`、`AGENTS.md` 的链接（与 `check-docs.py` 的范围一致）。
- **后续动作**：无。如需要更严格，可把钩子内检查换成完整的 `check-all.sh`。

## 构建、交付及发布状态

- 不影响构建。
- 待提交；本次提交将实际经过钩子验证。
