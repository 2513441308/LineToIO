# 内存对照实验 · 字体加载策略

## 目的

用户反馈"Rust 写的功能还这么少，不应该占用这么高"。本实验隔离变量，量化中文字体加载对内存的影响，避免凭感觉归因。

## 方法

- 构建：`cargo build --release --offline -p lineto`
- 测量：启动后等待 6 秒（稳定态），`Get-Process lineto | Select WorkingSet,PrivateMemorySize64`
- 每次测完 `taskkill` 结束进程，保证互不影响
- 环境：Windows 11，Rust 1.99.1，egui/eframe 0.36.2

## 结果

| 组 | 配置 | 工作集 | 私有内存 |
|---|---|---|---|
| A | 不加载任何 CJK 字体（环境变量开关） | 118.2 MB | **65.7 MB** |
| B | `msyh.ttc` 整包，挂到 Proportional + Monospace | 157.0 MB | **103.5 MB** |
| C | `msyh.ttc` index 0，只挂 Proportional | 156.3 MB | 103.8 MB |
| D | `simhei.ttf`（单字体 TTF） | 137.1 MB | **84.7 MB** |

## 结论

1. **字体是内存的主要变量**：A 与 B 相差约 38 MB 私有内存，而 `msyh.ttc` 文件本身只有 18.8 MB。
2. **TTC 集合的解析开销大于文件体积**：B→C 修改 index 和挂载族，内存几乎不变（+0.3 MB 在测量噪声内），说明 epaint 解析 TTC 时加载整个集合，`index` 只影响选用哪个面，不影响加载量。
3. **单字体 TTF 有效**：C 与 D 相差约 19 MB，与 `simhei.ttf` 比 `msyh.ttc` 小约 9.5 MB 的关系相符（字形缓存约两倍于文件）。
4. **框架基线约 66 MB**：A 组已不含字体，剩余为 eframe + glow + winit + GPU 上下文 + 窗口系统的固定成本。这部分无法通过优化本项目代码消除，换 GUI 框架才可能改变。

## 采用方案

改用 `simhei.ttf` 优先、`msyh.ttc` 兜底，只挂 `Proportional`。界面中文字体从雅黑变为黑体，视觉上略有差异，可接受。

## 未验证

- 未测不同 DPI 下的字体缓存增量。
- 未测长时间运行后内存是否增长（字形缓存会随显示字符数增加）。
- 未对比其他 GUI 框架（iced、slint）的基线内存，缺乏横向数据。
