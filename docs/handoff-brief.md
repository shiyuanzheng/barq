# 会话交接简报 — 联想电脑管家精简 / thinkbook-lite

> 迁移自会话 `67de298c-1a97-47fb-82a6-c11ece0f89be`（2026-12-27，216 步）及其 CLI 副本 `98e8c89c-5df8-4bc1-8f08-3286064315a1`。
> 机型：ThinkBook 14 G4+ IAP（21CX），联想电脑管家 5.1.220.12152。
> 详细分析见同目录 [lenovo-pcmanager-analysis.md](lenovo-pcmanager-analysis.md)。

## 1. 已完成但分析文档未覆盖的工作

- **环境已就绪**：rustup + VS BuildTools 2022 已装好，`cargo 1.101.0` 可用。
- **参考源码已克隆**：ThinkBookToolkit、thinkbook-toolbox、thinkbook-fan-control（位于原会话 `brain\67de…\scratch\refs\`）。关键机制从 ThinkBookToolkit 的 C# 实现移植（`LenovoWmi.cs`、`FlipToStartController.cs`、`ItsModeController.cs`、`BatterySettingsController.cs`）。本机没有 `LENOVO_OTHER_METHOD`，开盖开机改用 `FBSWIF` UEFI 变量。
- **WMI 探测结论**：本机有 `LENOVO_UTILITY_DATA`、`LENOVO_SR_DATA`、VPC2004、IDEA2008 但无实例；实际可用通道是 **EnergyDrv IOCTL + LITSSVC 注册表**：
  - EnergyDrv：`\\.\EnergyDrv` → `0x831020F8` 充电模式（实测 `0x00860022`=养护）、`0x831020E8` USB 常供电、`0x8310213C` 极速全速。
  - LITSSVC：`HKLM\SYSTEM\CurrentControlSet\Services\LITSSVC\LNBITS\IC\MMC` 的 `AutomaticModeSetting`/`CurrentSetting`（实测 1、3=性能）。控制码 0x87、0x86+0x92、0x86+0x94。
  - 开盖开机：UEFI 变量 `FBSWIF`（GUID D743491E-…），需管理员 + SeSystemEnvironmentPrivilege；非管理员 err 1300 属预期。
- **托盘实现**：纯 Win32（`src/tray.rs`），默认双击启动托盘并自动 runas 提权；exe 约 0.29MB，运行内存约 13MB。上次会话的托盘进程已不在运行，需重新启动。
- **构建踩坑**：PowerShell 5.1 不支持 `u` 后缀，十六进制字面量按 Int32 处理；每次调用是新 shell，Add-Type 不跨调用保留；cargo stderr 警告会触发 `NativeCommandError`，不代表构建失败。

## 2. 用户决策与偏好

- 明确**要 Rust**、**必须保证管家卸载后仍可用**（硬性要求 → 只能驱动级/UEFI/注册表通道）。
- 用截图标定保留功能：性能模式（野兽/极速）、空间清理、开盖开机、开机画面定制、网络测速、网络修复、电池养护。
- 未执行方案 A/B 服务禁用脚本，直接跳到自研替代；未选 Python 原型，一步到位 Rust。
- 优先零第三方 crate（手写 FFI）。

## 3. 遗留待办 / 未验证

- **所有写操作尚未实测**（perf/battery/usb/flip 的 set）——只有读操作与管家对齐。
- **开机画面定制未实现**：需 Vantage addin `BiosUtility.dll`（本机未装）→ 首期放弃。
- **geek 模式叠加 EnergyDrv 全速 IOCTL 未验证生效**。
- **风扇精确 RPM**（EC PWM，需 PawnIO）未做；备选通道 `LENOVO_OTHER_METHOD`。
- **开机自启未做**：建议计划任务，待用户确认。
- **驱动更新模块缺失**：联想官方 catalog API（`https://{host}/catalog/{machineType}_{os}.xml`，机型 21CX）未实现。
- **管家尚未卸载**（占 1.3GB）：建议先验证写操作一致后再按方案 C 卸载。
- `speed` 测速 URL 未最终确定（原建议 curl 联想 CDN）。

## 4. 继续点

按约定从以下三件事继续：

1. **开机自启**（计划任务）
2. **写操作实测**（perf/battery/usb/flip set，触发 UAC 后与管家读数对比）
3. **卸载管家**（方案 C）
