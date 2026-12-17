# 实际变更 · 地基：主题 crate、网格重做、缩放平滑、内存优化

- 状态：已完成
- 日期：2026-12-17
- 关联草案：`docs/proposals/2026-12-16-initial-vision.md`（阶段 0）

## 日期、版本、基线和原有改动

- 基线：提交 `f87ef13`（阶段 0 首版画布）。
- 用户反馈四条问题：网格看不见、缩放不平滑、内存高、界面丑。并要求"颜色、字体、内核引擎优先做好，上层慢慢优化"。

## 关联问题、方案与确认范围

- 已确认：主题独立成 crate；网格用细线；本轮只做地基初版，撤销接线、缩放动画、文字工具均延后。
- 参考：Excalidraw 源码（`refs/interaction/excalidraw/`，MIT），色值与网格算法均取自其实现。

## 实际文件、行为前后和原因

| 文件 | 变更 |
|---|---|
| `crates/theme/` | **新增 crate**：`palette.rs`（浅/深两套语义色）、`typography.rs`（字号阶梯）、`lib.rs`（主题聚合、圆角、间距、线宽、阴影） |
| `Cargo.toml` | workspace 依赖加 `lineto-theme` |
| `crates/ui/Cargo.toml` | 依赖 `lineto-theme` |
| `crates/ui/src/canvas.rs` | 网格重写；缩放改指数；所有硬编码颜色改走主题；适配新的 `ArrowDisplay` |
| `crates/ui/src/app.rs` | 改为 Excalidraw 式悬浮布局；字体加载策略重写；`Rounding`→`CornerRadius` |
| `crates/render/src/display.rs` | 显示列表扩展：`ArrowDisplay` 结构体、`corner_radius`、`arrowhead`、`label`、`bounds` |
| `crates/render/src/lib.rs` | 导出新类型 |
| `scripts/check-layers.sh` | 加 `lineto-theme`，允许其被任何 crate 依赖 |

### 四项问题的处理

**1. 网格看不见**

原实现两个错误：

- 颜色 `#E6E6E2` 与背景 `#F7F7F5` 只差 17 级亮度
- 1px 线落在像素边界时会被渲染成两行各半透明，等于消失

参照 Excalidraw 的 `strokeGrid`（`packages/excalidraw/renderer/staticScene.ts:98`）修正：

- 颜色改为其 `GridLineColor`：细线 `#E5E5E5`、粗线 `#DDDDDD`，画布背景改纯白 `#FFFFFF`
- 位置对齐到设备像素中心
- 细线改虚线（dash 3px / gap 4px），粗线保持实线，每 5 格一条粗线
- 格子像素小于 10 时跳过细线

**2. 缩放不平滑**

原实现每个滚动事件固定乘 1.1/0.9，高精度滚轮一次滚动产生几十个事件，累乘后失控。改为按滚动距离指数缩放：每 100 像素约 12%，单帧钳制在 ±8%。

**3. 内存**

做了 A/B 对照实验（详见 `docs/data/2026-12-17-stage0-egui/memory-ab-test.md`）：

| 组 | 配置 | 私有内存 |
|---|---|---|
| A | 不加载 CJK 字体 | 65.7 MB |
| B | `msyh.ttc` 双族挂载 | 103.5 MB |
| D | `simhei.ttf` 单字体 | 84.7 MB |

结论：字体占约 38 MB，框架基线约 66 MB。改用单字体 `simhei.ttf` 后减少约 19 MB。同时移除了把字体重复挂到 `Monospace` 的错误做法。

**4. 界面**

按 Excalidraw 布局重做：画布铺满、顶部居中悬浮工具栏、左上菜单按钮、左下缩放胶囊、空画布居中品牌提示。色值取自 `refs/interaction/excalidraw/packages/excalidraw/css/theme.scss`。

## 兼容、升级及恢复

- `lineto-theme` 无第三方依赖，纯数据，可被 SVG 导出等后续模块复用。
- 深色主题已定义数据，但界面切换尚未接入。
- 回退：`git checkout f87ef13 -- .`，删除 `crates/theme`。

## 验收编号、环境、命令、实测与结果

| 检查 | 命令 | 结果 |
|---|---|---|
| 编译 | `cargo check --offline -p lineto` | 通过，0 错误 0 警告 |
| release 构建 | `cargo build --release --offline -p lineto` | 通过，产物 6.5M |
| 全部门禁 | `bash scripts/check-all.sh` | 全部通过（6 项） |
| 内存对照 | 见上表 | 私有内存 103.5 → 84.7 MB |
| 网格可见性 | 需要用户目视 | **待用户确认** |
| 缩放平滑度 | 需要用户体感 | **待用户确认** |
| 界面观感 | 需要用户目视 | **待用户确认** |
| 中文显示 | 换用黑体后是否正常 | **待用户确认** |

## 实测批次、产物摘要与数据位置

- `docs/data/2026-12-17-stage0-egui/memory-ab-test.md`
- `docs/data/2026-12-17-stage0-egui/README.md`

## 未验证项、原批失败与补跑、影响和后续动作

- **未验证**：本轮的三项视觉/体感改进（网格、缩放、界面）只能由用户确认。
- **未验证**：内存只测了启动稳定态，未测长时间运行与多元素场景。
- **已知局限**：内存基线 66 MB 属于 eframe + glow 的框架成本，不换框架无法消除。
- **未做**（本轮明确延后）：撤销/重做界面接线、缩放平滑动画、文字工具与中文输入法验证。
- **后续动作**：等用户对四项改进的反馈；之后补文字编辑以验证 IME，这是阶段 0 唯一未闭合的核心风险项。

## 构建、交付及发布状态

- `target/release/lineto.exe` 6.5M，未打包、未发布。
- 待提交。
