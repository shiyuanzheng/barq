请读取并按 `D:\Projects\barq\docs\superpowers\plans\2027-01-01-barq-phase1-polish-and-closure.md` 落地 Phase 1 实施。

## 基线与分工
- 我已完成基线分批提交（`e2ad0a0` / `e1d1d15` / `fe49f30`），**请勿运行 `git commit`**，也不要重复你上一轮已经落盘且符合要求的改动（例如你已做好的图标化传感器 OSD / 浅深色自动切换）。
- 完成后请只列出**本轮修改文件、新增单测与跳过项说明**，由我负责执行 `cargo test`、`cargo build --release`、备份部署、21CX 只读探测与双主题多宽度截图验收。

## 必须优先修复的实测基线问题
刚实测 `cargo test --no-fail-fast` 结果为 **54 passed / 1 failed**，唯一失败项是：
`barq::theme::token_guard_tests::no_raw_hex_colors_or_unicode_checks_outside_theme`
报了 8 处 `layout-thrashing margin inside with_animation`：
1. `src/barq/drawer.rs:228`
2. `src/barq/mod.rs:1155`
3. `src/barq/mod.rs:1556`
4. `src/barq/mod.rs:1675`
5. `src/barq/overlays.rs:203`
6. `src/barq/overlays.rs:521`
7. `src/barq/overlays.rs:841`
8. `src/barq/pages/cleanup_views.rs:400`

请把这些 `with_animation` 内的 margin 动画改为非布局抖动属性（如 opacity / offset / top / left），确保 `token_guard_tests` 全部通过。

## 本轮实施范围（Task 1 部分 + Task 2–7）
1. **规范 SSOT**：重写 `.agents/skills/barq-design/SKILL.md` 为 Batch 5 规范（8–10px 圆角、去嵌套边框、无文字开关、统一线性图标、无框分段、数值滑杆、图标化 OSD 且主窗口打开时默认隐藏桌面传感器 OSD），完整保留 `theme::lh` 显式行高、`BarqIcons` 注册+像素验证、clean-room 协议与 DPI 截图规范。
2. **Task 2（图标资产与死代码）**：确认新增图标均注册在 `BarqIcons`（`src/barq/mod.rs`）并补充 `all_barq_icons_load_non_empty` 单测；移除死代码 `pending_tag`（`src/barq/widgets.rs:98`）、`open_lenovo_pcmanager()`（`src/media.rs:1370`）及无调用者的 `help_icon`。
3. **Task 3（性能页 `src/barq/pages/perf.rs`）**：移除重复左侧仪表盘 `mode_gauge`，改为横向 3 张紧凑模式大卡（节能=叶 / 均衡=圆环 / 野兽=火焰 + 实测 PL1），下方保留 5 格指标带、CPU 大曲线与策略行；无风扇转速数据时诚实注明。
4. **Task 4（OSD 策略 `src/barq/osd_state.rs` + `src/barq/mod.rs` + `src/barq/pages/settings.rs`）**：确认 `OsdState` 全面使用非文字 `icon_kind`（去掉 `"节"/"衡"/"兽"` 单字依赖）；新增 `sensor_osd_always_top` 设置（默认 `false`，即主窗口打开/可见时默认自动隐藏桌面传感器 OSD）并补单测。
5. **Task 5（音视频页 `src/media.rs` + `src/barq/pages/av.rs`）**：补齐 Core Audio 默认输出/输入设备名 + 音量滑杆（0–100%）+ 静音开关（语义一致）；按实机支持情况露出杜比子预设/自定义开关；不留假开关或联想电脑管家入口。
6. **Task 6（跨页组件收口）**：`power.rs` 移除 `help_icon` 与旧式 `pill(...)` 改紧凑单选并精确对齐电池 75–80% 养护刻度；`cleanup.rs`/`cleanup_views.rs` 用线性图标替换彩色圆点、对齐 0B 行与操作栏；`hardware.rs`/`settings.rs` 统一控制列右对齐、子导航选中态、正式关于卡与空/错状态。
7. **Task 7（闭环单测）**：`src/driver_catalog.rs` 增加 `sanitize_catalog_error` 单测（不泄露 `code=Some(22)` 等 Rust `Debug` 格式）；`src/telemetry/battery.rs` 增加 `update_battery_power_extremes` 毛刺过滤单测（过滤 `NaN`、`|w| > 150` 及单点异常毛刺）。

## 硬约束
- 不造假数据、不加假按钮、不依赖/不跳转联想电脑管家。
- 每个文本节点显式声明 `theme::lh` 行高。
- 仅在关键视觉锚点使用几何矢量/微动效，不引入位图动图。
- 完成后保持工作区未提交状态，由我来验收。
