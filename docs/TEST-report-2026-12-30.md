# Barq 完整功能与 UI 交互测试报告

- **测试日期**：2026-12-30
- **测试对象**：`D:\Projects\barq`（`barq v0.2.0`，Rust + GPUI `gpui-kit = 1.2.0`）
- **参照对象**：联想电脑管家 `5.1.220.12152`（`C:\Program Files (x86)\Lenovo\PCManager\5.1.220.12152\`）、[lenovo-pcmanager-analysis.md](lenovo-pcmanager-analysis.md)、[DESIGN-final.md](DESIGN-final.md)、[index-v2-8.html](index-v2-8.html)
- **测试原则**：只测不改（未修改任何源码/资源/构建配置）；不删真实文件；测后系统设置全部还原。
- **证据目录**：`docs/test-evidence-2026-12-30/`（共 47 张实测截图）

---

## 0. 测试环境与构建基准

| 项目 | 实测值 | 备注 |
|---|---|---|
| 机型 / BIOS | ThinkBook 14 G4+ IAP (`21CX`) / `HYCN54WW` | 与联想管家一致 |
| CPU | 12th Gen Intel Core i5-12500H | 12 核（4P+8E）/ 16 逻辑线程，基准 2.5 GHz |
| 内存 | 16 GB DDR5（8 × 2 GB Samsung，6400 MT/s，运行 4800 MT/s） | Windows 可见 15.73 GB |
| 显卡 | Intel Iris Xe Graphics（驱动 `32.0.101.7095`） | 另有 GameViewer / MuMu 虚拟显卡 |
| 存储 | Micron MTFDKBA512TFH (512 GB) + Samsung SSD 970 EVO Plus 500GB | 双 NVMe |
| 屏幕 / DPI | 物理 `2880 × 1800`，逻辑 `1646 × 1029`，缩放 **175%**（`AppliedDPI = 168`） | 工作区 `1646 × 981` |
| 运行权限 | **标准用户（非管理员，`IsAdmin = False`）** | 涉及管理员提权的写操作均未反复弹 UAC |
| PawnIO | `C:\Program Files\PawnIO\` 存在（`PawnIOLib.dll`、`PawnIOUtil.exe`），但 `PawnIO.sys` 路径检测为 False，且 Barq 默认未启用传感器 | 传感器状态显示「未启用」 |
| Release 构建 | `cargo build --release` **成功（0 errors, 18 warnings）** | 耗时 6m28s（含 LTO） |
| 可执行文件体积 | Release：`13,565,952 bytes`（**12.94 MB**）；Debug：`42,610,176 bytes`（**40.64 MB**） | — |
| 冷启动到首帧 | **950 ms / 979 ms / 1068 ms**（三次实测，来自 `barq-log.txt`） | 字体加载：`Segoe UI Variable Text` / `Microsoft YaHei UI` / `Cascadia Mono` 全命中（共 216） |
| 历史 Panic 发现 | `%TEMP%\barq-panic.log` 存在 1 条旧运行记录（`src\barq\mod.rs:282:23` `RefCell already borrowed`） | 本轮 Release 测试未复现 |

> **环境限制说明**：联想电脑管家以管理员高完整性运行，本会话自动化工具为标准用户（中等完整性），UIPI 阻止向联想管家发送点击以进入其子页面，因此联想管家侧仅采集到首页截图（[lenovo-01-home.png](test-evidence-2026-12-30/lenovo-01-home.png)）。其余硬件/电池/网络/Dolby/性能档位对照采用 **Windows WMI、注册表、`Runtime.xml` 及性能计数器真值**交叉核验。

---

## 1. 功能测试结果（对照联想电脑管家对应功能）

结论口径：`通过` / `失败` / `未验证`（附原因）。

| # | 模块 / 测试项 | 结论 | 实测结果与核验说明 | 证据截图 / 日志 |
|---|---|---|---|---|
| 1.1 | 性能模式 — 三处读取同步 | **通过** | 概览页（野兽）、性能页（野兽）、托盘飞出（野兽）与 `LITSSVC` 注册表 `CurrentSetting = 3` 完全一致；读不到功耗上限时显示 `野兽 · 上限 —`，未编造数值。 | [barq-01-overview.png](test-evidence-2026-12-30/barq-01-overview.png)、[barq-02-perf-top.png](test-evidence-2026-12-30/barq-02-perf-top.png)、[barq-tray-flyout.png](test-evidence-2026-12-30/barq-tray-flyout.png) |
| 1.2 | 性能模式 — 非管理员写操作提示 | **通过** | 标准用户下按 `1` 切节能，弹出错误 toast `需要管理员权限，请先提权（设置 → 通用）`，模式未误改，日志无脏写入。 | [barq-nonadmin-mode-toast.png](test-evidence-2026-12-30/barq-nonadmin-mode-toast.png) |
| 1.3 | 性能模式 — 实际切换写入 / Fn+Q / 与管家功耗风扇对照 | **未验证** | 原因：当前为标准用户且红线禁止反复提权弹 UAC；物理 Fn+Q 按键无法由软件模拟。 | — |
| 2.1 | 电源与电池 — 状态/容量/循环对照 | **通过** | 显示 `78%`、`AC 供电中`、`养护 60%`、`L21M4PD6`、`满充 55.9 Wh`、`循环 182 次`，与联想管家首页（78% 电源已连接）及 WMI（`55870 mWh`、`182` 次）完全一致；`BatteryStaticData` 不可读时设计容量与健康度显示 `—`，tooltip 如实说明原因。 | [barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png)、[barq-tooltip.png](test-evidence-2026-12-30/barq-tooltip.png)、[lenovo-01-home.png](test-evidence-2026-12-30/lenovo-01-home.png) |
| 2.2 | 电源与电池 — 充电上限档位 | **失败（与规格不符）** | 规格与测试要求为 `60 / 80 / 100`，实际界面仅提供 `养护 60%` / `常规 100%` / `智能快充`（无 80% 档）。写入切换因非管理员权限未执行。 | [barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png) |
| 2.3 | 电源与电池 — 电源计划显示 | **失败（P2 瑕疵）** | 「电源计划」字段显示 `自定义 ()`，括号内为空字符串。 | [barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png) |
| 2.4 | 电源与电池 — 智能续航开关 | **失败（P1 缺陷）** | 首次点击后 `settings.ini` 已写入 `saver_on=1`、`events.log` 已记 `saver = on (balanced)`，但 **1.5s 后 UI 开关仍显示关闭**（慢采样未即时回刷），导致用户二次点击时闭包读到旧值又下发 `saver = on (balanced)` 而非关闭；再过 ~1.2s UI 才变为开启。已等待稳定后单次点击还原为 `saver_on=0`。 | [barq-saver-on.png](test-evidence-2026-12-30/barq-saver-on.png)、[barq-tooltip.png](test-evidence-2026-12-30/barq-tooltip.png) |
| 2.5 | 电源与电池 — 临时充满 / 充电上限写入 | **未验证** | 原因：标准用户权限受限，未触发 UAC 提权执行硬件 IOCTL 写入。 | — |
| 3.1 | 网络 — 断网自动恢复开关与计数 | **通过** | 初始运行中、`已恢复 0 次`；关闭后 `settings.ini` 写 `net_monitor=0`、`events.log` 记 `net auto-recovery = off`；重开后写 `net_monitor=1`、`events.log` 记 `net auto-recovery = on`。 | [barq-net-diag.png](test-evidence-2026-12-30/barq-net-diag.png) |
| 3.2 | 网络 — 六项诊断真实性 | **失败（P1 误报）** | 5 项与系统真值一致（网络硬件 `WLAN 正常`、路由器 `网关 192.168.71.1 可达`、IP 地址 `IPv4 地址正常`、网络代理 `未启用系统代理`、上网流畅度 `外网连通正常`）；但 **「本地配置安全」将 hosts 中合法的 2 条 Tailscale CGNAT（RFC 6598 `100.64.0.0/10`）记录误报为「2 条可疑映射（异常）」**（`src/net.rs` 仅放行 `10.x / 192.168.x / 172.16-31.x`）。另 `打开 hosts 文件` 按钮换行位置略尴尬。 | [barq-net-diag.png](test-evidence-2026-12-30/barq-net-diag.png)、[barq-net-diag-bottom.png](test-evidence-2026-12-30/barq-net-diag-bottom.png) |
| 3.3 | 网络 — 真实断网 / 自动恢复触发 | **未验证** | 原因：主动断网会中断当前会话与代理连接。 | — |
| 4.1 | 音视频 — Dolby 状态读取与模式列表 | **通过** | 当前显示 `游戏 · 已启用`，与 `C:\ProgramData\Dolby\DAX3\Runtime.xml`（`internal_speaker="true"`、`SelectedMainProfile="game"`）一致；本机 `Runtime.xml` 的 `ProfileList` 实测仅含 `music / movie / personalize / game`（无 `voice`），Barq 按真实列表显示 4 项，未伪造 `语音` 项。超分辨率入口（打开 Intel 显卡控制中心）与扬声器降噪开关回读（关）均正常。 | [barq-05-av.png](test-evidence-2026-12-30/barq-05-av.png) |
| 4.2 | 音视频 — Dolby 模式切换与服务重启中断时长 | **未验证** | 原因：写入 `Runtime.xml` 并重启 `DolbyDAXAPI` 需管理员权限，标准用户下未反复提权实测。 | — |
| 5.1 | 硬件信息 — 与 WMI / 管家对照 | **通过（含小缺项）** | 处理器、内存、双 NVMe 硬盘、核显及驱动版本、Wi-Fi 网卡、电池（型号/满充/循环）、整机/BIOS 全部 8 项与 WMI 及联想管家首页完全一致；仅未列出有线网卡（`Intel I219-V`，当前未连接）。 | [barq-06-hardware.png](test-evidence-2026-12-30/barq-06-hardware.png) |
| 5.2 | 硬件信息 — 复制配置 & 隐藏/显示 | **通过** | 点击「复制」后剪贴板完整包含全部 8 行配置并弹绿色 toast `配置已复制`；点击「隐藏」后所有型号/规格均以深色条脱敏，按钮切换为「显示」，复原正常。 | [barq-hw-hidden.png](test-evidence-2026-12-30/barq-hw-hidden.png) |
| 6.1 | 清理 — 只读扫描与勾选交互 | **通过** | 真实 `%TEMP%` 仅扫描不删：扫出 `381 KB`（用户临时 381 KB·跳过 95 / 系统临时 0 B·跳过 1 / 更新缓存 0 B·跳过 3）；未勾选时「删除所选到回收站」禁用；全选/取消全选切换正常，已勾选体积实时显示 `已选 381 KB / 共 381 KB`；整行点击勾选有效。 | [barq-clean-scan.png](test-evidence-2026-12-30/barq-clean-scan.png)、[barq-clean-selected.png](test-evidence-2026-12-30/barq-clean-selected.png) |
| 6.2 | 清理 — 删除进回收站（仅隔离测试文件） | **通过** | 将 `TEMP` 重定向至自建目录 `scratch\barq-clean-test`（含 2 个 3 天前测试文件，共 8,410 B = `8 KB`），仅勾选「用户临时文件」并点击删除：弹绿色 toast `已删除 2 项到回收站（约 8 KB），可恢复`，圆环清零，日志记录 `cleanup: 1 categories, 2 items → recycle bin (8 KB)`；经 PowerShell `Shell.Application` `NameSpace(10)` 核验，`$RB247UD.tmp`（2805 B）与 `$RD7DDUD.log`（5605 B）确已进入回收站。测后已清理这两个测试项。 | [barq-clean-iso-scan.png](test-evidence-2026-12-30/barq-clean-iso-scan.png)、[barq-clean-iso-rowchecked.png](test-evidence-2026-12-30/barq-clean-iso-rowchecked.png)、[barq-clean-recycle.png](test-evidence-2026-12-30/barq-clean-recycle.png) |
| 6.3 | 清理 — 扫描中途取消 | **未验证（缺入口）** | 界面无「取消扫描」按钮（且 `src/barq/pages/cleanup.rs` 未提供取消机制）。 | [barq-clean-scan.png](test-evidence-2026-12-30/barq-clean-scan.png) |
| 7.1 | 开机自启开关回读 | **通过** | 开启后 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Barq` 真实写入 `"D:\Projects\barq\target\release\barq.exe" tray` 且 `settings.ini` 写 `autostart=1`（联想管家亦弹窗捕捉到该启动项写入）；关闭后注册表项真实移除且 `autostart=0`。 | [barq-08-settings.png](test-evidence-2026-12-30/barq-08-settings.png) |
| 7.2 | 开盖开机开关回读 | **未验证** | 需管理员权限读取 UEFI 变量 `FBSWIF`，标准用户下正确显示「需提权」且开关禁用。 | [barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png) |
| 7.3 | 单实例唤醒 | **通过（含 P2 延迟）** | 二次启动 `barq.exe` 后最终退出并保留原 PID 35260、唤醒已有窗口；但因 `wait_single_instance()` 执行 `5 × 400ms` 重试，约 2 秒内会短暂存在双进程。 | 实测日志 |
| 7.4 | 关闭窗口隐藏到托盘 | **失败（P1 缺陷）** | 点击右上角 **`X` 按钮无效**（鼠标悬停至红色 hover 态多次点击均无反应，无日志记录）；改用 **`Alt+F4`** 可正常隐藏到托盘（`IsWindowVisible = False`，日志记 `window hidden to tray · daemon continues`）。 | [barq-bug-close-x.jpg](test-evidence-2026-12-30/barq-bug-close-x.jpg) |
| 7.5 | 托盘右键退出真退出 | **通过** | 右键托盘图标 → 点击「退出」后，进程数归零（`count = 0`），后台 daemon 线程同步退出。 | [barq-tray-menu.png](test-evidence-2026-12-30/barq-tray-menu.png) |
| 8.1 | 遥测准确性（3 次同屏对照） | **通过（含 P2 瑕疵）** | 见下表 1.8；CPU 与内存同屏误差极小（CPU +1~2pp，MEM ≤0.3pp，电池 78% 一致）；16 个每核占用条与逻辑核数一致且正确区分 `0-7 P` / `8-15 E`；未启用 PawnIO 时 CPU 温度与 PL1 显示 `—`。**瑕疵**：Sample 1 中 GPU 卡瞬时显示 `••• %` 占位符。 | [barq-tm-compare-1.png](test-evidence-2026-12-30/barq-tm-compare-1.png)、[barq-tm-compare-2.png](test-evidence-2026-12-30/barq-tm-compare-2.png)、[barq-tm-compare-3.png](test-evidence-2026-12-30/barq-tm-compare-3.png) |
| 9.1 | 内存高占用告警触发/消失 | **通过** | 临时在 `settings.ini` 设 `mem_threshold=70`（低于当前 84%）：左栏出现 `内存 84%` 徽标、顶部出现告警横幅（含最高进程 `language_server.exe (327 MB)` + 忽略/查看）、内存卡切至橙色 `告警` 态；移除阈值后全部恢复正常。 | [barq-mem-alert.png](test-evidence-2026-12-30/barq-mem-alert.png)、[barq-mem-alert-cleared.png](test-evidence-2026-12-30/barq-mem-alert-cleared.png) |
| 9.2 | 事件日志完整性与来源标注 | **通过** | `%LOCALAPPDATA%\Barq\events.log` 为 UTF-8 文本，持续记录 `daemon`、`ui` 来源及时间/级别/动作明细；`Fn+Q` / `tray` 切换来源因非管理员限制未实测写入。 | 实测日志 |
| 10 | 自身占用（5 分钟可见 + 隐藏） | **失败（隐藏态私有字节 > 80 MB 标红）** | 见第 3 节详细实测表。 | `footprint-visible.csv` / `footprint-hidden.csv` |

### 表 1.8：遥测 3 次同屏采样对照

| 采样 | Barq CPU / MEM / GPU / DISK / NET / BATT | 底部实时监控（同屏）CPU / MEM | PowerShell CIM 真值 CPU / MEM / DISK / NET / BATT | 误差分析 |
|---|---|---|---|---|
| 1 (`08:48:55`) | `13%` / `13.3/15.7 GB` / **`••• %`** / `1.7 MB/s (2%)` / `10 KB/s` / `78%` | `13%` / `84%` | `7%` / `13.29/15.73 GB (84.5%)` / `0 KB/s` / `0 KB/s` / `78%` | 同屏 CPU 差 0pp，MEM 差 <0.5pp；GPU 瞬时占位符 |
| 2 (`08:49:02`) | `32%` / `13.4/15.7 GB` / `24%` / `4.7 MB/s (2%)` / `46 KB/s` / `78%` | `30%` / `85%` | `24%` / `13.36/15.73 GB (84.9%)` / `2.34 MB/s (2%)` / `8.5 KB/s` / `78%` | 同屏 CPU +2pp，MEM <0.3pp |
| 3 (`08:49:09`) | `17%` / `13.3/15.7 GB` / `21%` / `1.2 MB/s (1%)` / `32 KB/s` / `78%` | `16%` / `85%` | `19%` / `13.32/15.73 GB (84.7%)` / `1.97 MB/s (1%)` / `0.9 KB/s` / `78%` | 同屏 CPU +1pp，MEM <0.3pp |

---

## 2. UI 交互测试结果

| # | 测试项 | 结论 | 实测结果说明 | 证据截图 |
|---|---|---|---|---|
| 1.1 | 8 页逐页进入无白屏/错位 | **通过** | 概览、性能、网络、电源与电池、音视频、硬件信息、清理、设置（全部 6 个子页）均渲染正常，无白屏无豆腐块，175% DPI 文字锐利。 | `barq-01` ~ `barq-08`、`barq-settings-*` |
| 1.2 | 右栏（事件日志+常驻行为）折叠/展开 | **失败（功能缺失）** | GPUI 版 `src/barq/shell.rs` 完全未实现右栏事件日志与折叠/展开按钮（与 [DESIGN-final.md](DESIGN-final.md) 存在架构缺口）。 | [barq-01-overview.png](test-evidence-2026-12-30/barq-01-overview.png) |
| 1.3 | 三档宽度布局（960 / 1280 / 1646） | **失败（960 宽裁切）** | `1280` 与 `1646`（物理 2860px）布局完美，无黑洞/裁切/双线；**`960`（物理 1660px）出现裁切**：CPU 卡 `温度 —` 右侧截断，内存卡 `占用 82%` 贴边裁切（更窄的 `880` logical 时 GPU 卡亦裁切）。 | [barq-width-960.png](test-evidence-2026-12-30/barq-width-960.png)、[barq-width-1280.png](test-evidence-2026-12-30/barq-width-1280.png)、[barq-width-1646.png](test-evidence-2026-12-30/barq-width-1646.png) |
| 2.1 | 键盘 — `1/2/3`、`Ctrl+K`、`Ctrl+,`、`Esc` | **通过** | 概览页按 `1` 触发模式切换鉴权提示；`Ctrl+K` 开命令面板、`↑/↓/Esc` 正常；`Ctrl+,` 直达设置页；点击 CPU 卡开抽屉，`Esc` 正常关闭。 | [barq-palette.png](test-evidence-2026-12-30/barq-palette.png)、[barq-ctrl-comma.png](test-evidence-2026-12-30/barq-ctrl-comma.png)、[barq-drawer.png](test-evidence-2026-12-30/barq-drawer.png) |
| 2.2 | **P0 回归**：弹窗/抽屉打开时按 `1` 不切模式 | **通过** | 无残留 toast 状态下，CPU 详情抽屉打开时按 `1` 无 toast 无模式切换；命令面板打开时按 `1` 仅输入字符 `1` 到搜索框，无 toast 无模式切换。 | [barq-p0-drawer-press1.png](test-evidence-2026-12-30/barq-p0-drawer-press1.png)、[barq-p0-palette-press1.png](test-evidence-2026-12-30/barq-p0-palette-press1.png) |
| 3.1 | 鼠标 — 药丸单选 / Tooltip / 卡片抽屉 | **通过** | 性能/电源/音视频药丸与分段选择器交互正常；悬停「设计容量 ?」出现准确 tooltip；点击遥测卡正常展开右侧详情抽屉。 | [barq-tooltip.png](test-evidence-2026-12-30/barq-tooltip.png)、[barq-drawer.png](test-evidence-2026-12-30/barq-drawer.png) |
| 3.2 | **P0 回归**：busy 时所有开关不可点击 | **未验证** | 原因：源码中部分开关（如网络页 `net-page-mon-sw`）未校验 `busy`，但本轮标准用户下耗时长的硬件写操作未触发持续 `busy` 窗口，无法稳定抓到重入点击。建议后续在管理员环境下专门压测。 | — |
| 4.1 | 托盘飞出面板 | **失败（P1 高度裁切）** | 左键托盘图标成功在右下角贴合任务栏弹出（175% DPI）；失焦后 `barq-log.txt` 确认 `flyout lost focus -> remove_window (hide)`；状态（模式/电量/内存/开关）与主窗口一致。但 **`340×340` 固定高度裁切底部「打开主窗口」与设置齿轮按钮**，且左上角图标未复用羽翼 Logo。 | [barq-tray-flyout.png](test-evidence-2026-12-30/barq-tray-flyout.png) |
| 5.1 | OSD（出现 / 点击穿透 / 不抢焦点 / 自动消失） | **未验证** | 原因：本轮标准用户无法真正完成模式切换，`show_mode` 不会触发；历史 `barq-log.txt` 曾记录 `OSD exstyle: 0x200188 -> 0x82001a8 (transparent+noactivate)`，但本轮未实机目视复测。 | — |
| 6.1 | 主题（深/浅/跟随系统）与强调色 | **失败（P1 未实现）** | 在设置→外观点击「浅色」会写入 `settings.ini` (`theme=light`) 并高亮分段标签，但**界面依然保持深色**（硬编码深色令牌，tooltip 标注后续迭代接入）；无强调色与 Mica 选项。 | [barq-theme-light.png](test-evidence-2026-12-30/barq-theme-light.png) |
| 6.2 | 175% DPI 文字锐利无豆腐块 | **通过** | 所有中文/英文/等宽数字与符号（✓/—）锐利清晰，无模糊或缺失字形。 | 全套截图 |
| 7.1 | 四处状态一致性 | **通过（除前述滞后窗口）** | 稳态下概览/子页/托盘飞出四处的模式（野兽）、电量（78%）、AC、养护上限（60%）、智能续航、断网恢复均一致；唯独右键托盘菜单未标识当前选中的模式。 | [barq-01-overview.png](test-evidence-2026-12-30/barq-01-overview.png)、[barq-tray-flyout.png](test-evidence-2026-12-30/barq-tray-flyout.png)、[barq-tray-menu.png](test-evidence-2026-12-30/barq-tray-menu.png) |
| 8.1 | 异常态 — 传感器缺失 | **通过** | PawnIO 未启用时 CPU 温度与 PL1 显示 `—`，抽屉提供「启用传感器」入口，无崩溃。 | [barq-drawer.png](test-evidence-2026-12-30/barq-drawer.png) |
| 8.2 | 异常态 — 断网 / 拔电源 / 清理扫描中途取消 | **未验证** | 断网与拔电源受物理/会话条件限制未测；清理无取消按钮。 | — |

---

## 3. 自身占用 5 分钟长测（Release `barq.exe`，PID 46512）

采样方式：每 15 秒采样 1 次，各 20 次（5 分钟）；CPU% 为进程时间增量 ÷ 间隔 ÷ 16 逻辑核 × 100%。

| 状态 | 采样数 | CPU% 均值 / 峰值 | Working Set (WS) 最小 / 均值 / 最大 | Private Bytes (私有字节) 最小 / 均值 / 最大 | 门槛（隐藏态 >80 MB 标红） |
|---|---:|---:|---:|---:|---|
| **可见态**（稳态 n=19，第 20 次被 OS 裁剪至 17.12 MB） | 19 | **0.34%** / 0.45% | 105.25 / **105.80** / 106.43 MB | 92.41 / **92.98** / 93.70 MB | —（参考） |
| **后台/OS 裁剪态**（n=20，注：脚本当时 `Alt+F4` 未抢到焦点，`IsVis=True`） | 20 | **0.37%** / 0.42% | 18.05 / **21.83** / 27.34 MB | 92.57 / **93.16** / 93.86 MB | 🔴 **超标（私有字节均值 93.16 MB > 80 MB）** |
| **真托盘隐藏态瞬时复核**（确认 `IsVis=False` + 日志 `window hidden to tray`） | 1 | — | **27.23 MB** | **92.68 MB** | 🔴 **超标（私有字节 92.68 MB > 80 MB）** |

> **关键分析**：WS（工作集）在隐藏/后台被 OS 裁剪后可低至 ~22–27 MB，但 **Private Bytes（实际提交私有内存）在可见态、裁剪态和真托盘隐藏态均恒定在 ~93 MB**（GPU/GPUI 渲染器上下文常驻未释放），超过 80 MB 门槛，需 **标红关注**。且若要达到设计稿期望的极低常驻占用，建议评估隐藏态销毁主窗口/切换 headless daemon 或释放渲染管线。
> （注：原始 40 行采样数据见 scratch 目录 `footprint-visible.csv` 与 `footprint-hidden.csv`。）

---

## 4. 与联想电脑管家的差异清单

| 功能 | 联想电脑管家 | Barq | 差异说明 | 建议 |
|---|---|---|---|---|
| 性能模式切换（节能/均衡/野兽） | 有 | 有 | 均走驱动/ITS；Barq 多了极速全速散热开关与 1/2/3 快捷键，无官方品牌动效 | 保持（补齐管理员实写验证） |
| 电池养护 / 充电控制 | 有（55%~60%） | 有（养护60%/常规100%/快充） | Barq 额外支持「临时充满一次」；无 80% 中间档；非管理员缺设计容量与健康度 | 视机型硬件支持补充说明或 80% 档 |
| USB 常供电 | 有 | 有 | Barq 在性能页提供关闭/睡眠/始终三档 | 保持 |
| 开盖开机 | 有 | 有（UEFI `FBSWIF`） | 非管理员需提权读写 | 保持 |
| 驱动检测与自动更新 | 有（TVSU 官方源） | **无** | Barq 尚未接入联想 catalog API | 后续评估补齐（高价值功能） |
| 硬件信息 / 复制 / 隐私隐藏 | 有（含主机编号/保修查询） | 有（8 项真实 WMI） | Barq 支持复制和一键隐藏脱敏；缺有线网卡、主机序列号与保修查询 | 补齐有线网卡展示；保修按需不做 |
| 网络诊断 / 修复 / 测速 / 断网自动恢复 | 有 | 有 | Barq 额外支持 30s 断网自动恢复；但 hosts 校验误报 Tailscale CGNAT 网段 | 补齐 `100.64.0.0/10` 白名单 |
| 音视频（Dolby / 降噪 / 超分入口） | 有 | 有 | Barq 按真实 `Runtime.xml` 列表显示 4 项（本机无语音） | 保持 |
| 磁盘清理 | 有（独立工具） | 有（扫描→勾选→回收站） | Barq 更安全（仅回收站不静默），但仅覆盖 3 个目录且无取消扫描按钮 | 补取消按钮，按需扩目录 |
| 遥测监控 / 每核 P/E 标注 / 进程告警 | 部分（首页 CPU/MEM/NET） | 有（6 卡+16 核 P/E+抽屉+告警） | Barq 更极客、信息密度更高且不依赖 CEF；但无温度传感器时为 `—` | 补齐右栏事件日志与隐藏态内存瘦身 |
| 安装体积 / 形态 | ~1275 MB（内嵌 CEF） | **12.94 MB**（单 exe） | Barq 磁盘体积仅为管家约 1% | 保持优势 |
| 体检评分 / 一键加速 / 软件商店 / 装机必备推广 / 悬浮球 / AI 桌边栏 / 弹窗拦截 | 有 | **有意不做** | 属臃肿/广告/黑盒优化功能，按 [DESIGN-final.md](DESIGN-final.md) 明确拒绝 | **不做（不算缺陷）** |

---

## 5. 缺陷清单（P0 / P1 / P2）

### P0（误触 / 数据错误 / 崩溃）
- *本轮实测未新触发 P0*（抽屉/命令面板开时按 `1` 防误触回归已通过）。
- **历史观察项**：`%TEMP%\barq-panic.log` 存有 1 条旧运行 panic 记录（`src\barq\mod.rs:282:23`：`RefCell already borrowed`），建议排查异步回调重入风险。

### P1（功能不通 / 状态不一致 / 门槛超标）
1. **[P1-1] 标题栏右上角 `X` 关闭按钮点击完全无效**
   - **复现**：打开主窗口 → 鼠标移至右上角 `X`（变成红色 hover）→ 左键单击。窗口无响应、无日志。
   - **对比**：`Alt+F4` 可正常隐藏到托盘。
   - **定位**：`src/barq/shell.rs:40` 父级 `titlebar` 的 `WindowControlArea::Drag` + `on_mouse_down(window.start_window_move())` 吞掉了子按钮点击。
   - **证据**：[barq-bug-close-x.jpg](test-evidence-2026-12-30/barq-bug-close-x.jpg)
2. **[P1-2] 智能续航开关状态回刷滞后，连续点击重复下发开启**
   - **复现**：在电源页点一次「智能续航」开关 → 1.5s 内 `settings.ini` 已变 `saver_on=1` 但 UI 仍显示关闭 → 再点一次又发送 `saver = on (balanced)`，无法关闭。
   - **证据**：[barq-saver-on.png](test-evidence-2026-12-30/barq-saver-on.png)、[barq-tooltip.png](test-evidence-2026-12-30/barq-tooltip.png)
3. **[P1-3] 托盘飞出面板高度（340px）裁切底部操作按钮**
   - **复现**：左键点击托盘 Barq 图标打开飞出面板（175% DPI）。底部「打开主窗口」与设置齿轮按钮被下边框截断一半。
   - **证据**：[barq-tray-flyout.png](test-evidence-2026-12-30/barq-tray-flyout.png)
4. **[P1-4] 隐藏态私有内存（Private Bytes）恒定 ~93 MB，超出 80 MB 门槛**
   - **复现**：启动 Release `barq.exe` 并隐藏到托盘（`IsVis=False`），观测 `PrivateMemorySize64`。WS 降至 ~27 MB，但 Private Bytes 维持 `92.68–93.86 MB`。
5. **[P1-5] 浅色 / 跟随系统主题点击后不生效**
   - **复现**：设置 → 外观 → 点击「浅色」→ `settings.ini` 写入 `theme=light`，但全部界面仍维持深色。
   - **证据**：[barq-theme-light.png](test-evidence-2026-12-30/barq-theme-light.png)
6. **[P1-6] 缺失右栏（事件日志 + 常驻行为）及折叠/展开功能**
   - **说明**：与 [DESIGN-final.md](DESIGN-final.md) 规格不符，用户无法在主窗口直接查看事件日志。
   - **证据**：[barq-01-overview.png](test-evidence-2026-12-30/barq-01-overview.png)
7. **[P1-7] 网络诊断「本地配置安全」误报 Tailscale `100.64.0.0/10` hosts 映射**
   - **复现**：hosts 含 `100.94.166.103` / `100.112.230.116`（Tailscale 内网）时点击「开始诊断」，判为「2 条可疑映射（异常）」。
   - **证据**：[barq-net-diag.png](test-evidence-2026-12-30/barq-net-diag.png)

### P2（视觉细节 / 交互打磨 / 轻微差异）
1. **[P2-1] 960（及更窄 ~880）逻辑宽度下遥测顶卡文本裁切**（CPU `温度 —`、内存 `占用 82%` 被右边框裁掉）：[barq-width-960.png](test-evidence-2026-12-30/barq-width-960.png)、[barq-tm-compare-1.png](test-evidence-2026-12-30/barq-tm-compare-1.png)
2. **[P2-2] 切页不重置主内容区滚动位置**（从滚动后的概览切到性能/网络时顶部被截断）：[barq-02-perf.png](test-evidence-2026-12-30/barq-02-perf.png)、[barq-03-network.png](test-evidence-2026-12-30/barq-03-network.png)
3. **[P2-3] 多处图表 Y 轴刻度超出 100%**（显示 `107.7` / `107.9`）：[barq-02-perf.png](test-evidence-2026-12-30/barq-02-perf.png)、[barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png)、[barq-drawer.png](test-evidence-2026-12-30/barq-drawer.png)
4. **[P2-4] 电源计划显示空括号 `自定义 ()`**：[barq-04-power.png](test-evidence-2026-12-30/barq-04-power.png)
5. **[P2-5] 磁盘在 `256.3 MB/s` / 活动 `21%` 时状态词仍为「空闲」**：[barq-mem-alert.png](test-evidence-2026-12-30/barq-mem-alert.png)
6. **[P2-6] 网络卡小字节数缺单位 `B`**（显示 `收 462 · 发 0`）：[barq-01-overview-scrolled.png](test-evidence-2026-12-30/barq-01-overview-scrolled.png)
7. **[P2-7] GPU 卡偶现瞬时 `••• %` 占位符**：[barq-tm-compare-1.png](test-evidence-2026-12-30/barq-tm-compare-1.png)
8. **[P2-8] 清理页 `?` 图标与标题间距过宽**；扫描无取消按钮；网络诊断「打开 hosts 文件」按钮换行缩进不整齐；性能仪表盘「均衡」文字略压蓝弧：[barq-clean-scan.png](test-evidence-2026-12-30/barq-clean-scan.png)、[barq-net-diag.png](test-evidence-2026-12-30/barq-net-diag.png)、[barq-02-perf-top.png](test-evidence-2026-12-30/barq-02-perf-top.png)
9. **[P2-9] 托盘飞出图标与主窗口羽翼 Logo 不一致**；右键菜单当前性能模式无勾选标记：[barq-tray-flyout.png](test-evidence-2026-12-30/barq-tray-flyout.png)、[barq-tray-menu.png](test-evidence-2026-12-30/barq-tray-menu.png)
10. **[P2-10] 概览页电池卡缺健康度与 24h 小趋势**；硬件信息缺有线网卡；设置页缺强调色/Mica/全局快捷键/语言选项；二次启动单实例因 `5×400ms` 重试短暂共存 ~2s。
11. **[P2-11] 充电档位为 `60% / 100% / 智能快充`**，与文档 `60/80/100` 不一致。

---

## 6. 测后系统设置还原确认表

| 设置项 | 测前值 | 测后值 | 核验结果 |
|---|---|---|---|
| `%LOCALAPPDATA%\Barq\settings.ini` | `theme=dark`、`dolby_profile=game` | `theme=dark`、`dolby_profile=game` | ✅ 完全还原（字节一致） |
| `LITSSVC\...\MMC` 性能模式 | `AutomaticModeSetting=1`, `CurrentSetting=3` | `AutomaticModeSetting=1`, `CurrentSetting=3` | ✅ 未变更 |
| Dolby `Runtime.xml` | `internal_speaker="true" mode="low"`, `SelectedMainProfile="game"` | `internal_speaker="true" mode="low"`, `SelectedMainProfile="game"` | ✅ 未变更 |
| `HKCU\...\Run\Barq` 开机自启 | 不存在（空） | 不存在（空） | ✅ 已还原（测中写入并验证移除） |
| 计划任务 `*Barq*` | 0 个 | 0 个 | ✅ 未变更 |
| 残留 `barq.exe` 进程 | 0 个 | 0 个 | ✅ 已全部退出 |
| 自建清理测试目录 `scratch\barq-clean-test` | 不存在 | 不存在 | ✅ 已清理 |
| 回收站测试文件（`barq-test-sample-*`） | 0 个 | 0 个 | ✅ 已清理 |
| 源码 / 构建文件 | 基线状态 | 未作任何修改 | ✅ 符合只测不改 |

---

## 7. 管理员权限实机对齐与复测（2026-12-30 14:00）

本节在**管理员权限会话（`IsAdmin = True`）**下使用 `cua-driver`（后台 UIA + 截图）重新操作联想电脑管家 `5.1.220.12152` 全部对应子页，并对 Barq **2026-12-30 10:17 重构版 Release**（拆分架构：`PID 48544` headless daemon + `PID 49600` UI 窗口）逐项进行**功能对齐与缺陷复测**。新增证据截图共 31 张（前缀 `align-lenovo-*` / `align-barq-*`，位于 `docs/test-evidence-2026-12-30/`）。

### 7.1 联想电脑管家 vs Barq 管理员实机逐项对齐

| 功能模块 | 联想电脑管家实测真值 | Barq 实测真值（管理员） | 对齐结论与差异定位 | 截图证据 |
|---|---|---|---|---|
| **性能模式与双向同步** | `节能模式` / **`智能模式`** / `野兽模式`（支持 Fn+Q）；实测当前 `野兽模式`，`智能续航` 在野兽模式下禁用 | `节能` / **`均衡`** / `野兽`（快捷键 `1/2/3`）；Barq 切 `均衡` 后 `LITSSVC` 即变 `AutomaticModeSetting=2 / CurrentSetting=0`，管家**实时同步为 `智能模式`**；管家再切回 `野兽模式`，Barq **<1s 反向同步为 `野兽`** | **双向实时同步通过**；命名轻差异（管家「智能模式」vs Barq「均衡」）。**发现新小缺陷**：外部切换时 `events.log` 1 秒内重复记录了 2 条 `mode: intelligent → performance (external)`。 | [align-lenovo-13-perf-modes.png](test-evidence-2026-12-30/align-lenovo-13-perf-modes.png)、[align-barq-mode-intelligent.png](test-evidence-2026-12-30/align-barq-mode-intelligent.png)、[align-lenovo-sync-intelligent.png](test-evidence-2026-12-30/align-lenovo-sync-intelligent.png)、[align-barq-sync-perf.png](test-evidence-2026-12-30/align-barq-sync-perf.png) |
| **充电模式与上限档位** | **仅 3 档**：`养护模式` / `常规模式` / `智能快充`（**无独立 80% 档**）；且本机 `ThinkBook 14 G4+ IAP` 的养护模式文案明确写为：**「电量维持在 75%-80%」**（实测 AC 下电量长期停在 77%–78%） | 3 档：`养护 60%` / `常规 100%` / `智能快充`；文案与橙色阈值线硬编码在 **`60%`**（直接切穿 77% 绿色电量条） | **重大对齐修正**：撤回原报告 `P2-11` 对“缺 80% 档”的误判（联想本机同样无独立 80% 档）。**真正需要修复的缺陷（新 P1）**：Barq 在本机硬编码显示 `养护 60%` / `充电至 60% 停止` 与实际固件行为（**75%–80%**）不符。 | [align-lenovo-11-charging.png](test-evidence-2026-12-30/align-lenovo-11-charging.png)、[align-barq-04-power.png](test-evidence-2026-12-30/align-barq-04-power.png) |
| **电池设计容量与健康度** | 硬件配置页显示 **`出厂设计容量: 62 Wh`** | 管理员下仍显示 **`设计容量 —`** / **`健康度 —`** | **失败（新 P1 / 数据漏读）**：实测 `Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData` 在本机即使管理员也返回空，导致 `src/hwinfo.rs:164` 读取失败；而 **`Get-WmiObject -Namespace root\wmi -Class BatteryStaticData`** 与 `powercfg /batteryreport /xml` 均可读出 **`DesignedCapacity = 62000` mWh（62 Wh）**，真实健康度应为 **`55.87 / 62.0 = 90.1%`**。 | [align-lenovo-02-hardware.png](test-evidence-2026-12-30/align-lenovo-02-hardware.png)、[align-barq-04-power.png](test-evidence-2026-12-30/align-barq-04-power.png) |
| **开盖开机（`FBSWIF`）** | 抽屉详情页蓝灯**开启**：`该功能已开启，当您打开笔记本盖子时，系统将自动开机`（注：管家外层摘要卡片自身渲染 Bug 显示灰字「关」，但其 UIA 树与详情抽屉均确认开启） | 显示**开启**；`barq.exe status` 报 `on` | **完全一致（通过）**；PowerShell 直读 UEFI `FBSWIF` 原始 4 字节确认：`len=4 attrs=0x7 bytes=1,0,0,0 err=0`。 | [align-lenovo-10-smart-other.png](test-evidence-2026-12-30/align-lenovo-10-smart-other.png)、[align-lenovo-16-flip-to-boot.png](test-evidence-2026-12-30/align-lenovo-16-flip-to-boot.png)、[align-barq-04-power.png](test-evidence-2026-12-30/align-barq-04-power.png) |
| **智能续航** | 分 `智能均衡` / `极致续航` 两子档（当前 `极致续航` 开启，野兽模式下自动禁用），另含「允许弹窗告知省电效果」 | 单开关（当前关闭），野兽模式下仍可交互（独立于联想 SmartEngine） | 策略不同，按设计差异记录。 | [align-lenovo-14-smart-saver.png](test-evidence-2026-12-30/align-lenovo-14-smart-saver.png)、[align-barq-04-power.png](test-evidence-2026-12-30/align-barq-04-power.png) |
| **杜比音效（Dolby）** | SmartEngine UI 显示 **`关`**，且列出 5 项（电影/音乐/游戏/语音/定制，均灰置） | 显示 **`游戏 · 已启用`**，列出 4 项（电影/音乐/游戏/个性化） | **Barq 与系统真值一致**：`Runtime.xml` 为 `<DolbyEnabled value="true"/>` + `<internal_speaker value="true" mode="low"/>` + `<SelectedMainProfile value="game"/>`，且注册表 `HKLM\SOFTWARE\Dolby\DAX\DolbyEnable = 1`、`DolbyDAXAPI` 运行中；`ProfileList` 本机确实无 `voice`。管家 SmartEngine UI 读的是其自身场景规则状态。 | [align-lenovo-12-dolby.png](test-evidence-2026-12-30/align-lenovo-12-dolby.png)、[align-barq-05-av.png](test-evidence-2026-12-30/align-barq-05-av.png) |
| **硬件信息** | 9 项（CPU 含实时温度 `71℃`、显卡、内存 `4800 MT/s`、主硬盘、电池设计容量 `62 Wh`、显示器 `14 英寸`、主板、声卡、网卡） | 9 项（**已补齐有线网卡 `Intel I219-V`** + 双 NVMe 全列出 + 满充/循环）；缺显示器/主板/声卡/设计容量 | 互补各有侧重；建议补 `BatteryStaticData` 设计容量读取。 | [align-lenovo-02-hardware.png](test-evidence-2026-12-30/align-lenovo-02-hardware.png)、[align-barq-06-hardware.png](test-evidence-2026-12-30/align-barq-06-hardware.png) |
| **空间清理** | 7 大专项清理 + **支持「取消扫描」按钮**（实测可点击取消） | 仅 3 类临时目录（安全进回收站），无取消按钮 | 差异保持；「取消扫描」仍可作为后续体验补齐。 | [align-lenovo-03-clean.png](test-evidence-2026-12-30/align-lenovo-03-clean.png)、[align-barq-07-cleanup.png](test-evidence-2026-12-30/align-barq-07-cleanup.png) |
| **原厂驱动 / 网络 / 工具箱** | 驱动页确认「当前驱动已最新」；网络含断网恢复/网络修复/带宽保护/WIFI自动切换；工具箱含开盖开机/极速模式/护眼卫士/网络测速/网络修复/智能散热调节/右键管理 + 若干收费/推广项 | 无原厂驱动检测；网络 6 项诊断**已全绿通过**（Tailscale hosts 误报已修）；故意不做广告/收费/AI 桌宠 | 原厂驱动仍是高价值缺口；广告/收费项继续不做。 | [align-lenovo-04-drivers.png](test-evidence-2026-12-30/align-lenovo-04-drivers.png)、[align-lenovo-07-smart-net.png](test-evidence-2026-12-30/align-lenovo-07-smart-net.png)、[align-lenovo-15-toolbox.png](test-evidence-2026-12-30/align-lenovo-15-toolbox.png)、[align-barq-03-net-diag-result.png](test-evidence-2026-12-30/align-barq-03-net-diag-result.png) |

### 7.2 此前缺陷复测与新发现缺陷

#### 已验证修复（对比 10:17 重构版 Release）
- ✅ **`P1-1` 右上角 `X` 关闭按钮无效**：点击 `X` 立即隐藏到托盘（`window hidden to tray · daemon continues`），UI 进程 `49600` 正常退出。
- ✅ **`P1-4` 隐藏态私有内存 > 80 MB**：拆分进程后，隐藏态仅剩 headless daemon `PID 48544`，**WS `29.62 MB`、Private `4.59 MB`**（由 `92.68 MB` 下降 **95%**，远低于 80 MB 门槛）。
- ✅ **`P1-5` 浅色主题不生效**：设置→外观→「浅色」真实切换为浅色界面（含强调色、Mica、界面动画），切回深色即时生效：[align-barq-theme-light.png](test-evidence-2026-12-30/align-barq-theme-light.png)。
- ✅ **`P1-6` 缺失右栏事件日志与折叠按钮**：顶部新增「日志」切换按钮，设置页等宽视图下右栏（事件日志 + 常驻行为）完整渲染：[align-barq-09-settings.png](test-evidence-2026-12-30/align-barq-09-settings.png)。
- ✅ **`P1-7` 网络诊断误报 Tailscale hosts**：6 项全绿 `✓ 正常`（`hosts 文件未见异常`）：[align-barq-03-net-diag-result.png](test-evidence-2026-12-30/align-barq-03-net-diag-result.png)。
- ✅ **`P2-2 / P2-3 / P2-4 / P2-5 / P2-8(部分) / P2-10(部分)`**：切页滚动重置、Y 轴刻度上限 `100`、电源计划改为 `智能均衡`、磁盘 `7.3 MB/s` 显示 `读写`、性能仪表盘「均衡」不再压弧、清理 `?` 间距正常、硬件信息已补齐有线网卡 `Intel I219-V`、概览电池卡已显示上限与趋势条。

#### 本轮新发现缺陷
1. **[新 P1-A] 养护模式上限文案与阈值线硬编码 `60%`，与本机实际（`75%–80%`）不符**
   - 位置：概览电池卡（`上限 60%`）、电源与电池页（`养护 60%` / `充电至 60% 停止` / 60% 橙线）。
   - 对照证据：[align-lenovo-11-charging.png](test-evidence-2026-12-30/align-lenovo-11-charging.png) vs [align-barq-04-power.png](test-evidence-2026-12-30/align-barq-04-power.png)。
2. **[新 P1-B] 管理员下仍读不到电池设计容量（`62 Wh`）与健康度（`90.1%`）**
   - 根因：`src/hwinfo.rs:164` 使用 `Get-CimInstance` 查询 `BatteryStaticData`，本机返回空；应回退/改用 `Get-WmiObject -Namespace root\wmi -Class BatteryStaticData`（或 `powercfg /batteryreport /xml`）。
3. **[新 P2-A] 清理页展开右栏时右侧被裁切**
   - 复现：在清理页点击右上角「日志」展开右栏，事件日志与常驻行为右侧文字被窗口边缘截断（设置页正常）：[align-barq-08-right-rail.png](test-evidence-2026-12-30/align-barq-08-right-rail.png) vs [align-barq-09-settings.png](test-evidence-2026-12-30/align-barq-09-settings.png)。
4. **[新 P2-B] 设置→关于显示的 `daemon pid` 与状态栏不一致**
   - 复现：状态栏显示 **`PID 48544`**（真实 daemon），关于页显示 **`pid 49600`**（UI 进程自身 PID）：[align-barq-09-settings.png](test-evidence-2026-12-30/align-barq-09-settings.png)。
5. **[新 P2-C] 外部（联想管家/Fn+Q）切换性能模式时 `events.log` 重复写入 2 条记录**
   - 实测日志：`1798610906` 与 `1798610907` 连续写入两条 `acc|Fn+Q|mode: intelligent → performance (external)`。

### 7.3 仍未验证项说明
- **OSD 目视捕获**：在管家切换模式瞬间执行全屏 `desktop_observe` 未抓到 OSD（OSD 停留时间极短或切换发生在 `Antigravity` 聚焦前已消失），后续可在切换同时连拍复核。
- **Dolby 写入与 `DolbyDAXAPI` 重启中断时长**：为避免打断用户当前音频环境，本轮仅做 `Runtime.xml` 与注册表只读核验。
- **托盘飞出面板（`P1-3`）与智能续航滞后（`P1-2`）**：本轮聚焦管理员对齐与主窗口复测，未在任务栏再次弹出飞出面板验证。

### 7.4 本轮测后还原确认
- `LITSSVC\...\MMC`：`AutomaticModeSetting=1`, `CurrentSetting=3`（已从 `智能模式` 经联想管家切回 `野兽模式`）。
- `settings.ini`：与测前备份 `settings-align.ini.bak` **字节一致**（`theme=dark`、`dolby_profile=game`、`close_action=hide`）。
- `Dolby Runtime.xml`：未改动（`DolbyEnabled=true`、`internal_speaker=true`、`SelectedMainProfile=game`）。
- `HKCU\...\Run\Barq`：无残留项；`FBSWIF` 未写入（只读 `1,0,0,0`）。
- 仅保留原已运行的 headless daemon `PID 48544`（WS `29.62 MB`，Private `4.59 MB`）。

---

## 8. 合并 `master` 后 Release 定向复测（2026-12-30 16:30）

基于 `master` 提交 `b2f0951`（拆分进程架构 + 第 7 节缺陷修复合入，版本维持 `barq v0.2.0`，未打 tag）执行 `cargo build --release` 与非破坏性定向复测（跳过 Dolby `Runtime.xml` 写入与反复 UAC 切换；测后已还原 `settings.ini`）。

### 8.1 构建与基准数据

| 项目 | 实测值 | 备注 |
|---|---|---|
| Release 构建 | `cargo build --release` **成功（0 errors, 0 warnings）** | 初次 159.7s；OSD 小修重编 4m13s（含 LTO） |
| 可执行文件体积 | `13,821,952 bytes`（**13.18 MB**） | 含嵌入 Logo 图标资源 |
| 隐藏态 daemon 占用 | `WS 15.92 MB` / **`Private 3.14 MB`**（PID `49960`） | 远低于 80 MB 门槛（较初版 `92.68 MB` 下降 **96.6%**） |
| 可见态 UI 占用 | `WS 103.95 MB` / `Private 91.75 MB`（PID `26940`） | 仅主窗口打开期间存在，点 `X` 后立即退出 |
| 冷启动到首帧 | **1833 / 1863 / 1882 / 2025 ms**（4 次实测） | 含首次同步采样（避免首帧 `CPU % / MEM G` 空白闪烁） |
| `barq.exe status` | `performance` / `conservation` / `always` / `on` / `智能均衡` / `76%（接通电源）` / `杜比音效 : on` | 与界面一致 |
| `barq.exe netdiag` | **7/7 `[OK]`**（Tailscale hosts 正常） | 第 7 项显示 `自动断网监测未开启` 系短生命 CLI 未启动监测线程，非故障 |

### 8.2 定向复测结果

| 编号 / 复测项 | 结论 | 实测结果说明 |
|---|---|---|
| **P1-1** 标题栏右上角 `X` 关闭按钮 | **通过** | 单击 `X` 后 UI 进程 `26940` 立即退出，headless daemon `49960` 保持低内存常驻。 |
| **P1-2** 智能续航开关状态与防重入 | **通过** | 已修复闭包旧值问题；`saver::apply` / `restore` 执行期间（约 1.5–2.5s，`powercfg` 子进程耗时）开关与药丸按 `busy` 正确降透明度防重入，完成后准确切换为 `on (balanced)` → `off`，`settings.ini` 与 `events.log` 一致。 |
| **P1-3** 托盘飞出面板（`412px` 高度） | **通过** | `barq.exe ui --flyout` 实测物理尺寸 `619×733`（175% DPI，`354×419` 逻辑含边框），顶部复用羽翼 Logo，显示 `AC · 76% · 内存 84%`、`野兽`、`CPU 23%`、`MEM 13.3/15.7G`、`电池养护 75–80% · AC`，底部「打开主窗口」与设置齿轮按钮完整无裁切。 |
| **P1-4** 隐藏态私有内存 < 80 MB | **通过** | 点 `X` 隐藏后仅剩 daemon `PID 49960`：`WS 15.92 MB`、**`Private 3.14 MB`**。 |
| **新 P1-A** 养护模式 `75–80%` 文案与刻度带 | **通过** | 概览电池卡显示 `电源 · 上限 75–80% · 健康 90.1%`；电源与电池页显示 `养护 75–80%` 琥珀色校准带、副标题 `电量维持在 75–80%`、右侧药丸 `养护 75–80%`、用电统计 Y 轴上限 `100` 且标注 `75–80%`。 |
| **新 P1-B** 电池设计容量 `62.0 Wh` / 健康度 `90.1%` | **通过** | `Get-WmiObject` 回退生效，电源与电池页真实显示 `设计容量 62.0 Wh`、`满充容量 55.9 Wh`、`健康度 90.1%`（绿色）、`循环次数 182 次`、`电源计划 智能均衡`。 |
| **新 P2-A** 清理页展开右栏右侧裁切 | **通过** | 弹簧动画展开过程（~500ms）未完全落位时短暂出现右侧贴边；动画落位后清理页（含扫描结果 `1.7 MB`）与设置页右栏均完整无裁切。 |
| **新 P2-B** 设置→关于 `daemon pid` 一致性 | **通过** | 状态栏与设置→关于均显示真实 daemon PID **`49960`**（不再显示 UI 进程 PID）。 |
| **新 P2-C** 外部切换模式重复记日志 | **通过（代码核验）** | `src/barq/sampler.rs` 在 daemon 存活时跳过重复 `policies()` 记日志，且 `src/events.rs` 的 `recently_logged_mode` 按 `(mtime, len)` 去重；未触发硬件切换实写。 |
| **清理页扫描与 `取消扫描` 入口** | **通过（部分实测）** | 只读扫描正常（`<1s` 完成，扫出 `1.7 MB` 并实时写入右栏事件日志；未勾选时删除按钮禁用）。因 SSD 扫描极快未抢点到中途取消；代码中已实现 `clean-cancel-btn` 与 `clean::cancel_scan()`。 |
| **OSD 视觉与穿透（本轮修复并复测）** | **通过（含极轻微细节）** | 初次实拍发现 `OsdView` 的 `osd-enter` 入场动画在 `focus: false` + `inactive_frame_interval: None` 下停留在半透明/下移态，导致文字发暗且顶部出现黑边。已在 `src/barq/mod.rs` 移除该动画并改为不透明 `tok::panel()`，重编复测确认 **`3 / 野兽 / 全功率性能释放`** 满对比度清晰显示、无顶边间隙、`exstyle=0x82001a8`（穿透 + 不抢焦点）、`584×124` 居中底部并自动退出。残留微细节：Win32 弹窗四角外侧有约 2–3px 深色直角边（后续可加 `DWMWCP_ROUND` 收敛）。 |

### 8.3 本轮收尾与未提交改动说明
- 源码改动仅 1 处：[src/barq/mod.rs](src/barq/mod.rs)（`OsdView::render` 移除卡在半透明态的 `osd-enter` 动画并改用不透明 `panel()`）。
- `settings.ini` 已从测前备份还原；所有测试启动的 `barq.exe` 进程均已退出，无残留。
- 本轮验证截图保存在会话 scratch 目录（未入库）：`flyout-pw.png`、`osd-screen.png`（修前）、`osd-screen-v2.png`（修后）。
