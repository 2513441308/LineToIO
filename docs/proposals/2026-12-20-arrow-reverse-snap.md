# 开发草案 · 图形拖动反向吸附自由箭头端点（第一版）

- 状态：第一版已实施，自动化测试与真实 Windows GUI 验收完成（保留原设计基线讨论与已知限制）
- 日期：2026-12-20
- 分支：`feat/font-picker`
- 基线提交：`b35119d92e333b19e57b8a9d862f13fe2b29d9e5`
- 关联架构文档：[系统架构现状](../architecture/system-architecture.md)
- 关联变更记录：[反向吸附第一版实施](../changes/2026-12-20-arrow-reverse-snap.md)
- 关联既有规格：[connectors V1/V2](2026-12-18-connectors.md)、[shape-transform](2026-12-18-shape-transform.md)、[drawing-capabilities](2026-12-18-drawing-capabilities.md)

## 目标与当前现状

用户问题：为什么只能从箭头吸附到别的图形，不能拖动图形靠近箭头后自动吸附？当前代码只能实现箭头端点向形状的单向吸附：

1. 文档模型：`crates/doc/src/element.rs` 中 `ArrowEndpoint` 为 `Free(Point)` 或 `Bound(ElementId)`；`ArrowEndpoint::translated` 只平移 `Free`，`Bound` 原样保留；`binding()` 返回绑定目标。绑定关系已随 `.lto` JSON 序列化（`crates/io/src/json.rs` 的 `write_endpoint` / `read_endpoint` 和 `arrow_bindings_survive_round_trip` 测试）。
2. 端点解析：`crates/doc/src/arrow.rs` 的 `arrow_points` 对绑定端读取形状当前几何并调用 `crates/doc/src/outline.rs::boundary_point` 求轮廓交点；**已绑定端会跟随形状移动/拉伸**，显示、边界和渲染共用同一解析结果。`boundary_point` 是**径向交点**，不是最近轮廓点。
3. 引擎命令：`crates/engine/src/command.rs` 的 `Command::Translate` 在 `crates/engine/src/session.rs` 中只平移形状/文字包围盒和箭头自由端点，不扫描其他箭头，也不会把 `Free` 改成 `Bound`。`Connect`/`AddArrow`/`SetArrowEndpoints` 才写入绑定。
4. UI 交互：`crates/ui/src/arrow_canvas.rs` 的 `ARROW_SNAP_RADIUS = 14.0` 是 egui 逻辑点；`snap_shape_at` 在创建箭头或拖动箭头端点时寻找形状（形状内部直接命中，外部检查中心与四边中点），再转成 `Bound`。**旧箭头创建和端点编辑吸附在本版保持原行为，不在本次功能中重构。** `b35119d` 基线时形状拖动在 `CanvasView` 的 `dragging` 分支每帧发送 `Command::Translate`，松手只调用 `session.end_translation()`，没有“图形释放 → 绑定自由端点”的流程；阶段 3 已改为 `ShapeDragDraft` 本地草稿 + 释放一次 `TranslateShapeAndSnap`。
5. 粘贴：`Session::paste` 只重绑选区内部箭头；指向选区外形状的 `Bound` 通过 `endpoint_position` 退化为 `Free` 快照（当前位置取形状中心）并整体偏移，不会自动重新绑定。
6. 事务现状：`Session` 只对同一元素的连续 `Command::Translate` 做拖动合并（`begin_translation`/`end_translation`），`History` 是整份 `Document` 快照；没有通用事务/批处理接口。`end_translation()` 在失焦、切换工具、撤销/重做、加载等多个退出路径上被调用，语义只是“停止合并”。
7. 几何现状：`crates/geom` 有 `Point`、`Vec2`、`Rect`、`Segment`（含 `Segment::distance_to_point`）；`lineto-doc` 有径向轮廓交点 `boundary_point`，但还没有“点到形状真实轮廓的最近距离”，引擎里也没有吸附候选查找。

本次设计评审后的基线结论：**采用方案 B（新增复合命令 `Command::TranslateShapeAndSnap` + UI 本地 `ShapeDragDraft` 草稿）**；`lineto-doc` 新增真实轮廓距离查询，`lineto-engine` 负责候选规划、绑定决策和原子修改；第一版不修改 `ArrowEndpoint` 和 `.lto` 持久化格式，接受现有径向解析造成的端点位移，但必须满足下文的产品约束和安全校验。

## 实施状态（2026-12-20 最终更新）

以下为最终实现事实，详细文件、取消路径、测试和验收证据见[变更记录](../changes/2026-12-20-arrow-reverse-snap.md)：

- **Doc**：`lineto_doc::outline_proximity` 已实现 Rect、RoundedRect、Terminator、Circle、Ellipse、Diamond 六种形状的真实轮廓最近距离查询（`crates/doc/src/outline.rs`），返回 `OutlineProximity { distance, inside }`，无效输入返回 `None`；`boundary_point`、`arrow_points`、`valid_arrow`、`ArrowEndpoint` 和 `.lto` 格式保持不变。
- **Engine**：`crates/engine/src/snap.rs` 已实现候选扫描、内部/边界与外部排序、同箭头双端冲突、`Bound` 保护、方向和合法性校验；`Command::TranslateShapeAndSnap` 与 `Session::execute_translate_shape_and_snap` 已在临时文档上完成规划、应用、整体校验后一次记录 History 并替换正式文档（`crates/engine/src/command.rs`、`session.rs`）。
- **UI**：`crates/ui/src/shape_drag.rs` 的 `ShapeDragDraft` 已接入选择工具的形状拖动：拖动期间不改正式 Document，预览使用克隆文档；释放时非零位移只提交一次 `TranslateShapeAndSnap`，阈值使用 `14.0 / locked_zoom`；拖动期间锁定 zoom；预览形状、选中框和 8 个缩放控制点统一使用 `preview_bounds()`。
- **取消与文件/剪贴板边界**：Esc、失焦、PointerGone、切换工具、中键平移、Delete、Undo/Redo、New/Open/SaveAs、无路径 Save、Paste、Overlay、文字编辑等路径均取消草稿且不写历史/不清 Redo；已有路径 Save 保留草稿并保存正式 Document；真实 egui `Event::Copy` / `Event::Paste(String)` 已接入，空剪贴板通过 Ctrl/V 组合键状态回退取消草稿，覆盖正常、反向和鼠标先释放顺序且不重复粘贴。
- **验证**：六种形状 Go/No-Go、Doc/Engine/UI 自动化测试和真实 Windows GUI 验收已完成；数值限制与第一版未支持场景见下文“已知限制与未验证项”。
- **后续项未实现**：统一连接点模型、空间索引、统一交互状态机、旧箭头吸附与新决策统一、`SnapCandidate`/`SnapConfig`/`SnapResult` 公共接口定型仍为后续评估方向，不在第一版实现。

## 第一版功能范围

| 功能 | 第一版 | 说明 |
|---|---|---|
| 拖动图形吸附自由箭头端点 | 必须 | 仅选择工具拖动单个形状，释放时一次提交 |
| 已绑定端点跟随图形 | 保留现有能力 | 由 `arrow_points`/`boundary_point` 继续负责，不改变语义 |
| 多条箭头同时吸附 | 支持 | 释放时对每个满足规则的自由端点独立判断，一次原子提交 |
| 已绑定端点抢占 | 不支持 | 已经是 `Bound` 的端点一律保持原绑定 |
| 旧箭头创建/端点编辑吸附 | 保持原行为 | 不在本版重构；仍使用既有 UI 吸附逻辑 |
| 拖动箭头反向吸附形状 | 暂不纳入 | 创建/端点编辑箭头已有吸附，本版不改 |
| 复制粘贴后自动重新绑定 | 暂不纳入 | 保留现有 `Paste` 语义 |
| 拖动过程中实时预览吸附 | 暂不纳入 | 第一版只在释放时提交，不逐帧改绑定或写历史 |
| 形状拉伸释放后自动吸附 | 暂不纳入 | 仅处理拖动平移，不扩大到 `Resize` |
| 绑定瞬间端点位置不变 | 不承诺 | 接受现有径向解析造成的端点移动，但必须通过轮廓、有限性、合法箭头和方向约束 |

## 交互和候选规则

### 阈值与坐标单位

- 吸附阈值统一为 **14 个 egui 逻辑点**（不是设备物理像素；DPI 缩放后的物理像素由 egui 统一换算）。
- 在 UI 交互边界换算为文档单位：`snap_threshold_doc = 14.0 / zoom`；引擎只接收文档单位的 `snap_threshold`，不读取 zoom 或 egui 状态。
- 形状拖动草稿期间**锁定 zoom 基准**：忽略滚轮/捏合缩放并暂停该次拖动的缩放动画推进（或保持拖动起始帧的缩放状态），保证拖动期间的预览、释放阈值和文档坐标使用同一基准。

### 场景 A：拖动图形靠近自由箭头端点

- 前置：选择工具、单个形状（`ElementKind::Shape`）被拖动；必须在按下后产生有效拖动，文字、箭头整线拖动、控制点拉伸、旧箭头端点编辑不触发本功能。
- 拖动过程中：UI 只更新本地 `ShapeDragDraft` 并绘制预览；不修改文档、不写历史、不计算吸附候选、不提交绑定。
- 释放时：
  1. 由 UI 调用一次 `Command::TranslateShapeAndSnap { shape_id, dx, dy, snap_threshold }`；不在 UI 层连续发送 `Translate` + `SetArrowEndpoints`。
  2. 对文档中所有箭头的两端逐个检查；**仅处理 `ArrowEndpoint::Free`**。`Bound` 端点跳过，即使拖动后的形状更近也不抢占、不改绑。
  3. 端点与候选形状的距离使用文档坐标的真实轮廓距离（`outline_proximity`，见下文“轮廓距离要求”），不使用包围盒中心或径向交点代替。
  4. 只有端点位于有效 `ElementKind::Shape` 的真实轮廓上/内部，或外部距离 `<= snap_threshold_doc`，才可成为候选；文字、箭头、零/负尺寸、非有限 bounds 的形状全部排除。
  5. 绑定目标只能是被拖动形状本身，且只有被拖动形状在该端点的候选排序中胜出时才允许绑定；胜出候选是其他静止形状时，本版不把端点绑定到其他形状，端点保持 `Free`。
  6. 已有 `Bound` 端点不参与候选，不因拖动其他形状而解绑或改绑。
  7. 同一端点只能有一个目标（由 `ArrowEndpoint` 枚举本身保证）。
  8. 绑定后端点变为 `ArrowEndpoint::Bound(shape_id)`；箭头另一端保持原状态。**绑定后的两端必须通过 `ElementStore::valid_arrow` 校验**，并满足下文“端点跳变的产品约束”；任一校验失败的候选端点不写入绑定。
  9. 若一次释放没有任何端点需要改变、且最终位置无变化，则不产生文档变化、不记历史、不清空重做。
- 释放完成由引擎做一次原子提交；预览草稿在命令执行前后由 UI 清理，UI 不直接修改 `Document`。

### 场景 B：多个候选图形、多条箭头与同一箭头双端

#### 候选排序（必须按以下总顺序确定性选择）

对每个待绑定自由端点，先按键区分候选类别：

1. **内部/边界候选优先于外部候选**：端点位于形状内部或边界上（有效距离 0，`inside = true`）时，只要存在内部/边界候选，就不考虑外部候选。
2. **多个内部/边界候选**：按文档绘制顺序选择最上层图形（`ElementStore::iter_rev` 中先遇到者，即最后绘制者优先）。
3. **多个外部候选**：按真实轮廓距离升序，最近者优先。
4. **平局规则**：同一类别内仍无法区分时，先按文档绘制顺序最上层优先，再按 `ElementId` 升序（`ElementId` 已实现 `Ord`）；遍历箭头按文档元素顺序进行，确保同一文档重复执行结果一致。
5. 只有排序第一的候选是**被拖动形状本身**时才生成绑定计划；否则该端点保持 `Free`。

#### 多箭头和特殊冲突

- 多条箭头：对每条箭头独立判断，多个符合条件的自由端点可在同一次命令中一起绑定到拖动形状；只要各端点均通过校验即可。
- **同一箭头两端同时命中同一目标形状**：两端均不绑定（整条箭头保持原有端点状态）。即使原先只有一端是自由端、另一端已绑定到目标形状，若自由端绑定后会与另一端绑定到同一形状，则跳过该自由端绑定，避免自连接和非法箭头。
- 已绑定端点不修改；同一形状附近已有绑定箭头继续由 `arrow_points` 跟随形状几何，不重新走候选决策。
- 单个端点候选校验失败（`valid_arrow`、轮廓点、方向约束失败）只跳过该端点的绑定，不影响其他合法端点和图形平移；若所有绑定都被跳过且位移有效，仍可只做普通平移（一步历史）。

### 端点跳变的产品约束

第一版**不承诺绑定瞬间端点位置保持不变**：因为 `ArrowEndpoint::Bound(ElementId)` 只保存形状 id，`arrow_points` 会按现有径向规则重新解析绑定端。但绑定计划必须同时满足：

1. **有效轮廓**：绑定后的端点在目标形状的有效轮廓上（使用文档几何检查，有限数，不能退化为中点/原点回退值），且端点落在目标形状边界容差内。
2. **无 NaN/Inf**：拖动后的 bounds、候选距离、`arrow_points` 解析结果和最终端点全部有限；任何非有限值直接拒绝该候选/命令。
3. **合法箭头和禁止自连接**：绑定后的完整箭头通过 `valid_arrow`；两端解析长度大于 eps，不允许同一箭头两端绑定同一形状。
4. **不允许明显错误的箭头方向反转**：对每个候选绑定，比较绑定前自由端点 `p0`、另一端点解析位置 `q` 与绑定后候选端点解析位置 `p1`；若 `p0 - q` 与 `p1 - q` 长度都大于 eps，则要求单位向量点积 `dot(normalize(p0 - q), normalize(p1 - q)) > 0`（同一半平面，箭头对该另一端点的方向不反转）；任一向量退化为零长度或点积不满足则拒绝该候选绑定。
5. **不得绕过验证**：不能通过关闭校验、放宽容差或把失败样例排除出测试来宣称完成。若阶段 3 的前置验证发现现有径向解析在常规形状/几何样例上系统性无法满足上述约束（例如必须绕过方向或轮廓校验才能绑定），**必须暂停阶段 3 实施并重新评审模型/格式**，而不是在实现中使用例外规则绕过。
6. 第一版不把端点侧边、端口或锚点写入文档，也不实时预览绑定；释放后如果视觉上端点落到形状另一侧，属于当前径向解析的已接受结果，需在验收中如实记录。

## UI 草稿职责与完整状态转换

### ShapeDragDraft 最小职责

`ShapeDragDraft` 只保存拖动所需的最小交互状态，最终实现字段如下（`crates/ui/src/shape_drag.rs`）：

```rust
// 已实现；不是文档模型的一部分
pub(super) struct ShapeDragDraft {
    pub shape_id: ElementId,
    pub original_bounds: Rect,
    pub press_doc: Point,
    pub current_doc: Point,
    pub locked_zoom: f64,
}
```

- **不保存完整 `Document`**；不负责候选/吸附计算；不直接修改 `Document`、`ArrowEndpoint`、`History` 或选择集（释放提交时由引擎命令维护现有选择语义）。
- 预览通过 `CanvasView::draw_elements` 对草稿形状 bounds 做绘制覆盖实现；释放时只计算总位移并调用一次引擎命令。
- 取消拖动通过丢弃草稿实现，不修改文档、历史和 redo；不调用可以触发快照的 `Session` 命令。
- 拖动期间锁定 zoom 基准（可由 UI 手势状态保存/冻结，不属于文档状态）；不清空或重写已有绑定。
- 只有选择工具、命中形状且未命中控制点/箭头端点、没有弹窗/文字编辑/其他草稿时才能创建草稿；任意时刻最多一个拖动草稿。

### 状态转换

| 当前状态 | 事件 | 处理 | 副作用 |
|---|---|---|---|
| `Idle` | 选择工具下拖动阈值越过、命中形状且无其他交互阻挡 | 创建 `ShapeDragDraft`，选中该形状（保持原有选择行为） | 文档/历史/绑定不变 |
| `Idle` | 单击形状、空白、控制点、箭头端点或旧箭头吸附 | 走既有路径，不创建形状拖动草稿 | 无反向吸附 |
| `DraggingShape` | 指针移动 | 更新 `current_doc`，通过 `delta()`/`preview_bounds()` 绘制预览；不执行命令 | 文档不变，不逐帧记历史 |
| `DraggingShape` | 指针回到按下点、最终 bounds 不变 | 视为无有效位移；释放时不产生命令 | 无历史、无绑定 |
| `DraggingShape` | 主按键释放，窗口仍聚焦 | 计算总位移与当前锁定 zoom 下的 `14.0 / zoom`，执行一次 `TranslateShapeAndSnap`，然后清草稿 | 有效则一步快照、移动形状并绑定合法端点；无效/无变化不记历史、不清 redo |
| `DraggingShape` | Esc | 清草稿并抑制本次按键释放前的点击/提交 | 文档不变、redo 不变 |
| `DraggingShape` | 窗口失焦、指针取消、指针丢失 | 取消并清草稿，不提交 | 文档不变、redo 不变 |
| `DraggingShape` | 切换工具、中键/空格平移、打开对话框/文件菜单、进入文字编辑、面板遮挡输入 | 先取消并清草稿，再进入其他交互 | 不提交任何绑定 |
| `DraggingShape` | Delete/Backspace、Ctrl+Z/Ctrl+Y、打开/新建/加载等全局操作 | 全局操作执行前取消草稿；画布帧处理发现形状不存在也清理草稿 | 不向已删除/已变化形状提交命令 |
| `DraggingShape` | 拖动中滚轮/捏合缩放 | 忽略缩放或保持锁定 zoom，不允许阈值/坐标基准中途变化 | 阈值一致，无绑定副作用 |
| `DraggingShape` | 释放时形状已被删除、id 无效或参数非有限 | 引擎校验失败，UI 清草稿 | 不改文档、不记历史、不清 redo |

## 事务与撤销重做设计

### 方案选择：采用复合 Command（方案 B）

已评估两种方案：

- **方案 A（未采用）**：扩展现有 `Session::Translation`，让释放时在同一 `Translation` 事务里追加绑定和回滚。未采用原因：现有 `Translation { id, recorded }` 没有起始文档快照，`end_translation()` 被失焦、切换工具、撤销、重做、加载等多处作为“停止合并”调用；把绑定提交/取消回滚塞进该状态会提高误提交、回滚和 redo 污染风险，职责不清晰，且未来扩展批处理/多选困难。
- **方案 B（采用）**：新增 `Command::TranslateShapeAndSnap`，形状拖动使用 UI 本地 `ShapeDragDraft`，释放时一次提交。优点：校验、候选规划、快照和历史都在引擎内一次完成；取消只需丢弃草稿；一次拖动天然对应一个撤销步骤；旧 `Translation` 可继续服务文字/箭头等非形状拖动，不破坏现有路径；未来可在引擎内扩展 Batch/事务或脚本化测试。
- **不采用**：UI 连续发送 `Translate` + `SetArrowEndpoints`，或 UI 直接调用 `elements_mut()` 修改绑定，均会绕过校验/历史或产生多步撤销。

### 命令数据与校验顺序

```rust
// 已实现（crates/engine/src/command.rs）
Command::TranslateShapeAndSnap {
    shape_id: ElementId,
    dx: f64,
    dy: f64,
    /// 文档坐标单位：由 UI 按 14.0 / 锁定 zoom 换算
    snap_threshold: f64,
}
```

`Session::execute` 对该命令的实现约束：

1. 非平移合并命令，先结束现有 `translation` 分组（现有其他 `Translation` 路径保持不变）。
2. 在 `history.record` 之前完成全部校验和规划（可抽成 `changes_document` 的新分支和纯函数 `plan_reverse_snap`）：
   - 形状存在且是 `ElementKind::Shape`；最终 bounds（原 bounds 平移 `dx/dy`）的所有坐标有限且宽高为正；
   - `dx`、`dy` 有限；`snap_threshold` 有限且 `>= 0.0`（负数、NaN、Inf 整体拒绝，不静默当作 0）；
   - 最终 bounds 必须与原 bounds 不同；无有效位移（含拖回原点）不执行绑定、不记历史；
   - 用最终 bounds 作为被拖动形状几何计算候选计划：只检查 `Free` 端点；按“内部/边界优先于外部、内部最上层优先、外部最近优先、绘制顺序、ElementId”选择；只有被拖动形状胜出时绑定；同一箭头两端同目标时两端均不绑；已 `Bound` 不修改；所有候选绑定通过轮廓有效、有限、`valid_arrow` 和方向反转约束后才进入计划；
   - 无任何绑定但位移有效：命令仍执行普通形状平移（一步历史）；最终无文档变化则返回 `false`，不记历史、不清 redo。
3. 校验通过后只调用一次 `History::record(self.doc.clone())`（保存拖动前的完整文档，undo 栈得到原位置与原 `Free/Bound`；按现有 `History` 语义清空 redo）。
4. 应用：先按 `dx/dy` 平移被拖动形状 bounds；再按计划将对应端点的 `Free` 替换为 `Bound(target_shape_id)`；不修改其他端点、不修改选择集（形状已在拖动开始时被选中）。
5. 不发生部分提交：所有校验在修改前完成；单个候选校验失败在计划阶段跳过，不会留下半更新绑定。

### 撤销、重做、取消和持久化流程

- **撤销**：`Session::undo()` 按现有流程结束 `translation`，把当前文档（已平移 + 已绑定）压入 redo，恢复拖动前快照（原 bounds + 原 `Free` 端点），清空选择；位置、绑定一起恢复为一步。
- **重做**：`Session::redo()` 恢复平移后 bounds 和 `Bound` 绑定，清空选择；一次重做同时恢复两者。
- **取消/异常中断**：草稿丢弃即可，文档未改动、未调用 `execute`，因此不产生历史、不改文档、不清空/污染 redo。
- **保存/加载**：不修改 `ArrowEndpoint` 和 `.lto` 格式；保存将 `Bound` 以既有 JSON 表示写入，加载后由 `arrow_points` 按当前形状几何解析。加载仍按现有 `Session::load` 清空历史和选择。
- **删除级联**：`Document::delete` 仍级联删除引用被删除形状的箭头；撤销快照可恢复形状与箭头绑定。

## 轮廓距离要求

`lineto-doc` 已提供纯文档坐标的真实轮廓距离查询（`crates/doc/src/outline.rs`）；`lineto-geom` 提供不依赖 `ShapeKind` 的基础几何原语（已有 `Segment::distance_to_point` 等，不反向依赖 `doc`）。

```rust
// 已实现；纯文档坐标 f64，不含 zoom/egui 状态
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineProximity {
    /// 到真实轮廓的非负欧氏距离；内部/边界上为 0
    pub distance: f64,
    /// 点是否在形状内部或边界上
    pub inside: bool,
}

/// 形状无效或输入非有限时返回 None
pub fn outline_proximity(
    kind: ShapeKind,
    bounds: Rect,
    corner_radius: f64,
    point: Point,
) -> Option<OutlineProximity>;
```

按形状的实现和边界要求：

- **矩形（Rect）**：内部/边界 `inside = true`、距离 0；外部取点到四条边的真实最近距离（可用 `Segment::distance_to_point`/矩形投影）。
- **圆角矩形（RoundedRect）**：使用圆角矩形有符号距离场；半径 clamp 到 `[0, min(half_w, half_h)]`；内部/边界距离 0，外部为到圆角轮廓的最短距离。
- **起止框（Terminator）**：与 `outline.rs` 现有规则一致，圆角半径取 `min(half_w, half_h)`（两端全圆），同样使用圆角矩形 SDF 求真实轮廓距离。
- **圆/椭圆（Circle / Ellipse）**：按现有渲染和 `outline.rs` 的实际椭圆轮廓（使用 bounds 半宽/半高）计算；椭圆没有简单径向距离，需稳定的最近点数值迭代（例如拉格朗日乘子牛顿迭代或分段搜索），有迭代上限、收敛容差、有限数检查；不得用 `boundary_point` 径向交点代替最近距离。圆形如果 bounds 为正方形可按解析圆处理，非正方形按椭圆轮廓处理。
- **菱形（Diamond）**：内部判断 `|x|/half_w + |y|/half_h <= 1`；到四条边真实距离取最小，内部/边界距离 0。
- 所有形状：bounds 非有限、宽/高 `<= 0` 返回 `None`（不产生 NaN 或原点点）；距离和 `inside` 必须对称、连续、可重复；轮廓点由实际几何决定，不受 `SnapCandidate.anchor` 或 UI 屏幕状态影响。

## 分层职责与接口边界

| 模块 | 负责内容（设计基线） | 明确不负责 |
|---|---|---|
| `lineto-geom` | 点到线段、基础矩形/距离原语、有限数几何计算 | 不依赖 `doc::ShapeKind`，不依赖 UI/egui |
| `lineto-doc` | `ArrowEndpoint` 绑定关系、`boundary_point`、`arrow_points`、各 `ShapeKind` 的 `outline_proximity` 真实轮廓距离 | 不加 zoom、屏幕阈值、鼠标/草稿等 UI 状态；不修改 `.lto` 格式 |
| `lineto-engine` | 候选规划、内部/边界与外部排序、绑定决策、`valid_arrow`/轮廓/方向校验、`TranslateShapeAndSnap` 原子修改、撤销重做 | 不读 egui、不转换屏幕坐标、不持有 `ShapeDragDraft` |
| `lineto-ui` | 形状拖动输入、`ShapeDragDraft` 最小状态与预览、屏幕↔文档坐标转换、锁定 zoom、在释放时把 14 逻辑点换算为 `14.0/zoom` 文档阈值并调用一次引擎命令 | 不计算候选、不直接改 `Document`/绑定、不逐帧提交命令、不保存完整文档草稿 |
| `lineto-render` | 把最终文档通过 `arrow_points` 转成显示列表 | 不参与绑定决策，不反向修改文档 |

- 旧 `arrow_canvas.rs` 的箭头创建/端点编辑吸附**保持现有行为，不在本版重构**，因此第一版可能存在“旧入口采用 UI 5 点吸附、反向吸附采用真实轮廓距离”的暂时差异；文档要如实记录，不把两套算法宣称为已统一。后续统一连接决策服务列为后续事项，不在阶段 3 扩大范围。
- 引擎内部接口已实现（`crates/engine/src/snap.rs`，crate 内可见，不进入公共 API）：

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndpointSide {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SnapBinding {
    pub arrow_id: ElementId,
    pub side: EndpointSide,
    pub target_shape_id: ElementId,
    /// 文档坐标有效距离；内部/边界为 0
    pub distance: f64,
    pub inside: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReverseSnapPlan {
    pub bindings: Vec<SnapBinding>,
    pub changed: bool,
}

/// 纯规划函数，不修改文档，供引擎命令和单测共用；参数无效返回 None
pub(crate) fn plan_reverse_snap(
    doc: &Document,
    moved_shape: ElementId,
    final_bounds: Rect,
    snap_threshold: f64,
) -> Option<ReverseSnapPlan>;
```

- `SnapCandidate`、`SnapConfig`、`SnapResult` 仍只作为未来统一决策机制的评估方向，**不作为本版必须实现的公开接口，不提前定型**；`anchor` 不写回 `.lto` 或文档。

## 验证矩阵（四层测试体系）

以下为第一版设计时确定的验证矩阵，实施后对应的自动化测试与验收结果见[变更记录](../changes/2026-12-20-arrow-reverse-snap.md)；原矩阵保留作为覆盖依据。

| 层 | 覆盖目标 | 必备用例（含边界与负面测试） |
|---|---|---|
| Geometry Tests（`lineto-geom` / `lineto-doc`） | 轮廓距离、阈值、退化输入 | 各形状内部/边界/外部点；矩形四角、圆角半径 0/最大/中间、起止框全圆端、菱形边界、圆/椭圆长宽不等；椭圆数值迭代收敛与迭代上限；距离等于阈值/略小/略大；非有限点/bounds、零宽高、负尺寸返回 `None`；距离函数与密集采样轮廓对比；既有 `boundary_point` 径向解析回归 |
| Document Tests（`lineto-doc` / `lineto-io`） | 模型、解析、序列化 | `Free`/`Bound` 端点解析；绑定端跟随移动/拉伸；`.lto` JSON 往返（不改格式版本）；`Document::delete` 级联删除箭头；`ElementStore` 绘制顺序/最上层候选与 `ElementId` 排序；`valid_arrow` 拒绝自连接、同一目标两端、零长度；文档结构不引入 egui/zoom/草稿字段 |
| Engine Tests（`lineto-engine`） | 规则、事务、撤销重做 | 自由端点在阈值内/边界/外；内部/边界优先于外部；多个内部候选取最上层；多个外部候选取最近；平局按绘制顺序和 `ElementId`；胜出非拖动形状时不绑到其他形状；多条箭头同时绑定；已 `Bound` 不修改；同一箭头双自由端同目标两端均不绑；一端已绑目标形状时自由端跳过；文字/箭头/无效形状跳过；绑定结果通过轮廓/有限性/`valid_arrow`/方向反转校验；非法参数（不存在/非形状/NaN/Inf/负阈值）、零位移/拖回原点、无候选时无变化/无历史/不清 redo；有效命令一步 undo 同时恢复位置和 `Free`，一步 redo 恢复位置和 `Bound`；取消/无效不污染 redo；保存加载与粘贴现有语义回归 |
| UI Integration Tests（`lineto-ui`） | 草稿、释放、异常中断、坐标换算 | 拖动期间文档/历史/绑定不变且只绘制预览；单击不触发；释放只发一次 `TranslateShapeAndSnap`；阈值内/外（14 逻辑点边界）；zoom 0.5/1.0/2.0 下 `14/zoom` 屏幕等价；拖动中锁定 zoom；DPI ppp 1.0/1.25/1.5 逻辑点阈值一致；Esc、失焦、指针丢失、切换工具、中键平移、对话框、文字编辑、Delete、撤销/重做、打开/新建均取消草稿且无绑定残留；删除形状后释放不提交；选择框/手柄/命中预览跟随草稿；旧箭头创建与端点编辑吸附回归；多箭头同屏与保存加载回归；真实 Release/GUI 窗口人工验收已在阶段 3 完成（触控板硬件捏合未验证） |

**Go/No-Go 与架构门禁（已执行）**：实施前已用几何/文档测试覆盖六种 `ShapeKind` 的常规几何（内部、近边界、近角点、不同宽高比、圆角），验证 `boundary_point`/`arrow_points` 解析满足“轮廓上、有限、非自连接、无方向反转”；Go/No-Go 用例保留在 `crates/engine/tests/reverse_snap_go_no_go.rs`。架构门禁继续沿用 `scripts/check-all.sh`、`scripts/check-layers.sh` 和 `scripts/check-layers-test.sh`，未引入新依赖或反向依赖。

**真实窗口验收（已完成，保留验收边界）**：已在真实 Windows GUI 验证六种形状右/左/下方向吸附、远离不误绑、目标移动后绑定保持、多箭头同时绑定、候选优先级、Undo/Redo、主要取消路径、Save/SaveAs 原生对话框、滚轮缩放锁定、形状预览/选中框/8 个控制点同步，以及空系统剪贴板下 Ctrl+V 正常/反向/鼠标先释放顺序。触控板硬件双指捏合未在本机验证；原生文件对话框通过真实窗口人工/脚本操作验证，不作为自动化无头测试。

**已知数值限制（保留设计假设，不宣称已完全证明）**：

- 圆角矩形和菱形使用保守边界容差，极靠近轮廓外侧的点可能按内部处理（距离 0）以保证边界稳定；常规与边界样例已有测试，未严格证明所有极端舍入输入。
- 椭圆最近点使用归一化迭代（200 次上限、区间容差和残差检查）；极端长宽比、下溢或未收敛时返回 `None`（不吸附），不返回近似错误距离。
- 极大坐标相对极小尺寸导致中心/尺寸舍入不可分时返回 `None`，属于保守拒绝。
- 绑定端点继续由 `boundary_point` 径向解析，绑定瞬间不承诺端点位置不变；这是第一版明确接受的产品语义。

## 保存、加载、复制粘贴兼容性

| 操作 | 设计基线与兼容性 |
|---|---|
| `.lto` 保存/加载 | 第一版**不修改 `ArrowEndpoint` 和 `.lto` 格式/版本**；`Bound` 继续写为既有 `{"bound": id}`；加载后由 `arrow_points` 解析。 |
| 保存时机 | 采用 `ShapeDragDraft` 后，拖动期间文档未变化，保存不会写入半途位置；释放提交后才写入最终位置和绑定。 |
| 撤销/重做 | 复合命令只记录一次整份快照；undo/redo 同时恢复图形位置和端点 `Free/Bound`；`Session::undo/redo` 现有清空选择行为保持不变。 |
| 复制/粘贴 | 选区内部绑定经 `Session::paste` 重映射后保持；选区外绑定按既有语义退化为 `Free`，且 `endpoint_position` 当前取形状 `bounds().center()` 而非轮廓点。第一版不自动重新绑定粘贴后的自由端点，测试按此既有行为断言并在变更记录说明。剪贴板仍为内部 `Vec<Element>`，不解析系统文本剪贴板格式。 |
| 真实 Ctrl+C / Ctrl+V 事件 | 已接入 egui `Event::Copy` / `Event::Paste(String)`，与旧 Key 路径去重；Paste 先取消 `ShapeDragDraft` 再执行内部粘贴；空系统剪贴板下通过 `PasteChord` 组合键状态在 V 释放时回退取消并最多补一次内部粘贴，覆盖正常、先释放 Ctrl、鼠标先释放和连续两次 Ctrl+V。 |
| 删除形状 | `Document::delete` 级联删除引用该形状的箭头；undo 快照恢复形状和箭头绑定。 |
| 加载异常绑定 | 现有 `json.rs` 不校验 `Bound` 目标存在；缺失目标时 `arrow_points` 返回 `None`，显示层跳过该箭头。第一版不改格式，作为既有行为记录并覆盖测试边界。 |
| 端点跳变 | 不修改模型意味着绑定后按现有径向解析显示；保存/加载、撤销/重做后解析结果一致；不承诺绑定瞬间位置不变。 |

## 实施顺序、前置条件与长期预留

1. 阶段 1（已完成）：核验仓库、提交和核心代码；证据见系统架构文档。
2. 阶段 2（已完成）：反向吸附草案与系统架构文档修订为设计基线，等待人工批准。
3. 阶段 3（已完成）：Go/No-Go 局部解析验证、`outline_proximity`、Engine 反向吸附规划与 `TranslateShapeAndSnap` 原子复合命令、UI `ShapeDragDraft` 接入、Save/SaveAs 与 Ctrl+C/V 边界修复、形状预览/选中框/控制点统一、自动化测试和真实 Windows GUI 验收均已完成。
4. 阶段 4（进行中/本次已同步）：架构文档维护与历史文档状态审计；本次更新反向吸附提案、README、架构说明并新增变更记录，其余历史文档状态仍按后续审计处理。
5. 阶段 5（待后续批次）：依赖方向、重复逻辑、UI/Engine 边界、测试与 Release 检查。

长期优化（本轮不实施，架构设计预留空间）：

| 方向 | 价值 | 优先级 | 暂不实施的约束 |
|---|---|---|---|
| 统一连接点模型 | 支持多端口、自动连接、连接预览、自动路由 | 高 | 不先改 `ArrowEndpoint` 或文件格式 |
| 空间索引 | 大量图形时避免吸附/命中全表扫描 | 中 | 当前元素规模用简单遍历；性能实测证明必要时再引入，不先上 R-tree |
| 统一交互状态机 | 降低拖动、拉伸、文字、选择、吸附之间的状态冲突 | 中 | 先保持现有 `CanvasView` 状态，阶段 3 只做必要扩展 |
| 旧箭头吸附与新决策统一 | 消除两套入口候选规则差异 | 中 | 本版保持旧箭头创建/端点编辑行为，后续单独评审 |

## 明确排除项

- 第一版不实现箭头端点抢占已绑定形状、不实现拖动箭头反向绑定新规则、不实现粘贴后自动重绑、不实现拖动过程中实时吸附预览、不实现形状拉伸后吸附；其中设计阶段“仅修订文档、不实施代码”的批次说明已被后续阶段 3 实施取代，保留在修订历史中。
- 不新增依赖、不修改 `.lto` 格式版本、不修改字体/渲染逻辑；本轮文档同步不执行 Git commit。
- 不修改 `ArrowEndpoint` 或 `.lto` 格式以保存端口/锚点；如未来要求零跳变/端口连接，另行设计并评审兼容性。
- 不重构旧箭头创建和端点编辑吸附，不引入正交接线、自动绕障、自由曲线、手动折点。
- 不将历史失败尝试（如 `fac6c67`）改写为成功记录；历史提交核验结果见系统架构文档。

## 修订历史

- 2026-12-20：依据当前代码和 `b35119d` 基线建立第一版反向吸附草案（方案比较阶段，仅文档）。
- 2026-12-20：根据设计评审报告修订为可实施设计基线：确定方案 B（`Command::TranslateShapeAndSnap` + UI `ShapeDragDraft`）；补充真实轮廓距离、内部/边界/外部候选排序与平局规则、同箭头双端冲突、端点跳变产品约束与方向校验、拖动状态转换、缩放锁定、保存/加载/复制粘贴兼容性、四层测试矩阵和 Go/No-Go 前置验证；保留方案 A 的取舍记录，不删除任何历史文档/失败尝试。本轮未修改生产/测试代码，未提交。
- 2026-12-20：阶段 3 实施完成并同步状态：Doc `outline_proximity`、Engine 规划/原子复合命令、UI `ShapeDragDraft`、Save/SaveAs 草稿取消边界、真实 Windows Ctrl+C/Ctrl+V 事件接入及空剪贴板释放顺序修复、形状预览/选中框/8 个缩放控制点统一均已完成；补齐自动化测试与真实 Windows GUI 验收。详细文件、测试命令和已知限制见 `docs/changes/2026-12-20-arrow-reverse-snap.md`。
