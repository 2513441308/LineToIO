# 实际变更 · 钩子策略定为 A：只启用提交门禁

- 状态：已完成
- 日期：2026-12-18
- 关联草案：无（维护性改动，沿用 `docs/changes/2026-12-18-upstream-v16-sync.md` 的钩子同步背景）

## 日期、版本、基线和原有改动

- 基线：提交 `051369b`（流程规范同步至 v16），分支带入的钩子脚本已入库，但安装脚本尚未运行。
- 用户要求：跑一下新钩子。选项对比后用户选择 A。

## 关联问题、方案与确认范围

实测三条证据：

1. `auto-version.py` 在构造时拒绝 `main`/`master` 分支（`自动归档必须在功能分支执行`），在 main 上 `init`、`after-commit` 均 exit=1。
2. `.claude/settings.json` 的 `Stop` 钩子调用 `auto-version.py hook`，在 main 上返回 `decision: block`，会卡住回合。
3. `hook` 动作在 Windows 下打印 JSON 时触发 `UnicodeEncodeError: 'gbk' codec`，即使非 main 分支也会报错退出。

已确认：采用 A——只安装新版 `pre-commit`，不安装 `post-commit`，停用 `Stop` 钩子。不修改 `auto-version.py` 的分支限制，也不删除相关文件。

## 实际文件、行为前后和原因

| 位置 | 变更 |
|---|---|
| `.git/hooks/pre-commit` | 由旧版替换为新版。两版仅失败提示文案不同（"或 `--no-verify` 跳过" → "不得跳过检查"），检查项一致：`cargo fmt`、docs、流程文档 |
| `.git/hooks/post-commit` | 保持不存在 |
| `.claude/settings.json` | `hooks.Stop` 清空为 `{}`，停用自动归档钩子 |

停用原因：该钩子只在功能分支工作流下成立，且当前实现在 Windows 上必然编码崩溃；启用它会让每次回合结束都报错。

## 兼容、升级及恢复

- 提交门禁不受影响，仍为三项快速检查；完整六项用 `bash scripts/check-all.sh`。
- 恢复自动归档：`bash scripts/install-hooks.sh` 并还原 `.claude/settings.json` 的 `Stop` 配置；前提是先修掉 GBK 输出问题并改用功能分支。

## 验收编号、环境、命令、实测与结果

环境：Windows 11 Home China 26300，Python 3.12，Git for Windows。

| 编号 | 检查 | 命令 | 结果 |
|---|---|---|---|
| H1 | 新版 pre-commit 已就位 | `cmp -s scripts/pre-commit .git/hooks/pre-commit` | 一致 |
| H2 | post-commit 未安装 | `ls .git/hooks/post-commit` | 不存在 |
| H3 | 新钩子实际执行 | 本次提交触发 | 见下方提交输出 |
| H4 | `auto-version-tests.py` 回归 | `python -I scripts/auto-version-tests.py` | 连跑三次均 OK；首次运行出现过一次偶发失败，未能复现 |

## 未验证项、原批失败与补跑、影响和后续动作

- **偶发失败**：`auto-version-tests.py` 首跑出现 `FAILED (failures=1)`，三次重跑均 OK，原因未定位。因不启用自动归档，暂不阻塞。
- **已知缺陷**：`auto-version.py` 在 Windows 上的 GBK 输出崩溃未修，只通过停用规避。若将来启用自动归档需先修。
- **后续动作**：无。

## 构建、交付及发布状态

- 随本次提交推送至 `origin/main`。
