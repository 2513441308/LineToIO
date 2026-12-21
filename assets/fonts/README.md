# 随包字体

以下是未修改的上游原版字体。每个字体随相应的 SIL Open Font License 1.1 原文及上游声明分发。保留文件名和版权，字体许可独立于 LineToIO 的代码许可。更新时按固定版本核对文件内容和许可证；不要把系统字体或测试缓存放到此目录。

| 文件 | 官方发行版 | 字节数 | SHA-256 | 许可 |
|---|---|---:|---|---|
| `NotoSansSC-Regular.otf` | [Noto CJK Sans2.004](https://github.com/notofonts/noto-cjk/releases/tag/Sans2.004)，`18_NotoSansSC.zip` | 8331336 | `faa6c9df652116dde789d351359f3d7e5d2285a2b2a1f04a2d7244df706d5ea9` | [OFL-NotoSans.txt](OFL-NotoSans.txt) |
| `NotoSansSC-Bold.otf` | 同上 | 8543168 | `c6cb5a93abaa9edc8ee7463b7ebb7f42d618d40e6ed2f7a5371c97b0b64767c0` | [OFL-NotoSans.txt](OFL-NotoSans.txt) |
| `NotoSerifSC-Regular.otf` | [Noto CJK Serif2.003](https://github.com/notofonts/noto-cjk/releases/tag/Serif2.003)，`14_NotoSerifSC.zip` | 11625800 | `e8f396decc1f0963a016a989c3d8852e863d1350996f573860a80767c83a1cd3` | [OFL-NotoSerif.txt](OFL-NotoSerif.txt) |
| `LXGWWenKaiLite-Regular.ttf` | [霞鹜文楷轻便版 v1.530](https://github.com/lxgw/LxgwWenKai-Lite/releases/tag/v1.530) | 13949472 | `f799a538a3355877e597a0ae04050e897932c9ae7689eb9227c2953c5dd549ea` | [OFL-LXGWWenKaiLite.txt](OFL-LXGWWenKaiLite.txt) |
| `ZhuqueFangsong-Regular.ttf` | [朱雀仿宋 v0.212](https://github.com/TrionesType/zhuque/releases/tag/v0.212)，`ZhuqueFangsong-v0.212.zip` | 8824084 | `558c62730844fe54ba220146ed62f859d4e2880188d92d985f8921c6e3743bc4` | [OFL-ZhuqueFangsong.txt](OFL-ZhuqueFangsong.txt) |
| `LXGWZhenKaiSlabGB-Regular.ttf` | [霞鹜臻楷 v0.828](https://github.com/lxgw/LxgwZhenKai/releases/tag/v0.828) | 17457748 | `0080f74d986f5f232bad9815c947fa68916edcf17c3ffbaf6a2f72021312034c` | [OFL-LXGWZhenKai.txt](OFL-LXGWZhenKai.txt) |
| `Inter-Regular.ttf` | [Inter 4.1](https://github.com/rsms/inter/releases/tag/v4.1)，`Inter-4.1.zip` | 411640 | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` | [OFL-Inter.txt](OFL-Inter.txt) |
| `Inter-Bold.ttf` | 同上 | 420428 | `288316099b1e0a47a4716d159098005eef7c0066921f34e3200393dbdb01947f` | [OFL-Inter.txt](OFL-Inter.txt) |
| `JetBrainsMono-Regular.ttf` | [JetBrains Mono 2.304](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304)，`JetBrainsMono-2.304.zip` | 273900 | `a0bf60ef0f83c5ed4d7a75d45838548b1f6873372dfac88f71804491898d138f` | [OFL-JetBrainsMono.txt](OFL-JetBrainsMono.txt) |
| `JetBrainsMono-Bold.ttf` | 同上 | 277828 | `5590990c82e097397517f275f430af4546e1c45cff408bde4255dad142479dcb` | [OFL-JetBrainsMono.txt](OFL-JetBrainsMono.txt) |
| `SourceSerif4-Regular.ttf` | [Source Serif 4.005R](https://github.com/adobe-fonts/source-serif/releases/tag/4.005R)，`source-serif-4.005_Desktop.zip` | 261868 | `e5a4ee6a3d87bb9024796be390c6771e2a0eb1883dae25effaf57ca01668e24b` | [OFL-SourceSerif.txt](OFL-SourceSerif.txt) |
| `SourceSerif4-Bold.ttf` | 同上 | 271568 | `7cf4f4e1ad74f45058d5bc61716b82560442fbdcd9d3654d2dea96bf6c683d86` | [OFL-SourceSerif.txt](OFL-SourceSerif.txt) |
| `SourceSans3-Regular.ttf` | [Source Sans 3.052R](https://github.com/adobe-fonts/source-sans/releases/tag/3.052R)，`TTF-source-sans-3.052R.zip` | 431196 | `4644c81b86ec9caaa76b634889968ed3c4f4f52f054855933acc7c2b21e53b0f` | [OFL-SourceSans.txt](OFL-SourceSans.txt) |
| `SourceSans3-Bold.ttf` | 同上 | 428176 | `9214b9d95e4231c609802815c2646c98174e2102d0d37f88978a7f8e71006e6a` | [OFL-SourceSans.txt](OFL-SourceSans.txt) |

### 字重与中文覆盖

- **简体中文**：Noto Sans SC（常规和粗体）、Noto Serif SC、霞鹜文楷轻便版、朱雀仿宋技术预览版、霞鹜臻楷 Slab GB。后四种仅随包常规字面，粗体走应用的降级绘制。五种均通过常用图表中文样例「中文图形文字流程审批测试，。」的字符表检查；不代表生僻字全集覆盖。
- **拉丁文字**：Inter、JetBrains Mono、Source Serif 4、Source Sans 3 均提供独立常规/粗体，不覆盖中文样例；混排缺字时回退到随包 Noto Sans SC。JetBrains Mono 的[作者声明](AUTHORS-JetBrainsMono.txt)一并保留。
- Source Han Sans（思源黑体）和 Source Han Serif（思源宋体）与 Noto CJK 分别来自同一合作字体设计。随包已选用 Noto SC 发行版，不再重复分发 Adobe 版，也不把两者的版本号视为相同。

### 本轮未随包的推荐项

| 字体 | 本轮处理 |
|---|---|
| [霞鹜新晰黑](https://github.com/lxgw/LxgwNeoXiHei) / [霞鹜新致宋](https://github.com/lxgw/LxgwNeoZhiSong) | 上游分别为 IPA Font License 1.0，不是 OFL。原样再分发须保留原名、内容和完整协议；衍生版本还有额外条件。本轮不与 OFL 字库一并打包。 |
| 阿里巴巴普惠体 2.0、Tsanger ShuYuan | 免费商用与允许把原始字库随软件再分发不是一回事；未以 OFL 或等效的再分发条款核实，不随包。 |
| Chill Kaiti | 本轮未核实官方发布来源及对应再分发许可，不随包。 |

这些字体若已安装在 Windows 字体目录，且格式和字面可用，仍可在本机候选中使用；应用不会带走或分发系统字体文件。

`cargo build -p lineto` 把本目录复制到可执行文件同级的 `fonts/`。移动或分发时请把该目录一起带上。14 个字体文件合计 71,508,212 字节（约 68.2 MiB）。首屏只同步读取 8,331,336 字节的 Noto Sans SC 常规；其他字面按需读取，系统字体发现只在后台读取元数据。
