# Barq 精修 v2 落地报告

日期：2026-12-31（第二次验收修正轮）

## 结论

本轮针对验收提出的两个问题给出根因级修复并给出像素级证据：

1. **Dolby 圆盘中心没有图标。** 根因不是颜色或对比度，而是**图标资产从未注册到应用的 `AssetSource`**。`IconName::Clapperboard` / `Music` / `Gamepad2` 虽然是合法枚举、能编译，但 GPUI Kit 默认 `Assets` 只注册 101 个图标；Barq 的 `CombinedAssets` 只注册默认 `Assets` 加上 `BarqIcons` 小集合，其中缺少这三项。`CombinedAssets.load()` 找不到对应 SVG，图标元素便没有任何可绘制内容，圆盘只剩一个空面。修复方式是在 `src/barq/mod.rs` 的 `icon_assets!(BarqIcons, [...])` 中补入 `Clapperboard, Music, Gamepad2, Mic`（`SlidersHorizontal` 原本已在列），并新增回归测试 `av_icon_asset_tests::all_five_dolby_mode_icons_are_registered_assets`，逐个断言五档 Dolby 图标都能从 `CombinedAssets` 加载。修复后中心图标区实测有 **3,644 个亮色像素**（亮度 > 170），五档列表图标列也各有 61–125 个亮色像素。
2. **截图被裁切、混入桌面背景。** 根因是捕获线程 **DPI-unaware**：`GetWindowRect` 返回逻辑尺寸 1294×787，而窗口实际 DPI 为 168，物理矩形是 2264×1377。修复方式是让捕获线程先 `SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2)`，再按物理矩形建位图、`SetResolution(dpi, dpi)`，并用 `PrintWindow` 针对 HWND 捕获。实测已验证该线程下 `GetWindowRect` 返回 2264×1377。全部 8 张页面图现在都是 **2264×1377**，四角像素均为窗口自身表面色，桌面背景不再混入，顶栏右端、右列与底边全部入画。

`cargo test` **20/20 通过**，release 构建成功，默认 exe 已先备份再部署，本轮部署的 exe 冷启动首帧 **1,282 ms**、帧驱动 **64.3–65.3 fps**、UI CPU **0.0–3.2%**。

## 本轮改动文件

- `src/barq/mod.rs`：`icon_assets!(BarqIcons, ...)` 补入 `Clapperboard, Music, Gamepad2, Mic`；新增 `av_icon_asset_tests` 资产注册回归测试模块。
- `docs/REFINED-v2-report.md`：本文件（重写）。
- `.learnings/ERRORS.md`：记录一次 `rtk` 搜索包装器失败（与产品代码无关）。

上一轮（精修 v2 主体）的改动文件保持不变，详见文末「上一轮改动」。

## 根因一：Dolby 图标不渲染

### 证据链

| 环节 | 观察 |
|---|---|
| 枚举层 | `IconName` 包含 `Clapperboard` / `Music` / `Gamepad2` / `Mic`，编译通过 |
| 资产层 | `CombinedAssets` 只注册默认 `Assets`（101 个图标）+ `BarqIcons` 小集合 |
| 回归测试 RED | 未注册时 `cargo test all_five_dolby_mode_icons_are_registered_assets` 失败：`missing registered SVG for Dolby mode movie` |
| 回归测试 GREEN | 补注册后同一测试通过：`1 passed; 19 filtered out` |
| 像素验证 | 修复后中心图标区亮色像素 3,644（见「截图证据」） |

### 为什么对比度测试没抓到

`theme::token_guard_tests::dolby_disc_ink_is_legible_when_enabled_or_disabled_in_both_themes` 只验证 `tok::dolby_icon_hex()` 返回的颜色与圆盘面的对比度 ≥ 4.5:1。它证明的是**颜色选对了**，与**该颜色是否被画出来**完全无关 —— 资产缺失时图标元素不渲染任何像素，颜色再正确也无从体现。这正是上一轮「对比度通过但圆盘仍是空心白圆」的原因。

## 根因二：截图裁切

| 环节 | 观察 |
|---|---|
| 默认线程 | `GetWindowRect` = 1294×787（逻辑尺寸，DPI 虚拟化） |
| DWM visible frame | 2244×1367（屏幕可用区，非窗口） |
| `PER_MONITOR_AWARE_V2` 线程 | `GetWindowRect` = 2264×1377（物理矩形） |
| 窗口 DPI | `GetDpiForWindow` = 168（175%） |
| 修复后成图 | 8 张页面图全部 2264×1377 |

物理矩形 2264×1377 = 逻辑 1294×787 在 168 DPI 下的正确尺寸。旧捕获之所以「右侧和底部被切」，是因为位图按逻辑尺寸建立，只画下了物理窗口的左上角约 57%×57%。

## 测试与构建

| 项目 | 结果 |
|---|---|
| `cargo test all_five_dolby_mode_icons_are_registered_assets` | **1 passed; 0 failed; 19 filtered out**（RED→GREEN 已确认，见「证据链」） |
| `cargo test`（全套） | **20 passed; 0 failed; 0 ignored; 0 measured**。日志：[`refined-v2-cargo-test.log`](refined-v2-cargo-test.log) |
| `cargo build --release --target-dir target\combo-release` | 成功，**4 分 55 秒**，8 条既有 dead-code 警告。日志：[`refined-v2-release-build.log`](refined-v2-release-build.log) |
| `cargo test` 编译警告 | 8 条 dead-code（`sample_note`、`uptime`、`cached_pl1`、`per_core_bars_pub`、`PendingOp.label`、`is_busy`、`action_row`、`info_row`），全部为既有未使用代码，非本轮引入 |
| `git diff --check` | 通过 |
| `cargo fmt --check` | 未通过。报告的是仓库多处**既有**格式差异（`build.rs`、`actions.rs`、`tray.rs` 等）。未跑全仓格式化，避免引入与本次精修无关的大量改动 |

## 备份与部署

| 文件 | 大小 | 修改时间 | SHA-256 |
|---|---:|---|---|
| 部署后的 `target\release\barq.exe` | 14,453,248 B | 2026-12-31 12:42:28 | `1820201DB35BA2FD76F3D3201E32291FE16F33AF0F0E095514CE6D38DFD026DD` |
| release candidate `target\combo-release\release\barq.exe` | 14,453,248 B | 2026-12-31 12:42:28 | `1820201DB35BA2FD76F3D3201E32291FE16F33AF0F0E095514CE6D38DFD026DD` |
| 部署前备份 [`barq-pre-refinedv2-iconfix-20261231-124316.exe`](../target/release/barq-pre-refinedv2-iconfix-20261231-124316.exe) | 14,451,712 B | 2026-12-31 12:16:44 | `58D180DD42D42B2008FE84DA1615F64A4A48D7C6B1E20D90B1008C496E5507FD` |

candidate 与 deployed 的 SHA-256 一致，备份在覆盖前完成。

**未结束的进程**：daemon PID 187388（12-30 19:47 启动）与 UI PID 608040（12-31 11:10 启动）都保持运行，未被结束；二者内存映像仍是旧版，本轮新代码需完整重启 Barq 后才会在常驻进程中生效。本轮测量用的临时实例由我启动、测完已自行关闭，未触碰上述两个进程。

## 截图证据

目录：[`docs/refined-v2-evidence`](refined-v2-evidence/)

全部页面图通过 per-monitor v2 线程 + `PrintWindow(HWND)` 捕获，位图按窗口物理矩形建立，窗口 DPI 168。

| 截图 | 文件尺寸 | 说明 |
|---|---:|---|
| [`overview.png`](refined-v2-evidence/overview.png) | 2264×1377 | 完整主窗口；遥测曲线占格子下半部，核心为横向浅轨道 + 填充 + 百分比 |
| [`performance.png`](refined-v2-evidence/performance.png) | 2264×1377 | 完整主窗口 |
| [`network.png`](refined-v2-evidence/network.png) | 2264×1377 | 完整主窗口 |
| [`power.png`](refined-v2-evidence/power.png) | 2264×1377 | 完整主窗口 |
| [`av.png`](refined-v2-evidence/av.png) | 2264×1377 | 五档图标行；**圆盘中心图标已渲染** |
| [`hardware.png`](refined-v2-evidence/hardware.png) | 2264×1377 | 完整主窗口 |
| [`cleanup.png`](refined-v2-evidence/cleanup.png) | 2264×1377 | 完整主窗口 |
| [`settings-general.png`](refined-v2-evidence/settings-general.png) | 2264×1377 | 完整主窗口；设置通用组 |
| [`flyout-preview.png`](refined-v2-evidence/flyout-preview.png) | 619×733 | 独立 GPUI 飞出预览；**不是**原生 Win32 托盘飞出 |

### 像素级验收数据（av.png）

| 探测项 | 区域（物理像素） | 结果 |
|---|---|---|
| 圆盘中心图标区 | 中心 (630, 426)，102×102 | **LightPixels = 3,644**（亮度 > 170），DarkPixels = 6,648，Mid = 112 |
| 五档列表图标列 | x = 1786–1818，各行中心 y = 270 / 350 / 430 / 510 / 590 | 亮色像素 **125 / 86 / 107 / 61 / 84** —— 五档图标全部可见 |
| 五档列表文本行 | x = 1780–1960 | 5 个文本行（y ≈ 280 / 360 / 440 / 520 / 600）均有亮色像素 |
| 旧版对照 | 旧 `av.png` 1294×787，中心 x=326,y=220，58×58 | DarkPixels = **0**，LightPixels = 3,364，DistinctColors = 3（空心白圆，无图标） |

主题说明：本轮截图时设置存档为 `theme=dark`（深色主题），圆盘面 `panel()` 亮度约 61，激活态图标色 `0xe9edf3` 亮度约 237，因此「亮色像素」即为图标的直接证据。

### 设置外观页仍缺图

现有 CLI `--page` 只接受顶层页索引 0–7，`--page 7` 打开设置且 `Slow::default().settings_group` 为 0（通用组）。**缺少 `--settings-group appearance`（或等价参数）**，因此本轮仍没有设置外观组截图。没有擅自新增 CLI 参数。

### 原生托盘飞出

`src/flyout_native.rs` 的深浅两套调色板已同步到 refined-v2 令牌，但运行中的 daemon PID 187388 是旧映像，新调色板需完整重启才生效。`flyout-preview.png` 是 GPUI 飞出预览，**不冒充原生 Win32 飞出证据**。

## 实测运行指标

以下为**本轮部署的 exe**（新实例，时间戳从 0 起算）实测，不是目标值也不是上一轮基线：

| 指标 | 实测值 |
|---|---|
| 冷启动到主窗口首帧 | **1,282 ms**（n=1，本轮新实例） |
| 帧驱动 fps | **64.3 – 65.3**，均值约 **64.8**（8 个 5 秒采样窗口，概览页） |
| UI CPU | **0.0 – 3.2%**，均值约 **1.5%**（全机线程口径，应用内 self-stat 采样） |
| 工作集 | 109 – 111 MB |
| 部署 exe 大小 | **14,453,248 B**（13.77 MB） |

补充：仍在运行的旧 daemon（长跑）同口径读数稳定在 64.3–65.3 fps，与本轮新实例一致。

**未测项（明示）**：逐帧时间戳分位数（p50/p95/p99）没有可用的采集通道，仍不声称。90 fps 是日志里的目标值，不是实测结果。

## 设置与硬件状态

- 设置存档本轮操作前后完全一致，只读复核确认：`theme=dark`、`accent=2`、`mica=1`、`anim=1`、`density=loose`、`dolby_profile=game`。
- 说明：上一版报告记录的是 `theme=system`，本次读取到的实际存档值是 `theme=dark`。本轮未写入任何设置项，截图按存档的实际深色主题渲染。
- 未切换任何硬件模式、充电模式、Dolby 状态；`dolby_profile=game` 保持原值，截图中游戏档为选中态。

## 原型逐项核对

| 要求 | 结果 |
|---|---|
| 石墨六级表面、浅色对应层级、发丝线 | 已由共享主题令牌覆盖；Win32 飞出颜色常量已同步 |
| 单一克制青色；五个低饱和色点；accent=2 灰紫 | 已实现。可见顺序为青、雾蓝、灰绿、沙金、灰紫；索引 2 仍是灰紫，系统色另列 |
| 顶栏、侧栏、共享开关、分段、radio | 共享 shell/widgets 按 v2 结构实现；无大面积选中色块 |
| 概览、音视频、性能 | 概览曲线占格下半部、核心横向轨道；音视频五档 Dolby 每档独立图标且**全部渲染可见** |
| 设置外观真实预览、控件右边缘对齐 | 代码已实现；设置其余组共用同一列布局 |
| 网络、电源、硬件、清理、抽屉、命令面板、右栏 | 共用同一套主题令牌与行/控件规则 |
| 原生飞出深浅色调色板同步 | 源码已同步，运行态需 daemon 重启后生效（本轮未重启） |

## 验证分类

### 已验证

- 20/20 测试通过（含新资产注册回归测试），release 构建成功，8 条既有 dead-code 警告。
- 默认 exe 已备份并部署，candidate 与 deployed SHA-256 一致。
- 8 张页面截图均为 2264×1377 物理像素，四角为窗口表面色，桌面背景未混入，顶栏右端、右列、底边全部入画。
- 圆盘中心图标区 3,644 个亮色像素；五档列表图标列五行均有亮色像素。
- 本轮部署 exe 实测：冷启动 1,282 ms、fps 64.3–65.3、UI CPU 0.0–3.2%、WS 109–111 MB。
- 设置存档与硬件状态未改动。

### 目标未达到或验证不足

- 90 fps 是日志里的目标，不是实测结果；本轮实测约 64.8 fps（60Hz 显示器呈现上限附近）。
- 设置外观组缺图：CLI 缺 `--settings-group appearance` 参数，未擅自新增。
- 原生托盘飞出的新调色板未在运行态生效（daemon 187388 为旧映像），没有原生飞出截图。
- 逐帧时间戳分位数仍未测。

## 上一轮改动（精修 v2 主体，本轮未回退）

- `src/barq/pages/av.rs`：五档 Dolby 右侧列表改为每档一枚独立图标；Voice 即使未由 DAX 报告也保留为可见禁用行并显示「本机未提供」；定制档兼容 `personalize/custom` 两种后端名；中心圆盘使用相应图标和 58px 尺寸。
- `src/barq/overview.rs`：遥测曲线直接排在上下文行下方，以 58px 曲线区占卡片下半部，移除中间 `flex_1` 空白；P/E 核心每核一行，浅色横轨 + 横向填充 + 百分比取代底部锚定竖条，并补入数据映射测试。
- `src/barq/theme.rs`：新增 Dolby 图标深浅主题与开关态颜色映射、对比度测试。
- `src/barq/pages/settings.rs`：设置各组统一 248px 控件列；外观预览改为真实 CPU/内存数值、真实曲线、当前性能模式和续航状态；五个低饱和色点，系统色独立文字选项。
- `src/barq/pages/power.rs`：电池常态填充改为低饱和浅色，AC 状态去除包围式胶囊。
- `src/barq/pages/hardware.rs`：隐私隐藏状态显示「已隐藏」，去掉易被误认为加载中的骨架条。
- `src/flyout_native.rs`：Win32 飞出深浅色表面、文字、曲线色、开关和选择 wash 同步到 refined-v2 令牌。
- `.agents/skills/barq-design/SKILL.md`：更新 v2 表面、强调色、控件、页面、图表和验收规则。
