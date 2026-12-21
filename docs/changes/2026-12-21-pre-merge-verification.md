# 合入前验收 · 字体面板与反向吸附

- 日期：2026-12-21
- 产品候选：`feat/font-picker@1ffc581f4c14e15f6139bb342f61f2d6aeccd216`；对照：`main@033f837caf129ff9d0edfbd18a5d349ba5b4f18f`。
- 依据：[绘图 V1 总账](../../tasks/todo.md)、[反向吸附第一版提案](../proposals/2026-12-20-arrow-reverse-snap.md)、[桌面验收规格](../proposals/2026-12-18-desktop-verification.md)。本批只整理证据与核验候选，不改产品代码、锁文件或文件格式，不发布、不创建 PR、不合并。前台输入须单独授权。

## 已有证据：可复用，但不等于本轮重测

- `a1b0976`：修复字体候选开合反向撑宽面板；已有 Release 窗口开合记录，没有布局告警。见[变更记录](2026-12-20-font-list-width-feedback.md)。`b35119d`：修复内联降级粗体错位；已有黑体 24px 居中实机像素对照及编辑/成品离屏矩阵，未覆盖超高文字、高 DPI 的完整实机操作。见[变更记录](2026-12-20-inline-bold-overlap-edit-origin.md)。
- `522b151` / `1ffc581`：六种形状释放时反向吸附、草稿不写文档、移动与绑定一次撤销/重做、空剪贴板 Ctrl+V 的释放顺序、选框/八个控制点跟随预览；[实施记录](2026-12-20-arrow-reverse-snap.md)记载 Doc 26、Engine 40、UI 126 项通过及 Windows 原生 Save/SaveAs 对话框等实测。不能据此关闭「重新打开 → 框选」或真实触控板捏合。
- `main@033f837`：[保存/打开与复制粘贴、框选记录](2026-12-18-save-open-clipboard.md)已有文件往返、粘贴重映射和框选几何证据；当时未实测文件对话框和桌面框选。保存对话框已有上述后续实测，但原生打开及重新打开后的框选仍缺证。

## 本轮验收结果

| 检查 | 命令或证据 | 结果 |
|---|---|---|
| 分层方向 | `bash scripts/check-layers-test.sh`、`bash scripts/check-layers.sh` | 四个门禁场景通过，实际 workspace 0 处分层问题 |
| UI / Engine / Doc 边界 | `crates/ui/src/canvas.rs` 发出 `TranslateShapeAndSnap`，`crates/engine/src/session.rs` 调用 `snap.rs`，`snap.rs` 使用 `lineto_doc::outline_proximity` | 静态核对通过：UI 管输入、草稿、坐标和预览，Engine 管候选/原子提交，Doc 管轮廓距离，Render 不选候选。普通箭头创建/端点编辑仍走原有吸附，未宣称与反向吸附统一 |
| 文件往返 | `cargo test --locked -p lineto-io --test file_round_trip` | 2 通过，0 失败；不含原生对话框 |
| Engine 反向吸附 | `cargo test --locked -p lineto-engine --test reverse_snap_engine --test reverse_snap_go_no_go` | 16 + 10 通过，0 失败 |
| UI 定向回归 | `cargo test --locked -p lineto-ui --lib <筛选项>`，见下方 | 6 通过，0 失败；为离屏验证，不含实际系统 IME、DPI 切换或鼠标输入 |
| Windows Release | `cargo build --locked --release -p lineto` | 成功，Rust `1.100.0`/`x86_64-pc-windows-msvc`；`lineto-ui` 8 条未使用代码相关编译警告，工作区 `repository` 字段另有未使用提示 |
| 文档和格式 | `cargo fmt --all --check`、`python -I scripts/check-docs.py`、`python -I project-development/scripts/check_skill.py` | 格式通过；63 个 Markdown、59 项流程技能，均 0 问题 |
| 原生诊断 D1 | 经确认使用仓库忽略的 `.tmp`；项目 `scripts/run-desktop.py` 的 `probe` 启动候选，日志和 JSON 在 `.tmp/acceptance-1ffc581-13ysyjvx/` | 通过启动身份核验：PID `31600`，进程映像与候选路径和摘要一致，窗口 `1100×720`、响应正常，启动日志为空；未完成可见截图检查 |
| Windows 前台交互 D2–D6 与文件链路 | 窗口恢复后核对 Win32 前台、命中归属、实际 DPI 和键盘布局 | 受阻：恢复后可查到窗口矩形，未能安全取得焦点；临时将测试窗口置顶再点击的调用被工具自动模式拦截，未执行。未输入 IME、未操作文件对话框、未框选。本机只有一个显示器，窗口为 96 DPI，不能作为高 DPI 实测 |

- UI 筛选项：`ctrl_v_release_order_variants_cancel_drag_and_paste_once`、`shape_drag_preview_selection_border_and_eight_handles_follow_preview_bounds`、`overflowing_`（2 项）、`chrome_text_uses_readable_sizes_at_native_dpi_without_changing_document_text`、`font_list_open_close_keeps_panel_within_allocated_width_for_all_families_and_sizes`。Rust 检查均用 `CARGO_NET_OFFLINE=true`；本轮没有重跑全工作区回归。
- 产物：`target/release/lineto.exe`，7,644,672 字节，SHA-256 `34a2162fab2de65c2b50133ce524918a94712568d9433e0381637e501b850a40`。磁盘产物与实际进程已对齐。续测时确认仍是该候选进程和窗口，再进行 UI 操作；若进程结束，用同摘要候选重新启动。
- 归档：本批桌面验收未结束，未安装钩子、未建立自动提交完成清单，也未提交或推送。

## P14 / K1–K5 验收矩阵

| 编号 | 已有证据入口 | 当前仍需确认的结果 |
|---|---|---|
| K1 · S1–S6 | [样式规格](../proposals/2026-12-18-shape-style.md)、总账 P01–P03/Q12；透明形状命中、浮层打开后应用填充、新建默认值不改旧对象的 UI 回归 | D2：真实窗口中新建形状可看见网格，设填充再取消并读回目标；确认样式、历史和未选对象保持契约 |
| K2 · R1–R7 | [拉伸规格](../proposals/2026-12-18-shape-transform.md)、总账 P04–P06；八点拉伸、历史与连接预览 UI 回归 | D3：三类形状拉伸后移动；跨对边不掉尺寸、不换目标；高 DPI、不同缩放下手柄稳定，连接不留在旧位置 |
| K3 · T1–T6 | [文字规格](../proposals/2026-12-18-text-editing.md)、总账 P07–P09/Q11；内联编辑提交、字体面板、编辑/成品像素矩阵 | D4：实机对独立文字和形状文字分别组字、确认、取消；IME 确认不得提交对象或触发画布命令。高 DPI 下验证候选字体和超高多行文字，确认编辑/成品均可见且无重叠 |
| K4 · C1–C6 | [连线规格](../proposals/2026-12-18-connectors.md)、总账 P10–P12；原连线预览/命中回归和六种形状反向吸附 Windows 记录 | D5：用当前候选验证椭圆↔菱形上下双向拖出连线，预览和成品都贴轮廓、方向正确；在混合场景确认移/拉/删、撤销/重做后不悬空 |
| K5 · D1–D6 / P14 | [桌面规格](../proposals/2026-12-18-desktop-verification.md)、P13 诊断入口与历史窗口记录；文件往返和独立的吸附/保存证据 | D1 启动身份已核对，可见截图仍待验。用同一候选做 D2–D6 混合链路；D6 每动作一步且未选对象不变。另做「新建 → 保存到测试文件 → 重新打开 → 框选」，读回对象、样式和连接，核对框内/框外选择。不关闭未覆盖编号 |

触控板捏合、窄窗浮层观感和字体全加载内存须分别记录其验证状态；内存结论需同口径实测。实时吸附预览、统一连接点、空间索引、统一交互状态机均不在本批范围内。

## PR 草稿（未创建）

**标题：** 完善字体属性面板与形状拖动反向吸附

**目标：** 从 `feat/font-picker` 合入 `main`，使字体可在属性面板预览和应用，避免浮层干扰提交、内联粗体重叠及候选开合撑宽；拖动形状靠近自由箭头端点时，在释放动作中原子移动和绑定，撤销/重做保持一步。

**变更：** 加入 11 种字体与字重、按需加载及分组工具栏；接入六种真实轮廓反向吸附、拖动草稿和统一控制点预览；修复 Save/SaveAs 与 Ctrl+C/V 边界。反向吸附不改变 `.lto` 格式和旧箭头创建/端点编辑规则；字体字段保持旧文件可读。

**评审重点：** 检查草稿取消不改文档或清空 Redo、候选失败不破坏既有绑定、Ctrl+V 任一已覆盖释放顺序最多粘贴一次、属性入口不修改未选对象。当前仅完成上述静态边界核对，不替代对完整分支差异的代码评审。

**验收与风险：** 根据上表列明现有及本轮证据，原生 IME、高 DPI/超高文字、打开/框选及混合场景没有当前候选实测证据；在补齐或明确接受剩余风险前不提请合入。若候选变化，重新核对受影响证据。

🤖 Generated with [Claude Code](https://claude.com/claude-code)
