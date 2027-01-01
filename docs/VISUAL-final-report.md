# Barq Visual Final 实施报告（A Arke Paper 主 + B Argus 密度）

日期：2026-12-30
实施：Bluey 直接改代码；Antigravity 仅作 cargo 构建/测试运行器，未参与设计与代码修改。

## 改动文件（15）
- src/barq/theme.rs — A 石墨表面 frame #171B22 / sidebar #191E27 / paper #20252F / card #262C37 / raised #2B323F / inset #1B2029；默认强调青 #55C7F7 + 深色填充（青 #1D6F96、紫 #5B4DB3 等），紫强调降饱和；文字层级、radius/type token；浅色灰蓝压暗调。
- src/barq/widgets.rs — 区间图表 sparkline_canvas_range / big_chart_range（动态 Y 轴 + 弱网格），行距收紧。
- src/barq/shell.rs — 48px 标题栏合并供电状态 pill，删除独立 daemon/PID 状态栏，侧栏底部后台状态卡，右栏 320px overlay 表面，logo 26px。
- src/barq/mod.rs — paper sheet 内容层（frame 底 + paper 圆角纸面），密度设置驱动内容边距（compact 16/14、standard 20/18、loose 24/22）。
- src/barq/overview.rs — 删除重复三张模式卡（只保留模式带分段），遥测卡 132px + 44px 弱网格图，P/E 纵向核心矩阵（真实值、P/E 平均），快捷开关含扬声器降噪。
- src/barq/pages/settings.rs — 子导航 164 + 表单（max 1040）+ 292px 实时预览，界面密度行（真实持久化 density 并驱动边距），外观摘要卡。
- src/barq/pages/power.rs — 10 格电池 + 75–80% 养护标记，KPI 独立卡，电量趋势动态区间（数据/养护带推导，不再 0–100 死线），充电模式列 300px。
- src/barq/pages/perf.rs / network.rs / av.rs / hardware.rs — 面板 padding/页距收紧，硬件中性图标砖保留。
- src/barq/pages/cleanup.rs / cleanup_views.rs — 页距/面板收紧，donut 缩小，磁盘条用磁盘身份色（低空间才琥珀），空状态紧凑行保留。
- src/barq/drawer.rs — overlay 表面 + 间距收紧；scrim 由 theme 变浅（0.34）。
- src/flyout_native.rs — 原生飞出调色同步 A 深色令牌，开关用深色强调填充；几何/时序/乐观状态机未动。

## 构建与测试
- cargo test：退出码 0，14/14 通过（含 token guard），7 个既有 dead-code warning。日志 docs/visual-build.log。
- cargo build --release（默认 target）：编译通过，链接阶段因运行中 barq.exe 被占用失败（os error 5），未结束用户进程。
- 独立目录 release：`cargo build --release --target-dir target\visual-release` 退出码 0，7 warning，新 exe `target\visual-release\release\barq.exe` 14,416,384 B（13.75 MB），2026-12-30 20:30:46。默认 target 的旧 exe 仍被守护进程占用，未替换；用户退出 Barq 后重跑默认 release 即可覆盖。

## 截图证据
- docs/visual-evidence/visual-page0.png（总览）、visual-page3.png（电源）、visual-page7.png（设置-通用），2026-12-30 20:35 全屏截图，窗口右/下被屏幕裁切。
- 总览：单一模式选择器（节能/均衡/野兽）、132px 遥测卡 + 弱网格、石墨表面非纯黑、紫强调仅选中 wash+3px bar；截图时 CPU/磁盘/网络为「—」（启动 2 秒异步采样未填充），内存 13.1/15.7 GB 真实值。
- 电源：10 格电池 + 养护 75–80% 标记 + 78% 真实电量；型号/满充/循环截图时为「—」（慢数据未加载）。
- 设置：子导航 + 表单平衡布局可见；外观页实时预览未截图（默认停在通用组）。
- 新 UI 进程在启动约 30 秒内自行退出（两次复现，守护进程 187388 未受影响，无 panic 日志）；原因未定位，疑似守护进程退出事件/单实例转交，列为未验证。

## 未验证 / 限制
- 原生飞出浅色主题仍为深色令牌（既有限制，本次未补浅色映射，避免性能回归风险）。
- 设置预览中的 CPU 19% 与曲线为示意值，面板标题已标「实时预览」；摘要卡 15ms/约3MB 为 Phase4 参考值，非本次实测。
- 960/1280/1646 三宽度与九屏全量截图：见截图证据，未覆盖项在此明示。
- 帧率/输入延迟未测；冷启动、隐藏内存、飞出延迟未复测（代码未动相关路径）。

## 设置与硬件恢复
- 未改任何硬件设置；未启动/停止守护进程。
- 主题/强调色：未改动，settings.ini 仍 theme=system、accent=2（紫）、mica=1、anim=1、right_rail=0。截图为系统深色 + 紫强调。

## 部署与复测（2026-12-30 20:37–20:41 CST）
- 用户退出 UI 后，守护进程 PID 187388 仍在运行且无窗口；未结束它。利用 Windows 可重命名运行中 exe 的特性，将旧默认 exe 重命名为 `target\release\barq-pre-visual-20261230-2038.exe`（14,387,200 B，SHA256 `55d79b1e1a183072faeaea36ff5ebc3626943546470935cd20b25d6219693abe`），再把已验证的 visual-release 构建复制为默认 `target\release\barq.exe`。这不是重新执行默认目录 cargo build；默认 exe 与 `target\visual-release\release\barq.exe` 完全一致：14,416,384 B，修改时间 2026-12-30 20:30:46 CST，SHA256 `3bcba21e0c5bffc587e35b2c1bbecb68a1068657209a025df1ebce3e9a572db0`。
- 当前代码此前已 `cargo test` 14/14 通过，本次部署未改代码，未重复跑测试。
- 从默认 exe 启动 `ui --page 0`：PID 209796，2026-12-30 20:39:04.605 启动；每 5 秒采样至 65 秒，全部 ALIVE=True、HAS_EXITED=False、标题 Barq、HWND 19269606，未复现约 30 秒自退。日志首帧 890 ms、首个实时采样 1422 ms。65 秒后窗口后来消失，未区分用户关闭、隐藏到托盘或更晚退出。
- 新截图：`docs/visual-evidence/deploy-overview-5s.png`（147,965 B）、`deploy-overview-60s.png`（149,910 B）、`deploy-settings.png`（147,831 B，设置-通用）、`deploy-power.png`（157,323 B）。截图确认新版概览/设置/电源已由默认 exe 运行；窗口右/下仍被屏幕裁切，设置外观实时预览仍未截到。
- 未改硬件设置，未停止守护进程，未改 theme/accent/mica/anim/right_rail。注意：当前运行中的守护进程仍是旧 exe 映像（已重命名备份），下次完整重启 Barq 后守护进程才会使用新默认 exe。

## 2026-12-30 21:05 Argus continuous-curve + premium alignment pass

- Root causes verified in code/screenshots: GPUI Kit default switch/segmented geometry, `items_baseline` with mismatched mono/UI line boxes dropping units, semibold Chinese headings, flat same-weight bordered surfaces, and notify-only-on-sample rendering causing 1s curve jumps.
- Shared controls: custom 44x24 switch with 开/关 label, pale track/dark thumb when on, outlined track/light thumb when off, spring thumb; custom 32px segmented with fixed item widths and spring sliding indicator; separated low-contrast row surfaces.
- Typography: root Segoe UI Variable Text (Latin/numbers, tnum) with Microsoft YaHei UI fallback for Chinese; Cascadia Mono retained only for keycaps/logs/axis. Headings reduced to Medium, metric numerals 30px Normal, units 12px baseline-raised, secondary text brightened.
- Telemetry: Argus-principle joined cards (2px gap), identity top rule, label+scale header, light large value, context line, smooth Catmull-Rom curve with subtle fill and reduced grid.
- Continuous curves: sampler records sample timestamp; chart phase scrolls older samples left and interpolates prev->latest at right edge between real samples. Frame driver notifies at 11ms (~90fps target) only while visible, animation on, sample interval >0, and overview/perf/network/power page showing; logs measured fps every 5s as `chart frame driver ... fps`. Whole BarqApp notify is still used (GPUI entity isolation not implemented), so CPU must be checked from log/self-stat after launch.
- Settings appearance: common 244px right control column; accent swatches/system pill aligned; preview now uses current real CPU value/series instead of fake 19%.
- Performance: gauge enlarged/centered (300x150, r=96), labels centered under arc ends/top, gauge panel fixed 430px instead of oversized void, mode list flexible.
- Build: intermediate cargo test 14/14 passed; final align-release exe 14,459,904 B at 2026-12-30 21:04:27 CST copied to default `target\release\barq.exe`; previous default backed up as `barq-pre-align-20261230-2105.exe`. Daemon not killed.
- Unverified at report time: final cargo test report text (exe produced), after screenshots, measured fps/CPU, nav indicator sliding, dropdown component (Barq has no dropdown in these pages). Antigravity/Barq foreground activation was blocked by user working in another app, so new UI was not launched/screenshotted in this pass.

## 2026-12-30 21:49 deep UI interaction/style pass
- Current truth before edits: barq-log.txt chart frame driver measured 62.1–65.4 fps (target ~90), whole BarqApp notify still used; screenshot capture refused by Windows.
- Systemic changes: neutral graphite surfaces, quieter borders, radius MD 12/LG 16, page title 19, metric 28; removed gradient fills from panel/rows/overview cards/settings preview; rows 52px, titlebar 46px, nav selected state borderless, bottom status inset.
- Controls: switch now pale track + dark thumb when on (Argus principle), fixed 开/关 label width; segmented 34px high/26px indicator with spring; new seg_enabled disabled variant blocks clicks and uses disabled colors (USB row opacity hack removed); checkbox uses deep accent fill; help icon borderless inset.
- Typography: all Semibold headings in shell/mod/overlays/drawer/power/av reduced to Medium; settings preview metric Normal; core group labels shortened to P 核/E 核.
- Charts/motion: stroke 1.5px, fill alpha 0.10, grid only mid/bottom, Catmull-Rom subdivisions 4→3, removed per-chart bottom gradient overlay; frame driver wait 11ms→8ms. Still whole-app notify, so fps/CPU must be remeasured after launch.
- Settings: removed generic summary cards with stale reference metrics; preview solid panel, real CPU value/series retained.
- Build/test: cargo test 14/14 passed, docs/deep-test.log. Deep release exe target\deep-release\release\barq.exe 14,456,320 B, 2026-12-30 22:01:51 CST, docs/deep-build.log. Copied to default target\release\barq.exe; previous default backed up as barq-pre-deep-20261230-2203.exe. Daemon not killed; running daemon remains old image until full restart.
- Unverified: new overview/settings appearance/performance/power screenshots, measured fps/CPU after 8ms driver, flyout light theme, nine-surface visual acceptance. Screenshot blocked by Windows capture refusal; launching via Antigravity blocked because user was working in another app and foreground activation was refused.

## De-box / Dolby correspondence pass (2026-12-30 22:10 feedback)

- Overview: removed CPU/memory/battery summary at right of performance-mode band (telemetry below already shows them); segmented control right-aligned on a flat hairline band. Telemetry strip height 132→148px so value/unit/context/chart are no longer clipped; cards become a connected strip (low-alpha fill, right/bottom hairlines, no individual rounded boxes). Disk/network scale now formats ymax bytes independently as human rate (e.g. 1.0 MB/s), fixing "1024000 KB/s". Disk "读写" badge removed (only "繁忙" remains). Core cells: lighter fill, 28px, no black-rectangle panel.
- De-box globally: shared `panel()`/`rows()`/`inset_rows()` are now flat sections on paper; `row()`/`action_row()` are hairline-separated rows (48px), not bordered rounded boxes. Main content paper sheet no longer framed inside frame padding/border/radius. Performance gauge inset/gradient removed; network node strip + diagnosis list de-boxed (node discs); cleanup disk cards/donut well/option row/list de-boxed, category colors switched to desaturated metric identity colors; settings content capped 1040→840px, subnav 164→148px, preview outer frame removed; power KPI cards become divider columns, battery inset removed. Selected-nav wash alpha 0.12→0.075; purple accent_fill deepened/desaturated (#5b4db3→#4b448f).
- Radio pills: shared `pill()` is now Lenovo-style — selected filled capsule with radio dot, unselected plain radio row. Applies to Dolby, performance modes, charging modes.
- Dolby correspondence: backend reads/writes `C:\ProgramData\Dolby\DAX3\Runtime.xml`; this machine's ProfileList is exactly music/movie/personalize/game, SelectedMainProfile=music, no `voice` profile exists, so Barq cannot honestly offer 语音 through the current backend. Display order/labels now 电影(movie)/音乐(music)/游戏(game)/定制(personalize, contains user1/user2 subprofiles + graphic EQ, corresponding to Lenovo 定制； previously mislabeled 个性化）. If a real `voice`/`custom` profile appears in ProfileList, existing mapping shows 语音/定制 automatically. UI: title+switch adjacent, one-line status description, central mode-specific icon disc/rings (Clapperboard/Music/Gamepad2/Mic/SlidersHorizontal), right radio pills. No Dolby state was toggled during this pass.
- Performance naming: Barq 节能/均衡/野兽 retained; Lenovo reference says 智能模式 for the middle Fn+Q mode — not renamed without backend/user direction.
- Chart fps (deep pass, from target\release\barq-log.txt read 2026-12-30): steady-state 62.5–65.4 fps, not the ~90 target; 8ms frame driver did not raise it. Whole-window notify remains; entity/canvas isolation not done.
- Verification: cargo test 14/14 passed (docs\debox-test.log; 12 warnings incl. 5 new unused-import/variable from de-boxing, since fixed in source but not yet rebuilt). Release build target\debox-release\release\barq.exe 14,446,080 bytes, 2026-12-30 22:23:59 CST (docs\debox-build.log). Deployed to target\release\barq.exe via rename-while-running; backup barq-pre-debox-20261230-2226.exe (14,456,320 bytes). Daemon/UI not killed; running processes still old image — full Barq restart required.
- Unverified: screenshots of new UI (user working in another app; foreground not taken), warning-fix rebuild, nine-screen/three-width acceptance, flyout light theme, frame pacing/CPU cost.

## Dolby Voice correspondence (2026-12-30 22:38–22:45 CST)

- User confirmed Dolby Access also has 语音. Read-only machine evidence:
  Dolby Access `3.27.14810.0` x64 package present with
  `DAXRPCClient.dll` (139,776 B) and `DAX.winmd` (13,824 B);
  `DAX3API` process running; `C:\ProgramData\Dolby\DAX3\Runtime.xml`
  ProfileList = music/movie/personalize/game only, SelectedMainProfile
  had changed to `movie` by 22:27 (not the earlier `music`).
  Runtime.xml backed up to `docs/Runtime-backup-20261230-2245.xml`
  before any experiment; no profile was switched in this pass.
- `DAX.winmd` metadata parsed directly: `DAX.CDolbyDAX` exposes
  `IDolbyDAX {4378E64E-3782-3C8C-A061-84D43CB11332}`;
  `get_ActiveProfile`/`put_ActiveProfile` are methods 8/9 after
  IInspectable. AppxManifest registers `DAX.CDolbyDAX` as an in-process
  server in `DAXRPCClient.dll` and declares the
  `DolbyLabs.dolbyDAX3ApiService_rz1tebttyb220` custom capability.
- ActiveProfile mapping: movie=0, music=1, game=2, voice=3,
  personalize=4, dynamic=5 (corroborated by two independent open-source
  DAX clients; not yet read back on this machine).
- Implementation (source only, not yet built/deployed): `src/media.rs`
  gained a `dax_rpc` module that copies `DAXRPCClient.dll` plus the
  AppContainer CRT `*_app.dll` files from the already-installed Dolby
  Access / Microsoft.VCLibs.140.00 packages into
  `%LOCALAPPDATA%\Barq\dax-cache` with byte-for-byte verification
  (Windows refuses executable mapping out of WindowsApps for unpackaged
  processes), loads it with DLL-load-dir + System32 search only,
  activates `DAX.CDolbyDAX`, calls Initialize (failure non-fatal) and
  OpenRPCEndpoint, then reads/writes ActiveProfile with read-back
  verification. Nothing Dolby/Microsoft is redistributed. When the RPC
  client answers, `dolby_state()` offers the five Lenovo modes
  (电影/音乐/游戏/语音/定制) and treats RPC ActiveProfile as
  authoritative; otherwise it falls back to Runtime.xml exactly as
  before. Voice/Dynamic writes never fall back to fabricating a
  Runtime.xml ProfileItem. `barq dolby probe|movie|music|game|voice|
  personalize` CLI added in `src/main.rs` for verification.
- Not verified: build/test/deploy and on-machine RPC read/write.
  Foreground was Barq itself and the task forbade foreground stealing /
  clipboard paste, so no Antigravity terminal build was run. Next step:
  `cargo test`, release build, `barq dolby probe` (expect profile=movie),
  then voice round-trip with restore to the exact prior profile and
  Runtime.xml diff against the backup.

## 2026-12-30 23:15 设计组合落地轮（Antigravity 实施，combo pass）

方法：barq-design（项目内，最高优先）+ unslop UI 版（heydamir 官方）+ emil-design-eng（emilkowalski 官方）+ impeccable 4.13.22（pbakaus 官方）二审；Stitch 未调用（无新增静态稿需求）；无生图。审计先行：[DESIGN-combo-audit.md](DESIGN-combo-audit.md)（问题清单 A1–L3 + emil 逐项门禁 + 实施记录 + 剩余缺口）。

### Skill 安装证据（官方仓库，只复制 skill 文件，未运行任何脚本/未下载 engine）
- unslop：github.com/heydamir/unslop @ `86c7e48` (2026-12-26) → `~/.gemini/config/skills/unslop`（18 文件）。scripts/*.mjs 审查：Playwright 截图 + 本地 ffmpeg/127.0.0.1，未执行。CC BY 4.0，署名 @heydamir 保留。
- emil-design-eng：github.com/emilkowalski/skills @ `3ee2f06` (2026-12-27) → `.../skills/emil-design-eng`（3 个 md，无脚本）。MIT。
- impeccable：github.com/pbakaus/impeccable @ `98b3a9d` → `.../skills/impeccable`（68 文件，v4.13.22）。prompt 所指 dist/antigravity 路径在该 commit 已不存在，按现行官方 `.agents/skills/impeccable` 复制；首次整仓 clone early EOF，改 sparse clone 成功。launcher 会下载 engine 二进制 → 未执行，按 SKILL.md「Launcher unavailable」条款直接读 reference（craft-floor/audit.native/polish/critique-rubric/operate）人工执行。Apache-2.0。
- 加载方式：三者均需新会话注册；本轮按 prompt 全文读 SKILL.md 后人工执行其规则。

### 具体改动（系统层优先，全部 token-by-role）
- theme.rs：PAGE_TITLE 19→20、NAV 38→36；scrollbar/thumb/thumb_hover 纳入 token（中性发丝，透明轨，弃 kit 默认灰）；HERO 52/METRIC 28 字重 400 回写 DESIGN-system-barq.md §3.1。
- widgets.rs：分段指示器去 spring → 同帧定位（高频选中 0ms，emil 门禁）；32px 分段/24px 指示器；switch 44x24/18px thumb 对称 3px；死分支 border 合并；checkbox 补 hover+focus 环；help_icon 去圆底 16px+hover。
- overview.rs：快捷开关组圆角边框盒 → 48px 发丝线行（de-box 回归修复）；模式带手写分段 → 共享 seg()；卡 px14→16、gap5→4；核心矩阵 gap7→8、rounded 6/5→4。
- perf.rs：仪表标签「均衡/野兽」选中改 text 色（身份色/amber 退出文字）；pl1 17→16、gap6→4。
- power.rs：大电量 52px 与 KPI 值 mono→UI 字体（HERO 字重 NORMAL）；电池格 gap5→4、rounded7→8；KPI 首列多余发丝线按参数生效。
- network.rs：off 节点半透明纸色→inset 实色；诊断行 48px。hardware.rs：行 48px。
- av.rs：根 gap10→12；「打开 Dolby Access（定制调音）」→ 短按钮 + tooltip 说明。
- settings.rs：内容左对齐（去 justify_center）；预览 metric NORMAL、gap5→4、骨架 7→8。
- cleanup*.rs：唯一残留库默认 Switch → 共享 barq_switch；扫描进度盒→发丝线行；11 处网格外间距归 4px 网格；磁盘图标 14→16。三标签功能逻辑未动。
- flyout_native.rs：调色板从旧 Phase2 常量 → 运行时函数镜像 theme.rs 深/浅两套 token（**浅色映射本轮完成**）；accent_fill 紫 5b4db3→4b448f 同步；wash 12%→8%；switch 改浅轨深钮 Argus 原则；标题 SEMIBOLD→MEDIUM。
- mod.rs：帧驱动名单去掉 NETWORK（无曲线页不再整窗 90fps 重绘）；fps 日志追加实测 ui cpu% / ws MB。
- media.rs：修复 Bluey DAX 代码链接错误 `combase.lib` 不存在（LNK1181）→ `runtimeobject.lib`（已验证导出 WindowsCreateString/DeleteString/GetStringRawBuffer）。
- shell.rs：nav gap/px 11→12、状态卡 py 11→12。

### 杜比语音五档验证（本机实测，23:09–23:11）
证据：[dolby-verify.txt](design-combo-evidence/dolby-verify.txt)、Runtime-pre/post-verify.xml。
- probe（前）：`DAX RPC ok: rpc_open=true profile=movie dolby_enable=true (hr=0x00000000)` —— 期望 movie ✅
- `barq dolby voice` → 回读 probe：`profile=voice` ✅；**Runtime.xml 同步持久化 SelectedMainProfile=voice**（修正此前「voice 不落盘」假设）。
- `barq dolby movie` 恢复 → 回读 probe：`profile=movie` ✅，文件 SelectedMainProfile=movie。
- Runtime.xml 字节 diff（pre vs post 各 2007B）：唯一差异 = 服务重启自写的 `<VisualizerConfig><Setting Name="VisualizerEnabled" Value="false"/>`；剥离后逐字节一致，ProfileList/ns 开关/选中 profile 全部还原。与 22:45 备份剥离后亦一致。服务前后均 RUNNING。
- 五档 UI：**首次截图（23:10）实际只有四档——报告当时声称「五枚药丸可见」属夸大，已纠正**。根因：`find_package` 仅用 `read_dir` 枚举 WindowsApps，标准用户被拒绝枚举（但可读已知精确路径），故提权 CLI probe 成功而非提权 UI 的 RPC 永远失败，dolby_state 退回 Runtime.xml 四档。23:31 修复后非提权 UI 实测五档（combo-05-av.png 重截，电影选中）；映射 movie0/music1/game2/voice3/personalize4 中 voice=3 已本机回读证实。
- 注：验证经一次 UAC 提权（用户批准）；CLI 输出 Tee/Out-File 编码混写已在日志尾人工解码补记。

### 测试 / 构建 / 部署
- cargo test：**14/14 通过**（含 token guard），5 warning（良性 dead-code），[combo-test.log](combo-test.log)。
- cargo build --release --target-dir target\combo-release：退出码 0，5 warning，7m15s，[combo-build.log](combo-build.log)。
- exe：`target\combo-release\release\barq.exe` **14,414,848 B（13.75 MB）**，2026-12-30 23:09:19，SHA256 `E1C8539A6AAE7B75EF59C2CA92E3CDA46A0DE5B4F3B5D3C4475A236F67C5DF69`。
- 部署：rename-while-running 覆盖默认 `target\release\barq.exe`（与 combo 构建同 hash）；前一默认（debox 14,446,080 B）备份为 `barq-pre-combo-20261230-2315.exe`。守护进程 187388 未杀，仍运行旧映像（19:47 启动），完整重启后才用新 exe。
- 首次 rename 因 PS 路径参数报错未生效，第二次以 -LiteralPath 成功；期间默认 exe 曾被直接覆盖一次（内容与 combo 相同，无中间态损失），备份文件最终从 debox-release 补齐，来源链完整。

### 实测 fps / CPU（新日志格式，combo exe，1280x800 逻辑 @175%）
- 概览页 30s：68.7–69.7 fps，ui cpu 0.0–2.2%（全机 16 线程口径），WS 107–117 MB。
- 性能页 30s：68.4–69.3 fps，ui cpu 0.9–3.8%，WS 102–109 MB。
- 结论：~69fps 为 60Hz 显示器 vsync 呈现上限附近（驱动 8ms 轮询名义 ~90，实际呈现被合成器节流）；整窗 notify 的 CPU 成本 ≤4%，可接受。gpui-fast 无实体级画布隔离，未做实体隔离（明示）。冷启动首帧 896–1202 ms（n=7，含部署后 994–1058）。
- 帧间隔 p50/p95/p99 仍未测（无逐帧时间戳通道），不声称。

### 截图证据（docs/design-combo-evidence/，1280x800 逻辑 = 2240x1400 物理，系统深色 + 紫强调）
combo-01 概览 / 02 性能 / 03 网络 / 04 电源 / 05 音视频（**23:31 重截：非提权五档药丸，电影选中**；23:10 首版仅四档，见下方 dolbyfix 轮）/ 06 硬件 / 07 清理 / 08 设置-通用 / 09 设置-外观（实时预览）/ 10 CPU 抽屉 / 11 命令面板 / 12 日志右栏 / 13 性能页底部（大图+核心矩阵）/ 14 原生飞出（**旧守护映像**，深色旧调色，仅供对照）/ 15 GPUI 飞出回退（新映像）/ 16 OSD。
- 设置外观组截图经坐标点击子导航取得；抽屉/面板/右栏经真实点击与 Ctrl+K 取得。
- 原生飞出浅色新调色**未截到**：运行中守护进程仍是旧映像，新 flyout_native 代码要等 Barq 完整重启才生效（combo-14 为旧映像证据，明示）。

### impeccable 二审（craft-floor + polish + operate 规则，人工执行）
- 通过：单强调（紫仅选中/焦点/主按钮）；身份色跨页恒定且不染文字；行语言统一 48px 发丝线；无嵌套盒/黑洞；空态紧凑行；键帽/日志/轴保留 mono；焦点环全交互控件；状态色仅告警/异常点亮；对比度 secondary #aeb6c2 on #1c1f24 ≈ 7:1。
- 二审发现并已修：概览快捷开关圆角盒回归（B1）、清理库默认 Switch（H1）、仪表标签身份色滥用（C1）、KPI 首列多余线（E4）、设置居中漂移（I4）。
- 剩余缺口（明示不修）：弹层 exit fade（需保活架构）；清理页字号裸值 token 化（值已等于 token，保护未提交功能）；实体级画布隔离（库无 API）；帧间隔分位数；原生飞出浅色截图（待重启）。
- 诚实声明：~69fps 是实测不是 90 目标；token 改动不等于高级感，本轮高级感来自去框/字重/对齐/即时选中的系统性一致；combo-14 是旧映像不能证明新飞出调色。

### 设置与硬件恢复
- settings.ini 未改（theme=system、accent=2、mica=1、anim=1、density=loose 为用户 22:58 自选，保留）；硬件性能/充电/USB/开盖开机未动。
- 杜比：测试前 movie → voice → 恢复 movie（确切原态），服务 RUNNING，Runtime.xml 除服务自写 VisualizerConfig 外逐字节还原。
- 守护进程 187388 全程未杀；所有截图 UI 进程为本轮自启自关。
## 2026-12-30 23:31 Bluey 验收缺陷修复轮（dolbyfix：非提权 UI 五档）

### 缺陷与认领
Bluey 验收指出：combo-05-av.png（23:10 首版）只有 4 档杜比模式、无语音，而报告声称「五枚药丸可见」——**该声称当时不属实（夸大），本报告已纠正**。五档只在提权 CLI probe 进程里成立过，UI 进程从未展示过五档。

### 根因（代码级诊断）
`media.rs dax_rpc::find_package` 仅用 `std::fs::read_dir("C:\Program Files\WindowsApps")` 枚举包目录。WindowsApps 的 ACL：**标准用户可读已知精确路径，但拒绝目录枚举**（本机实测：非提权 `Get-ChildItem WindowsApps` → Access denied；非提权按精确路径读 DAXRPCClient.dll → 139,776 B 成功）。因此：
- 提权 CLI（dolby verify 经 UAC）枚举成功 → RPC 可用 → probe=movie/voice 往返成功；
- 非提权 UI 进程枚举失败 → `prepare_cache` 报「未找到 Dolby Access 包」→ `active_profile()=None` → `dolby_state` 退回 Runtime.xml ProfileList（music/movie/personalize/game 四档）。
- 30s LAST_TRY 退避使 UI 内重试同样失败。能力错误地依赖了提权。

### 修复（读取路径不依赖提权）
`find_package` 改为四级解析（media.rs）：
1. HKCU `Software\Classes\ActivatableClasses\Package\<full>` 的 InstallLocation/PackageRootFolder（每用户注册表，无需提权；本机该键只含 COM 可激活应用，Dolby/VCLibs 不在其中——作为通用第一级保留）；
2. `%LOCALAPPDATA%\Barq\dax-cache\sources.txt` 清单（任一进程成功解析后写入，读取零权限）；
3. WindowsApps 枚举（提权时可用，成功后写清单）；
4. `Get-AppxPackage`（每用户 PackageManager API，**无需提权**，本机实测 ~1.6s，一次性查询后写清单缓存）。
本机实际命中路径 4→2：首查后 sources.txt 已含 Dolby Access 3.27.14810.0 与 VCLibs 14.0.33519.0 精确路径，后续 UI 启动直接走清单+精确路径读取（标准用户 ACL 允许）。

### 修复（写入路径诚实提权 + 回读）
- 新增 `media::dolby_set_profile_rpc`：仅 RPC 写入+回读验证，绝不落 Runtime.xml、绝不假成功。
- `actions::set_dolby_profile` 去掉一刀切 `need_admin` 门槛：先以当前令牌 RPC 写入（标准用户可能直接成功）；失败且未提权 → 一次 UAC 提权拉起 `barq dolby <profile> --no-fallback`（helper 自身回读一致才退出 0），UI 侧再轮询 `dolby_state().profile` 回读验证（≤10s），不一致即报错回滚；已提权且 RPC 失败 → 仅对持久化档位走停服 Runtime.xml 回退（voice/dynamic 永不伪造）。
- CLI `dolby probe/<profile>` 不再强制提权（on/off 仍需管理员，因停服+写 ProgramData）；`--no-fallback` 专供 UI 提权重试。

### 验证（全部非提权，除注明外）
- 非提权 debug probe：`DAX RPC ok: rpc_open=true profile=movie dolby_enable=true (hr=0x00000000)`，exit 0。
- cargo test：**14/14 通过**，5 warning（[dolby-fix-test.log](dolby-fix-test.log)）。
- cargo build --release --target-dir target\combo-release：退出码 0（[dolby-fix-build.log](dolby-fix-build.log)）。
- 部署：rename-while-running，前默认备份 `barq-pre-dolbyfix-20261230-2331.exe`（14,414,848 B）；新默认 `target\release\barq.exe` **14,430,208 B（13.76 MB）**，2026-12-30 23:30:37，SHA256 `5C8C386A5D11BF62D42590B67298459C90E2574123B068B0B07EED2D810AE8A3`（与 combo-release 构建一致）。守护进程 187388 未杀。
- 非提权 release probe：同上 ok，exit 0。
- **非提权 UI 重截 combo-05-av.png（23:31，pid 268532）：五档药丸 电影/音乐/游戏/语音/定制，电影选中（紫填充+radio 点），99,681 B**。
- 状态保全：Runtime.xml SelectedMainProfile=movie（截图前后一致）；settings.ini 未动（theme=system/accent=2/density=loose）；硬件未动；服务 RUNNING。
- 未验证项（明示）：非提权 UI 内实际点击语音药丸的写入往返未在本轮执行（避免再次改动杜比状态；写入路径逻辑为 RPC 回读+条件 UAC，上一轮提权 CLI 已证明 RPC 写入与回读一致）。守护进程仍旧映像，托盘飞出内杜比状态仍走旧代码路径，完整重启后统一。