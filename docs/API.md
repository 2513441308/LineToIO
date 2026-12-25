# LineToIO 命令行 API

用 `lineto-cli.exe` 可以从脚本读取 `.lto`、修改画布或导出 PNG / SVG。命令行 API 通过进程参数接收请求，通过标准输出返回 JSON。AI 客户端接入方式见 [MCP 使用说明](MCP.md)。

## 先选一种模式

| 模式 | 适合做什么 | 从哪里读取 | 修改后保存在哪里 |
|---|---|---|---|
| 文件模式（默认） | 批处理、自动出图、读取旧图 | 磁盘上的 `.lto`，无需打开桌面端 | `apply` 生成新的 `.lto`，每次运行独立 |
| 桌面模式（Windows） | 读取和编辑用户正在看的画布，包括已提交到画布但还未保存的改动 | 显式开启联动的桌面实例 | 编辑即时进入桌面的撤销历史。`save` 将当前画布另存为副本 |

## 快速开始

在包含 `lineto-cli.exe` 的便携包目录打开 PowerShell。下面假设 `D:\Drawings\flow.lto` 已存在。换成自己的文件路径后运行。

```powershell
$cli = (Resolve-Path .\lineto-cli.exe).Path
$root = "D:\Drawings"
$file = Join-Path $root "flow.lto"
$out = (New-Item -ItemType Directory -Force (Join-Path $root "out")).FullName
$doc = & $cli --read-root $root inspect --input $file | ConvertFrom-Json
$doc.elements | Select-Object id, type, text
& $cli --read-root $root --write-root $out render --input $file --expected-version $doc.version --width 1200 --out (Join-Path $out "flow.png")
```

成功后打开输出目录里的 `flow.png`。示例中的输出名必须可用，重跑时可以换一个新名字。

## 通用参数

| 参数 | 用法 |
|---|---|
| `--help` | 单独使用，打印命令提示。无参数启动也打印提示 |
| `--read-root DIR` | 允许读文件的目录，可重复指定。源文档和批次文件都需要在已授权的读目录内 |
| `--write-root DIR` | 允许输出的目录，可重复指定。`status` 核对文件回执时也需要输出目录权限 |
| `--desktop INSTANCE` | 切换到指定 Windows 桌面实例，见后文 |
| `--workflow-id ID` | 填上一次成功或失败响应的 `workflow_id`，把多次调用串起来查日志 |
| `--json` | 可省略。普通命令默认返回 JSON |

读写目录需要提前存在。CLI 会解析实际路径再检查权限，当前目录也需要显式授权。可用相对路径，按 CLI 的工作目录解析。建议脚本使用绝对路径。普通命令只输出一条 JSON。`mcp` 用于启动持续运行的 MCP 服务，详见 [MCP 使用说明](MCP.md)。

## 文件模式命令

以下参数接在命令名后。方括号标记可选项。

| 命令 | 参数 | 成功返回 |
|---|---|---|
| `capabilities` | 无 | `contract_version`（当前为 1）、`backend`、`operations`、`formats`、`render_scopes`、`max_operations`、`overwrite`、`webpage_content` |
| `inspect` | `--input FILE [--query JSON]` | 文档版本、对象、图层和分页字段，见[读取对象和图层](#读取对象和图层) |
| `apply` | `--input FILE --expected-version VERSION --batch FILE --dry-run` | 批次结果。试跑会逐项检查，整体有变更时返回 `planned` |
| `apply` | `--input FILE --expected-version VERSION --batch FILE --key KEY --out FILE` | 批次结果和文件回执。输出文件扩展名须为 `.lto` |
| `render` | `--input FILE --out FILE [--expected-version VERSION]`，另见[导出图片](#导出图片) | 图片元数据、版本和产物编号 |
| `status` | `--key KEY` | 重新核对输出文件，返回该操作原有的文件回执 |
| `mcp` | 使用读写目录参数配置文件权限 | 开启标准输入输出服务，具体见 [MCP 使用说明](MCP.md) |

文件模式的 `version` 取自输入文件内容。调用 `inspect` 取得版本后，将它原样传给 `apply` 或 `render`，可以防止读完之后源文件又被改动。另存返回的 `output_version` 对应新文件。想继续修改时，下一次以新文件为输入。

## 读取对象和图层

`--query` 传一个 JSON 对象，可同时用多个筛选条件。省略它会按文档顺序读取对象。

| 字段 | 含义 |
|---|---|
| `ids` | 对象 ID 字符串数组，如 `["1","2"]`。空数组不限制 ID |
| `layer` | 图层 ID 字符串 |
| `kind` | `shape`、`text`、`arrow`、`stroke`、`image`、`frame`、`webpage` 之一 |
| `region` | 与对象内容范围相交的画布矩形 `[x,y,width,height]` |
| `limit` | 每页 1 到 256 个对象，默认 100 |
| `cursor` | 下一页用上一次的 `next_cursor`，保持其他筛选字段和页大小一致 |

下面用 PowerShell 7 调用，只取前 20 个形状。

```powershell
& $cli --read-root $root inspect --input $file --query '{"kind":"shape","limit":20}'
```

响应含 `version`、全图对象总数 `element_count`、当前页 `elements`、图层列表 `layers`。末页的 `next_cursor` 为 `null`。各图层含 `id`、`name`、`visible`、`locked`。

每个对象含字符串 `id`、`type`、从 0 开始的文档顺序 `order`、`bounds`、`layer`、`parent`（无父对象时为 `null`）、`visible`、`locked`。样式 `style` 含 `fill`、`stroke`、`stroke_width`、`font_size`、`text_color`。

| 对象 | 额外字段 |
|---|---|
| 形状 | `shape` 和 `text` |
| 文字 | `text` |
| 箭头 | `start`、`end`、`text`。端点用 `{"point":[x,y]}`、`{"target":"对象ID"}` 或附带 `"direction":[dx,dy]` 的目标表示 |
| 图片 | `image_size`，即原图尺寸 |
| 网页卡 | `source_type` 为 `url` 或 `html` |
| 笔画、框架 | 使用公共字段 |

## 批量编辑

批次文件是 UTF-8 JSON，格式为 `{"operations":[...]}`，最多 1 MiB，包含 1 到 256 项。每项用 `op` 指定操作，按给定顺序执行。任何一项被拒绝，整批不会生效。成功的批次在同一个会话里占一个撤销步骤。

坐标用画布单位。矩形写成 `[x,y,width,height]`，宽高必须大于 0，矩形两端的坐标绝对值不超过 1 亿。颜色写成 `[红,绿,蓝,透明度]`，每项为 0 到 255 的整数。已有对象使用 `inspect` 返回的字符串 ID。同批新增形状可取一个最长 64 字节的唯一 `ref`，后面的操作用 `@名称` 引用。

| `op` | 必填字段 | 可选字段与作用 |
|---|---|---|
| `add_shape` | `kind`、`bounds` | `ref`。形状可用 `rect`（也接受 `rectangle`）、`rounded_rect`、`diamond`、`ellipse`、`circle`、`terminator` |
| `move` | `ids`、`dx`、`dy` | 把一组对象按给定距离移动 |
| `resize` | `id`、`bounds` | 设定对象的新矩形 |
| `set_text` | `id`、`text` | 修改支持文字的对象 |
| `connect` | `from`、`to` | 在两个对象之间新建连线 |
| `delete` | `ids` | 删除指定对象 |
| `set_style` | `id` | 可选 `fill`、`stroke`、`stroke_width`，只改给出的样式。线宽大于 0 且不超过 128 |

下面创建一个圆角框并改文字。先看试跑结果，确认后再执行最后两行。

```powershell
$batch = Join-Path $root ("line-to-io-batch-" + [Guid]::NewGuid().ToString("N") + ".json")
$batchJson = @'
{
  "operations": [
    {"op":"add_shape","kind":"rounded_rect","bounds":[80,60,180,80],"ref":"start"},
    {"op":"set_text","id":"@start","text":"开始"}
  ]
}
'@
[IO.File]::WriteAllText($batch, $batchJson)
& $cli --read-root $root apply --input $file --expected-version $doc.version --batch $batch --dry-run
$key = [Guid]::NewGuid().ToString("N")
& $cli --read-root $root --write-root $out apply --input $file --expected-version $doc.version --batch $batch --key $key --out (Join-Path $out "flow-edited.lto")
```

批次结果含 `result`（`planned`、`applied` 或 `unchanged`）、`changed`（涉及的对象 ID 数组）和 `commit_count`（提交的历史步数，0 或 1）。试跑给出的新对象 ID 仅供预览。即使结果是 `unchanged`，正式执行仍可以生成一个副本。

## 导出图片

| 参数 | 用法 |
|---|---|
| `--out FILE` | 必填，新文件名。扩展名需与格式一致 |
| `--scope all` | 默认。按可见绘制内容取整图范围并留边距 |
| `--scope region --bounds x,y,w,h` | 按画布坐标裁切，如 `--bounds 0,0,640,480` |
| `--scope objects --ids id,id` | 用指定可见对象的范围取图，如 `--ids 1,2`。范围内其他可见对象也会一起绘制 |
| `--width N`、`--height N` | 可指定一个边长并按比例补齐另一个，或同时指定宽高。每边 1 到 8192 像素，总面积最多 16,777,216 像素 |
| `--format png\|svg` | 可选。省略时从输出扩展名推断 |
| `--expected-version VERSION` | 可选。只导出指定版本 |

渲染响应含 `scope`、`pixel_size`（宽、高）、`origin`（图像左上角对应的画布坐标）、`scale`（画布单位到像素的比例）、`empty`（原绘制场景是否为空）、`warnings`、`version`、`artifact_id`。文件模式另外返回 `result: "ok"`，桌面模式额外带 `extension`。`warnings` 可能包含 `font_fallback`（用替代字体出图）或 `webpage_placeholder`（网页卡只画占位）。

## 桌面联动

在便携包目录启动一个显式开启联动的 Windows 桌面实例。下面的凭据生成命令使用 PowerShell 7。凭据只放在本次进程环境里，联动客户端需要继承同一个 `LINETO_AUTOMATION_TOKEN`。

```powershell
$instance = [Guid]::NewGuid().ToString("N")
$env:LINETO_AUTOMATION_TOKEN = [Convert]::ToHexString([System.Security.Cryptography.RandomNumberGenerator]::GetBytes(32))
Start-Process .\LineToIO.exe -ArgumentList "--automation=$instance"
```

等窗口出现，在桌面手动打开要编辑的图，再用同一个 PowerShell 获取当前文档。实例名允许字母、数字、连字符和下划线，最长 64 字符。凭据是 64 位十六进制字符。别把凭据写进共享脚本或发给他人。

```powershell
$active = (& $cli --desktop $instance documents | ConvertFrom-Json).documents[0]
& $cli --desktop $instance inspect --document $active.document --expected-version $active.version
```

下面的命令均加 `--desktop INSTANCE`。每次写入后，从响应取新 `version`。桌面切换图纸后重新执行 `documents`。

| 命令 | 参数 | 成功返回 |
|---|---|---|
| `capabilities` | 无 | 与文件模式相同，`backend` 为 `desktop`。验证桌面是否已经连通请用 `documents` |
| `documents` | 无 | `documents` 数组，含当前 `document`、`version`、`dirty`（有未保存编辑）、`pending_interaction`（有进行中的交互） |
| `inspect` | `--document ID [--expected-version VERSION] [--query JSON]` | 与文件模式的查询结构相同 |
| `apply` | `--document ID --expected-version VERSION --batch FILE --key KEY [--dry-run]` | 批次结果、`document`、`version`、`receipt_id`。批次文件仍需 `--read-root` |
| `undo` / `redo` | `--document ID --expected-version VERSION --key KEY` | `result`（`applied` 或 `unchanged`）、`commit_count`、`document`、`version`、`receipt_id` |
| `save` | `--document ID --expected-version VERSION --key KEY --out FILE` | `result: "ok"`、`version`、`commit_count: 0` 及文件回执。需 `--write-root`，另存后桌面仍使用当前路径和脏标记 |
| `render` | `--document ID` 及[图片参数](#导出图片) | 当前文档快照的图片元数据，需 `--write-root` |
| `status` | `--key KEY` | 优先查本地文件回执，找不到时向桌面查编辑回执 |
| `mcp` | 可加读写目录参数 | 以桌面模式启动 MCP |

桌面正在拖动对象或有待提交的编辑时，读图、渲染和编辑可能返回 `interaction_busy`。先在界面完成或取消当前操作，再读一次当前版本。

## 回执、重试和错误

文件输出成功后位置由发请求时的路径决定。编辑另存和桌面保存会在回执中带 `output_version`、`receipt_id`、`artifact_id` 和 `publish_count`。普通图片导出返回 `artifact_id`，没有按键查询的回执。

- `--key` 是客户端为一次操作选的重试标识，长度 1 到 128 字节。给每次新操作一个新键，包括桌面试跑。重发完全相同的请求时才用原键。内容不一致时会遇到 `key_conflict`。
- 同键重发命中回执会带 `replayed: true`，`commit_count` 为 0，文件回执的 `publish_count` 也为 0。
- 超时或断线先查 `status --key KEY`。查文件保存要用同一个日志目录，并授权当初的输出目录。查桌面编辑要找同一实例的同一张图。收到 `commit_unknown` 时，先检查输出文件或桌面当前内容，再决定下一次操作。
- 文件回执在超过 24 小时后访问时失效。桌面编辑回执最多 128 条，仅保存在当前进程内，切换文档或关闭程序后会失效。

普通命令失败时，JSON 含 `result: "failed"` 和 `error`，错误对象有 `code`、`stage`、`exit`，能定位到批次项时还有从 1 开始的 `item`。PowerShell 可用 `$LASTEXITCODE` 读取退出码。成功和失败回执都带 `trace_id`、`workflow_id`。

| 退出码 | 含义与常见处理 |
|---|---|
| 0 | 命令成功。按具体命令检查结果，试跑和无变化同样是成功 |
| 2 | 参数或操作不合法。检查字段、对象 ID、批次项。桌面拒绝的部分操作会归为 `desktop_request_rejected` |
| 3 | 无权限或文件越过授权目录。检查 `--read-root`、`--write-root` 和系统权限 |
| 4 | 版本、回执或状态冲突。常见有 `version_conflict`、`stale_document`、`stale_cursor`、`output_exists`、`key_conflict`、`receipt_busy`、`receipt_not_found`、`interaction_busy`。按错误码重读版本、检查回执或选新输出名 |
| 5 | 文件、图像或桌面连接失败。常见有 `file_not_found`、`invalid_document`、`encode_failed`、`published_unverified`、`render_limit`、`render_missing_glyph`、`desktop_unavailable`。遇到回读失败先核对输出是否已经存在 |
| 6 | 排队超时、结果未知或响应写出失败。常见有 `queue_timeout`、`commit_unknown`。涉及写入时先查回执 |
| 7 | 内部初始化、编码或桥接响应异常。记录错误码及 `trace_id` 后按日志定位 |

## 全链路日志

Windows 默认日志目录为 `%LOCALAPPDATA%\LineToIO\logs`。CLI 写 `cli` 子目录，MCP 写 `mcp` 子目录，桌面日志在日志根目录。文件回执在 `receipts`。可在启动前将 `LINETO_LOG_DIR` 设为另一个绝对路径。要跨进程联查或查询文件回执，相关进程应使用同一个日志根目录。

CLI 和 MCP 默认写 JSON 日志，每行一个事件。启动桌面前可设置 `$env:LINETO_LOG_FORMAT = "json"`。用 `LINETO_LOG` 可调整等级，例如 `automation=info,engine=debug`。文件权限不够时先检查日志目录是否可写。

拿到失败响应，先按 `trace_id` 找本次调用。下面以默认路径为例。若设置过 `LINETO_LOG_DIR`，将 `$logRoot` 换成该目录。

```powershell
$logRoot = Join-Path $env:LOCALAPPDATA "LineToIO\logs"
Get-ChildItem $logRoot -Recurse -File -Include "*.jsonl", "*.log" |
  Select-String -SimpleMatch $doc.trace_id
```

- 看到 `request.received` 可以确认请求进来。接着看 `access.checked`、`document.decode_result`，或桌面联动的 `bridge.sent`、`bridge.received`、`queue.started`、`target.checked`。
- 批次看 `batch.started`、`item.resolved`、`item.finished`，渲染看 `render.started`、`scene.built`、`image.encoded`、`render.finished`。
- 文件发布看 `publish.finished`、`verify.finished`，查回执看 `receipt.reconciled`。最后看 `response.written`、`request.finished`，确认响应是否写给调用方。`commit_count` 和 `publish_count` 可用来核对提交和发布的次数。
- 一套操作跨多次请求时，复用 `workflow_id` 搜整套流程。单次请求跨层查 `span_id` 和 `parent_span_id`，它们把子步骤连到上一步。

## 当前边界

- 输入 `.lto` 最大 128 MiB，支持 v1–v10 JSON 和 v10 单文件容器。另存选择能够无损保留文档的格式。桌面桥传递的保存快照和图片仍各限 8 MiB。
- 视图支持整图、指定区域和对象范围。桌面窗口的当前缩放和视口尚无自动化截图命令。网页卡在图片里显示占位。
- 自动化输出使用新文件名。CLI 文件模式的历史不跨进程保留。需要连续编辑和撤销时，可使用桌面联动或 [无窗口 MCP 会话](MCP.md)。
