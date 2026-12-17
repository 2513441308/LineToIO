# 实际变更 · 界面打磨第二轮：菜单、缩放动画、标题栏、工具栏、画布拖动

- 状态：已完成（视觉与手感项待用户确认）
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（阶段 0）

## 日期、版本、基线和原有改动

- 基线：提交 `fea397f`（地基：主题 crate、网格、缩放、内存优化）。
- 用户反馈六条：菜单白框太大、底部重复显示缩放百分比、滚轮缩放"死板"且要点很多次、顶部窗口标题栏和画布不搭、工具栏部件按钮偏小且选中后没有背景变化、画布不能拖动。
- 用户指定参考 `https://github.com/DEEIX-AI/Winc.git` 的 UI、内存与顺滑度，并要求加动画。

## 关联问题、方案与确认范围

- 已确认：加动画，采用 A 方案——浅色自定义标题栏与画布协调。
- 已确认：本轮仍只做界面层，撤销接线、文字工具、缩放动画之外的交互不改。
- 参考分析：winc 使用自研 CPUI 渲染层（`cpui-render`），不基于 egui，且为 GPL-3.0-or-later，**只借鉴思路，不复制代码**。可迁移的思路两条：
  1. 动画用"时钟 + 缓出曲线"表达，而不是逐事件直接改状态（`crates/winc-app/src/app/animation.rs` 的 `ease_out` / `Clock::between`）；
  2. 交互的"目标值"与"显示值"分离，每帧向目标收敛。

## 实际文件、行为前后和原因

| 文件 | 变更 |
|---|---|
| `crates/ui/src/canvas.rs` | 缩放改为"目标值 + 每帧指数平滑"；新增中键拖动、空白处拖动平移；移除右下角重复的缩放百分比；新增 `nudge_zoom` / `reset_zoom` / `reset_view` |
| `crates/ui/src/app.rs` | 工具栏按钮改自绘三态（悬停 / 按下 / 选中）；菜单面板收窄内边距；缩放胶囊增加 −/+/适应；接入标题栏着色 |
| `crates/ui/src/titlebar.rs` | **新增**：调用 winit 的 DWM 接口给 Windows 11 标题栏着色 |
| `crates/ui/src/lib.rs` | 注册 `titlebar` 模块（仅 Windows） |
| `crates/ui/Cargo.toml` | Windows 下增加 `winit = { version = "0.30.13", default-features = false }` |
| `Cargo.lock` | 随依赖更新 |

### 六项问题的处理

**1. 菜单白框太大**

内边距由 6 收窄到 2，阴影模糊由 12 降到 8，按钮本身仍为 40 逻辑像素的可点区域。

**2. 底部有两个缩放百分比**

画布右下角那份删掉，只保留左下角胶囊。胶囊同时补上了 −、+ 和"适应"按钮，百分比可点击重置为 100%。

**3. 滚轮缩放"死板"、要滚很多次**

原实现每个滚动事件直接乘一个因子，且单帧上限 8%，快速滚动时事件被丢弃。
改为两段式：

- 滚轮只设定**目标缩放**，锚定光标下的文档点；
- 每帧以指数平滑（时间常数 60 ms）向目标收敛，`request_repaint` 维持动画。

滚轮每点 `e^(-0.0032·Δ)`；egui 把滚轮一行折算为 40 点，所以一格约 13.6%，**滚动 5 格即约翻倍**，次数比之前少一半以上。动画与帧率解耦（用 `stable_dt`），不会因掉帧变快或变慢。

**4. 顶部标题栏和画布不搭**

Windows 11 起 DWM 支持 `DWMWA_CAPTION_COLOR` / `DWMWA_TEXT_COLOR` / `DWMWA_BORDER_COLOR`。启动首帧调用 winit 的 `set_title_background_color`、`set_title_text_color`、`set_border_color`，把标题栏与工具栏同为白色、标题文字用正文色。老旧系统调用失败，静默跳过。

**5. 工具栏按钮偏小、选中后没背景变化**

原按钮用 `egui::Button::new(...).frame(false).fill(...)`。查 egui 0.36 源码（`widgets/button.rs:334-378`）：`frame(false)` 会把整个 `Frame` 换成不含填充的空框，**`fill` 被丢弃**，这正是选中态没背景的原因。
改为自绘：`allocate_exact_size` + `painter.rect_filled` + `painter.text`，三态配色取自主题：

| 状态 | 背景 | 符号色 |
|---|---|---|
| 选中 | `brand_light` #E3E2FE | `brand` #6965DB |
| 悬停 | `surface_mid` | `on_surface` |
| 按下 | `surface_low` | `on_surface` |

按钮边长 40 逻辑像素；egui 按系统 DPI 折算逻辑像素，150% 缩放下实际 60 物理像素。

**6. 画布不能拖动**

原实现只支持"空格 + 左键"，且依赖 `response.dragged()`——egui 对同时感知点击与拖动的控件会延迟判定拖动（要等指针移动超过阈值或按住超过 0.8 秒），按下瞬间不动。改为直接读 `i.pointer.delta()`：

- **中键拖动**：任何工具下都能平移；
- **空格 + 左键**：保留；
- **选择工具在空白处左键拖动**：也平移（Excalidraw 同款行为）。

平移时锚点同步移动，避免缩放动画未结束时被拉回。中键松手不会误触放置形状（只在 `clicked_by(Primary)` 时放置）。

## 兼容、升级及恢复

- `CanvasView.zoom` 由"直接可写"变为"动画的显示值"，外部改用 `reset_zoom()` / `reset_view()` / `nudge_zoom()`；只有 ui crate 使用它，无跨仓影响。
- `titlebar` 模块仅在 `cfg(target_os = "windows")` 编译，其他平台无此依赖。
- 回退：`git checkout fea397f -- crates/ui Cargo.lock` 并删除 `crates/ui/src/titlebar.rs`。

## 验收编号、环境、命令、实测与结果

环境：Windows 11 Home China 26300，Rust 1.99.1，egui/eframe 0.36.2。

| 编号 | 检查 | 命令 | 结果 |
|---|---|---|---|
| U1 | 编译 | `cargo check --offline -p lineto` | 通过，0 错误 0 警告 |
| U2 | release 构建 | `cargo build --release --offline -p lineto` | 通过 |
| U3 | 全部门禁 | `bash scripts/check-all.sh` | 6 项全部通过 |
| U4 | 菜单白框收窄 | 用户目视 | **待用户确认** |
| U5 | 缩放只显示一处 | 用户目视 | **待用户确认** |
| U6 | 滚轮缩放手感 | 用户体感 | **待用户确认** |
| U7 | 标题栏配色 | 用户目视 | **待用户确认** |
| U8 | 工具栏三态与大小 | 用户目视 | **待用户确认** |
| U9 | 中键 / 空白拖动平移 | 用户操作 | **待用户确认** |

## 实测批次、产物摘要与数据位置

- 本轮无新增实测数据批次。参考项目分析结论写在本文件"关联问题"一节。

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：U4–U9 全部需要用户在真机上看和用，编译与门禁通过不代表观感达标。
- **未验证**：高 DPI（125% / 150%）下的实际按钮尺寸，只按 egui 的逻辑像素机制推断。
- **已知局限**：标题栏着色依赖 Windows 11 build 22000+，Windows 10 上保持系统默认。
- **未做**：工具栏尚无键盘快捷键（悬停提示里写了 V，但未接线）；缩放上限仍为 1000%。
- **后续动作**：等用户对六项的反馈；仍欠文字工具与中文输入法验证。

## 构建、交付及发布状态

- `target/release/lineto.exe` 构建通过，未打包、未发布。
- 已推送到 `https://github.com/2513441308/LineToIO.git` 的 `main`；本文件随下一次提交推送。
