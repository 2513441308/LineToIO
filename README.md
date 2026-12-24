# LineToIO

轻量、本地优先的流程图编辑器。Rust + 原生桌面，离线可用，单文件保存。

## 当前状态

阶段 0 技术验证：已有桌面画布、形状放置、选择移动、连线、缩放和平移。已增加透明默认/可选填充、独立颜色、八点拉伸、独立及形状多行文字、真实轮廓连线预览与撤销重做快捷键。保存/打开尚未实现；真实 IME 和桌面交互的证据边界见[绘图增量记录](docs/changes/2026-12-18-drawing-v1.md)。

- UI 规范：[统一样式与渐进字体](docs/proposals/2026-12-18-ui-consistency.md)。首屏仅加载必要中文字体，其他候选在悬停/选择时按需后台读取。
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
bash scripts/check-all.sh                # 门禁：格式化、必要测试、分层、docs、流程文档（--full 全量）
cargo check                              # 编译检查
bash scripts/check-env.sh                # 环境自检
python scripts/check-docs.py             # docs 链接、命名、README、索引检查
```

### Git 提交和推送菜单

在仓库根目录打开 Git Bash（Windows），使用 Bash 4.4 或更新版本运行。启动时不用传参数。

```bash
bash scripts/git-menu.sh
```

用 **↑ / ↓** 移动高亮，按 **Enter** 选中，按 **Esc** 返回上一级。也可输入编号后按回车，**0** 返回或退出。完成后留在当前分类。输入被重定向时，菜单仍支持数字。

- **1 查看**可看状态、改动和历史。
- **2 整理文件**可暂存或取消暂存。暂存时先选范围，移到要勾选的文件后按 **空格**。选好后进入「执行所选」预览并确认。
- **3 提交与同步**可提交、推送、提交并推送或拉取。提交前会显示最近提交、暂存清单和未提交文件数，完成后会显示实际提交的文件数与剩余改动。推送前可看基于本地记录的待推送提交，推送后会核对实际目标分支的最新提交。
- **4 分支**可查看最近分支、新建或切换分支。近期分支按最新提交时间排序，默认最多显示 5 个。可按分支查看历史和跟踪关系。

提交或推送结束后，可在「结果详情」查看提交明细、最近分支，或主动重新核对远端。推送前的远端记录和分支列表来自本地，远端是否已更新以实时核对为准。拉取只允许快进，本地和远端分叉时会停下来。

命令和结果会分色显示。脚本操作自身所在的仓库，启动时会显示工作区和分支。脚本沿用已安装的 Git 钩子，选择「提交」时达到项目自动同步条件也可能推送。

### 编译和打包

在 Git Bash 中运行 `bash scripts/build.sh` 或 `bash scripts/package.sh`，用 **↑ / ↓** 或数字选择 Debug / Release，按 **Enter** 开始，按 **0 / Esc** 退出。编译菜单默认选中 Debug，打包菜单默认选中 Release。也可以直接指定模式：

```bash
bash scripts/build.sh debug      # 编译调试版
bash scripts/build.sh release    # 编译发布版
bash scripts/package.sh release  # 编译并打包发布版，也可指定 debug
```

打包会在 `exports/` 下新建一个独立目录，包含 `LineToIO.exe`、`fonts/` 和 Visual C++ 运行库。双击 `LineToIO.exe` 启动，复制时请带上整个目录。网页预览功能需要目标电脑有 WebView2 Runtime。

## 启动和操作

字体选择器提供 9 个随包开源字族，另列出本机已安装的微软雅黑、宋体、黑体、楷体和 Arial；没有系统字体仍可使用随包字库。构建会把[字库和许可](assets/fonts/README.md)复制到可执行文件旁的 `fonts/`（约 68.2 MiB）。分发或移动程序时，请保留这个目录。

```bash
cargo build --locked -p lineto
python -I scripts/run-desktop.py          # 诊断启动：路径、摘要、PID、日志、响应窗口
python -I scripts/run-desktop.py --release # 先构建 release，再选择它
python -I scripts/run-desktop-tests.py    # 隔离诊断回归
```

诊断启动不激活窗口，不关闭已有窗口；日志和 JSON 报告在系统临时目录。`ready` 只说明本次 PID 有响应窗口，不代表功能或输入法验收通过；`not_ready` 的存活进程也不会被脚本杀掉。

- 顶部选择形状后按下拖动决定尺寸（支持反方向），单击也可放置默认尺寸，完成后自动回到选择工具；V 选择、拖动移动，八个控制点改变尺寸，Escape 取消当前拉伸。
- 形状卡片只包含描边和填充，箭头卡片只包含连线外观。原位编辑时显示独立的文字设置卡片。设好后单击画布空白处即可提交，已有对象的修改可一步撤销。
- 字体位于属性面板；点击当前字体展开可滚动的候选，原位编辑时仍可用。左上主菜单提供命令查找、视图侧向子菜单与独立操作说明，不充当侧栏开关。
- T 文字工具可点击空白处新建文字，或点击形状就地编辑。用选择工具双击图形或文字也可进入编辑。Enter 换行，单击画布空白处或按 Ctrl+Enter 提交，文字和样式一起记为一步撤销。
- 选箭头工具后在空白处拖动可画独立箭头；从形状起笔或拖到形状可绑定对应端点。放开选中箭头，拖线身移动自由端，拖端点圆手柄可调整或重新绑定；Escape 取消草稿。
- 左下缩放组旁为撤销/重做图标，无历史时置灰；Ctrl+Z 撤销，Ctrl+Shift+Z 或 Ctrl+Y 重做，Delete 删除；编辑文字时不转发这些画布操作。
- Ctrl+K 或主菜单“命令查找”打开搜索：输入中文名称或英文关键词，↑/↓ 选择，Enter 执行，Escape 关闭；组字期间不执行命令，编辑文字时禁止切工具及改画布历史。
- 滚轮缩放，中键或空格+左键平移。当前不保存绘图，关闭窗口会丢失该窗口的图。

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

LineToIO 项目代码采用 `MIT OR Apache-2.0` 双许可。使用者可在 MIT 和 Apache License 2.0 中任选一种。

来自 project-workflow-skills 的流程文档按原有的 [MIT 许可](LICENSE.project-workflow-skills) 授权。
