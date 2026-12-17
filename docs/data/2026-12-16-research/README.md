# 批次 2026-12-16-research · 知乎调研

## 采集说明

| 项 | 内容 |
|---|---|
| 采集日期 | 2026-12-16 |
| 工具 | `zhihu-search` 3.2.0（CLI 模式） |
| 查询范围 | `--scope zhihu`，每条 5–8 条结果；`ask --model thinking` 直答 1 次 |
| 采集目的 | 为「初创设想草案」收集开源项目线索、Rust GUI 选型、画布实现与连线路由资料 |
| 账号额度 | 知乎搜索、全网搜索各 5000 次/日（采集时已用 0） |

## 产物清单

| 文件 | 查询主题 | 原始命令 |
|---|---|---|
| `zhihu-search-01-flowchart-tools.md` | 流程图工具横评、draw.io / Excalidraw / Drawnix | `zhihu-search search "<query>" --scope zhihu --count 8 --format json` |
| `zhihu-search-02-rust-gui.md` | Rust GUI 框架讨论、Rust 重写创意软件 | 同上，3 条查询 |
| `zhihu-search-03-canvas-implementation.md` | 无限画布、节点编辑器、Excalidraw 架构 | 同上，4 条查询 |
| `zhihu-search-04-routing-and-lessons.md` | 正交连线算法、吸附设计、选型与踩坑 | 同上，4 条查询 |
| `zhihu-ask-01-open-source-tools.md` | 开源流程图/白板工具的优缺点与许可证 | `zhihu-search ask "<question>" --model thinking --format json` |

## 使用说明

- 文件内容为原始 JSON 或格式化后的结果，**未做删改**。
- 标题与链接指向知乎原文，文章内容属于二手资料，项目功能、许可证以官方仓库为准。
- `zhihu-ask-01` 含模型的推理过程原文，其中对许可证的结论已标注"以官方仓库为准"。
- 本批次的结论提炼见 `docs/proposals/2026-12-16-initial-vision.md` 的"开源资源与可借鉴点"一节。

## 已知问题

- 采集过程中一次 `ask`（Rust GUI 框架选型）上游返回 504，未重试，该问题在草案中以"待验证"处理。
- 终端为 GBK 编码，中文输出经转码写入 UTF-8 文件；原始 JSON 未保留，但格式化结果完整。
