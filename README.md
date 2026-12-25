<p align="center">
  <img src="assets/icon.png" width="104" height="104" alt="LineToIO 盘龙环图标">
</p>

<h1 align="center">LineToIO</h1>

<p align="center"><strong>在本地绘制流程图，用一个文件保存整张画布。</strong></p>

<p align="center">
  <img src="assets/readme/badges.png" width="388" alt="Windows x64 · Rust 1.95+ · MIT 或 Apache-2.0">
</p>

<p align="center">
  <a href="#快速开始">快速开始</a> ·
  <a href="#常用快捷键">常用快捷键</a> ·
  <a href="docs/API.md">命令行 API</a> ·
  <a href="docs/MCP.md">MCP 接入</a> ·
  <a href="#参与开发">参与开发</a>
</p>

LineToIO 是一款用 Rust 和 egui 构建的 Windows 桌面流程图编辑器。你可以离线梳理业务流程、设计程序分支，或把操作步骤画成团队文档。将原图保存为 `.lto`，下次打开可以继续编辑。分享时可导出 PNG 图片或能无损缩放的 SVG 矢量图。

![LineToIO 编辑器中的材料审批流程图，顶部是绘图工具栏，左侧显示所选“审核材料”节点的描边、填充、圆角和图层设置](assets/readme/editor.png)

## 主要功能

- **绘制流程**　用起止框标记入口和出口，用圆角矩形表示步骤，用菱形表示判断。双击形状即可编辑多行文字。
- **调整布局**　将箭头两端绑定到形状，移动节点时连线会跟随。框选多个对象后可组合、移动或调整前后顺序。
- **标注重点**　用画笔在画布上批注，通过属性面板调整描边、填充和文字样式。常用工具可以在设置中重新排列。
- **保存与分享**　保留可编辑的本地文件，在导出预览中检查图像，再生成适合演示或插入文档的副本。
- **自动化绘图**　用命令行批量读取、修改和导出图纸，也可以通过 MCP 让 AI 客户端调用本地绘图工具。

## 快速开始

### 使用 Windows 便携包

如果已有便携包，将整个目录解压到本地，双击 `LineToIO.exe`。移动程序时一起复制 `fonts/` 和随包运行库。使用网页预览功能还需要安装 Microsoft Edge WebView2 Runtime。

### 从源码启动

在 Windows x64 上安装 Git、Rust 1.95 或更高版本（MSVC 工具链），以及 Visual Studio Build Tools 的「使用 C++ 的桌面开发」组件。打开 PowerShell，进入包含 `Cargo.toml` 的仓库根目录。

```powershell
cargo build --locked -p lineto
.\target\debug\lineto.exe
```

首次构建需要下载依赖，构建脚本会自动将随包字体复制到程序旁的 `fonts/` 目录。

### 画出截图中的审批流程

1. 右键单击顶部的矩形工具，选择起止框，在画布上拖出第一个节点。双击它，输入「提交申请」，按 `Ctrl + Enter` 完成。
2. 在下方放置圆角矩形「审核材料」和菱形「材料齐全？」，再在菱形左右放置「补充材料」和「进入审批」。
3. 选择箭头工具，从一个形状拖到另一个形状。将「补充材料」连回「审核材料」，在审批分支下方接上「通知申请人」和「归档」。
4. 用文字工具在两条分支旁标注「否」和「是」。选中节点，在左侧面板调整填充和描边颜色。
5. 按 `Ctrl + S` 保存为 `.lto`。要把流程图放进文档，打开左上角主菜单，选择「导出图像」。

## 常用快捷键

| 操作 | 默认按键 |
| --- | --- |
| 选择 / 箭头 / 文字 | `V` / `A` / `T` |
| 矩形 / 圆形 / 多边形 | `R` / `O` / `D` |
| 画笔 / 橡皮 | `P` / `E` |
| 缩放 / 平移画布 | 滚轮 / 按住中键拖动或按住空格拖动 |
| 文字换行 / 完成编辑 | `Enter` / `Ctrl + Enter` |
| 组合 / 取消组合 | `Ctrl + G` / `Ctrl + Shift + G` |
| 撤销 / 重做 | `Ctrl + Z` / `Ctrl + Shift + Z` |
| 新建 / 打开 / 保存 | `Ctrl + N` / `Ctrl + O` / `Ctrl + S` |
| 另存为 | `Ctrl + Shift + S` |
| 查找命令 | `Ctrl + K` |

## 命令行与 AI 接入

便携包中的 `lineto-cli.exe` 可以独立操作磁盘上的图纸。若要操作正在编辑的画布，需要先为指定的桌面窗口开启联动。通过联动完成的编辑可以在窗口中撤销。

| 需求 | 使用指南 |
| --- | --- |
| 用脚本读取对象、批量修改图纸或生成 PNG / SVG | [命令行 API](docs/API.md) |
| 在 AI 客户端中配置本地服务、查看画布和另存副本 | [MCP 接入指南](docs/MCP.md) |

## 参与开发

源码按职责组织。桌面入口位于 [apps/lineto](apps/lineto)，界面和绘图交互位于 [crates/ui](crates/ui)。[编辑引擎](crates/engine)管理命令、选择和撤销历史，[文档模型](crates/doc)描述图形与连接关系，[文件模块](crates/io)负责读写和导出。

构建和打包脚本在仓库根目录的 Git Bash 中运行。项目检查脚本需要 Python 3.12 或更高版本。

```bash
bash scripts/build.sh release     # 构建发布版
bash scripts/package.sh release   # 在 exports/ 下生成独立便携目录
bash scripts/check-all.sh         # 检查格式、受影响的包、模块分层和文档
```

[项目文档](docs/README.md) · [界面规范](docs/proposals/2026-12-18-ui-consistency.md) · [协作约定](AGENTS.md)

<details>
<summary>环境检查与桌面启动诊断</summary>

```bash
bash scripts/check-env.sh
python scripts/check-docs.py
python -I scripts/run-desktop.py
python -I scripts/run-desktop.py --release
python -I scripts/run-desktop-tests.py
```

启动诊断记录程序路径、文件摘要、进程编号、日志和窗口响应状态。`ready` 表示本次启动的进程已有可响应的窗口。诊断结束后，仍在运行的窗口需要手动关闭。

</details>

<details>
<summary>Git 提交和推送菜单</summary>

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

</details>

<details>
<summary>设计参考与本地源码索引</summary>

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

</details>

## 许可

项目代码采用 `MIT OR Apache-2.0` 双许可，可任选其一。随包字体的授权信息见[字体与许可清单](assets/fonts/README.md)。来自 project-workflow-skills 的流程文档沿用 [MIT 许可](LICENSE.project-workflow-skills)。
