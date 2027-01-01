# Barq Phase 1 最终验收报告

> 验收时间：2027-01-01 20:51 CST  
> 验收基线提交：`e2ad0a0` / `e1d1d15` / `fe49f30`  
> 产物：`D:\Projects\barq\target\release\barq.exe`（**16,242,688 bytes / 15.49 MB**，编译于 `2027/1/1 20:46:33`）  
> 备份：`target\release\barq.exe.bak-20270101-201948`（16,169,472 bytes）、`target\release\barq.exe.bak-20270101-203911`（16,233,472 bytes）

---

## 1. 本轮已修复并验证闭环

### 编译与测试
- **`cargo test --no-fail-fast`**：**63 passed / 0 failed**（`0.47s`），`token_guard_tests` 全绿（8 处 `with_animation` margin 违规清零，全部文本显式 `theme::lh` 行高）。
- **`cargo build --release`**：**0 errors, 36 warnings**（较首轮 38 条减少 2 条：消除了 `empty_state` 未使用警告与 `PdhGetFormattedCounterValue` 跨文件签名冲突警告），耗时 `3m 33s`。

### 架构与功能收口
1. **Light Switch 迁移至系统级「设备控制」**（用户明确拍板）：
   - 从 `src/barq/pages/settings.rs`（`设置 → 外观`）整体移除，保留外观页纯粹管理 Barq 自身外观；
   - 迁入 `src/barq/pages/devices.rs`（`设备控制 → 系统主题自动切换`），位于「显示与护眼」与「机身硬件开关」之间，横向空间充裕、提示清晰；
   - 同步更新 `.agents/skills/barq-design/SKILL.md` 为 Batch 5 SSOT。
2. **修复 `--page 8`（设备控制）截断 Bug**：`src/main.rs:234` 与 `src/barq/mod.rs:143` 从 `.min(SETTINGS)` 修正为 `.min(DEVICES)`，已由实机截图验证。
3. **修复外观预览截断**：`src/barq/pages/settings.rs` `preview_metric` 数值字号从 `16px` 调整为 `13px`，避免 `14.7/1... GB` 省略截断。
4. **Core Audio 渲染缓存**：`src/barq/pages/av.rs` 引入 1 秒 TTL 缓存并在音量/静音写操作后立即失效刷新，避免每帧同步 COM 查询。
5. **去嵌套边框与空状态统一**：
   - `src/barq/pages/network.rs`：测速 6 节点 chip 去除内层 `border_1()`，统一为无边框 `tok::wash_selected()` / `tok::inset()`；
   - `src/barq/pages/cleanup_views.rs`：常规未扫描态改用统一 `empty_state` 组件。
6. **编译错误与死代码清零**：
   - 补 `driver_catalog.rs` 测试导入 `sanitize_catalog_error`、`power.rs` 导入 `SharedString`、移除 `overview.rs` 未使用 `h`、`perf.rs` `perf-usb-seg` 接入 `!usb_pending`；
   - 全库搜索 `pending_tag` / `help_icon` / `open_lenovo_pcmanager` / `PCManager.exe`：**0 残留**。
7. **21CX / Elevoc / 风扇只读探测**：
   - `21CX_Win11.xml` & `21CX_Win10.xml` 均为 **HTTP 200 OK**；
   - `ElevocService` 指向 `ElevocControlService.exe` 且无 `HKLM:\SOFTWARE\Elevoc` 注册表接口（无假开关）；
   - `root\wmi` 无任何 `Lenovo_Fan*` 风扇转速类（`perf.rs` 诚实注明无转速上报）。

### DPI 感知截图与像素级验证（`PER_MONITOR_AWARE_V2` + `PrintWindow(hwnd, hdc, 2)`）
- 证据目录：`docs/phase1-evidence/`（`DPI=168` / 175%，物理尺寸 `2264×1412` / `1704×1272` / `2904×1587`）。
- 图标像素探测全部非空：`Leaf=22`、`Ring=12`、`Flame=15`；杜比 6 模式 `17–27` 色彩桶。
- 已肉眼复核更新后的 5 张关键页：
  - `09-devices-dark-1280.png` / `09-devices-light-1280.png`：`--page 8` 直达设备控制，「系统主题自动切换」排布宽裕清晰，深浅色对比干净。
  - `03-network-dark-1280.png`：测速 6 节点 chip 无嵌套边框。
  - `07-cleanup-dark-1280.png`：统一 `empty_state` 空状态呈现清晰。
  - `05-av-dark-1280.png`：Core Audio 缓存后实时设备名、音量滑杆、静音开关渲染正常。

---

## 2. 仍留给后续版本（非阻断）与未验证项

- **未验证**：
  - `设置 → 外观` 预览卡片修改后的实机截图（CLI 默认打开 `通用` 子页，未加额外启动参数跳过人工点击，已在代码中确认 `16px → 13px`）；
  - 动态动画/OSD 自动隐藏实机手感、5 分钟 FPS/p95/CPU/内存长测、提权态 PawnIO/BIOS 温度功耗与真实音量写入回读；
  - 完整驱动下载/安装与 BIOS 更新流程（仅验证了 21CX XML 可达）。
- **后续可优化**：
  - `av.rs` 按需露出 `media.rs` 已有的杜比子预设/自定义开关；
  - 替换侧栏/概览默认的 `BatteryCharging` 括号感 SVG；
  - 清理剩余 36 条既有 `dead_code` 警告；
  - 重启切换新 `target\release\barq.exe` 守护进程（此前旧实例占用文件，已重命名为 `barq.exe.running-*`，未强杀）。
