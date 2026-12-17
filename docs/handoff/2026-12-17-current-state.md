# 任务交接 · LineToIO 当前状态交接

- 日期：2026-12-17
- 基线提交：`7869d2d`（上游规范同步）
- 关联记录：`docs/proposals/2026-12-17-intent-confirmation.md`、`docs/issues/2026-12-17-env-incidents.md`

## 已确认目标、用户原话与待决事项

### 已确认目标

用 Rust 做一个 Windows 优先的轻量本地流程图工具，支持形状、箭头、连线，离线可用，单文件保存。

### 用户原话（关键三句）

1. "语言主要用rust，主打一个轻量，好用"
2. "src的目录结构可以参考开源项目cadcraft的……改成多crate"
3. "按照规范要求补一下各种记录"

### 待决事项

| 编号 | 问题 | 阻塞什么 |
|---|---|---|
| D1 | 交互形态：空白画布 / 文本生成 | 阶段 0 技术验证的具体内容 |
| D2 | 主要用户：自用 / 团队 / 公开发布 | 安装包、文档投入 |
| D3 | 视觉风格：矢量 / 手绘 | 渲染风格系统 |
| D4 | 是否开源及许可证 | 依赖选择与发布计划 |
| D5 | P0 功能清单是否完整 | 阶段 1 范围 |
| D6 | 是否先做技术验证 | GUI 框架最终确定 |

完整的 6 项见 `docs/proposals/2026-12-17-intent-confirmation.md`。

## 项目或交付单元、基线、改动归属与边界

### 当前结构

```
H:\LineToIO\
├── Cargo.toml            workspace，成员 crates/* apps/*
├── crates/
│   ├── geom/             几何：点、向量、矩形、线段
│   ├── doc/              元素模型、存储、ID 分配
│   ├── render/           显示列表
│   ├── io/               JSON（占位）、PNG/SVG（未开始）
│   ├── engine/           命令、选择、快照式撤销
│   └── ui/               egui 前端（尚未引入 egui）
├── apps/lineto/          程序入口，仅打印骨架信息
├── refs/                 19 个参考项目（不入库）
├── docs/                 文档体系
├── project-development/  流程规范 v9（58 个专项）
└── AGENTS.md             协作规则
```

### 依赖方向

`geom ← doc ← render ← engine ← ui ← apps`，单向。只有 `lineto-ui` 允许依赖 egui。

### 边界

- 本仓库不含上游代码副本；`refs/` 被 `.gitignore` 排除，只有 `refs/README.md` 入库。
- `project-development/` 为上游文档，本地无定制，可随时整体替换。
- 代码许可证尚未最终确定（草案写 MIT OR Apache-2.0）。

## 已完成和证据位置

| 事项 | 证据 |
|---|---|
| 环境验证（Rust 1.99.1 MSVC、Windows SDK） | `docs/changes/2026-12-16-env-and-skeleton.md` |
| 19 个参考项目克隆与许可证核对 | `refs/README.md`、同上变更记录 |
| workspace 多 crate 改造 | `docs/changes/2026-12-16-workspace-split.md` |
| 上游规范同步至 v9 | `docs/changes/2026-12-17-upstream-sync.md` |
| docs 体系搭建 | `docs/changes/2026-12-16-docs-scaffold.md` |
| 当前构建状态 | `cargo check`、`cargo clippy --all-targets`、`bash scripts/check-layers.sh` 全部通过 |

### 可复现的验证命令

```bash
cargo check
cargo fmt --all --check
cargo clippy --all-targets
bash scripts/check-layers.sh
bash scripts/check-env.sh
python project-development/scripts/check_skill.py
cargo run -p lineto     # 输出：LineToIO 骨架就绪：Select 工具，文档 0 个元素
```

## 失败尝试与已排除原因

| 问题 | 原因 | 处理 | 详见 |
|---|---|---|---|
| git clone 失败，连 `127.0.0.1:12450` 超时 | 全局代理配置指向未运行的服务 | 用 `git -c http.proxy= -c https.proxy=` 临时绕过，未改全局配置 | `docs/issues/2026-12-17-env-incidents.md` §1 |
| `rm -rf project-development` 报 Device or resource busy | 目录被进程占用 | 改用 `cp -r .../.` 覆盖，已验证 0 差异 | 同上 §2 |
| mermaid/d2 克隆后工作区为空 | 后台进程内存不足被终止，git 检出未完成 | 删 `index.lock`，`git checkout -f HEAD -- .` 从本地对象库恢复 | 同上 §3 |
| `egui_node_graph` 克隆失败 | 上游仓库已删除（crates.io 2022 年后 yank） | 换用 `egui-snarl`（活跃维护） | `refs/README.md` |

## 下一步、负责人及通过条件

### 下一步（按优先级）

1. **等待用户回答 D1–D6**，尤其是 D1（交互形态）和 D6（是否先做技术验证）。
2. 若 D6 确认为"是"：引入 egui，做阶段 0 技术验证——可缩放平移画布、3 个矩形、一条跟随箭头、中文输入法验证。
3. 若技术验证通过：进入阶段 1，实现 `io/json.rs` 读写、选择、移动、撤销的完整闭环。

### 通过条件

- 阶段 0：`cargo run -p lineto` 能打开窗口，画布可缩放平移，中文可输入，箭头随形状移动。
- 阶段 1：验收 R2（连线跟随）、R3（撤销重做）、R4（保存打开）可演示。

### 接手须知

- 先读 `AGENTS.md` 了解流程约束，再读 `docs/proposals/2026-12-16-initial-vision.md` 了解设计意图。
- `project-development/` 已同步到 v9，专项从 26 个增加到 58 个，路由表在 `AGENTS.md`。
- `refs/` 不入库，需要时运行 `bash scripts/clone-refs.sh` 重建。
- 当前**没有任何产品功能代码**，只有骨架和占位实现。
