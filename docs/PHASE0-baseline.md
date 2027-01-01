# Barq Phase 0 基线报告：性能、视觉、参考对照与 Unslop 初始审计

- **日期**：2026-12-30
- **对象**：`D:\Projects\barq`（`barq v0.2.0`，Rust + `gpui-kit = 1.2.0` / `gpui-fast = 0.1.25`）
- **基线二进制**：`target/release/barq.exe`（`14,224,384 bytes` = **13.57 MB**，构建于 `2026-12-30 17:19:55`）
- **屏幕 / DPI**：物理 `2880 × 1800`，逻辑 `1646 × 1029`，缩放 **175%**（`AppliedDPI = 168`）
- **Git 保护说明**：工作区存在既有未提交改动（`src/barq/pages/cleanup.rs`、`src/barq/pages/cleanup_views.rs`、`src/clean/`、`src/ffi.rs`、`src/hwinfo.rs`、`src/main.rs`、`src/tray.rs` 等），全程保留，不回退、不覆盖。

---

## 0. 工具与 Skill 实际可用性披露

| 工具 / Skill | 状态 | 说明 |
|---|---|---|
| `design` skill | **名称不完全匹配（已替代）** | 当前环境无字面名为 `design` 的 skill；已显式读取并采用 `impeccable`（`v4.11.1`，Operate 模式）与 `frontend-design` 方法论产出 [DESIGN-system-barq.md](DESIGN-system-barq.md)。 |
| `unslop` skill | **已调用** | 已读取 `unslop/SKILL.md`、`references/signs.md`、`references/cjk.md`（CC BY 4.0 by Damir Sokolovsky `@heydamir`）。用于本 Phase 0 初始审计、每个视觉批次审查及最终交付审查。 |
| Stitch MCP | **已检查（空项目）** | 存在既有项目 `projects/12298513224890055130`（`2026-12-30`），但 `canvas_list` 返回空，无已有画布节点可复用；本任务按优先级原则不新建多余设计源，直接以实机基线截图与 v2.8 为准。 |
| Nano Banana / 生图 MCP | **未使用** | 遵守约束：Logo 使用 `res/logo-centered-256.png`，功能图标统一 Lucide SVG，动效由 GPUI 代码实现。 |

---

## 1. Argus / Arke 公开资料研究与对照表

研究日期：`2026-12-30`。来源均为公开仓库与文档（只学习设计原则与交互架构，**零代码、零图标、零文案复制**）：
- **Argus**：`https://github.com/Ray-lea/Argus`（Rust + GPUI Windows 系统监控工具，公开自测冷启动 ~739 ms、切页/排序 28–52 ms）
- **Arke**：`https://github.com/Koimsurai/Arke`（Rust + GPUI Windows 文件管理器，`docs/design.md`、`docs/architecture.md`，核心理念 "Waiting is a bug"）

| 维度 | 参考做法（来源） | Barq 当前差距 | 拟落到 Barq 的方式 | 验收方法 |
|---|---|---|---|---|
| 概览信息层级 | 大数字概览带先交代系统整体负载；性能页先读数与关键规格，再把空间给图表（Argus） | 概览三卡 + 六张大而空遥测卡 + 16 张同重小核卡；顶部没有整体状态概览带 | 概览顶部设紧凑 overview band（当前模式 + CPU/MEM/GPU/电源状态摘要）；缩短遥测卡空白，让位给读数与曲线；16 核改为紧凑条带矩阵 | 1280×780 首屏无滚屏可同时看到模式、六卡、每核矩阵与首组开关 |
| 指标身份色 vs 强调色 | 固定低饱和指标色（CPU 青/内存紫/磁盘琥珀/网络绿/GPU 玫红/电池黄绿），与选择/焦点强调色分离（Argus） | 切换 `accent=2`（紫）后，导航、曲线、P/E 核条、电池药丸全部变紫；未区分身份色与强调色 | `theme.rs` 独立定义 `metric_cpu/mem/disk/net/gpu/batt`（低饱和）；`accent` 仅用于选中、焦点与主按钮 | 切 4 种强调色截图对照，六条指标曲线颜色保持恒定 |
| 选中态与对比度 | 强调色浅底 + 左侧竖条，不靠单一浅底；开关与 focus ring 清晰；状态对比度 ≥3:1（Argus） | `nav_rail` 选中态是完整紫色描边盒子；`nav-ind` 做 160 ms 淡入造成切换空档；缺键盘 focus ring | 选中态改为 `selected_wash` + 同帧落位 3 px 左侧竖条；按钮/交互行增加 `focus_visible` ring | 键盘 Tab 与快速切页连拍，无空档、无描边盒子噪声 |
| 悬停/弹窗冻结列表顺序 | 列表悬停、菜单或确认框打开时冻结行位置，数值照常更新（Argus） | 清理列表、事件日志在刷新时直接重排/插入顶部，易挤走点击目标 | 事件日志和清理列表在悬停或弹窗打开期间保持行锚定；新事件只增计角标或尾部追加 | 悬停日志/清理行期间触发新事件，光标下行不位移 |
| “等待是 bug”异步架构 | 所有慢操作离 UI 线程；首帧优先展示上次已知值并标时间/陈旧态（Arke） | `run_ui` 首帧前同步调用 `monitor::sample()` + `collect()` + `saver::current_plan()`（耗时 **~1.1 s**）；`settings.rs` 同步执行 `schtasks /Query` | 首帧前禁止同步采集与子进程；daemon 写快照缓存，UI 秒开后立即显示缓存并标明更新时间，再异步刷新；`schtasks` 移到后台线程 | 冷启动 `barq-log.txt` 首帧 ≤800 ms；UI 线程无阻塞子进程 |
| 空闲安静 & 隐藏省资源 | 无变化不重绘；隐藏到托盘释放可释放缓存（Arke） | 拆分进程已实现隐藏态 **Private 3.26 MB**；但可见态每秒无条件全量克隆 `Snapshot` 并重建所有 `AreaChart` 与 60 条日志 | 隔离渲染域、图表改用缓存几何/轻量 `canvas`、日志限条/按需更新、未变化时不通知重绘 | 可见态空闲 CPU 与每 tick 耗时对比表 |
| Token-by-role 与禁止字面值 | 全部颜色/圆角/字号/间距/状态 wash 按角色命名，禁透明度冒充状态（Arke） | `drawer.rs`/`overlays.rs`/`shell.rs` 含 `rgb(0x...)`；字号有 10 种；非 4 px 间距 59 处；禁用态靠 `.opacity(0.45)` | 统一收敛到 `theme.rs`；增加 `cargo test` 源码静态检查守住页面层零字面色与规范圆角/字号；使用 `hover_wash/pressed_wash/selected_wash/disabled_bg` | `cargo test` token 守卫测试通过 |
| 统一组件纪律 | 页面不复制近似按钮/开关/卡片/键帽，仅在组件层扩变体（Arke） | `overview.rs` 另有一套 `toggle_row/action_row/info_row`；`btn` 与 `mem_alert_banner` 按钮风格不一致 | 收敛到 `widgets.rs` 统一原语（`button`、`switch_row`、`action_row`、`info_row`、`keycap`、`status_dot`、`section_header`） | 源码 grep 无重复 `toggle_row` / 私有按钮实现 |
| 侧栏折叠与覆盖式右栏 | 侧栏可折叠为图标列；辅助面板覆盖展开不挤压主区（Arke） | 左栏固定 196 px 不可折；右栏 `SpringAnimation` 改宽度 `0→284 px`，动画期间主区每帧重排 | 左栏支持手动折叠/窄窗（`<1120 px`）自动收起为图标列（56 px）；右栏改为 `position: absolute` 右侧覆盖抽屉（淡入 + 位置偏移），主区零重排 | 960/1280/1646 展开右栏无裁切、主区零宽度抖动 |
| 克制动效分工 | 切页/选择/输入/滚动/hover 即时；仅浮层/开关/抽屉/图表做连续动画（Arke + Argus） | 页面、抽屉、命令面板、弹窗、toast 全用 `margin-top` / `margin-right` 驱动重排；右栏改宽度；`nav-ind` 淡入延迟 | 建立 `motion` 令牌：`MENU 80ms / FAST 120ms / BASE 180ms / EXIT 120ms`；移除页面与导航切页动画；所有浮层改绝对定位 + opacity；尊重 `anim` 与 `reduce_motion` | 无 `mt`/`mr`/宽度动画；快速连点可中断不排队 |
| 可观察性能目标 | 冷启动 ~739 ms、切页 28–52 ms（Argus 公开自测） | 当前冷启动 p50 **1882 ms**（主因：首帧前 ~1.1 s 同步采样） | 以冷启动 ≤800 ms、切页热态 ≤60 ms、点击反馈 ≤50 ms、隐藏态 Private ≤80 MB 为 Barq 目标 | Phase 4 实测表对比 |

---

## 2. 启动延迟与内存基线（Phase 0 实测）

### 2.1 冷启动耗时拆解（来自 `barq-log.txt`，`n=8` 次主窗口 + `n=1` 飞出 + `n=4` OSD）

| 路径 | 样本数 | `main() → application run` | `application run → window open req` | `window open req → first render` | 总冷启动 (min / p50 / p95 / max) |
|---|---:|---:|---:|---:|---:|
| 主窗口（含同步 `sample` + `collect` + `powercfg`） | 8 | **1218–1406 ms** (p50 ~1242 ms) | 463–549 ms | 106–201 ms | **1821 / 1882 / 2025 / 2025 ms** |
| 托盘飞出（含同步 `sample` + `collect`） | 1 | **1240 ms** | 501 ms | 112 ms | **1853 ms** |
| OSD（**跳过** `monitor::sample()` 与 `saver::current_plan()`） | 4 | **132–301 ms** (p50 ~172 ms) | 558–636 ms | 7–25 ms | **701 / 736 / 949 / 949 ms** |

**关键结论（实测修正）**：
- 当前 1.88 s 冷启动里，**约 1.07 s（57%）完全浪费在 GPUI 启动前的同步采样与 `powercfg` 调用上**。
- GPUI 本身初始化 + 字体/资源加载 + 窗口创建 + 首帧渲染仅约 **~700 ms**（与 Argus 公开自测 ~739 ms 同一量级）。

### 2.2 进程与内存基线（实测 `Get-Process barq`）

| 进程 | PID | Working Set (WS) | Private Bytes | 门槛 (≤80 MB 隐藏态) |
|---|---:|---:|---:|---|
| headless daemon（常驻） | 91372 | **16.12 MB** | **3.26 MB** | ✅ 远低于门槛 |
| GPUI UI（主窗口打开时） | 92812 | **47.58 MB** | **92.92 MB** | 仅可见态存在 |

### 2.3 启动架构方案对比（Phase 1 决策依据）

| 方案 | 隐藏态 Private | 隐藏态 WS | 托盘飞出热态 | 主窗口冷/热态 | 是否需用户取舍确认 |
|---|---:|---:|---:|---:|---|
| 1. daemon + 预热隐藏 UI 常驻 | ~93 MB 🔴 | ~48 MB | <30 ms | <50 ms | 超 80 MB 红线 |
| 2. daemon + 轻量 Win32/预热飞出，主窗口按需 | ~6–12 MB | ~18–25 MB | **≤50 ms** | ~650–800 ms | 需新增一套非 GPUI 飞出渲染代码 |
| **3. daemon 常驻 + 快照缓存文件 + 异步首采（推荐）** | **~3.3 MB ✅** | **~16 MB** | ~650–750 ms（冷） | **~650–800 ms（冷）** | 无内存超标；先落地零风险提速，实测后再决定是否加轻量飞出 |
| 4. 维持当前同步首采 | ~3.3 MB | ~16 MB | ~1853 ms 🔴 | ~1882 ms 🔴 | 不可接受 |

---

## 3. 初始 `unslop` 审查清单（对照九张基线截图 + 源码扫描）

基线视觉判定：**Moderate Slop / 噪声与漂移偏高**（深色底 + `Segoe UI Variable` + `Cascadia Mono` 骨架健康，但颜色、徽章、间距、动效和密度明显漂移）。

- **[Color]** `theme.rs` 无独立指标身份色：`accent=2`（紫）时，导航、模式卡边框、全部 16 核条、CPU/MEM 曲线、开关、电池药丸、日志开关全部染成紫色（`align-barq-01-overview.png`）。
- **[Color]** Literal `rgb(0x...)` 泄漏到页面层：`drawer.rs:148`、`overlays.rs:106`、`overlays.rs:310`、`shell.rs:132`。
- **[Color]** 常态过度使用高饱和绿色徽章：概览 6 张卡每卡都有 `正常` / `在线` / `交流` 绿底绿框徽章，抢占视线（`align-barq-01-overview.png`）。
- **[Color]** `hardware.rs` 使用 8 个彩虹彩色图标瓦片（青/紫/琥珀/红/绿），违反中性图标纪律（`align-barq-06-hardware.png`）。
- **[Color]** `power.rs` 大电池块采用高饱和大面积绿色填充，仪器感偏廉价（`align-barq-04-power.png`）。
- **[Spacing]** 非 4 px 间距 59 处：`1px`×2、`2px`×8、`3px`×2、`5px`×1、`6px`×28、`10px`×16、`14px`×8。
- **[Type]** 字号发散为 10 档（`10/11/12/13/14/16/18/20/22/40`）；应收敛为角色阶梯。
- **[Radius]** 圆角混用 `4/5/6/8/10/12`；应严格收敛为控件 `6` 或 `8`、行/卡 `8`/`12`、浮层 `12`。
- **[Icons]** `network.rs:143` 仍残留 Unicode 符号 `"✓ 正常"`；应改为 Lucide `IconName::Check` + 文本。
- **[Layout]** `overview.rs` 遥测六卡中部空白过多、sparkline 被压在底部；16 核每核一张边框小卡，重量过重；顶部缺失系统负载概览带。
- **[Layout]** `settings.rs` 同时显示 主导航 + 设置子导航 + 内容 + 右栏 四列，且内容区下方大片空洞（`align-barq-09-settings.png`）。
- **[Layout]** `shell.rs` 顶部状态栏与右栏重复展示 `自身占用` 与 `采样间隔`；右栏无法覆盖展开。
- **[Copy]** 状态栏/日志中英文混杂且存在无必要的占位/重复标签（如每卡重复“正常”）。
- **[Motion]** `mod.rs:805/820/1068`、`drawer.rs:199`、`overlays.rs:77/189/414`、`settings.rs:116`、`shell.rs:278` 使用 `margin-top` / `margin-right` / `width` 动画，引起整页持续重排。
- **[Motion]** `actions.rs` 全部硬件操作无乐观反馈，仅一个全局 `busy` 槽位 + `.opacity(0.45)` 变淡；智能续航（1.5–2.5 s）点击后看起来像没反应。
- **[Interaction]** `settings.rs` 在 `render` 期间每 2 秒同步调用 `schtasks /Query`，阻塞 UI 线程。
- **[Components]** `overview.rs` 自建 `toggle_row` / `action_row` / `info_row`，与 `widgets.rs` 重复。
