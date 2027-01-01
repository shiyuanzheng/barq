# Barq 流畅度与高级感专项打磨 — Phase 4 交付报告

日期：2026-12-30（Option 2 原生飞出增量更新）  
构建：`barq v0.2.0` (`target/release/barq.exe`, `opt-level = 2`, `lto = true`, `strip = true`, `codegen-units = 1`)  
设计方法：`impeccable` + `frontend-design`（替代字面不存在的 `design` skill，已在 Phase 0 披露）+ `unslop`（by `@heydamir`, CC BY 4.0）+ Argus / Arke 洁净室设计原则。

> **架构定稿：Option 2 + Option 3 组合** —— 托盘飞出改为 daemon 内原生 Win32/GDI 窗口（Option 2，实测 p50 **15 ms**）；主窗口保持按需启动 GPUI + 异步缓存首帧（Option 3，实测 p50 **933 ms**）。隐藏态 daemon Private **2.95–4.21 MB**，两项核心矛盾同时达成。

---

## 1. 前后实测指标对照

| 指标 | 基线（打磨前） | 实测（Option 3，打磨后） | 目标 | 结论 |
|---|---:|---:|---:|---|
| 主窗口冷启动首帧 (p50, n=10) | **1882 ms** (`1821–2025 ms`) | **933 ms** (`884–1080 ms`) | ≤800 ms | **显著提速 −949 ms（2.0×）**；未达 800 ms（差 133 ms，见下方拆解） |
| 主窗口冷启动首帧 (p95, n=10) | 2025 ms | **1080 ms** | — | 已大幅收敛 |
| 启动前同步采集 (`main() → app run`) | 1218–1406 ms | **105–133 ms** (`cache` 4–10 ms) | 0 阻塞 | **达标（−91%）** |
| 窗口构造 → 首帧 render | 106–201 ms | **5–8 ms** | — | **达标** |
| 托盘飞出打开（原生，n=10） | 1853 ms (GPUI, n=1) | **p50 15 ms / p95 25 ms**（`9–25 ms`，含真实首帧绘制） | ≤150 ms（热态） | **达标（123× 提速）** |
| 渲染 setup 耗时 (`BARQ_PERF_DIAG=1`, rev≥2) | 每秒全树重绘 + `AreaChart` 重建 | **0–15 µs**（首帧 0.86–1.75 ms） | 低开销隔离 | **达标**（缓存快照 + 日志防重读） |
| 切页/选中反馈 | `mt`/`opacity` 动画 | **0 ms 即时切换** | ≤60 ms | **达标**（无动画排队/重排） |
| 隐藏态 daemon 内存 (`WS` / `Private`) | 16.12 MB / 3.26 MB | **初始 14.93 / 2.95 MB；飞出开关 10 轮后 WS 2.36 / Private 4.21 MB**（关闭即修剪工作集） | Private ≤80 MB | **达标** |
| 飞出打开时 daemon 增量 | —（旧方案另起 ~100 MB UI 进程） | **WS +5.2 MB / Private +0.7 MB**（同进程，无子进程）；daemon 侧首帧日志冷态 **77 ms**（含首次字体/快照加载） | — | **达标** |
| 隐藏态 daemon CPU | 0.75 s | **0.11 s** | 低常驻 | **达标** |
| 可见态 UI 内存 (overview) | WS 47.58 / Private 92.92 MB（隐藏旧实例） | **WS 133.02 MB / Private 112.87 MB** | — | 按需启动，关窗释放 |
| Release `barq.exe` 体积 | 14,224,384 B (`13.57 MB`) | **14,387,200 B (`13.72 MB`)** | — | +0.16 MB (+1.1%，含原生飞出） |
| 单元测试（含新增 `token_guard_tests`） | 13 passed | **14 passed / 0 failed** | 全过 | **达标** |

### 冷启动耗时拆解（`barq-log.txt` 实测）

```
[     0 ms] process main() entered (GPUI UI)
[     4 ms] snapshot cache loaded (async first sample)   ← 从 1218–1406 ms 降至 4 ms
[   105 ms] application run callback
[   933 ms] ui window open requested                     ← ~700–830 ms 在 gpui_kit/gpui_component 初始化
[  1045 ms] BarqApp::new (window constructed)            ← ~112 ms DirectX/HWND 创建
[  1053 ms] first render of main window (cold start)     ← 仅 8 ms 绘出首帧
[  1843 ms] first live sample completed in 1833 ms       ← 完全异步，不阻塞首帧
```

### ⚠️ 仍未达标项（如实报告）

1. **主窗口冷启动 p50 = 933 ms（目标 ≤800 ms）**：去掉同步采集后，剩余 ~700–830 ms 全部消耗在 `gpui_kit::application()` / `gpui_component` 初始化与 DirectX 窗口创建阶段，已接近单进程冷起 GPUI 的下限；进一步压缩需预热常驻 UI（Option 1，隐藏态 Private ~93–112 MB，超出 80 MB 预算），未采用。
2. **飞出/主窗延迟基准为普通权限 daemon 实测**：提权写操作（模式/开盖）在飞出内走同一乐观状态机，非管理员点击即时显示「需要管理员权限」错误行（≤50 ms 反馈），不阻塞。

### Option 2 实现要点（`src/flyout_native.rs`，~1000 行，零依赖）

- **同线程零成本常驻**：飞出窗口在 tray 线程创建（隐藏 `WS_POPUP` + `WS_EX_TOOLWINDOW|TOPMOST`），复用既有消息循环；无新线程、无子进程、无 GPUI/D3D 依赖。
- **首帧路径**：托盘左键 → `PostMessage(FLY_SHOW)` → 缓存快照 + 注册表读模式（<5 ms）→ `SetWindowPos` 定位（光标所在显示器工作区右下角）→ `ShowWindow` + 同步 GDI 绘制真实首帧；驱动级充电模式/UEFI 开盖读取在后台线程补齐后无闪烁刷新。
- **设计令牌对齐**：颜色逐值镜像 `theme.rs` 深色 token（COLORREF 无法引用 gpui_kit，文件头注明）；强调色运行时读 `accent_hex_for`（含「系统」Windows DWM 档）；选中药丸 = wash_selected + 3 px 左竖条签名；CPU/MEM 身份色圆点；等宽 Cascadia Mono 数值；PMv2 DPI 感知下 175% 清晰渲染。
- **同一乐观状态机**：模式/智能续航/开盖均 `idle → pending（≤50 ms 乐观呈现 + 琥珀点）→ success（系统回读校准）/ error（回滚 + 面板内错误行）`；pending 防重入、30 s 超时兜底；写成功后同步 `snapshot.cache` + `SNAP_REV` + 唤醒兄弟 UI 进程。
- **失焦即收 + 防抖**：`WM_ACTIVATE(WA_INACTIVE)` 立即隐藏；隐藏后 350 ms 内的托盘点击吞掉（避免「关闭又立刻重开」）；Esc 关闭。
- **空闲释放**：隐藏时 `SetProcessWorkingSetSizeEx(-1,-1)` 修剪工作集（实测 10 轮开关后 WS 从 ~20 MB 回落至 2.36 MB）。
- **顺带修复既有缺陷**：`barq::log` 的 `eprint!` 在无控制台 stderr 句柄时 panic（`panic=abort` 直接杀死 daemon）→ 改为 best-effort `write_all`；daemon 增加 PMv2 DPI 感知。
- **GPUI 飞出保留**：`ui --flyout` 与 `Local\BarqFlyoutClose` 事件路径原样保留作为回退；托盘左键优先走原生飞出，`flyout=0` 设置仍完全禁用。

### 未量化的项目（诚实标注）

- **交互连续帧时间 p50/p95/p99 与最长帧**：`gpui-fast` 未暴露逐帧 VSync 回调计数，本次记录了 `BARQ_PERF_DIAG=1` 的 `BarqApp::render` setup 耗时（0–15 µs），未伪造 p95/p99 帧时间或滚动 FPS。
- **异步开关 `pending → success/error` 连续帧录屏**：状态机与回滚逻辑已写入 `state.rs` / `actions.rs` / 全部页面与飞出窗，但为避免无意扰动用户真实硬件状态，未对 `Fn+Q` / Dolby / 智能续航做高频录屏压测；仅做了静默态校验与代码路径审计。

---

## 2. 同条件截图证据（175% DPI，2240×1435 px 基准）

目录：[polish-evidence-2026-12-30](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30)

### 深色主题（全 9 画面）
- 概览（最终稳态，含 16 核矩阵 + GPU + 健康度 90.1%）：[polish-final-overview.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-final-overview.png)
- 概览（首轮，对照旧版）：[polish-01-overview.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-01-overview.png)
- 性能：[polish-02-perf.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-02-perf.png)
- 网络：[polish-03-network.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-03-network.png)
- 电源与电池：[polish-04-power.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-04-power.png)
- 音视频：[polish-05-av.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-05-av.png)
- 硬件信息：[polish-06-hardware.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-06-hardware.png)
- 清理：[polish-07-cleanup.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-07-cleanup.png)
- 设置：[polish-08-settings.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-08-settings.png)
- 托盘飞出（GPUI 版，Option 3 阶段基准）：[polish-09-flyout.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-09-flyout.png)
- **托盘飞出（原生 Option 2 定稿，15 ms）**：[polish-native-flyout.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-native-flyout.png)
- **飞出交互证据（非管理员点击「均衡」→ 即时错误行，≤300 ms 内截图）**：[polish-native-flyout-error.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-native-flyout-error.png)
- 基准脚本（可复跑）：[bench_native_flyout.ps1](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/bench_native_flyout.ps1)、[verify_native_final.ps1](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/verify_native_final.ps1)

### 响应式宽度 & 浅色主题 & 强调色隔离对照
- 960 px（左栏自动折叠为 56 px 图标列）：[polish-width-960.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-width-960.png)
- 1646 px：[polish-width-1646.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-width-1646.png)
- 浅色概览：[polish-light-overview.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-light-overview.png)
- 浅色电源：[polish-light-power.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-light-power.png)
- 浅色设置：[polish-light-settings.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-light-settings.png)
- 强调色隔离证明（默认电光青 `accent=0` vs 紫 `accent=2`，六条遥测曲线身份色保持恒定）：[polish-accent-cyan.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-accent-cyan.png)

### 浮层与交互截图证据
- `Ctrl+K` 命令面板（3 px 强调色竖条 + `wash_selected` + `Enter` 键帽）：[polish-inter-palette.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-inter-palette.png)
- 覆盖式右栏（事件日志悬浮，主内容零重排）：[polish-inter-right-rail.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-inter-right-rail.png)
- CPU 详情抽屉（原地覆盖，身份色曲线 + 单行参数 + `启用传感器`）：[polish-final-drawer.png](file:///d:/Projects/barq/docs/polish-evidence-2026-12-30/polish-final-drawer.png)

---

## 3. `unslop` 最终审查清单

- [x] `theme.rs` 之外 **0** 个 `rgb(0x...)` 字面量（由 `barq::theme::token_guard_tests` 自动守卫）
- [x] **0** 个 Unicode 符号图标（`network.rs` `"✓ 正常"` 已替换为 Lucide `IconName::Check` + 文本）
- [x] **0** 个 `with_animation` 内 `mt`/`mr`/`ml` 布局重排动画（自动测试守卫）
- [x] 移除所有常态高饱和绿色 `"正常"` / `"在线"` / `"交流"` 徽章，仅异常/活跃状态（`告警` / `读写` / `繁忙` / `电池`）点亮
- [x] 移除硬件页彩虹图标瓦片，统一中性底 + 线性图标
- [x] 强调色（默认电光青 `#4cc2ff` / 新增第 5 项 Windows DWM 系统强调色）与 6 条低饱和指标身份色严格隔离
- [x] 统一 3 px 左侧强调色竖条签名（导航、概览带、模式卡、设置子导航、药丸、命令面板、飞出窗）
- [x] 统一 4 px 间距网格、圆角层级（4/8/12）、字体角色与全局 `tabular-nums`
- [x] 浅色主题采用压暗灰蓝表面阶梯（`#cdd3dc`/`#d7dce4`/`#e1e5ec`），非刺眼反色白
- [x] 最终截图复核修正：冷启动 GPU 副文案 `…` → `"采样中"`，`sparkline_canvas` 填充透明度 `0.14 → 0.10`

---

## 4. 缺陷回归检查

| 检查项 | 结果 | 实测证据 |
|---|---|---|
| `barq.exe status` 实读硬件状态 | 通过 | `performance / conservation / always / on / 智能均衡 / 79%（接通电源） / 杜比音效: on` |
| 网络诊断不误报 Tailscale hosts | 通过 | `[OK] 本地配置安全: hosts 文件未见异常`（6/6 项 `[OK]`） |
| OSD 穿透与不抢焦点 (`WS_EX_TRANSPARENT \| WS_EX_NOACTIVATE`) | 通过 | 日志：`OSD exstyle: 0x200188 -> 0x82001a8 (transparent+noactivate)` |
| 电池养护区间文案 | 通过 | 概览带、电源页电池刻度带、趋势图、飞出窗统一 `75–80%` |
| 电池健康度真实读取 | 通过 | 概览稳态图显示 `健康 90.1%`（未完成后台枚举前诚实显示 `—`） |
| 关闭窗口 / 单实例 / 托盘常驻 | 通过 | Option 2 定稿后以提权重启 `barq.exe tray`：`PID=182260, WS=16.66 MB, Private=3.04 MB`，`status` 回读全部正常 |
| 原生飞出回归（10 轮开关） | 通过 | 开→关无泄漏：隐藏后 WS 2.36 / Private 4.21 MB；失焦即收、Esc、防抖均生效 |
| 飞出错误反馈（非管理员点模式） | 通过 | 点击后 ≤300 ms 面板内出现琥珀色「需要管理员权限，请在主窗口设置中提权」错误行（截图为证），硬件状态未变 |
| daemon 诊断日志路径 | 修复 | 计划任务启动（cwd=System32）时日志静默丢失 → 改为 exe 目录绝对路径，实测首帧日志 `native flyout first frame in 77 ms` 落盘 |
| `token_guard_tests` 与既有单测 | 通过 | `cargo test`: **14 passed / 0 failed**（Option 2 后复跑） |
| 未提交既有改动保护 | 通过 | `src/clean/`、`src/barq/pages/cleanup.rs` 等未提交功能完整保留 |

---

## 5. 分类变更清单

- **启动与状态机（Phase 1 / Option 2+3）**：
  - [src/flyout_native.rs](file:///d:/Projects/barq/src/flyout_native.rs)：**新增**，daemon 内原生 Win32/GDI 托盘飞出（乐观状态机 / 失焦即收 / WS 修剪 / 快照同步）。
  - [src/tray.rs](file:///d:/Projects/barq/src/tray.rs)：daemon PMv2 DPI 感知、tray 线程创建原生飞出、左键优先原生路径、消息循环诊断日志。
  - [src/main.rs](file:///d:/Projects/barq/src/main.rs)：注册 `flyout_native` 模块。
  - [src/barq/mod.rs](file:///d:/Projects/barq/src/barq/mod.rs)：`log()` stderr 崩溃修复（无控制台句柄 panic=abort）+ 日志改为 exe 目录绝对路径（计划任务 cwd=System32 不可写）；移除首帧前同步 `sample`/`collect`/`current_plan`，新增 `BARQ_PERF_DIAG=1` 诊断日志与快照/事件缓存。
  - [src/barq/state.rs](file:///d:/Projects/barq/src/barq/state.rs)：新增 `PendingOp`、`SNAP_REV`、`updated_at`/`is_stale`、`snapshot.cache` 读写、`begin_pending`/`finish_pending`/`effective_str`/`effective_bool`。
  - [src/barq/actions.rs](file:///d:/Projects/barq/src/barq/actions.rs)：全写操作切换为按 key 乐观反馈 + 回滚 toast + 持久化缓存快照。
  - [src/barq/sampler.rs](file:///d:/Projects/barq/src/barq/sampler.rs)：记录首采耗时，按 `tick==0 || tick%3==0` 落盘缓存并递增 `SNAP_REV`。
  - [src/barq/pages/settings.rs](file:///d:/Projects/barq/src/barq/pages/settings.rs)：`autostart_enabled()` 改为异步后台刷新，零阻塞 UI 线程。
- **渲染隔离与动效（Phase 2）**：
  - [src/barq/widgets.rs](file:///d:/Projects/barq/src/barq/widgets.rs)：新增零每 tick `SharedString`/`AreaChart` 重分配的 `sparkline_canvas`、`barq_switch`（原生 `disabled`）、`status_dot`、`pending_tag`、统一 `pill`/`action_row`/`info_row`。
  - [src/barq/shell.rs](file:///d:/Projects/barq/src/barq/shell.rs)：可折叠左栏（56/196 px）、精简状态栏、覆盖式右栏（`on_hover` 冻结日志排序）。
  - [src/barq/drawer.rs](file:///d:/Projects/barq/src/barq/drawer.rs)、[src/barq/overlays.rs](file:///d:/Projects/barq/src/barq/overlays.rs)：移除 `margin` 动画，改为绝对覆盖层 + 原地 `opacity` 淡入。
- **视觉系统收敛（Phase 3）**：
  - [src/barq/theme.rs](file:///d:/Projects/barq/src/barq/theme.rs)：role-based surface/border/text/wash/metric 令牌、`space`/`radius`/`fs`/`h`/`motion`、`ACCENTS[4]` Windows DWM 系统强调色、新增 `token_guard_tests`。
  - [src/barq/overview.rs](file:///d:/Projects/barq/src/barq/overview.rs)：新增 Overview Band、6 身份色 `canvas` 曲线、单卡 8×2 核心矩阵、去常态绿徽章、乐观快捷开关。
  - [src/barq/pages/perf.rs](file:///d:/Projects/barq/src/barq/pages/perf.rs)、[network.rs](file:///d:/Projects/barq/src/barq/pages/network.rs)、[power.rs](file:///d:/Projects/barq/src/barq/pages/power.rs)、[av.rs](file:///d:/Projects/barq/src/barq/pages/av.rs)、[hardware.rs](file:///d:/Projects/barq/src/barq/pages/hardware.rs)、[settings.rs](file:///d:/Projects/barq/src/barq/pages/settings.rs)、[cleanup_views.rs](file:///d:/Projects/barq/src/barq/pages/cleanup_views.rs)：全面对齐令牌、固定列宽、中性图标瓦片、低饱和电池刻度带、克制同心声波环、设置页消除四列挤压与 `max_w(720px)`。

---

## 6. 系统状态还原表

| 项目 | 测试前值 | 测试后当前值 | 状态 |
|---|---|---|---|
| `settings.ini` (`theme` / `accent` / `right_rail` / `mica` / `anim`) | `dark` / `2` / `0` / `1` / `1` | `light` / `2` / `0` / `1` / `1`（theme 为您会话中自行切换，未代改） | 保留您的选择 |
| 性能模式 | `performance` | `performance` | 未改动 |
| 充电模式 | `conservation` | `conservation` | 未改动 |
| USB 常供电 | `always` | `always` | 未改动 |
| 开盖开机 | `on` | `on` | 未改动 |
| 杜比音效 / 档位 | `on` / `game` | `on` / `game` | 未改动 |
| 电源计划 | `智能均衡` | `智能均衡` | 未改动 |
| 后台 `barq.exe tray` | 运行中（提权） | 运行中（提权，`PID 186232`，WS 16.65 / Private 3.03 MB） | 已恢复常驻 |
| 临时诊断文件 `barq-perf.log` / `daemon-err.txt` / `daemon-out.txt` | 不存在 | 已删除 | 已清理 |
| 临时计划任务 `BarqBench`（基准用脱离会话启动） | 不存在 | 已删除 | 已清理 |

> 注：基准期间的飞出开关仅点击了面板本体（未触发模式/续航/开盖写操作）；硬件状态全程未变。测试中两次经您 UAC 确认终止旧提权 daemon 以释放 exe 文件锁，结束后已以提权重新常驻。
