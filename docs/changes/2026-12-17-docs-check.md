# 实际变更 · 新增 docs 检查脚本与提交前总门禁

- 状态：已完成
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（记录体系部分）

## 日期、版本、基线和原有改动

- 基线：提交 `453b90c`（按 v9 规范补齐记录体系）。
- 上一份变更记录 `2026-12-17-record-system.md` 的"未验证项"已写明：`check_skill.py` 只覆盖 `project-development/`，`docs/` 内部链接无自动校验。本次补齐该缺口。

## 关联问题、方案与确认范围

- 用户要求："扩展脚本吧"，随后确认"四个检查项全做，并加总入口"。
- 方案选择：**新建 `scripts/check-docs.py`，不修改 `check_skill.py`**。原因：`check_skill.py` 属于上游 `project-development/`，上游同步时会整体覆盖，在其中加检查会丢失。
- 实现约束：Python 标准库；输出格式沿用 `check_skill.py`（统计行 + 逐条问题 + 退出码）。

## 实际文件、行为前后和原因

| 文件 | 变更 | 说明 |
|---|---|---|
| `scripts/check-docs.py` | 新增 | 四项检查；支持 `--root`；退出码 0/1/2 |
| `scripts/check-all.sh` | 新增 | 串行运行 6 项门禁，任一项失败即计入失败但继续跑完，最后汇总 |
| `docs/README.md` | 修改 | 补登记 `2026-12-17-record-system.md`（新脚本立刻抓到的真实遗漏） |

### `check-docs.py` 检查项

| 检查 | 规则 |
|---|---|
| 相对链接 | `docs/**/*.md` 内的 `[...](path)` 目标必须存在；忽略 `http/https/mailto/tel/#`；支持 `#锚点`；拒绝指向仓库外的路径 |
| 记录命名 | `proposals/`、`changes/`、`issues/`、`handoff/` 下的非 README 文件必须匹配 `YYYY-MM-DD-<主题>.md` |
| 目录说明 | 含 Markdown 的目录必须有 `README.md` |
| 索引双向一致 | `docs/README.md` 中反引号包裹的日期文件名必须实际存在，反之实际文件必须已登记 |

### 三处实现细节（均由运行中的真实误报驱动）

1. **索引识别的收紧**：初版正则匹配任意反引号 `.md`，把命名规则示例 `YYYY-MM-DD-<主题>.md` 和 `README.md` 误判为索引项。改为只匹配 `\d{4}-\d{2}-\d{2}-...\.md`。
2. **Windows 编码**：初版输出在 GBK 终端显示乱码。加入 `sys.stdout.reconfigure(encoding='utf-8')`，保留 `-I` 隔离模式下可用。
3. **代码块过滤**：初版本记录里写在表格和代码块中的示例语法被当成真链接报错。加入 `strip_code()`，先移除围栏代码块和行内代码再匹配链接。已回归验证：真链接仍被捕获，代码块内的假链接被忽略。

## 兼容、升级及恢复

- 不改变代码与构建，不接触上游目录。
- 回退：删除两个脚本文件并还原 `docs/README.md` 的一行即可。
- `check-all.sh` 会运行 `cargo test`，当前无测试，输出 0 passed，不影响通过。

## 验收编号、环境、命令、实测与结果

### 功能验证（反向测试，确认检查真的会报错）

| 注入的缺陷 | 命令 | 实际输出 | 结果 |
|---|---|---|---|
| 追加 `[坏链接](./不存在.md)` | `python -I scripts/check-docs.py` | `链接目标不存在 -> ./不存在.md`，exit 1 | 正确 |
| 同时注入外部链接与锚点 | 同上 | 未误报 | 正确 |
| 新建 `changes/wrong-name.md` | 同上 | `命名不符 YYYY-MM-DD-<主题>.md` + 未登记索引，exit 1 | 正确 |
| 新建 `issues/tmp-test/note.md`（无 README） | 同上 | `缺少 README.md`，exit 1 | 正确 |
| 恢复全部测试改动 | `git status` | 仅预期文件变更 | 正确 |
| 代码块/行内代码内的假链接 | 追加测试段后运行 | 不报错 | 正确 |
| 同时存在的真链接 | 同上 | `链接目标不存在 -> ./真的不存在.md` | 正确 |

### 正向验证

| 检查 | 命令 | 结果 |
|---|---|---|
| docs 检查 | `python -I scripts/check-docs.py` | `20 个 Markdown，0 个问题`，exit 0 |
| 全部门禁 | `bash scripts/check-all.sh` | `全部通过（6 项）` |

### 总门禁覆盖范围

`cargo fmt` · `cargo clippy --all-targets` · `cargo test` · crate 分层 · docs 文档 · 流程文档

环境：Windows 11，Git Bash，Python 3.14.3，Rust 1.99.1。

## 实测批次、产物摘要与数据位置

- 无实验数据。反向测试属于脚本自检，测试后已全部还原，无残留文件。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：`check-docs.py` 只检查 `docs/`，不检查根目录 `README.md`、`AGENTS.md` 和 `refs/README.md` 的链接。这三处目前靠人工，暂未纳入。
- **未验证**：`check-all.sh` 未接入 Git hooks 或 CI，需手动调用。
- **已知限制**：索引检查依赖 `docs/README.md` 的具体表格格式（反引号包裹文件名）；若改写该表结构需同步调整正则。
- **后续动作**：可考虑加 `pre-commit` 钩子自动运行 `check-all.sh`，需用户确认后再做。

## 构建、交付及发布状态

- 不影响构建。
- 待提交。
