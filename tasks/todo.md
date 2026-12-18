# 绘图体验 V1 · 实施任务与全局总账

- 状态：计划已批准，按下列任务持续实施。
- 来源：[计划](plan.md)、[已确认能力地图](../docs/proposals/2026-12-18-drawing-capabilities.md)。
- 文件清单为实现源文件上界，现有文件内测试随对应文件维护；模块就近测试优先。若实际需要跨出边界，先重拆，不偷偷扩大任务。
- 各任务统一执行红灯 → 修复 → 绿灯；提交前审查并跑 `CARGO_NET_OFFLINE=true bash scripts/check-all.sh`，构建 `cargo build --locked -p lineto`。缺证不标完成，原有 15 个 Rust 测试和 4 个分层场景继续保留。

## P01 · 新形状默认透明并独立显示文字色

- [x] 实现与定向自动验证完成；依赖：无；规格 S1/S3。
- 验收：默认 fill alpha=0；透明图形仍可选择和移动；文字色不再跟随描边变色，普通绘制样式不因选择高亮永久丢失。
- 验证：`cargo test --locked -p lineto-doc -p lineto-render`；`cargo test --locked -p lineto-ui --lib`，检查实际绘制指令及透明命中对照。
- 文件（≤5）：doc `element.rs`；UI `canvas.rs`、`canvas_tests.rs`；必要 render `display.rs`。

## P02 · 通过命令修改指定元素样式

- [x] 实现与定向自动验证完成；依赖 P01；规格 S2/S3/S4/S6。
- 验收：明确目标的 SetStyle 命令保留内容/位置/尺寸和未选对象；撤销/重做恢复样式；相同样式或缺失目标不改历史。
- 验证：`cargo test --locked -p lineto-engine`，形状与箭头分别取反例。
- 文件：engine `command.rs`、`session.rs`（测试就近）。

## P03 · 可选填充与颜色面板接通

- [x] 实现与定向自动验证完成；依赖 P02；规格 S1–S6。
- 验收：“新建样式”与“已选对象”明确区分；描边/填充/文字独立、支持无填充和自定义颜色；一次确认才写一次历史，取消不变。
- 验证：`cargo test --locked -p lineto-ui --lib`；输入帧验证控件、对象和历史，最小 640×400 界面截图另验。
- 文件：UI `app.rs`、`canvas.rs`、`lib.rs`；新增 `style_editor.rs` 及就近测试文件。

### K1 · 样式闭环

- [ ] S1–S6 各有执行证据；完整门禁与新构建通过；未选对象保护通过；缺失桌面证据单列。用户可审阅透明和填充效果。

## P04 · 合理默认比例与八点拉伸几何

- [x] 实现与定向自动验证完成；依赖 P03；规格 R1/R2/R3/R4。
- 验收：新建分别为 160×100 / 140×120 / 144×104 等规格尺寸，已有对象不被重置；八点计算固定对边/对角；最小 32、有限坐标、不翻转。
- 验证：doc/geom 的方向表和反向拖动测试；`cargo test --locked -p lineto-doc -p lineto-geom`，UI 新建比例定向回归。
- 文件：doc `element.rs`；UI `canvas.rs`、`canvas_tests.rs`；必要新增 geom 尺寸辅助及 `lib.rs`，总计≤5。

## P05 · 尺寸最终提交与历史契约

- [x] 实现与定向自动验证完成；依赖 P04；规格 R2/R4/R5/R6。
- 验收：Resize 只接受合法形状和有限正尺寸；一次完成只记录一次快照；重复值、空操作拒绝且保留重做，样式/文字不变。
- 验证：`cargo test --locked -p lineto-engine`，直接命令与拒绝路径。
- 文件：engine `command.rs`、`session.rs`（测试就近）。

## P06 · 控制点交互与可取消预览

- [x] 实现与定向自动验证完成；依赖 P05；规格 R1–R7。
- 验收：八点固定屏幕尺寸及方向光标；拖动临时文档视图预览，正常释放提交一次、Escape 恢复；中键/空格/失焦/工具切换不串操作，连线预览随临时边界。
- 验证：`cargo test --locked -p lineto-ui --lib`，八点×缩放代表值、205帧、取消/无效对照；原移动/平移测试保留。
- 文件：UI `canvas.rs`、`canvas_tests.rs`；新增 `resize.rs` 及必要就近测试，合计≤4。

### K2 · 尺寸编辑闭环

- [ ] R1–R7 核对；样式不回退；一次拉伸/移动历史独立，构建门禁通过。实际鼠标手感与 DPI 缺证单列。

## P07 · 独立文字模型及所有消费分支

- [x] 实现与定向自动验证完成；依赖 P06；规格 T1/T5/T6（模型层）。
- 验收：ElementKind::Text 为独立类型，不伪装形状；总边界、Display、命中、移动、删除接通；文字被连接端点验证拒绝。尚未开放新建工具是允许的中间态。
- 验证：`cargo test --locked -p lineto-doc -p lineto-engine -p lineto-render -p lineto-ui`，预设模型对象测试，不声称用户入口完成。
- 文件恰5：doc `element.rs`、`store.rs`；engine `session.rs`；render `display.rs`；UI `canvas.rs`，测试在对应模块内。

## P08 · 文字新建和修改命令

- [x] 实现与定向自动验证完成；依赖 P07；规格 T1/T2/T3/T5。
- 验收：AddText 和 SetText 适用于合法目标；新建非空、相同文字不记历史；独立文字/形状文字撤销重做正确且未选对象不变。
- 验证：`cargo test --locked -p lineto-engine`，多行中文样本、缺失/错误类型目标对照。
- 文件：engine `command.rs`、`session.rs`。

## P09 · 文字工具与原生多行编辑

- [x] 实现与定向自动验证完成；依赖 P08；规格 T1–T6。
- 验收：T/双击打开稳定目标草稿；Enter 换行、Ctrl+Enter/完成确认、Escape/取消恢复，失焦保留；文字独立颜色/换行/对齐生效，编辑时画布不抢键。
- 验证：`cargo test --locked -p lineto-ui --lib`，真实 TextEdit 输入帧与草稿状态；字体加载和中文 glyph 检查，IME 真机在 K3/D4 单列。
- 文件恰5：UI `toolbar.rs`、`app.rs`、`canvas.rs`；新增 `text_editor.rs`、`fonts.rs`，由现有模块注册，测试就近。

### K3 · 文本闭环

- [ ] T1–T6 检查；英文/中文/多行/取消/重做均有分层证据；真实中文 IME 未执行时不得标整体通过；检查样式与拉伸仍正常。

## P10 · 五种形状真实轮廓求交

- [x] 实现与定向自动验证完成；依赖 P06；规格 C1/C2/C6（几何层）。
- 验收：矩形、圆角矩形、菱形、椭圆、起止框有同一个纯文档坐标接口；上下左右斜向的点在真实轮廓；同中心/过短返回确定有限结果。
- 验证：`cargo test --locked -p lineto-doc -p lineto-geom`，从独立轮廓方程检验结果，不用同一函数自证；不声称绕障。
- 文件：doc 新增 `outline.rs`、`lib.rs`、`element.rs`；必要 geom `point.rs`，合计≤4。

## P11 · 正式箭头端点统一接入

- [x] 实现与定向自动验证完成；依赖 P09/P10；规格 C1/C2/C3/C5/C6。
- 验收：Store 的实际端点同时用于 Display、总边界、命中；移动/拉伸后重算不固定左右锚点；颜色及删除/撤销不回退，文字不能连接。
- 验证：`cargo test --locked -p lineto-doc -p lineto-engine -p lineto-render -p lineto-ui`，椭圆→菱形上下与逆方向为必测。
- 文件≤5：doc `store.rs`；engine `session.rs`；render `display.rs`；UI `canvas.rs`、`canvas_tests.rs`。

## P12 · 完整连线预览及收尾

- [x] 实现与定向自动验证完成；依赖 P11；规格 C1–C6/S4。
- 验收：拖动显示线与箭头并高亮合法目标，预览和正式端点同源；合法释放仅一条连接；空白/自连/文字/箭头/失焦/取消无副作用。
- 验证：`cargo test --locked -p lineto-ui --lib`，快拖、释放、取消和颜色绘制断言；命中与画面端点比对。
- 文件：UI `canvas.rs`、`canvas_tests.rs`；必要新增 `connection_preview.rs` 及就近测试，合计≤4。

### K4 · 箭头闭环

- [ ] C1–C6 检查；预览/正式/命中/边界一致；删除和重做不悬空；检查透明、文字、尺寸旧能力未回退，门禁和构建通过。

## P13 · 项目诊断启动入口

- [ ] 未完成；依赖 P12（实现可提前做，不改产品顺序）；规格 D1。
- 验收：记录 exe 路径/摘要/PID/日志/真实退出码；仅查自己的 Windows 窗口，区分就绪、提前退出、存活但未就绪；不激活窗口、不杀用户进程。
- 验证：隔离进程回归正常/非零/缺失 exe/无窗口超时，然后 `python -I scripts/run-desktop.py` 检查当前新构建；失败读日志，不猜原因。
- 文件：新增 `scripts/run-desktop.py`、`scripts/run-desktop-tests.py`；`README.md`，合计3。使用标准库，不安装桌面控制框架。

## P14 · 独立全局用户效果验收与记录

- [ ] 未完成；依赖 P01–P13；规格 D1–D6 及全部 S/R/T/C 编号。
- 验收：新建透明 → 可选填充 → 八点拉伸 → 中文编辑 → 上下/逆向箭头 → 移动 → 撤销重做混合链路；读回目标和未选对象；核对实际新窗口与文件摘要。
- 验证：`CARGO_NET_OFFLINE=true bash scripts/check-all.sh`、`cargo build --locked -p lineto`、项目诊断入口；只捕获本窗口并实际看截图。真实 IME/前台手势需用户授权，未取得则保留 D4 等待验，不冒充全局完成。
- 文件：新建当批 `docs/changes/` 记录及该目录 README、`docs/README.md`、本任务清单、`tasks/plan.md`，合计≤5；若发现产品问题，重开所属 P 任务而非往文档批次混入代码。

### K5 · 完整交付复核

- [ ] 每个规格编号均可追到测试或明确待验，不按测试数量推算总体完成。
- [ ] 真实窗口身份、临时日志、图像和输入证据边界明确；原有用户进程/数据未被破坏。
- [ ] 锁文件及依赖未变化，未跳过断言或新增压制；无临时文件入暂存。
- [ ] 逐次提交和两次一推回执齐全，工作区归属清楚，未强推或擅自安装钩子。
