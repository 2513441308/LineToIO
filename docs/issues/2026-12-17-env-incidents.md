# 问题登记 · 环境与工具链的三个问题

- 日期：2026-12-17
- 严重程度：低（均不阻塞开发，已全部处理）
- 关联变更：`docs/changes/2026-12-16-env-and-skeleton.md`、`docs/changes/2026-12-17-upstream-sync.md`

## 事件一：git 克隆被失效代理阻断

### 发生情况与影响

- 时间：2026-12-17
- 触发条件：`git clone https://github.com/2513441308/project-workflow-skills.git`
- 错误码：`Failed to connect to 127.0.0.1 port 12450 after 2030 ms`
- 影响：上游同步任务阻塞，无法拉取最新规范
- 发生次数：1 次，重试（绕过代理）后成功

### 首个分歧与原因验证

- 现象：直连 `https://github.com` 返回 HTTP 200（`curl` 验证），但 `git clone` 试图连本地 12450 端口
- 原因：`git config --global http.proxy` 和 `https.proxy` 都配置为 `http://127.0.0.1:12450`，该代理服务当时未运行
- 证据：`git config --global --get http.proxy` 输出 `http://127.0.0.1:12450`；`netstat` 未发现该端口监听
- 确认程度：已确认

### 同类入口和成功样本核查

- 受影响的同类操作：所有 `git clone` / `fetch` / `push` 到 GitHub 的操作
- 本次未受影响的原因：12-16 的克隆成功，说明当时代理可用；代理服务是之后停止的
- 未检查：HTTPS 环境变量（`HTTP_PROXY` 等）为空，不影响
- 未验证：其他工具（`cargo`、`curl`）是否也读这个代理配置——`curl` 直连成功，说明它没读

### 应对方案与验收

- **已采用的止损**：用 `git -c http.proxy= -c https.proxy= clone ...` 临时绕过
- **未采用的方案**：改全局配置（`git config --global --unset`）——会改变用户环境，超出授权
- **建议用户自查**：确认 12450 代理是否仍需要；若不需要，可自行 `git config --global --unset http.proxy` 和 `--unset https.proxy`
- **验收**：本次克隆成功，`git log` 显示上游最新提交 `b5953f5`

### 实际变更与状态

- 已解决，未改动任何全局配置。后续若再遇到，可直接复制绕过命令。

---

## 事件二：删除 `project-development` 目录报"设备或资源忙"

### 发生情况与影响

- 时间：2026-12-17，上游同步过程中
- 触发条件：`rm -rf project-development`
- 错误：`rm: cannot remove 'project-development': Device or resource busy`
- 影响：无法按计划"删除后整体复制"，临时改为覆盖式复制
- 发生次数：1 次

### 首个分歧与原因验证

- 现象：目录内容已被清空（`ls -la` 只有 `.` 和 `..`），但目录本身删不掉
- 候选原因：有进程持有该目录句柄。`tasklist` 显示当时有 `claude.exe` 和两个 `python.exe` 在运行
- 确认程度：**未完全确认**——没有进一步查是哪个进程持有句柄
- 直接后果：无数据损失，因为目录内容在删除前已确认全部为上游文件

### 同类入口和成功样本核查

- 本次采用的替代方案：`cp -r .tmp-pws/project-development/. ./project-development/`
- 验证：`diff -rq project-development .tmp-pws/project-development` 输出 0 处差异
- 说明：覆盖式复制能达到与"删除后复制"相同的效果，前提是目标目录没有多余文件

### 应对方案与验收

- **已采用**：覆盖式复制 + `diff` 验证一致性
- **预防**：后续同步流程改为"先 `cp -r` 覆盖，再用 `diff -rq` 验证，最后清理 `diff` 中标记的"Only in 目标"多余文件"
- **验收**：`diff` 0 差异、`check_skill.py` 通过
- **未解决**：该目录本身仍无法删除，但内容已正确；若后续需要彻底删除整个项目目录，可能需先关闭占用进程

### 实际变更与状态

- 已解决（以覆盖方式）。记录在 `docs/changes/2026-12-17-upstream-sync.md` 的"未验证项"。

---

## 事件三：后台克隆进程被内存压力终止，造成工作区损坏

### 发生情况与影响

- 时间：2026-12-16
- 触发条件：`mermaid` 和 `d2` 两个仓库的后台浅克隆，系统内存不足
- 通知：`Background command was stopped because the system is running low on memory`
- 实际状态：Git 对象库完整（mermaid 19485 个对象、d2 4496 个对象在 pack 内），但工作区文件未检出，索引为空
- 影响：两个参考项目表面"克隆成功"（能读到 HEAD 提交），实际文件缺失
- 发生次数：2 个仓库同时受影响

### 首个分歧与原因验证

- 现象：`git log` 显示有提交，但 `git status` 显示所有文件为 `D`（删除）状态，`git ls-files` 返回 0
- 原因：clone 分"下载对象"和"检出工作区"两阶段，进程在检出阶段被终止
- 佐证：`.git` 目录大小正常（mermaid 32M），`git cat-file -t HEAD^{tree}` 返回 `tree`，说明对象完好
- 确认程度：已确认

### 同类入口和成功样本核查

- 同类风险：所有后台运行的 `git clone`
- 本次未受影响：其余 17 个仓库克隆完整
- 本次的另一现象：残留 `index.lock`（0 字节），说明进程在写索引时被终止

### 应对方案与验收

- **已采用**：确认无 git 进程运行 → 删除残留 `index.lock` → `git checkout -f HEAD -- .` 从本地对象库恢复
- **未采用**：重新克隆（浪费带宽，且对象库本来就完好）
- **结果**：mermaid 恢复 18041 个文件，d2 恢复 4084 个文件，`git status` 干净
- **预防**：后台批量克隆时避免同时运行两个大仓库；克隆完成后用 `git -C <dir> status --short` 验证工作区完整，而不是只看 `git log`

### 实际变更与状态

- 已解决。记录在 `docs/changes/2026-12-16-env-and-skeleton.md` 的"二次事故"条目。

## 历史追溯

- 三个问题都发生在 2026-12-16 至 12-17 的项目初始化阶段，与产品代码无关。
- 无历史遗留：三个问题均已闭环，未留下需要后续修复的存量风险。
- 已知未决：`project-development` 目录的句柄占用原因未查明，但不影响使用。

## 应对方案与验收（汇总）

| 问题 | 状态 | 预防措施 | 验证方式 |
|---|---|---|---|
| git 代理失效 | 已解决 | 记住绕过命令；建议用户自查代理配置 | 克隆成功 |
| 目录占用 | 已绕过 | 同步流程改用覆盖 + diff 验证 | diff 0 差异 |
| 克隆工作区损坏 | 已恢复 | 克隆后用 `git status` 验证，不只查 `git log` | 文件数恢复、status 干净 |

## 实际变更与状态

- 三个问题均不产生代码变更。
- 相关记录：`docs/changes/2026-12-16-env-and-skeleton.md`、`docs/changes/2026-12-17-upstream-sync.md`
- 未验证项：目录占用根因、12450 代理的用途。
