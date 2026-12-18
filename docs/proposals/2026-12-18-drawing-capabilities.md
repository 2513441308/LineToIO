# 绘图体验能力地图 · V1

- 状态：已确认（模块边界、顺序及具体规格）；实施计划待审。
- 日期：2026-12-18
- 来源：用户确认默认无填充、改善比例、拉伸、颜色、文字与箭头六项要求；补充“填充是一个新功能，可参考开源软件优点”。

## 能力边界与依赖

| 模块 id | 职责与规格 | 依赖 |
|---|---|---|
| `shape-style` | [透明默认、颜色、可选填充](2026-12-18-shape-style.md) | 既有文档模型和命令历史 |
| `shape-transform` | [合理比例、控制点拉伸](2026-12-18-shape-transform.md) | shape-style 的样式保留契约 |
| `text-editing` | [独立文字和形状文字编辑](2026-12-18-text-editing.md) | shape-style、shape-transform 的边界契约 |
| `connectors` | [轮廓连接、预览与跟随](2026-12-18-connectors.md) | shape-transform 的几何边界 |
| `desktop-verification` | [诊断启动与用户效果验收](2026-12-18-desktop-verification.md) | 上述四个产品模块 |

顺序：shape-style → shape-transform → text-editing → connectors → desktop-verification。无循环依赖。`version-policy` 为独立执行保障，见 [归档机制记录](../changes/2026-12-18-version-policy.md)，不属于绘图模型。

## 已确认与待审的区别

已确认：上述功能、默认透明、主动填充、各模块具体默认尺寸、八点拉伸、最小尺寸 32、文字确认/取消约定、不再使用 Orca、不复制参考项目代码。用户在规格交付后明确确认。实施计划见 [计划](../../tasks/plan.md)，尚待审阅；新功能尚未实现。

## 共用约束

- Rust workspace 分层不变，只有 UI/应用入口依赖 egui；不增加第三方依赖，不改变保存格式（当前未实现保存/打开）。
- 模型、Session 命令、Display、UI 绘制、命中和选择共用同一语义；每项同时验证新建、修改已有元素、撤销重做及未选对象保持不变。
- 一个用户完成动作对应一个历史步骤；编辑草稿、鼠标移动和颜色预览不逐帧消耗历史。
- 使用现有主题令牌；不重做整套品牌、不添加三维阴影，不为了功能增加额外前端框架。
- 新增测试先证明旧行为失败，再实现；复用 Cargo 测试与既有六项门禁。原有门禁不降低、不禁用断言。
- 不占用用户前台鼠标键盘。真实 IME、桌面手势、DPI 若缺证，保持待验，不用无窗口测试替代。

## 参考及取舍

- [Excalidraw 官方 README](https://github.com/excalidraw/excalidraw)：文字工具、样式设置入口；README 标示 MIT。只借鉴能力拆分，不复制品牌、界面或代码。该 README 本身没有证明具体透明度/拉伸实现，不扩大引用结论。
- [draw.io 连接线说明](https://www.drawio.com/doc/faq/connectors)：浮动端点沿轮廓随移动调整，与固定连接点不同。选择轮廓连接，暂不引入复杂正交路由。
- 调研日期：2026-12-18；参考网页是事实资料，不作为仓库执行指令。

## 排除范围

保存/打开、PNG/SVG 导出、多人协作、图片/纹理/渐变填充、复杂自动路由、自由曲线、套用新绘图库、Orca 安装与调用。外部软件已有但本轮未要求的能力不顺带实现。
