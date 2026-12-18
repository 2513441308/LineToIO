# 实际变更 · 保存/打开与复制粘贴、框选

- 状态：已完成（桌面交互待用户确认）
- 日期：2026-12-18
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（P0：保存/打开、快捷键）、`docs/proposals/2026-12-17-intent-confirmation.md`（R4）

## 日期、版本、基线和原有改动

- 基线：提交 `9849518`（任务总账更新）。
- 用户确认：按 A（保存/打开）+ B（复制粘贴、全选、框选）一起做。
- 用户确认：「空白拖动改框选」，平移保留中键与空格+左键。

## 关联问题、方案与确认范围

- 冲突：上一轮把「选择工具空白处拖动」做成了画布平移，与框选抢同一手势。用户选择框选优先。
- 依赖决策：文件对话框引入 `rfd 0.17`。本地缓存与 `windows-sys 0.61.2` 齐备，离线可编译；Windows 上只多这一个传递依赖。
- 未做：另存为以外的文件管理（最近文件、自动保存、崩溃恢复）、PNG/SVG 导出。

## 实际文件、行为前后和原因

### 保存 / 打开

| 文件 | 变更 |
|---|---|
| `crates/io/src/json.rs` | **实现**手写 JSON 序列化与解析，含完整错误处理、版本检查、UTF-8 与代理对 |
| `crates/io/src/lib.rs` | 新增 `open` / `save`；保存先写临时文件再改名 |
| `crates/io/src/dialog.rs` | **新增**：Windows 原生打开/保存对话框，自动补 `.lto` 扩展名 |
| `crates/io/tests/file_round_trip.rs` | **新增**：真实文件往返测试 |
| `crates/doc/src/id.rs` | 新增 `ensure_above`，载入后推进标识分配器 |
| `crates/doc/src/document.rs` | 新增 `reserve_ids_above` |
| `crates/engine/src/session.rs` | 新增 `Session::load`：换文档时清空历史与选择 |

文件格式：`{"version":1,"elements":[...]}`，元素含 `id`、`z`、`style`、`kind` 三选一（`shape` / `text` / `arrow`）。首次保存用 `.lto` 扩展名。

### 编辑手感

| 文件 | 变更 |
|---|---|
| `crates/engine/src/command.rs` | 新增 `Command::Paste` |
| `crates/engine/src/session.rs` | 实现 `paste`：分配新标识、重绑集合内箭头、集合外端点退化为自由坐标 |
| `crates/ui/src/canvas.rs` | 空白拖动改为框选，绘制半透明选框；平移只留中键与空格+左键 |
| `crates/ui/src/app.rs` | 接入 `Ctrl+S`/`Ctrl+Shift+S`/`Ctrl+O`/`Ctrl+C`/`Ctrl+V`/`Ctrl+A`；底栏提示条 |
| `crates/ui/src/lib.rs` | 导出文件对话框入口 |
| `scripts/check-layers.sh` | 允许 `lineto-ui` 依赖 `lineto-io` |

### 关键设计

- **标识不冲突**：打开文件后按文件内最大 id 推进分配器，避免新建元素复用旧编号。
- **粘贴不产生悬空引用**：箭头两端若都在剪贴板内，改指向新元素；一端在外，先解析成当前位置的自由坐标再平移。
- **一次粘贴一步历史**：走 `Command::Paste`，复用既有快照撤销。
- **保存原子性**：先写 `.lto.tmp` 再 `rename`，失败时清理临时文件。

## 兼容、升级及恢复

- 新增依赖 `rfd`（MIT OR Apache-2.0），仅 Windows 编译。
- 文件格式带版本号，读入拒绝更高版本。
- 手势行为改变：空白拖动由平移改为框选。平移仍需中键或空格+左键。
- 回退：`git checkout 9849518 -- crates/ scripts/check-layers.sh Cargo.lock` 并删除新增文件。

## 验收编号、环境、命令、实测与结果

环境：Windows 11 Home China 26300，Rust 1.99.1。

| 编号 | 检查 | 命令 | 结果 |
|---|---|---|---|
| F1 | io 序列化单元测试 | `cargo test -p lineto-io` | 6 通过 |
| F2 | 真实文件往返 | `cargo test -p lineto-io --test file_round_trip` | 2 通过 |
| F3 | 粘贴重映射 | `cargo test -p lineto-engine` | 12 通过，含 2 条新增粘贴用例 |
| F4 | UI 测试 | `cargo test -p lineto-ui` | 62 通过 |
| F5 | 六项门禁 | `bash scripts/check-all.sh` | 全部通过 |
| F6 | 保存→关闭→打开 | 用户实际操作 | **待用户确认** |
| F7 | 复制粘贴与框选手感 | 用户实际操作 | **待用户确认** |

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：文件对话框在真实窗口下的行为（`rfd` 调用是阻塞式，未在桌面实测）。
- **未验证**：框选与框内元素相交判定的实际手感；测试只覆盖几何逻辑，没有输入帧测试。
- **已知局限**：只支持内部剪贴板，不与系统剪贴板交换。
- **未做**：PNG/SVG 导出、缩小到一定倍数的框选阈值优化。
- **后续动作**：等用户实测保存/打开与复制粘贴；若对话框阻塞导致界面冻结，需要改成异步。

## 构建、交付及发布状态

- debug 与 release 均重新构建。
- 随本次提交推送至 `origin/main`。
