# 实际变更 · 改为 workspace 多 crate 架构

- 状态：已完成
- 日期：2026-12-16
- 依据：`docs/proposals/2026-12-16-initial-vision.md`；用户确认"改成多 crate"

## 日期、版本、基线和原有改动

- 基线：提交 `fca0f0d`（单体 `src/` 骨架 + 参考项目）。
- 本次重写了 `Cargo.toml`，删除 `src/` 与 `target/`，新增 `crates/` 与 `apps/`。

## 关联问题、方案与确认范围

- 用户要求：`src` 的目录结构参考 `storytold/cadcraft`，改为基础架构。
- 已确认：改成 workspace 多 crate。
- 参考依据：CADCraft 2026-12-16 的 `main`（`452dd4f`），Apache-2.0 / MIT 双许可。

## 实际文件、行为前后和原因

### 架构对照

| CADCraft | 本项目 | 职责 |
|---|---|---|
| `crates/geom` | `crates/geom` | f64 几何：点、向量、矩形、线段 |
| `crates/doc` | `crates/doc` | 文档模型、元素存储、ID 分配 |
| `crates/render` | `crates/render` | 显示列表，与后端无关 |
| `crates/io` | `crates/io` | JSON 读写、PNG/SVG 导出 |
| `crates/engine` | `crates/engine` | 命令、选择、快照式撤销 |
| `crates/ui-egui` | `crates/ui` | egui 前端 |
| `apps/cadcraft` | `apps/lineto` | 桌面程序入口 |

### 从 CADCraft 借鉴的设计

1. **前端隔离**：`ui` 是唯一依赖 egui 的 crate。"Nothing below `ui-egui` knows about egui" 对应本项目 `docs/proposals` 里的可替换前端要求。
2. **命令系统**：`engine::Command` 枚举所有用户可见动作，将来可被 CLI、MCP 或其他前端复用。
3. **快照式撤销**：`Document` 实现 `Clone`，`History` 直接保存文档快照（CADCraft 用 copy-on-write 实体存储让克隆变便宜；本项目先在千级元素规模用 `Vec`，接口预留替换空间）。
4. **质量约束**：每个 crate 顶部 `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` + `#![forbid(unsafe_code)]`。
5. **分层检查**：`scripts/check-layers.sh` 对应 CADCraft 的 `cargo xtask ci` 中的 crate layering 检查。

### 文件变更

| 文件 | 变更 |
|---|---|
| `Cargo.toml` | 从单包改为 `[workspace]`，`resolver = "3"`，成员 `crates/*`、`apps/*` |
| `src/` | 删除（旧 7 个模块占位） |
| `crates/geom/` | 新增：`point.rs`、`rect.rs`、`segment.rs` |
| `crates/doc/` | 新增：`id.rs`、`element.rs`、`store.rs`、`document.rs` |
| `crates/render/` | 新增：`display.rs`（显示列表与 `build`） |
| `crates/io/` | 新增：`json.rs`（格式版本号与错误类型，读写待实现） |
| `crates/engine/` | 新增：`command.rs`、`history.rs`、`session.rs` |
| `crates/ui/` | 新增：`canvas.rs`（视口变换）、`toolbar.rs`（工具状态） |
| `apps/lineto/` | 新增：程序入口，装配各层 |
| `scripts/check-layers.sh` | 新增：crate 分层与 egui 隔离检查 |
| `README.md` | 更新目录结构与开发命令，补 CADCraft 参考项 |

## 兼容、升级及恢复

- 旧的单体 `src/` 已删除，无外部消费者，不涉及兼容。
- `cargo check` 与 `cargo run -p lineto` 可验证骨架完整。
- 回退：`git revert` 本次提交即可恢复单体结构。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| 编译 | `cargo check` | 通过，无警告 |
| 格式 | `cargo fmt --all --check` | 通过 |
| 静态检查 | `cargo clippy --all-targets` | 通过，无警告 |
| 分层规则 | `bash scripts/check-layers.sh` | 0 处分层问题 |
| 运行 | `cargo run -q -p lineto` | 输出 `LineToIO 骨架就绪：Select 工具，文档 0 个元素` |
| 依赖树 | `cargo tree -p lineto --depth 1` | 6 个内部 crate，方向正确 |

环境：Windows 11，Rust 1.99.1 stable MSVC。

## 实测批次、产物摘要与数据位置

- 无实验数据。
- 参考源码：`refs/rust/cadcraft/`（32M，Apache-2.0 / MIT）。

## 未验证项、原批失败与补跑、影响和后续动作

- **未实现**：`io::json` 的序列化与反序列化目前返回"尚未实现"错误；PNG/SVG 导出未开始。
- **未验证**：egui 尚未引入，`lineto-ui` 目前无第三方依赖；中文输入法、大画布性能留待阶段 0。
- **已知取舍**：`ElementStore` 用 `Vec` 而非 CADCraft 的分块 copy-on-write。当元素达到数千以上时需要替换，接口保持 `insert/get/get_mut/remove/bounds` 不变。
- **后续动作**：引入 egui，实现阶段 0 技术验证（可缩放画布 + 3 个矩形 + 一条箭头 + 中文输入）。

## 构建、交付及发布状态

- 无发布产物。
- 尚未提交，等待本次记录一并入库。
