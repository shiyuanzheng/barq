# Barq

Barq 是面向 **ThinkBook 14+（ThinkBook 14 G4+ IAP / 21CX）** 的轻量级 Windows 系统工具箱，基于 Rust 与 GPUI Kit 构建，采用 daemon / UI 分进程架构：后台 daemon 常驻采样与控制，关闭主窗口仅退出 UI 进程；原生 Win32 托盘飞出不拉起主窗口，隐藏态低内存驻留。

目标是替代联想电脑管家 / Lenovo Vantage 的常用硬件控制功能，不做体检评分、一键加速、商城与悬浮球。

## 界面

| 概览 | 性能 |
| --- | --- |
| ![概览](docs/screenshots/overview.png) | ![性能](docs/screenshots/performance.png) |
| 网络 | 设备控制 |
| ![网络](docs/screenshots/network.png) | ![设备控制](docs/screenshots/devices.png) |

架构说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 主要特性

- **实时遥测与设备详情**：CPU、内存、多物理磁盘（含 NVMe/ATA 温度与 SMART 健康度）、多网卡（WLAN / Tailscale / FlClash 分列）、GPU 与电池实时曲线；1 秒硬件采样与连续曲线渲染分离，采样不阻塞 UI。
- **性能与电源**：性能模式（节能 / 均衡 / 野兽，Fn+Q 同步）、CPU 实时功耗与温度分色、电池养护充电（75–80%）、临时充满一次、USB 常供电、拔电自动切节能。
- **设备控制**：开盖开机、FnLock、键盘背光（关/低/高）、智能续航、显示刷新率切换与轮换、护眼色温、CapsLock/NumLock OSD。
- **音视频**：Dolby 六种模式（动态/游戏/电影/音乐/语音/定制）真实读切换、扬声器降噪、麦克风静音状态、超级分辨率状态。
- **网络**：链路拓扑与断网恢复、国内节点测速（下载/上传/延迟）、网络诊断。
- **硬件信息**：实时遥测详情、本机配置、Lenovo 公共目录驱动更新检查。
- **清理**：系统清理 / 开发缓存 / 大文件，删除进回收站，危险项默认不勾。
- **OSD 与传感器**：模式切换 OSD、传感器实时 OSD 条（指标可选）、传感器 CSV 记录、阈值告警。
- **浅深色切换**：按计划自动切换系统浅色/深色模式，托盘与命令面板一键切换。
- **命令面板**：Ctrl+K 搜索命令与开关。

## 构建

需要 Rust 工具链（MSVC）与 Visual Studio Build Tools（C++ 桌面开发）。

```powershell
cargo test
cargo build --release
```

产物为 `target/release/barq.exe`。部分硬件读数（CPU 温度/功耗等）依赖 [PawnIO](https://pawnio.eu/) 驱动，未安装或未授权时对应读数显示 `—`，不影响其他功能。

## 兼容性

主要在 ThinkBook 14 G4+ IAP（21CX，i5-12500H）上开发与实机验证。其他 Lenovo 机型的固件接口（EnergyDrv / ACPI VPC2004）可能不同，未验证机型请谨慎使用硬件写入功能；所有写入均回读验证，失败回滚。

## 开源许可与致谢

本项目整体采用 **GNU Affero General Public License v3.0 or later（AGPL-3.0-or-later）**，完整文本见 [LICENSE](LICENSE)。

- 遥测数据层与图表渲染核心部分改编自 [Argus](https://github.com/Ray-lea/Argus)（AGPL-3.0-or-later）。
- 显示/驱动目录/传感器记录等功能参考 [ThinkBook Toolkit](https://github.com/lhzlhz419/ThinkBookToolkit)（MPL-2.0）的公开协议与工作流，clean-room Rust 实现，未复制 C# 源码。
- 逐文件来源与改动记录见 [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES)。

## 参与

见 [CONTRIBUTING.md](CONTRIBUTING.md)。安全问题见 [SECURITY.md](SECURITY.md)。

## 免责声明

- 本项目为个人自用工具，与联想（Lenovo）、ThinkBook 品牌及其相关公司**无任何关联**，未获得其授权、认可或背书；文中出现的 Lenovo、ThinkBook、Dolby 等名称与商标归各自权利人所有，仅用于说明兼容对象。
- 本项目仅在作者自己的电脑（ThinkBook 14 G4+ IAP / 21CX，i5-12500H）上开发与测试，**不对其他型号、其他配置或其他 BIOS/驱动版本的电脑保证功能可用性、正确性或安全性**。
- 本项目涉及硬件控制（固件接口、MSR 读取、注册表与全局热键等），在其他设备上使用可能导致功能异常、系统不稳定、数据丢失或硬件损坏。使用者应自行评估风险并备份重要数据。
- 本软件按 AGPL-3.0-or-later「按原样」提供，不提供任何明示或暗示的担保；因使用本软件造成的任何直接或间接损失，作者不承担责任。
- 如需官方支持，请使用联想官方软件（Lenovo Vantage / 联想电脑管家）与官方驱动渠道。
