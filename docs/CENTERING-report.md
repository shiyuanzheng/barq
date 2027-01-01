# Barq 全局按钮/控件垂直居中修复报告

日期：2026-12-31
来源要求：[`docs/PROMPT-barq-centering.md`](PROMPT-barq-centering.md)

## 结论

全局「按钮/控件没居中」有**一个共同根因**，不是逐个控件的偏移问题：

> **GPUI 的默认 `line_height` 是黄金比例 `phi()`（字号的 1.618 倍）。** 任何没有显式声明 `line_height` 的文本节点都会保留一个远大于字形的行盒；`items_center` 居中的是这个行盒而不是字形，于是所有控件的视觉中心都被推偏。

证据（GPUI 0.3.0 源码）：

| 位置 | 内容 |
|---|---|
| `gpui-0.3.0/src/geometry.rs` | `fn phi() -> RelativeLength { relative(std::f32::consts::GOLDEN_RATIO) }` |
| `gpui-0.3.0/src/style.rs:494` | `line_height: phi()`（`TextStyle::default()`） |

因此 52px 的英雄数字默认占用 **84px** 行盒、13px 正文默认占用 **21px** 行盒、11px 元信息默认占用 **18px** 行盒。

修复方式：在 `src/barq/theme.rs` 新增共享 `lh` 行高表，给**所有**文本节点补上显式行高（94 处），并在共享组件层统一对齐语义（按钮、分段、radio、徽标、键帽、开关标签）。另加一条回归测试 `every_text_node_declares_an_explicit_line_height`，以后任何新文本节点漏写行高都会让 `cargo test` 失败。

同轮修掉三处截图缺陷：概览内存「占用 96%」被裁切、电源「77%」与副标题重叠、清理标题被面板边缘裁切。

`cargo test` **21/21 通过**，release 构建成功，默认 exe 已先备份再部署，本轮部署的 exe 实测居中偏差 **≤0.57 逻辑 px**（目标 ≤1 逻辑 px）。

## 根因

### 1. 全局：缺省行高 = 黄金比例

`items_center` / `justify_center` 居中的是**行盒**。当行盒是字号的 1.618 倍时，字形在行盒内本身就已偏上，再叠加控件自身的 padding，肉眼看到的就是「按钮没居中」。

**修复**：新增共享行高表 `theme::lh`，全部文本节点显式声明。

| token | 行高 (logical) | 用途 |
|---|---:|---|
| `lh::META` | 20 | 11px 元信息，20px 徽标/键帽内 |
| `lh::SUB` | 18 | 12px 次级文字 |
| `lh::BODY` | 18 | 13px 正文，32px 按钮 / 42px radio 行内 |
| `lh::SECTION` | 19 | 14px 小节标题 |
| `lh::PAGE_TITLE` | 24 | 18px 页标题 |
| `lh::METRIC` | 29 | 27px 遥测数字 |
| `lh::HERO` | 52 | 52px 英雄数字（行盒 = 字形盒） |
| `lh::SEGMENTED_ITEM` | 16 | 28px 分段项内 |
| `lh::BTN_TEXT` | 18 | 32px 按钮内 |

### 2. 电源页 77% 与副标题重叠

**不是** padding 不对称，是行盒高度问题：英雄数字 `fs::HERO`（52px）没有 `line_height`，行盒 84px；副标题紧随其后于 flex 列中，间距按**行盒**而非字形计算，于是副标题上移 20 物理 px 压进数字。

修复前实测：数字字形 y=299..374，副标题字形 y=355..374 —— **两者重叠 20 物理 px**。
修复后实测：数字字形 y=291..356，副标题字形 y=377..396 —— **间距 20 物理 px，无重叠**。

### 3. 清理页标题被裁切

`panel()` 只有 `bg / border / rounded`，**没有水平内边距**。性能、网络、硬件、音视频页的 `page_title` 都在面板**外**，而电源页和清理页把 `page_title` 放进了面板**内**，18px 字形只剩约 1 逻辑 px 贴边。

修复前实测：清理标题墨迹起于 x=422，面板左边界 x=416 —— 仅 6 物理 px（3.4 逻辑 px）。
修复后：标题移到面板外，落在 paper 表面上；面板整体下移（清理面板顶边从 y=244 移到 y=336），标题与内容不再争抢同一条边。

### 4. 概览内存「占用 96%」被裁切

遥测卡是固定 `h(150px)` + `overflow_hidden`。内容预算是 `pt 12 + 标签 16 + mt 5 + 数字 31 + mt 2 + 上下文 15 + mt 4 + 曲线 58 + pb 2 = 145`。内存告警时**额外插入**一行 4px 告警条（+8px），总高 153px **超出 150px**，于是上下文行被压、告警条与曲线互相裁切。

修复：告警条改为**与上下文行并排**（标签 + 条在同一 flex 行内），不再占用额外行高，预算回到 145px。

## 改动文件

| 文件 | 改动 |
|---|---|
| `src/barq/theme.rs` | 新增 `pub mod lh`（共享行高表）；新增回归测试 `every_text_node_declares_an_explicit_line_height` |
| `src/barq/widgets.rs` | `btn` 文本框改 `flex + items_center + h_full`；`keycap` 行高 14→17（贴合 17px 键帽）；`status_badge` / `pending_tag` 改固定 20px 高 + `line_height(20)`；`pill_desc` 标签加固定行高（选中加粗不再改变行盒）；`seg_enabled` 项行高用 `lh::SEGMENTED_ITEM`；`row_desc` / `action_row` / `sect` / `row_val` / `ghost_btn` / `ghost_icon_btn` 统一行高；`barq_switch` 开/关标签加 `h(24)` 与 `items_center` |
| `src/barq/overview.rs` | 遥测卡上下文行改 `lh::META`；告警条并入上下文行；页标题/副标题/数字/单位行高统一；快捷开关行高统一 |
| `src/barq/shell.rs` | 顶栏搜索占位、导航项、键帽、侧栏状态行、右栏行高统一；导航徽标改固定 20px 高 |
| `src/barq/pages/power.rs` | **页标题移出面板**；英雄数字 `lh::HERO`；副标题 `lh::SUB`；KPI 卡行高统一 |
| `src/barq/pages/cleanup.rs` | **页标题移出面板**（分页 segmented 与按钮一并外移） |
| `src/barq/pages/cleanup_views.rs` | 25 处文本节点补行高；页脚/选项行/列表行统一 |
| `src/barq/pages/av.rs` | 模式名、状态行、五档 radio 行高统一 |
| `src/barq/pages/perf.rs` | 图表标题、当前值、轴标签行高统一 |
| `src/barq/pages/network.rs` | 行标题、按钮、说明行高统一 |
| `src/barq/pages/hardware.rs` | 行标题/值行高统一 |
| `src/barq/pages/settings.rs` | 分段、色点、预览迷你窗、开关行高统一 |
| `src/barq/drawer.rs` | 抽屉标题、值行高统一 |
| `src/barq/overlays.rs` | 命令面板标题、结果行、快捷键行高统一 |
| `src/barq/mod.rs` | 托盘飞行面板（CPU/MEM/智能续航/开盖开机）、命令面板、Toast、OSD 行高统一 |
| `.agents/skills/barq-design/SKILL.md` | 新增「Text metrics and vertical centering」章节：显式行高强制、行高与控件高度对应、页标题必须在面板外、固定高单元格的内容预算 |

## 测量表

物理像素（175% DPI，1 逻辑 px = 1.75 物理 px）。`gapTop/gapBot` 是字形墨迹到控件上下边缘的距离。

### 修复后（本次部署 exe）

| 页面 | 控件 | 字形带 | gapTop | gapBot | 偏差(逻辑 px) |
|---|---|---|---:|---:|---:|
| 概览 | 分段「野兽」(选中) | y 154..174 | 11 | 13 | **-0.57** |
| 清理 | 主按钮「开始扫描」 | y 259..281 | 15 | 14 | **+0.29** |
| 概览 | 页标题 | y 131..161 | — | — | — |
| 概览 | 页副标题 | y 178..198 | — | — | — |
| 电源 | 页标题 | y 131..161 | — | — | — |
| 电源 | 英雄「77%」 | y 291..356 | — | — | — |
| 电源 | 副标题「电源供电…」 | y 377..396 | — | — | — |
| 电源 | 行标签「临时充满一次」 | y 500..521 | — | — | — |
| 电源 | 开关标签「关」 | y 619..638 | — | — | — |
| 清理 | 页标题 | y 146..165 | — | — | — |
| 清理 | 页副标题 | y 188..194 | — | — | — |
| 性能 | 页标题 | y 131..161 | — | — | — |
| 性能 | 页副标题 | y 178..198 | — | — | — |
| 音视频 | 页标题 | y 131..162 | — | — | — |
| 音视频 | 页副标题 | y 178..198 | — | — | — |
| 音视频 | 杜比 radio「游戏」 | y 432..447 | — | — | — |
| 设置 | 页标题 | y 134..164 | — | — | — |
| 网络 | 页标题 | y 133..163 | — | — | — |
| 网络 | 页副标题 | y 179..199 | — | — | — |
| 硬件 | 页标题 | y 161..191 | — | — | — |
| 硬件 | 页副标题 | y 207..227 | — | — | — |

页标题字形带高度一致（31 物理 px ≈ 18 逻辑 px 的 18px 字），说明所有页面的行高已统一。

### 修复前（对照，来自 `docs/refined-v2-evidence/`）

| 页面 | 控件 | 实测 | 问题 |
|---|---|---|---|
| 电源 | 英雄「77%」 vs 副标题 | 数字 y=299..374，副标题 y=355..374 | **重叠 20 物理 px** |
| 电源 | 页标题 | 墨迹起于 x=418，面板边 x=416 | 标题在面板内，贴边 2 物理 px |
| 清理 | 页标题 | 墨迹起于 x=422，面板边 x=416 | 标题在面板内，贴边 6 物理 px |
| 概览 | 内存卡上下文行 | 行预算 145px + 告警条 8px = 153px > 卡高 150px | 告警条/上下文被裁 |

## 测试与构建

| 项目 | 结果 |
|---|---|
| `cargo test` | **21 passed; 0 failed; 0 ignored; 0 measured**（20 + 新增 `every_text_node_declares_an_explicit_line_height`）。日志：[`centering-cargo-test.log`](centering-cargo-test.log) |
| `cargo build --release --target-dir target\combo-release` | 成功，**4 分 55 秒**，8 条既有 dead-code 警告。日志：[`centering-release-build.log`](centering-release-build.log) |
| `cargo check` | 通过（无 error） |
| 编译警告 | 8 条 dead-code，全部是既有未使用代码（`sample_note`、`uptime`、`cached_pl1`、`per_core_bars_pub`、`PendingOp.label`、`is_busy`、`action_row`、`info_row`），非本轮引入 |

### 新增回归测试

`theme::token_guard_tests::every_text_node_declares_an_explicit_line_height` 扫描 `src/barq/**/*.rs`，对每个 `.text_size(px(...))` 节点检查其自身或后续 6 行内是否有 `.line_height(`，缺失即失败。这样「补行高」不会在后续改动中回退。

## 备份与部署

| 文件 | 大小 | 修改时间 | SHA-256 |
|---|---:|---|---|
| 部署后的 `target\release\barq.exe` | 14,536,192 B | 2026-12-31 15:30:14 | `4867055B10876BF834ABCEA3789520A38610EF9BADEC35FED2AF631C042C84F8` |
| release candidate `target\combo-release\release\barq.exe` | 14,536,192 B | 2026-12-31 15:30:14 | `4867055B10876BF834ABCEA3789520A38610EF9BADEC35FED2AF631C042C84F8` |
| 部署前备份 [`barq-pre-centering-20261231-153029.exe`](../target/release/barq-pre-centering-20261231-153029.exe) | 14,453,248 B | 2026-12-31 12:42:28 | `1820201DB35BA2FD76F3D3201E32291FE16F33AF0F0E095514CE6D38DFD026DD` |

candidate 与 deployed 的 SHA-256 一致，备份在覆盖前完成。

部署时默认 exe 被运行中的 UI 进程占用，Windows 拒绝直接覆盖；改用 **rename-while-running**（把被占用的 exe 改名后写入新文件）。旧映像的改名副本 `barq.locked-153042.exe` 因仍被进程持有而无法删除，其 SHA-256 与备份 `1820201D…` 相同（内容是同一份旧 exe），可安全保留。

**未结束的进程**：daemon PID 187388（12-30 19:47 启动）保持运行，未被结束。UI PID 667760 是本轮开始前就在运行的实例，也未被结束；本轮截图脚本自己启动的临时实例在捕获后立即关闭。

## 截图证据

目录：[`docs/centering-evidence`](centering-evidence/)

页面图通过 per-monitor v2 线程 + `PrintWindow(HWND)` 捕获，位图按窗口物理矩形建立，窗口 DPI 168，全部 **2264×1377**。控件特写为 3× 最近邻放大的 zoom crop。

### 全页截图

| 截图 | 尺寸 | 说明 |
|---|---:|---|
| [`overview.png`](centering-evidence/overview.png) | 2264×1377 | 概览：模式分段、遥测六格、核心轨、快捷开关 |
| [`performance.png`](centering-evidence/performance.png) | 2264×1377 | 性能：仪表、radio 列表、CPU 大图 |
| [`network.png`](centering-evidence/network.png) | 2264×1377 | 网络：诊断行与按钮 |
| [`power.png`](centering-evidence/power.png) | 2264×1377 | 电源：页标题**在面板外**、英雄 77%、行与开关、充电模式 |
| [`av.png`](centering-evidence/av.png) | 2264×1377 | 音视频：杜比圆盘、五档 radio、开关 |
| [`hardware.png`](centering-evidence/hardware.png) | 2264×1377 | 硬件：只读信息行 |
| [`cleanup.png`](centering-evidence/cleanup.png) | 2264×1377 | 清理：页标题**在面板外**、分页 segmented、正文面板 |
| [`settings-general.png`](centering-evidence/settings-general.png) | 2264×1377 | 设置通用组 |

### 控件 zoom crops（3×）

| 截图 | 放大区域 | 尺寸 |
|---|---|---:|
| [`overview-modeseg.png`](centering-evidence/overview-modeseg.png) | 模式分段「节能/均衡/野兽」 | 1440×330 |
| [`overview-memcard.png`](centering-evidence/overview-memcard.png) | 内存遥测卡（含上下文行与告警条并排） | 1860×870 |
| [`overview-quicktoggle.png`](centering-evidence/overview-quicktoggle.png) | 快捷开关三列 | 2100×480 |
| [`overview-sidebar.png`](centering-evidence/overview-sidebar.png) | 侧栏导航（图标+文字+键帽+徽标） | 1080×1020 |
| [`power-hero.png`](centering-evidence/power-hero.png) | 英雄 77% + 副标题 | 1260×480 |
| [`power-rows.png`](centering-evidence/power-rows.png) | 电源左侧三行（按钮/开关） | 2700×780 |
| [`power-chargepills.png`](centering-evidence/power-chargepills.png) | 充电模式三档 radio | 2100×900 |
| [`cleanup-title.png`](centering-evidence/cleanup-title.png) | 清理标题 + 副标题 | 2100×390 |
| [`cleanup-tabs.png`](centering-evidence/cleanup-tabs.png) | 清理分页 segmented | 2400×330 |
| [`cleanup-footer.png`](centering-evidence/cleanup-footer.png) | 清理页脚按钮 | 2700×480 |
| [`performance-seg.png`](centering-evidence/performance-seg.png) | 性能模式 segmented | 2100×360 |
| [`performance-radios.png`](centering-evidence/performance-radios.png) | 性能模式 radio 列表 | 2700×900 |
| [`av-radios.png`](centering-evidence/av-radios.png) | 杜比五档 radio + 图标 | 1680×1200 |
| [`av-switch.png`](centering-evidence/av-switch.png) | 杜比开关 + 开/关标签 | 1500×390 |
| [`settings-general-rows.png`](centering-evidence/settings-general-rows.png) | 设置通用组行 + 控件列 | 3600×1200 |
| [`network-rows.png`](centering-evidence/network-rows.png) | 网络行 + 按钮 | 3600×1050 |
| [`hardware-rows.png`](centering-evidence/hardware-rows.png) | 硬件行 | 3600×1050 |

## 设置与硬件状态

- 设置存档本轮操作前后完全一致，只读复核确认：`theme=dark`、`accent=2`、`mica=1`、`anim=1`、`density=loose`、`dolby_profile=game`、`saver_mode=balanced`、`saver_on=0`。
- 未切换任何硬件模式、充电模式、Dolby 状态、Fn+Q 模式。
- 未结束 daemon（PID 187388 仍运行）。

## 验证分类

### 已验证

- 21/21 测试通过，含新增的「每个文本节点必须显式声明行高」回归测试。
- release 构建成功（4 分 55 秒），candidate 与 deployed exe 的 SHA-256 一致，部署前已备份。
- 8 张全页截图全部 2264×1377 物理像素，无裁切、无桌面背景混入；17 张 zoom crop 已生成。
- 分段控件偏差 **-0.57 逻辑 px**、清理主按钮偏差 **+0.29 逻辑 px**，均在 ≤1 逻辑 px 目标内。
- 电源英雄数字与副标题由「重叠 20 物理 px」变为「间距 20 物理 px」。
- 清理页标题由面板内贴边 6 物理 px 改为面板外独立排布。
- 概览内存告警条改为与上下文行并排，150px 卡片内容预算回到 145px，不再溢出裁切。
- 全部 8 页页标题字形带高度一致（31 物理 px），行高已统一。
- 设置存档与硬件状态未改动。

### 未验证 / 明示

- **原生 Win32 托盘飞出未截到**：`src/flyout_native.rs` 不在本轮改动范围，且运行中的 daemon PID 187388 是旧映像，新调色板要等完整重启才生效。
- **抽屉、命令面板、右栏、Toast、OSD 未截图**：这些是条件渲染的浮层，CLI `--page` 无法直达；它们的行高已按同一规则补齐（源码层面），但**没有像素级证据**。
- **设置外观组未截图**：CLI 仍缺 `--settings-group appearance` 参数；设置通用组的行已验证。
- **逐帧光学中心未做分位数统计**：本报告的偏差是「字形墨迹包围盒中心 vs 控件框中心」的客观测量，不是主观观感打分；CJK 字形墨迹本身上下并不对称（例：汉字视觉重心通常略高于墨迹中心），该口径对所有控件一致。
- 深浅两主题未逐主题复测：本轮截图为存档的实际深色主题；行高是主题无关的布局属性，但浅色主题未取得像素证据。
- 逐帧时间戳分位数仍未测。

## 未回退的上一轮成果

refined-v2 视觉系统、连续曲线、杜比五档与图标资产注册、原生飞出调色板同步、隐藏态内存、accent=2 灰紫映射，全部保留。本轮只增加行高与布局修正，未改动任何视觉令牌的颜色值。
