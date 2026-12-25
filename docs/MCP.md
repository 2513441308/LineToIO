# LineToIO MCP 使用说明

MCP 是 AI 客户端调用本地工具的一套协议。LineToIO 的 MCP 服务由 `lineto-cli.exe mcp` 启动。客户端通过标准输入输出和服务通信，可以读取 `.lto`、让 AI 修改画布，也可以直接在对话中接收 PNG。命令行和 PowerShell 用法见 [命令行 API](API.md)。

## 选择使用方式

| 方式 | AI 可以操作什么 | 桌面端是否要开着 |
|---|---|---|
| 无窗口模式（默认） | 打开磁盘上的 `.lto`，维持独立文档会话，编辑、撤销、取图和另存 | 不需要 |
| 桌面模式（Windows） | 查询或修改指定 LineToIO 窗口里的当前画布，读取还没保存的画布内容 | 需要显式开启联动 |

无窗口模式的编辑保存在 MCP 进程内。重启客户端可能重启服务，有用的结果请先用 `save_document` 保存。桌面模式的编辑进入桌面撤销历史。AI 另存副本后，桌面仍保留原路径和未保存状态。

## 接入 AI 客户端

在客户端的本地 MCP 服务设置中，选择通过标准输入输出启动（通常标为 `stdio`）。命令填便携包里 `lineto-cli.exe` 的绝对路径，启动参数逐项设置。如果客户端支持 `mcpServers` 格式，可以用下面的配置。将路径换成自己的，提前建好输出目录。

```json
{
  "mcpServers": {
    "linetoio": {
      "command": "D:/Apps/LineToIO/lineto-cli.exe",
      "args": [
        "mcp",
        "--read-root", "D:/Drawings",
        "--write-root", "D:/Drawings/out"
      ]
    }
  }
}
```

- `--read-root` 授权读取目录，`--write-root` 授权输出目录。两项都可重复。省略某类目录就没有该类文件访问权限。桌面读取当前画布本身无需读目录，输出文件仍需要写目录。
- 保存配置并让客户端重新加载服务。先在工具列表中找到 `capabilities`，然后让 AI 打开一份已保存的图并返回预览。可以直接说「打开 `D:/Drawings/flow.lto`，先读取对象，再返回一张宽 1200 像素的整图」。
- 如果 AI 客户端改用其他配置格式，保留同样的程序路径和参数。服务由客户端启动和维持。

### 接入正在运行的桌面

先从 PowerShell 7 启动一个允许联动的桌面实例。切到包含 `LineToIO.exe` 的便携包目录，执行以下命令，然后在窗口里打开要用的图。

```powershell
$instance = [Guid]::NewGuid().ToString("N")
$env:LINETO_AUTOMATION_TOKEN = [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32))
Start-Process .\LineToIO.exe -ArgumentList "--automation=$instance"
$instance
```

在客户端的服务参数里加上 `"--desktop", "上一步输出的实例名"`，并通过客户端的环境变量设置或进程继承方式，让 MCP 服务获得同一个 `LINETO_AUTOMATION_TOKEN`。实例名可用字母、数字、连字符和下划线，最长 64 字符。凭据由 64 位十六进制字符组成。保留在本机进程环境或客户端的私有设置中。

重载服务后先调用 `list_documents`。它会返回桌面正在显示的文档句柄和版本。它也能检查是否已经接通桌面。`capabilities` 只返回当前选择的模式及功能目录。

## 工具一览

`document` 是服务用来识别已打开文档的字符串句柄，从 `open_document` 或 `list_documents` 获得。`expected_version` 是本次要操作的版本，原样使用最近一次返回的 `version`。写入后更新版本，切换桌面文档或重启服务后重新取句柄。所有工具都接受可选的 `workflow_id`，用于把多次调用串到一组日志中。

下表中的 JSON 字段名都用下划线。除通用 `workflow_id` 外，只传表中列出的字段。

| 工具 | 模式 | 必填字段 | 可选字段 | 成功结果 |
|---|---|---|---|---|
| `capabilities` | 两种 | 无 | 无 | `contract_version`（当前为 1）、`backend`（`headless` 或 `desktop`）、`operations`、`formats`、`render_scopes`、`max_operations`、`overwrite`、`webpage_content` |
| `open_document` | 无窗口 | `path` | 无 | `document`、会话 `version`、输入文件 `source_version` |
| `list_documents` | 两种 | 无 | 无 | `documents` 数组。每项含 `document`、`version`、`dirty`。无窗口附 `source_version`，桌面附 `pending_interaction` |
| `inspect_document` | 两种 | `document` | `expected_version`、`query` | `version`、`element_count`、`elements`、`layers`、`next_cursor` |
| `render_view` | 两种 | `document` | `expected_version`、`scope`、`width`、`height`、`format`、`output` | 图片元数据，以及随响应返回的 PNG 或文件产物编号 |
| `apply_batch` | 两种 | `document`、`expected_version`、`operations`。桌面加 `key` | `dry_run`，默认 `false` | `result`（`planned`、`applied` 或 `unchanged`）、`commit_count`、`changed`、`version`。桌面还返回 `document` 和 `receipt_id` |
| `undo` | 两种 | `document`、`expected_version`。桌面加 `key` | 无 | `result`（`applied` 或 `unchanged`）、`commit_count`、`version`。桌面还返回 `document` 和 `receipt_id` |
| `redo` | 两种 | 同 `undo` | 无 | 同 `undo` |
| `save_document` | 两种 | `document`、`expected_version`、`output`、`key` | 无 | `result: "ok"`、`version`、`commit_count: 0` 和文件回执。无窗口模式保存成功会清除会话的未保存标记 |
| `operation_status` | 两种 | `key` | 无 | 根据键查回执。桌面模式先查文件回执，再向桌面查编辑回执 |
| `close_document` | 无窗口 | `document` | `discard`，默认 `false` | `result: "closed"`。有未保存改动时需先保存或显式传 `discard: true` |

### 读取对象

`query` 支持 `ids`（字符串数组）、`layer`（图层 ID）、`kind`（对象类型）、`region`（画布矩形）、`limit`（1 到 256，默认 100）和 `cursor`。把响应的 `next_cursor` 传回 `cursor` 即可翻页，其他筛选条件需相同。文档版本变化时请从第一页重新查。`element_count` 是全图对象总数。详细的对象、图层和样式字段见 [命令行 API 的查询说明](API.md#读取对象和图层)。

### 获取视图

| `scope` | 如何取图 |
|---|---|
| `{"type":"all"}` | 默认。按可见绘制内容取整图并留边距 |
| `{"type":"region","bounds":[0,0,640,480]}` | 从画布坐标 `[x,y,width,height]` 取图 |
| `{"type":"objects","ids":["1","2"]}` | 按指定的可见对象取范围，范围内其他可见对象也会绘制 |
| `{"type":"objects","ids":["1","2"],"isolate":true}` | 按指定对象取范围，并只绘制列出的对象 |

`format` 默认 `png`，也接受 `svg`。省略 `output` 时，PNG 图像作为工具响应的图片内容返回。SVG 要显式传 `"format":"svg"` 并指定新的 `.svg` 输出路径。PNG 输出文件用 `.png`，文件写入需要授权输出目录。

可指定 `width`、`height`。只给一个边长会按比例补齐另一个。单边最多 8192 像素，总面积最多 16,777,216 像素。内嵌 PNG 原始字节上限 8 MiB。桌面桥发送的 PNG、SVG 和保存快照各限 8 MiB。

图片元数据含 `version`、`scope`、`pixel_size`、`origin`、`scale`、`empty`、`warnings`，见 [图片字段说明](API.md#导出图片)。保存到文件时还带 `artifact_id`。无窗口保存图片会附 `result: "ok"`，桌面图片元数据会附 `extension`。

### 编辑、另存与恢复

`operations` 支持 `add_shape`、`move`、`resize`、`set_text`、`connect`、`delete`、`set_style`。每批 1 到 256 项。各操作的参数、形状种类、坐标和颜色格式见 [批量编辑参数表](API.md#批量编辑)。任何一项失败，整批不会生效。一次成功的批次占一个撤销步骤。传 `dry_run: true` 可以试跑。

`save_document` 生成新的 `.lto` 并回读校验，返回 `output_version`、`receipt_id`、`artifact_id`、`publish_count`。输入文件名不能作为已存在的输出路径。无窗口会话的 `version` 与磁盘文件的 `source_version`、`output_version` 用途不同。后续编辑继续用会话返回的版本。

`key` 是一次操作的重试标识，长度 1 到 128 字节。每次新操作用新键，桌面试跑也用独立的键。只有重发同一个请求时才复用原键。成功重发可看到 `replayed: true` 和 `commit_count: 0`。涉及文件时还会看到 `publish_count: 0`。断线或超时先查 `operation_status`。查文件回执要沿用原日志根目录和输出目录权限。桌面编辑回执最多 128 条，换文档或关闭程序会失效。文件回执超过 24 小时后访问时失效。

## 按顺序调用的例子

下面每行是一笔 `tools/call` 的 `params`，可以填进客户端的工具调试面板。先换掉示例路径。`HANDLE`、`V1`、`V2` 代表你刚收到的真实字段，依次替换。

```jsonl
{"name":"open_document","arguments":{"path":"D:/Drawings/flow.lto"}}
{"name":"inspect_document","arguments":{"document":"HANDLE","expected_version":"V1","query":{"limit":20}}}
{"name":"apply_batch","arguments":{"document":"HANDLE","expected_version":"V1","dry_run":true,"operations":[{"op":"add_shape","kind":"rect","bounds":[80,60,180,80],"ref":"start"},{"op":"set_text","id":"@start","text":"开始"}]}}
{"name":"apply_batch","arguments":{"document":"HANDLE","expected_version":"V1","operations":[{"op":"add_shape","kind":"rect","bounds":[80,60,180,80],"ref":"start"},{"op":"set_text","id":"@start","text":"开始"}]}}
{"name":"render_view","arguments":{"document":"HANDLE","expected_version":"V2","width":1200}}
{"name":"save_document","arguments":{"document":"HANDLE","expected_version":"V2","output":"D:/Drawings/out/flow-edited.lto","key":"flow-edited-001"}}
{"name":"operation_status","arguments":{"key":"flow-edited-001"}}
{"name":"close_document","arguments":{"document":"HANDLE"}}
```

`V1` 取打开文档的版本，`V2` 取正式编辑后的版本。重跑时给新输出名和新保存键。改用桌面时，第一步换成 `list_documents`，给两笔 `apply_batch` 各加一个不同的 `key`，然后从桌面查看画布变化。结束时在桌面上处理保存和关闭。

## 响应和排错

工具响应中的 `structuredContent` 是给程序读的结构化结果。第一个 `content` 项是同一份结果的 JSON 文本，供只显示文本的客户端使用。内嵌 PNG 会另带 `type: "image"`、`mimeType: "image/png"` 和 Base64 编码的 `data`。

```json
{
  "content": [
    {
      "type": "text",
      "text": "{\"result\":\"closed\",\"trace_id\":\"0123456789ab-0000000000000001\",\"workflow_id\":\"0123456789ab-0000000000000001\"}"
    }
  ],
  "structuredContent": {
    "result": "closed",
    "trace_id": "0123456789ab-0000000000000001",
    "workflow_id": "0123456789ab-0000000000000001"
  },
  "isError": false
}
```

工具执行失败时，`isError` 为 `true`，结构化结果含 `result: "failed"`。业务错误通过 `error.code`、`error.stage` 和 `error.exit` 说明原因。批次失败时可能附从 1 开始的 `error.item`。常见错误见 [CLI 错误表](API.md#回执重试和错误)。

| 遇到什么 | 怎么处理 |
|---|---|
| 客户端列不出工具 | 检查可执行文件路径、启动参数和目录是否存在，确认客户端完成初始化 |
| `desktop_unavailable`、`missing_desktop_token`、`invalid_desktop_token` | 核对桌面已开启联动、客户端实例名和环境变量。凭据格式正确但与桌面不一致时，连接可能中断，客户端可收到 `commit_unknown` |
| `interaction_busy` | 在桌面结束拖动或提交、取消当前编辑后，再读版本 |
| `version_conflict`、`stale_document`、`unknown_document` | 重新调用 `list_documents` 或 `open_document` 取当前句柄和版本 |
| `unsaved_document` | 用 `save_document` 保存，或确认要放弃后用 `discard: true` 关闭 |
| `svg_requires_output`、`inline_image_limit` | SVG 增加输出路径。PNG 超限时先减小尺寸；无窗口模式也可指定路径写文件 |
| `commit_unknown` 或写操作断线 | 先用原键查回执，然后检查实际文件或画布状态 |

如果在做客户端集成，服务使用每行一条 JSON-RPC 2.0 消息，单条输入上限 2 MiB。先发 `initialize`，收到响应后发 `notifications/initialized`，再用 `tools/list` 和 `tools/call`。`ping` 可用于检查服务是否响应。支持的握手版本为 `2025-11-25`、`2025-06-18`、`2025-03-26`、`2024-11-05`，请求其他版本时服务会答复 `2025-11-25`，客户端可据此决定能否继续。

协议错误在 JSON-RPC 顶层 `error` 返回，和工具错误的 `isError` 位置不同。可见的协议错误有 `-32700`（解析失败或消息超限）、`-32600`（无效请求）、`-32601`（未知方法）、`-32602`（参数无效）、`-32002`（未完成初始化）。协议错误里的追踪编号在 `error.data`。

## 全链路日志

默认 Windows 日志根目录为 `%LOCALAPPDATA%\LineToIO\logs`。MCP 日志在 `mcp`，桌面日志在根目录，文件回执在 `receipts`。可在启动前为两个进程设置一致的 `LINETO_LOG_DIR`。MCP 默认写 JSON 日志，桌面可用 `LINETO_LOG_FORMAT=json`。日志写入文件，服务的标准输出留给协议响应。

从 `structuredContent.trace_id` 找一笔请求。查看服务是否收到请求并写出响应，再根据操作向下查权限、文档解析、批次、渲染、文件发布与回读。桌面联动时用同一 `trace_id` 找桌面端，接上桥接、排队和画布操作。跨多次工具调用时，把第一次响应的 `workflow_id` 放进后续调用的 `arguments`。日志路径、PowerShell 搜索命令和事件名称见 [全链路日志](API.md#全链路日志)。

## 当前边界

- 无窗口模式每个服务进程最多打开 16 个会话。`.lto` 输入最大 128 MiB，支持 v1–v10 JSON 和 v10 单文件容器；另存选择能够无损保留文档的格式。桌面桥的 8 MiB 快照和图片传输上限不变。
- 当前可取整图、指定区域和对象视图。桌面当前视口没有 MCP 工具。网页卡在渲染图中显示占位。
- `stdio` 服务顺序处理请求。运行中的工具调用暂不支持用 `notifications/cancelled` 中断。写操作出错或失去连接时，可按回执流程核实结果。
