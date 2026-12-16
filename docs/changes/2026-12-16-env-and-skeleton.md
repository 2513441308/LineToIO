# 实际变更 · 搭建 Rust 环境、项目骨架与参考项目

- 状态：已完成
- 日期：2026-12-16

## 日期、版本、基线和原有改动

- 基线：上次提交 `f0a1773`（docs 结构与初创草案）。
- 本次开始前仓库不是 Git 仓库；本次执行了 `git init -b main` 并完成两次提交。
- 已有改动：`AGENTS.md`、`project-development/`、`docs/` 均保留，未修改内容。

## 关联问题、方案与确认范围

- 用户要求：先搭建环境和目录结构，然后把可参考的开源项目克隆下来。
- 已确认范围：检查并按需安装 Rust 工具链；建立 `src/` 模块骨架；`git init` 并初始提交；浅克隆 19 个参考项目到 `refs/`，不构建、不执行其中代码。
- 明确排除：不写产品功能代码；不引入 GUI 依赖；不拉取 PlantUML / Graphviz。

## 实际文件、行为前后和原因

| 文件 / 目录 | 变更 |
|---|---|
| `Cargo.toml` | 新增：包名 `line-to-io`，edition 2024，无依赖；dev 开优化、依赖包 opt-level 3 |
| `Cargo.lock` | 新增：空依赖锁文件 |
| `rust-toolchain.toml` | 新增：固定 stable、rustfmt、clippy、MSVC 目标 |
| `src/main.rs` | 新增：模块声明与占位入口 |
| `src/app.rs` | 新增：应用状态占位 |
| `src/canvas/mod.rs` | 新增：画布模块占位 |
| `src/element/mod.rs` | 新增：元素模型占位 |
| `src/routing/mod.rs` | 新增：连线路由占位 |
| `src/history/mod.rs` | 新增：撤销重做占位 |
| `src/io/mod.rs` | 新增：文件读写与导出占位 |
| `src/ui/mod.rs` | 新增：界面模块占位 |
| `assets/` | 新增：空目录，预留图标、模板 |
| `refs/` | 新增：参考项目浅克隆目录，不入库 |
| `refs/README.md` | 新增：参考项目索引与借鉴原则，入库 |
| `scripts/clone-refs.sh` | 新增：批量浅克隆脚本，可重复执行 |
| `scripts/check-env.sh` | 新增：环境自检脚本 |
| `README.md` | 从空文件改写：项目说明、结构、开发命令、参考项目表 |
| `.gitignore` | 新增：忽略 `target/`、`refs/*`（白名单保留 `refs/README.md`）、导出产物、编辑器文件 |
| Git 仓库 | `git init -b main`，两次提交 |

行为前后：

- 变更前：无 Rust 工程，无法 `cargo check`；无参考项目源码。
- 变更后：`cargo check`、`cargo fmt --check`、`cargo clippy` 全部通过；参考项目可本地翻阅。

## 兼容、升级及恢复

- 未安装或升级任何工具：本机已有 rustc 1.99.1、MSVC 14.38/14.44、Windows SDK 10.0.26100，环境检查全部通过。
- `refs/` 完全可删除，`bash scripts/clone-refs.sh` 可重建；脚本会跳过已存在的目录。
- 若需要更小体积，可删除 `refs/` 中单个目录，不影响工程构建。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| 工具链版本 | `rustc --version` / `cargo --version` | 1.99.1 / 1.99.1 |
| 目标平台 | `rustc -vV` | `x86_64-pc-windows-msvc` |
| MSVC | `vswhere -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64` | `D:\Program Files\Microsoft Visual Studio\2022\Community` |
| Windows SDK | 目录检查 | 10.0.22621.0、10.0.26100.0（`D:\Windows Kits`） |
| 编译检查 | `cargo check` | 通过，7.06s |
| 格式 | `cargo fmt --check` | 通过 |
| 静态检查 | `cargo clippy --quiet` | 通过，无警告 |
| 环境自检 | `bash scripts/check-env.sh` | 0 issue(s) |
| 忽略规则 | `git check-ignore refs/interaction/excalidraw` | 命中 `refs/*`；`refs/README.md` 例外 |

环境：Windows 11，Git Bash，Rust 1.99.1 stable MSVC，Python 3.14.3。

## 实测批次、产物摘要与数据位置

- 本次无实验数据。
- 参考项目清单与许可证核对结果见 `refs/README.md`。
- 克隆结果（`refs/` 总计 1.2G，全部为 `--depth 1` 浅克隆）：

| 目录 | 大小 | 数量 |
|---|---|---|
| `refs/interaction/` | 548M | 7 个 |
| `refs/rust/` | 254M | 10 个 |
| `refs/text/` | 399M | 2 个 |

- 体积大头（单项目）：

| 项目 | 大小 | 说明 |
|---|---|---|
| `text/mermaid` | 286M | `packages/` 占 214M，含大量测试快照与构建配置 |
| `interaction/drawio` | 210M | 图形资源与历史遗留目录 |
| `interaction/tldraw` | 141M | 示例与 SDK 产物 |
| `text/d2` | 113M | 含 Go 源码与文档站点资源 |
| `interaction/excalidraw` | 96M | 示例与 dev-docs |
| `rust/rnote` | 89M | 含资源与翻译 |

- 共 19 个参考项目，全部成功（含 1 个替代项）。
- 首轮失败 3 个，处理方式：
  - `rust/egui_node_graph`：上游仓库已删除（`git ls-remote` 返回 Repository not found；crates.io 最后更新 2022-12，已 yank）。改用 `zakarumych/egui-snarl`（活跃维护，MIT OR Apache-2.0）替代。
  - `text/mermaid`、`text/d2`：首轮 RPC 连接中断，重试成功。
- 二次事故：后台克隆进程因系统内存不足被终止时，`mermaid`、`d2` 的 Git 对象库完整、工作区文件却未检出（索引为空）。处理：清除残留 `index.lock`，用 `git checkout -f HEAD -- .` 从本地对象库恢复，未重新下载。恢复后 `mermaid` 18041 个文件、`d2` 4084 个文件，`git status` 干净。
- 精简选项：若需减小体积，可删除 `text/`（文本生成路线未定，暂非必需）与 `interaction/drawio`（210M，其形状库组织方式可只看在线文档），预计可省约 600M。

## 未验证项、原批失败与补跑、影响和后续动作

- **已核实**：19 个项目的 LICENSE 均读取本地克隆确认，结果写入 `refs/README.md`。
- **注意**：`rnote` 为 GPL-3.0、`tldraw` 为自定义许可，只能参考思路，不得复制代码。
- **未验证**：egui 中文输入法、PNG/SVG 导出、大画布性能，留待阶段 0 技术验证。
- **待确认**：代码许可证最终选 MIT、Apache-2.0 还是双许可。
- **后续动作**：等技术路线确认后引入 egui，进入阶段 0 技术验证。

## 构建、交付及发布状态

- 无发布产物。
- 代码已提交：`2f8ce51`（骨架与文档）、`f0a1773`（refs 索引）。
