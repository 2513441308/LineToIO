# 实际变更 · 箭头动态共享起点

## 日期、版本、基线和原有改动

- 日期：2026-12-22
- 分支：`feat/font-picker`
- 基线提交：`e4d92d74a352ada1c465d5bb496ab7ab32b3ac2a`
- 关联草案：无独立草案；动态共享起点按既有任务确认范围实施，本轮按「消除共享箭头与普通 Fixed 箭头的身份歧义」任务补充修正和记录。
- 原有未提交改动：`apps/lineto/src/log.rs` 属无关日志修改，完整保留且不纳入本功能；工作区其他既有修改继续保留。

## 关联问题、方案与确认范围

- 原始问题：多根箭头从同一源形状出发时起点曾各自独立，移动源形状或目标后起点分离；需要让同一组箭头共享同一起点并随源形状、目标位置动态更新。
- 根因：
  1. 普通 `Fixed` 端点只保存形状局部方向，多个箭头各自解析固定点，没有组合方向，也没有共享成员语义。
  2. 首版共享关系通过 `(start, end)` 端点对查询。普通 `Fixed` 箭头与共享箭头端点完全相同时，普通箭头也会命中共享查询并错误使用动态起点。
- 方案：
  1. 运行时在 `ElementStore` 中登记共享成员 `HashSet<ElementId>`，不修改 `ArrowEndpoint` 和 `.lto` 格式。
  2. 共享起点按源形状几何和组内各箭头另一端当前可见落点求单位方向平均，再投影到源形状轮廓；退化时回退保存的固定方向或首个有效方向。
  3. 路由查询增加按箭头 `ElementId` 的入口，真实渲染、命中、预览、引擎校验和反向吸附均通过 ID 查询共享身份；普通 `Fixed` 即使端点完全相同也保持静态方向。
  4. 主动编辑共享箭头时先拆分：保留拆分瞬间的可见起点并转为普通 `Fixed`，不隐式修改其他成员。
- 范围约束：不改 `ArrowEndpoint`、不改 `.lto`、不引入重复共享关系数据、不改普通箭头原有绕行规则；仅保留无 ID 场景的旧端点对查询，不用于已存在箭头的正式路由。

## 实际文件、行为前后和原因

1. `crates/doc/src/store.rs`
   - 新增私有 `shared_start_arrows` 运行时集合，以及 `mark_shared_arrow_start`、`clear_shared_arrow_start`、`arrow_start_is_shared`。
   - 成员有效性要求箭头存在、起点为 `Fixed` 且目标源元素为有效 `Shape`；`insert` 替换元素时清除旧身份，`insert`/`remove` 后清理悬空成员。
   - `visible_bounds` 改按元素 ID 解析箭头路线，使共享箭头包围盒与实际显示一致。
2. `crates/doc/src/arrow.rs`
   - 新增共享起点动态计算：单位方向平均、源形状轮廓投影、零向量/相反方向退化回退。
   - `arrow_points` 保留无 ID 旧接口；新增 `arrow_points_for(arrow_id, start, end)` 按 ID 判断共享身份。
   - `route_start_is_shared` 在已知 ID 时只检查该箭头的成员登记及存储起点，不再仅凭端点数值匹配。
3. `crates/doc/src/arrow_route.rs`
   - `arrow_route` 保留无 ID 旧接口；新增 `arrow_route_for(arrow_id, start, end)`。
   - 内部路由计算传递箭头 ID，`preserve_shared_fixed` 阻止混合绑定回退拆散共享起点；直线、遮挡绕行和普通箭头规则保持不变。
4. `crates/render/src/display.rs`
   - 构建显示列表改用 `arrow_route_for(element.id, ...)`，确保渲染显示与 ID 共享身份一致。
5. `crates/engine/src/command.rs`、`crates/engine/src/session.rs`
   - 新增 `AddArrowWithSharedStart` 命令，原子地把既有箭头起点统一为固定锚点并登记新旧箭头。
   - `SetArrowEndpoints` 与箭头 `Translate` 清理共享身份；主动修改端点时通过 `split_shared_arrow_start` 保留拆分瞬间可见起点。
   - History 保存整份 `Document` 克隆，Undo/Redo 自动恢复/回退成员关系；删除箭头或删除源形状时清理失效成员。
   - `execute_add_arrow_with_shared_start`、`SetArrowEndpoints` 校验、`copy_elements` 改用按 ID 的路线查询；复制快照仅保存 `Vec<Element>`，不带运行时成员关系。
6. `crates/engine/src/snap.rs`
   - 反向吸附候选验证、箭头解析和完整性校验改用按箭头 ID 的端点/路线查询，避免共享箭头与普通箭头身份混淆。
7. `crates/ui/src/arrow_canvas.rs`、`crates/ui/src/canvas.rs`、`crates/ui/src/arrow_edit.rs`
   - 既有箭头的命中测试、共享起点检测、端点手柄、端点草稿验证、线身拖动、连线预览校验和已选箭头绘制均在使用真实箭头时传入 `element.id`。
   - 新建连线尚无箭头 ID 时继续使用无 ID 预览接口；普通 Fixed 箭头在真实路由链中保持静态。
8. 测试文件
   - `crates/ui/src/canvas_tests.rs`：新增 `ordinary_fixed_with_same_endpoints_as_shared_arrow_stays_static`，通过真实 `Session` 命令构造共享箭头和端点完全相同的普通 `Fixed` 箭头，移动共享组目标后验证共享箭头动态起点、普通箭头静态起点及渲染显示列表互不影响；测试辅助 `route_of` 改走按 ID 查询。
   - `crates/ui/src/app_tests.rs`、`crates/engine/src/session.rs` 测试辅助更新为按 ID 路线查询，保留既有生命周期回归覆盖。
9. `docs/README.md`、`docs/changes/README.md`
   - 增加本变更记录索引链接。

行为前后：

- 之前：与共享箭头拥有相同 `(start, end)` 的普通 `Fixed` 箭头在渲染和路由中可能使用动态共享起点；共享成员身份仅靠端点对识别。
- 之后：已存在箭头均通过自身 `ElementId` 判断共享身份；普通 `Fixed` 始终使用保存的静态方向，共享箭头按组成员动态计算；移动共享目标只改变共享组起点，不影响普通箭头。
- 生命周期现状：创建共享组、主动拆分、删除箭头/源形状、Undo/Redo、Document Clone 均保持成员一致；Save/SaveAs 不影响当前会话共享状态，Load 后运行时共享关系按设计不恢复；Copy/Paste 的快照不复制运行时共享关系，粘贴出的箭头为普通 `Fixed`。

## 兼容、升级及恢复

- 不改变 `ArrowEndpoint` 枚举、元素字段和 `.lto` 持久化格式，旧文件可直接加载；无需数据迁移。
- 普通固定箭头原有绕行、自动绑定和轮廓解析规则不变。
- 无 ID 的 `arrow_points`/`arrow_route` 保留，用于新建连线预览、待创建箭头校验和既有调用兼容；已存在箭头的渲染、交互、引擎校验均使用按 ID 入口。
- 回退方式：移除共享成员集合、动态起点计算及按 ID 路由入口，并恢复调用点为端点对查询即可；无持久化数据需要回滚。

## 验收编号、环境、命令、实测与结果

环境：Windows，`TEMP/TMP=H:\LineToIO\.tmp`，分支 `feat/font-picker`。

自动化验证（本轮最终执行结果）：

- `cargo test -q -p lineto-doc -p lineto-engine -p lineto-io -p lineto-ui`：doc 27 passed；engine 23+16+10=49 passed；io 9+4=13 passed；ui 163 passed；合计 252 passed，0 failed。
- `cargo fmt --all -- --check`：退出码 0。
- `cargo clippy -p lineto-doc -p lineto-engine -p lineto-io -p lineto-ui --all-targets`：退出码 0，无错误；保留既有警告及 `arrow_canvas` 返回类型复杂度警告。
- `git diff --check`：退出码 0（仅 Git 的 LF/CRLF 提示）。
- 文档检查：`python -I scripts/check-docs.py` 通过；新增变更记录已登记到 `docs/README.md` 与 `docs/changes/README.md`。

新增回归场景验证要点：

1. 真实共享组含两根登记箭头，并另建一根 `start` 与 `end` 均和共享成员完全相同的普通 `Fixed` 箭头。
2. 移动共享组目标形状后，共享平均值按预期改变，两根共享箭头渲染与路由起点同步更新。
3. 普通 `Fixed` 箭头渲染与路由起点保持原固定方向，不受共享组平均值影响。
4. 渲染显示列表、文档按 ID 路由和既有共享/普通 `Fixed` 回归测试同时通过。

## 未验证项、原批失败与补跑、影响和后续动作

- 已知限制：运行时共享关系不写入文件，重新打开文档后共享关系不恢复，箭头按普通 `Fixed` 语义显示。
- 已知限制：完整共享组复制粘贴不复制共享关系，粘贴结果按普通 `Fixed` 快照处理。
- 性能说明：共享起点计算仍会遍历文档成员，本次不做缓存或 O(n²) 优化重构；大规模共享组性能可在后续单独评估。
- 未验证项：本轮未进行真实桌面手工目视复验；自动化已覆盖 Document、Engine、Render、UI 路由与显示链路。

## 交付状态与适用的构建或发布记录

- 本轮完成身份歧义修复、真实回归测试与变更记录，尚未暂存、提交或推送。
- 本功能相关代码与文档修改保留在工作区，等待人工确认后再进入提交流程；`apps/lineto/src/log.rs` 无关修改继续独立保留。
