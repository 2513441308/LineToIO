# 变更记录 · 图形拖动反向吸附自由箭头端点（第一版）

- 状态：第一版已实现，自动化测试与真实 Windows GUI 验收通过；本次仅同步文档，未提交 Git
- 日期：2026-12-20
- 分支：`feat/font-picker`
- 关联设计提案：[2026-12-20-arrow-reverse-snap.md](../proposals/2026-12-20-arrow-reverse-snap.md)
- 关联架构文档：[system-architecture.md](../architecture/system-architecture.md)

## 1. 功能目标与第一版范围

拖动形状释放时，如果附近存在箭头自由端点（`ArrowEndpoint::Free`），由 Engine 在文档坐标中规划合法绑定，并将形状最终位置与箭头端点绑定作为一次原子操作提交。第一版只处理普通 Shape 的拖动释放，不修改 `ArrowEndpoint` 公共模型和 `.lto` 持久化格式，不实现拖动过程实时吸附预览、拖动箭头创建/编辑的新规则、拉伸/粘贴后自动绑定、统一连接点模型或空间索引；旧箭头创建/端点编辑吸附保持原行为。

## 2. Doc / Engine / UI 职责划分

- **Doc（`crates/doc`）**：`outline_proximity` 只提供纯文档坐标的真实轮廓最近距离查询；`boundary_point`、`arrow_points`、`valid_arrow`、`ArrowEndpoint` 和 `.lto` 格式不变。
- **Engine（`crates/engine`）**：`snap.rs` 负责候选扫描、排序、同箭头双端冲突、`Bound` 保护、轮廓/有限性/方向/`valid_arrow` 校验；`Command::TranslateShapeAndSnap` 与 `Session::execute_translate_shape_and_snap` 负责规划、临时文档应用、整体校验、一次 History 记录和正式文档替换。Engine 不依赖 UI 或屏幕坐标。
- **UI（`crates/ui`）**：`ShapeDragDraft` 只保存草稿状态；Canvas 负责输入、坐标换算、临时预览副本、锁定 zoom 和释放时一次命令提交，不调用轮廓距离或候选规划逻辑。
- **Render（`crates/render`）**：未改动，不参与绑定决策；仅消费 `arrow_points` 结果构建显示列表。

## 3. 六种形状轮廓距离支持

`crates/doc/src/outline.rs` 的 `outline_proximity(bounds, kind, point, corner_radius) -> Option<OutlineProximity>` 支持：

- `Rect`：矩形边/内部距离；
- `RoundedRect`：圆角矩形 SDF 距离（圆角半径 clamp 到 `[0, min(hx, hy)]`）；
- `Terminator`：短半轴为端帽半径的胶囊形；
- `Circle`：圆/非正方形 bounds 按椭圆语义；
- `Ellipse`：归一化最近点迭代求解（200 次上限、区间容差与残差检查）；
- `Diamond`：菱形边线段距离。

内部/边界返回 `inside = true`、`distance = 0`；外部返回有限正距离；非有限点、反向/非有限/退化 bounds、非有限半径、极端舍入不可分、迭代不收敛返回 `None`。六种形状的 Go/No-Go 解析与吸附行为由 `crates/engine/tests/reverse_snap_go_no_go.rs` 及真实 GUI 验收覆盖。

## 4. 候选排序规则

- 只考虑 `ArrowEndpoint::Free` 端点；已绑定端点不被抢占；同一端点最多绑定一个目标。
- 同一箭头两端同时命中移动目标时两端都不绑定；一端已绑定移动目标时另一端不绑定。
- 无效轮廓不成为候选；候选必须通过轮廓距离、有限性、非自连接、非零长度、`valid_arrow` 和方向不反转校验；校验失败的端点跳过绑定，不影响其他合法端点与形状平移。
- 排序：内部/边界候选优先于外部候选；多个内部/边界候选按绘制顺序最上层优先；多个外部候选按距离最近优先；距离平局按绘制顺序，最后按 `ElementId` 升序，排序确定可复现。
- 只有被拖动形状成为该自由端点的最佳候选时才绑定，因此不能越过更优的静止形状绑定较差的移动形状。

## 5. 复合命令与原子 History 提交

- 新增 `Command::TranslateShapeAndSnap { shape_id, dx, dy, snap_threshold }`，由 `Session::execute` 进入专用路径，不参与普通 `Translate` 的合并分组。
- 执行顺序：校验参数和最终 bounds → 在临时文档上应用平移 → 规划 Free 端点绑定 → 应用绑定并验证所有受影响箭头 → 通过后 `history.record(self.doc.clone())` 一次并替换正式文档。
- 整体校验失败或参数无效时，正式文档、History 和 Redo 均保持不变；有效位移但无绑定记录一次平移历史；零位移不产生命令/历史。
- 多箭头同时绑定时仍只产生一个历史步骤。

## 6. Undo / Redo 行为

一次 Undo 恢复拖动前形状位置以及所有箭头的原 `Free/Bound` 状态；一次 Redo 同时恢复最终形状位置和绑定。取消拖动不写历史、不改变 Redo；失败命令不破坏既有 Redo。既有 `History` 快照模型和 `Session::undo/redo` 清空选择行为保持不变。

## 7. ShapeDragDraft 生命周期

`crates/ui/src/shape_drag.rs` 中 `ShapeDragDraft { shape_id, original_bounds, press_doc, current_doc, locked_zoom }`：

- 选择工具命中普通 Shape 时创建，不调用 `begin_translation`，不保存正式 Document。
- 拖动帧只更新 `current_doc`；`delta()` 为当前与按下指针的文档坐标差；`preview_bounds()` 为原始 bounds 加 delta。
- 预览通过克隆正式 Document 并在副本中替换目标 Shape bounds 实现，正式 Document、History、Redo 在拖动中不变。
- 释放时先取最终指针文档坐标再 `take()` 草稿；非零位移调用一次 `TranslateShapeAndSnap`，零位移不提交；命令失败时草稿已清除。
- 预览形状、选中框和 8 个缩放控制点使用同一份 `preview_bounds()`；普通 resize 继续使用 `resizing` 草稿 bounds。
- 箭头拖动、箭头创建/端点编辑、Resize、取消/提交等已有交互路径不共用该草稿，原有行为保留。

## 8. 14 逻辑点阈值与 zoom 锁定

吸附半径常量为 `SNAP_RADIUS_POINTS = 14.0`，文档阈值 `snap_threshold() = SNAP_RADIUS_POINTS / locked_zoom`，`locked_zoom` 在拖动开始创建草稿时快照到 `CanvasView.zoom`。拖动期间 `tick_zoom` 暂停，滚轮/捏合缩放被阻止，`nudge_zoom`/`reset_zoom`/`reset_view` 直接返回；即使外部直接修改 `view.zoom`，提交仍使用 `locked_zoom` 计算阈值。释放后缩放行为恢复。

## 9. 取消操作列表

以下入口均取消当前 `ShapeDragDraft`（无草稿时无操作），不提交命令、不改变正式文档/History/Redo，后续释放不会补交旧拖动：

- Canvas：Esc、窗口失焦、`PointerGone`、拖动中 `!primary_down` 兜底、切换非选择工具、中键平移开始、Overlay 输入阻塞、文字编辑开启/文本输入阻塞。
- App 全局操作：Delete、Backspace、Undo/Redo、New、Open、无路径 Save（弹选择器前）、SaveAs（弹选择器前）、Paste（有效事件或空剪贴板回退）、SelectAll、工具切换（T/V 到选择或工具栏动作）、命令/帮助等覆盖层开启。
- 拖动中执行 Delete/Undo/Redo/New/Open/Paste 时先取消草稿再执行原操作，保留原操作语义；已有路径普通 Save 和 Copy 不取消草稿。
- 拖动中普通 V 不再被当作取消或粘贴，Ctrl+V 组合键状态在完成、普通 V 按下、其他非修饰键按下、失焦或超时后清理。

## 10. Save / SaveAs 行为

- 已有 `file_path` 的普通 Save：不取消草稿，不弹保存对话框，保存正式 Document（不包含未提交预览位移）。
- 无 `file_path` 的普通 Save：在调用原生保存对话框前取消草稿；取消选择不改变文档、路径、History；成功选择路径只保存正式 Document；对话框返回后不恢复旧草稿。
- SaveAs：无论有无路径，在调用保存对话框前取消草稿；`Action::SaveAs` 与 Ctrl+Shift+S 统一通过 `save()`/`save_with_picker()` 处理，旧快捷键分支的重复取消已移除。
- 所有入口（Ctrl+S、Ctrl+Shift+S、`Action::Save`、`Action::SaveAs`、其他直接调用 `save()` 路径）行为一致。真实 Windows 原生对话框已在 GUI 验收中实际操作；自动化测试通过注入 picker 验证调用时序，不弹原生对话框。

## 11. Ctrl+C / Ctrl+V 事件处理

- 接入真实 `egui::Event::Copy` 与 `egui::Event::Paste(String)`，并与旧 `Key::C` / `Key::V` 路径合并去重，单次真实快捷键只执行一次操作。
- 粘贴处理顺序固定为：先 `cancel_shape_drag()`，再执行内部剪贴板 `paste_clipboard()`；无效/空文本或内部剪贴板为空都不会 panic 或破坏文档。
- 剪贴板仍使用既有内部 `Vec<Element>`；`Event::Paste(String)` 的实际系统文本 payload 不解析为新元素，也不引入第二套格式；复制形状不会把内部元素格式写入系统文本剪贴板。
- **空系统剪贴板回退**：egui-winit 在剪贴板为空时会吞掉 Ctrl+V 的 V 按下事件，只留下 V 释放事件。`PasteChord` 记录 Ctrl 是否按下、当前是否普通 V 按下、本轮是否已处理 Paste，以及待匹配状态的时间戳；当 `Event::Paste` 不存在时，V 释放确认本次 Ctrl+V 先取消草稿，再最多补一次内部剪贴板粘贴；已处理 Paste 的释放不重复粘贴。
- **释放顺序修复**：正常（先释放 V 再释放 Ctrl）、反向（先释放 Ctrl 再释放 V）均能取消草稿并最多粘贴一次；Ctrl/Shift/Alt/Super 自身产生的 `Event::Key` 不会清掉待匹配状态。鼠标先释放时，因为 egui-winit 在空剪贴板下不提供 V 按下事件，只要主键释放时仍按住 Ctrl 就先取消 ShapeDragDraft，随后 V 释放再决定是否补一次内部粘贴，旧拖动不会在鼠标释放时提交。组合键状态完成后普通 V 不会被误识别，连续两次 Ctrl+V 可各自正确识别。
- Ctrl+C、Copy/Paste 去重、Save/SaveAs 与既有测试语义保持不变。

## 12. 内部剪贴板限制

项目当前仅支持应用内元素剪贴板（`Vec<Element>`），用于保存复制出的选区元素、相对布局与绑定重映射。系统剪贴板只作为 egui Copy/Paste 事件的触发来源，不写入/解析项目私有文本格式，不支持跨应用粘贴形状，也不把系统文本解析为元素。该限制沿用既有设计，第一版明确保留。

## 13. 绑定后径向解析与端点移动

箭头绑定后继续由既有 `arrow_points` / `boundary_point` 径向解析端点。拖动目标形状时，绑定端点在轮廓上的具体位置会随目标新几何变化；第一版不承诺绑定瞬间端点位置保持不变，这是提案明确接受的产品语义。但绑定候选和最终状态必须满足轮廓有效、有限非负距离、非自连接、`valid_arrow` 合法和方向不反转。

## 14. 第一版明确不支持

- 不实现拖动过程中实时吸附预览（仅释放后规划提交）。
- 不实现拖动箭头创建/端点编辑新的反向绑定规则。
- 不实现箭头端点抢占已绑定形状、粘贴后自动重绑、形状拉伸后吸附。
- 不实现统一连接点模型、空间索引（如 R-tree）、统一交互状态机、`SnapCandidate`/`SnapConfig`/`SnapResult` 公共接口定型。
- 不修改 `ArrowEndpoint`、`.lto` 持久化格式、Render 或 Engine 既有箭头验证语义。

## 15. 测试结果

- Doc：26 passed，0 failed（六种形状内部/边界/外部距离、退化与有限性、对称/平移/缩放/重复性、`boundary_point` 一致性）。
- Engine：14 单元 + 16 `reverse_snap_engine` + 10 `reverse_snap_go_no_go` = 40 passed，0 failed（候选排序/平局、多箭头绑定、双端冲突、Bound 保护、候选失败跳过、最终校验原子失败、Undo/Redo、非法参数保留 Redo、传统 Translate 分组回归、六种形状 Go/No-Go）。
- UI：126 passed，0 failed（ShapeDragDraft 预览/释放/取消、阈值与锁定 zoom、Save/SaveAs、真实 egui Copy/Paste 与空/无效/重复事件、Ctrl+V 正常/反向/鼠标先释放顺序、普通 V 与连续 Ctrl+V 状态复位、选中框与 8 个控制点预览几何、普通 resize 及既有交互）。
- 真实 Windows GUI：六种形状吸附、多箭头/候选优先级、Undo/Redo、取消路径（含空剪贴板 Ctrl+V 三种释放顺序与连续粘贴）、Save/SaveAs 真实原生对话框、滚轮缩放锁定均实测通过；形状预览、选中框、8 个控制点已实测同步。真实触控板硬件捏合未验证。

## 16. 已知数值限制

- 圆角矩形/菱形采用保守边界容差，极靠近轮廓外侧的点可能归入内部（距离 0）；常规与边界测试通过，但未严格证明所有极端舍入情况。
- 椭圆最近点求解有 200 次迭代上限和收敛检查，极端长宽比/下溢/未收敛返回 `None` 而不是近似错误距离。
- 极大坐标与极小尺寸导致 bounds 中心或尺寸舍入不可分时返回 `None`，属于保守拒绝。
- 非有限点、bounds、半径、阈值均被拒绝；无效轮廓不进入候选。以上为第一版接受并记录的数值假设，不写成已经完全证明。
