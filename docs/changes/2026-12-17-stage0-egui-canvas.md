# 实际变更 · 阶段 0：引入 egui，实现可缩放画布

- 状态：**部分完成**（可自动验证部分已通过；中文输入法与窗口交互待用户验证）
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（阶段 0 技术验证）

## 日期、版本、基线和原有改动

- 基线：提交 `89d144f`（提交前钩子）。
- 本次是项目第一次引入第三方依赖，也是第一批产品功能代码。

## 关联问题、方案与确认范围

- 用户确认开始写代码，同意从阶段 0 技术验证起步。
- 已确认新增依赖：egui / eframe 0.36.2（MIT OR Apache-2.0），只允许 `lineto-ui` 和 `apps/lineto` 使用。
- 明确不做：保存/打开、PNG/SVG 导出、撤销界面接线、文本编辑。

## 实际文件、行为前后和原因

| 文件 | 变更 |
|---|---|
| `crates/ui/Cargo.toml` | 新增 `eframe`、`egui` 0.36 |
| `crates/ui/src/app.rs` | 新增：应用外壳，顶部工具栏、左侧形状面板、底部缩放条、中文字体加载 |
| `crates/ui/src/canvas.rs` | 重写：视口变换、滚轮缩放、空格平移、命中测试、拖拽移动、放置形状、连线、网格、箭头绘制 |
| `crates/ui/src/toolbar.rs` | 扩展：新增 `Connect` 工具 |
| `crates/ui/src/lib.rs` | 导出 `LineToIoApp`、`Tool` |
| `apps/lineto/src/main.rs` | 从打印骨架改为启动 `eframe` 窗口 |
| `apps/lineto/Cargo.toml` | 新增 egui / eframe |
| `crates/render/src/lib.rs` | 导出 `build`（原先只在模块内定义，外部不可见） |
| `crates/render/src/display.rs` | 去掉 `build` 上的 `#[allow(dead_code)]` |
| `crates/doc/src/store.rs` | 新增 `iter_rev()`，供命中测试从顶层往下查找 |
| `scripts/check-layers.sh` | 注释修正：允许 egui 的是 ui 和 apps/lineto |
| `Cargo.lock` | 新增约 1300 行依赖记录 |

## 兼容、升级及恢复

- 依赖全部来自本地 cargo 缓存，`--offline` 构建成功；crates.io 当时被失效代理阻断（见 `docs/issues/2026-12-17-env-incidents.md` §1）。
- 回退：`git checkout 89d144f -- .` 并删除 `app.rs`。
- 新增依赖的许可：egui / eframe 为 MIT OR Apache-2.0，与项目声明一致。

## 验收编号、环境、命令、实测与结果

### 自动验证（已通过）

| 检查 | 命令 | 结果 |
|---|---|---|
| 编译 | `cargo check --offline -p lineto` | 通过，0 错误 0 警告 |
| 构建 | `cargo build --offline -p lineto` | 通过，1m13s，产物 8.6M |
| 格式 | `cargo fmt --all --check` | 通过 |
| 全部门禁 | `bash scripts/check-all.sh` | 全部通过（6 项） |
| 启动 | `./target/debug/lineto.exe` | 进程存活，窗口标题 `LineToIO`，内存约 146M，关闭后 exit 0，无错误输出 |

### 待用户验证（未完成）

| 编号 | 内容 | 状态 |
|---|---|---|
| V3 | 界面中文是否正常显示 | **待用户确认** |
| V5 | 滚轮缩放、空格平移 | **待用户确认** |
| V6 | 放置形状 | **待用户确认** |
| V7 | 连线与跟随 | **待用户确认** |
| V4 | 中文输入（IME 组字） | **无法验证**：本版没有文本编辑入口 |

## 实测批次、产物摘要与数据位置

- 批次目录：`docs/data/2026-12-17-stage0-egui/`
- 目前只有说明文件，验证结果待用户填入。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：中文输入（V4）。这是阶段 0 的核心风险项，需要先实现双击形状编辑文字，才能验证 egui 的 IME 组字。
- **未验证**：窗口内的实际交互（V3、V5–V7），只能由用户目视确认。
- **实现期问题**：egui 0.36 的 API 与常见文档不一致——`TopBottomPanel`/`SidePanel` 合并为 `Panel::top/left/bottom`，`show` 接收 `&mut Ui`；`eframe::App` 的入口从 `update(&Context)` 改为 `ui(&mut Ui)`；`raw_scroll_delta` 改为 `smooth_scroll_delta`。均通过阅读本地 registry 源码确认后修正。
- **已知局限**：`hit_test` 目前的矩形命中不考虑形状轮廓（菱形/椭圆按外接矩形判定），后续需按形状细化。
- **后续动作**：实现文本编辑入口（双击形状），验证中文输入法；通过后进入 `io/json.rs` 与保存/打开。

## 构建、交付及发布状态

- 可执行文件：`target/debug/lineto.exe`（8.6M），未打包、未发布。
- 代码待提交。
