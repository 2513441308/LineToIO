# LineToIO

轻量、本地优先的流程图编辑器。Rust + 原生桌面，离线可用，单文件保存。

## 当前状态

阶段 0 技术验证：已有桌面画布、形状放置、选择移动、连线、缩放和平移。保存/打开、文字编辑、撤销界面接线尚未实现；桌面交互验收状态见[最新修复记录](docs/changes/2026-12-18-audit-eight-defects.md)。

- 技术路线：egui 优先（见 `docs/proposals/2026-12-16-initial-vision.md`）
- 目标平台：Windows 优先，保留跨平台能力
- 非目标：云同步、多人协作、AI 生成

## 目录结构

Workspace 多 crate，分层参照 [CADCraft](refs/rust/cadcraft)。**只有 `lineto-ui` 认识 egui**，其余 crate 可在无窗口环境下测试。

```
├── crates/
│   ├── geom/       几何基础：点、矩形、线段、距离
│   ├── doc/        文档模型：元素、存储、ID 分配（不认识 UI）
│   ├── render/     显示列表：文档 → 与后端无关的绘制指令
│   ├── io/         文件读写与导出：JSON、PNG、SVG
│   ├── engine/     编辑引擎：命令、选择、快照式撤销
│   └── ui/         egui 前端：画布视图、工具栏
├── apps/
│   └── lineto/     桌面程序入口，装配各层
├── assets/         图标、模板、示例文件
├── refs/           参考项目源码（只读，不入库）
├── docs/           proposals / changes / issues / data
├── scripts/        开发辅助脚本
├── project-development/  项目流程规范（见 AGENTS.md）
└── AGENTS.md       协作规则入口
```

依赖方向单向：`geom ← doc ← render ← engine ← ui ← apps`。
`bash scripts/check-layers.sh` 会检查这条规则，以及"只有 ui 能用 egui"的约定。

## 开发

需要 Rust 1.95+（Windows 使用 MSVC 工具链）和 Python 3.12+（流程脚本）。

```bash
bash scripts/check-all.sh                # 提交前门禁：格式化、clippy、测试、分层、docs、流程文档
cargo check                              # 编译检查
bash scripts/check-env.sh                # 环境自检
python scripts/check-docs.py             # docs 链接、命名、README、索引检查
```

## 参考项目

`refs/` 下是浅克隆的参考项目，用于翻阅实现。**只借鉴思路，不复制代码**；确需复用的先核对许可证。

| 目录 | 参考什么 |
|---|---|
| `refs/interaction/excalidraw` | 元素模型、箭头绑定、JSON 格式 |
| `refs/interaction/drawio` | 形状库、连接点、导出 |
| `refs/interaction/drawnix` | 单画布多模式、插件架构（MIT） |
| `refs/interaction/tldraw` | 拖拽手感、吸附参考线、工具状态机（非标准开源许可） |
| `refs/interaction/xyflow` | 节点连线、边重连、视口变换 |
| `refs/interaction/logicflow` | 正交路由、节点边模型 |
| `refs/interaction/flowchart-fun` | 文本生成 + 手动微调 |
| `refs/rust/egui` | 立即模式 GUI、Painter |
| `refs/rust/egui_node_graph` | 节点图编辑器完整实现 |
| `refs/rust/egui_graphs` | 图形布局与交互 |
| `refs/rust/rnote` | 无限画布渲染（GPL，只看思路） |
| `refs/rust/graphite` | 矢量编辑器架构、撤销栈 |
| `refs/rust/cadcraft` | **本项目架构蓝本**：workspace 分层、命令系统、快照式撤销、egui 隔离 |
| `refs/rust/tiny-skia` | 2D 光栅化、PNG 导出 |
| `refs/rust/resvg` | SVG 生成 |
| `refs/rust/vello` | GPU 2D 渲染（后期） |
| `refs/rust/kurbo` | 曲线与路径几何 |
| `refs/rust/parley` | 文本排版 |
| `refs/text/mermaid` | 文本描述生成图 |
| `refs/text/d2` | 声明式图表语言与布局 |

重新拉取参考项目：

```bash
bash scripts/clone-refs.sh
```

## 文档

- 产品设想与选型：[docs/proposals/2026-12-16-initial-vision.md](docs/proposals/2026-12-16-initial-vision.md)
- 文档规范：[docs/README.md](docs/README.md)
- 协作规则：[AGENTS.md](AGENTS.md)

## 许可

代码暂定 MIT OR Apache-2.0（待最终确认）。流程文档来自 project-workflow-skills，MIT，见 `LICENSE.project-workflow-skills`。
