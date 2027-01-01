# Barq Phase 1b 修复清单（2027-01-01 20:56 用户反馈 6 项）

基线提交：`fcda44c`。**请勿运行 `git commit`**，完成后保持未提交状态并列出修改文件与新增单测，由验收端执行 `cargo test`、`cargo build --release` 与 DPI 感知截图验收。

## 1. 网络收发双线形
- 文件：`src/monitor.rs`、`src/barq/charts.rs`、`src/barq/overview.rs`
- 要求：
  - `Monitor` / `MonState` 新增 `net_rx`、`net_tx` 历史序列（与 `sample_ts` 对齐，每 tick 记录 `last_rx` / `last_tx`）。
  - `charts.rs` 新增 `argus_dual_sparkline(...)`，复用既有 `paint_series(..., dashed = true)`：实线 + 渐变填充 = **收 (Rx)**，虚线无填充 = **发 (Tx)**。
  - `overview.rs` 网络卡改用双线形，context 行清楚标注收（实线）与发（虚线）。

## 2. 启动初期曲线禁止平拉左边缘
- 文件：`src/barq/charts.rs`
- 根因：`paint_series()` 三处左端平拉逻辑：
  - 单样本时平拉全宽（~434–439 行）
  - `clipped.is_empty()` 时平拉全宽（~460–465 行）
  - `first_vis_x > x0 + 0.5` 时水平延伸到左边缘（~468–473 行）
- 要求：
  - 移除虚假左端平拉（改为默认 `extend_left = false`），未采到的左侧区域留空，单样本仅画小圆点（radius ≈ 2.2px），曲线随真实采样从右向左自然展开。
  - 保留 `argus_sparkline` / `argus_mini_sparkline` / `argus_detail_chart` / `argus_dual_sparkline` 全部 API 一致且补充空/单样本纯逻辑单测。

## 3. 测速区域交互样式精致化
- 文件：`src/barq/pages/network.rs`
- 要求：
  - 顶部 `Ping / 下载 / 上传` 从 3 个独立小框改为**单层无嵌套边框的三列对齐指标带**（发丝竖线分隔、等宽数值、活跃阶段语义色圆点）。
  - 中间测速仪表从空心 `PieChart` 升级为精致 `PathBuilder` **刻度弧仪表**（轨道刻度 + 圆角端点进度弧 + 清晰数值/单位/量程）。
  - 节点选择栏排布规整（避免参差换行），底部节点/Wi-Fi 与上次测速结果单行对齐。

## 4. 网络诊断 6 步分步诊断
- 文件：`src/net.rs`、`src/barq/actions.rs`、`src/barq/pages/network.rs`
- 要求：
  - `net.rs` 拆出 `pub fn diag_step(step: usize) -> (&'static str, String, bool)`（`0..=6`，原 `diag()` 作为顺序封装保留）。
  - `actions.rs::start_diag` 逐项执行：同一时刻仅当前 step 标记为 `检测中…`，已完成项立即回写并 `wake_ui()` 刷新，未执行项保持 `待检测`。
  - `network.rs::diagnostics_panel` 按单步状态渲染（待检测 / 检测中… / 通过 / 异常），可附进度（如 `已完成 3/6`）。

## 5. 屏幕刷新率快捷键统一为 `Fn+R`
- 文件：`src/barq/pages/devices.rs`、`src/barq/overlays.rs`
- 事实：`Alt+Shift+R` 未在代码内注册任何 `RegisterHotKey`，纯属残留文案。
- 要求：
  - 将 `devices.rs:145`、`171` 与 `overlays.rs:593` 的 `Alt+Shift+R` 统一改为 `Fn+R`。
  - 在刷新率卡片标题旁加 `keycap("Fn+R")` 标识，说明文字简洁准确（说明与 ThinkBook 系统 `Fn+R` 轮换档位同步）。

## 6. 护眼色温描述精简 + 剔除不支持色温
- 文件：`src/display.rs`、`src/barq/pages/devices.rs`
- 实机验证数据（ThinkBook 14 G4+ IAP `21CX`，2027-01-01 实测 `SetDeviceGammaRamp`）：
  - `2700K` (`b=0.34`) → `False`
  - `3000K` (`b=0.43`) → `False`
  - `3200K` (`b=0.48`) → `False`
  - **`3400K` (`b=0.53`) ~ `6500K` (`b=0.98`) → 全部 `True`**
- 要求：
  - `src/display.rs` 将自定义色温下限收敛为 **`3400K`**（`clamp(3400, 6500)`），补单测断言 `kelvin_rgb_gains(3400).2 >= 0.50`。
  - `src/barq/pages/devices.rs` 滑杆范围改为 `3400K–6000K`（步进 `100K`，`−100K`/`+100K` 边界同步为 `3400K`），两端标注「3400K（暖黄）」与「6000K（自然白）」。
  - 精简护眼色温下部说明：删除「通过系统 Gamma 调节色温，不改动色彩空间。」与「（原生 Win32 Gamma 表，切回标准即恢复出厂值）」等跨平台冗余说明，只保留简洁的「生效时段」。

## 硬约束
- 严格遵循 `.agents/skills/barq-design/SKILL.md`（显式 `theme::lh` 行高、无嵌套 `border_1()`、零造假数据/假开关）。
- 完成后保持工作区未提交，列出修改文件与新增单测。
