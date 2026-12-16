# refs 参考项目索引

浅克隆（`--depth 1`）只读参考，**不入版本库**。重新拉取：`bash scripts/clone-refs.sh`。

## 借鉴原则

1. 只借鉴交互模式、数据结构、算法思路；不复制代码。
2. 确需复用代码时，逐文件核对许可证并保留版权声明。
3. GPL 项目（rnote）只读思路，不复制代码。
4. tldraw 使用自定义许可，不能当作标准开源项目对待。

## 清单

| 目录 | 上游 | 许可证（以仓库 LICENSE 为准） | 重点看什么 |
|---|---|---|---|
| `interaction/excalidraw` | excalidraw/excalidraw | MIT | 元素模型 `element/types.ts`、箭头绑定、文件格式 |
| `interaction/drawio` | jgraph/drawio | Apache-2.0 | 形状库、连接点、导出 |
| `interaction/drawnix` | plait-board/drawnix | MIT | 单画布多模式、插件架构 |
| `interaction/tldraw` | tldraw/tldraw | tldraw license | 拖拽手感、吸附、工具状态机 |
| `interaction/xyflow` | xyflow/xyflow | MIT | 连接点、边重连、视口变换 |
| `interaction/logicflow` | didi/LogicFlow | Apache-2.0 | 正交路由、节点边模型 |
| `interaction/flowchart-fun` | tone-row/flowchart-fun | 待核 | 文本生成 + 手动微调 |
| `rust/egui` | emilk/egui | MIT OR Apache-2.0 | Painter、输入处理、面板布局 |
| `rust/egui_node_graph` | setzer22/egui_node_graph | 待核 | 节点、端口、拖拽连线完整实现 |
| `rust/egui_graphs` | blitzarx1/egui_graphs | 待核 | 图形布局与交互 |
| `rust/rnote` | flxzt/rnote | GPL-3.0 | 无限画布渲染（只看思路） |
| `rust/graphite` | GraphiteEditor/Graphite | Apache-2.0 | 编辑器架构、撤销栈 |
| `rust/tiny-skia` | RazrFalcon/tiny-skia | BSD-3-Clause | 2D 光栅化、PNG 导出 |
| `rust/resvg` | linebender/resvg | MPL-2.0 | SVG 生成 |
| `rust/vello` | linebender/vello | Apache-2.0 OR MIT | GPU 2D 渲染（后期） |
| `rust/kurbo` | linebender/kurbo | Apache-2.0 OR MIT | 路径与曲线几何 |
| `rust/parley` | linebender/parley | Apache-2.0 OR MIT | 文本排版 |
| `text/mermaid` | mermaid-js/mermaid | MIT | 文本描述解析与布局 |
| `text/d2` | terrastruct/d2 | MPL-2.0 | 声明式语法、布局引擎 |
