# Barq

[![CI](https://github.com/shiyuanzheng/barq/actions/workflows/ci.yml/badge.svg)](https://github.com/shiyuanzheng/barq/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/shiyuanzheng/barq)](https://github.com/shiyuanzheng/barq/releases)
[![License: AGPL-3.0-or-later](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue.svg)](LICENSE)

中文 | [English](README.en.md)

**Barq** 取自阿拉伯语 **برق**，意为「闪电」；logo 以羽毛与闪电为形，取轻与快之意。

Barq 是为 **ThinkBook 14+** 打造的轻量级 Windows 系统工具：一个常驻后台的小程序，把实时遥测、性能与电源、设备控制、音视频、网络诊断收进一个干净利落的界面，替代联想电脑管家 / Lenovo Vantage 的常用硬件功能——没有体检评分、一键加速、商城和悬浮球。

![概览](docs/screenshots/overview.png)

## 为什么做 Barq

官方工具越来越臃肿，真正每天要用的就那么几件事：看一眼温度功耗、切个性能模式、调个充电上限、换个刷新率。Barq 只做这些事，并把它们做到快：

- **轻**：后台 daemon 隐藏态低内存驻留，关闭主窗口只退出界面；托盘飞出是原生小窗，不拉起主程序。
- **真**：所有读数来自真实硬件采样，读不到就显示 `—`，不编造、不做假按钮；所有硬件写入回读验证，失败自动回滚。
- **顺**：1 秒采样与连续曲线渲染分离，曲线平滑滚动不跳帧；开关乐观更新，状态不闪烁、不抖动。
- **独立**：直连固件与系统接口，不依赖、不跳转联想电脑管家。

## 功能

- **实时遥测**：CPU、内存、磁盘、网络、GPU、电池六卡实时曲线，点击进入详情；多物理磁盘温度与健康度、多网卡分列（WLAN / 虚拟网卡各自统计）。
- **性能与电源**：节能 / 均衡 / 野兽三档与 Fn+Q 同步，CPU 实时功耗与温度分色告警；电池养护充电（75–80%）、临时充满一次、USB 常供电、拔电自动切节能。
- **设备控制**：键盘背光、FnLock、开盖开机、智能续航；显示刷新率切换与 Fn+R 轮换、护眼色温滑杆；系统浅色/深色按计划自动切换。
- **音视频**：杜比六种模式真实切换（动态/游戏/电影/音乐/语音/定制），扬声器降噪，麦克风静音指示。
- **网络**：链路拓扑与断网自动恢复，国内节点测速（下载/上传/延迟），一键网络诊断。
- **硬件信息**：实时详情、本机配置、官方驱动目录更新检查。
- **清理**：系统清理 / 开发缓存 / 大文件扫描，删除进回收站，危险项默认不勾。
- **OSD 与记录**：模式切换与传感器实时 OSD（指标可选、位置/时长/透明度可调），传感器 CSV 记录，阈值告警。
- **命令面板**：Ctrl+K 搜索全部命令与开关，一步直达。

| 性能 | 网络 |
| --- | --- |
| ![性能](docs/screenshots/performance.png) | ![网络](docs/screenshots/network.png) |
| 设备控制 | |
| ![设备控制](docs/screenshots/devices.png) | |

## 使用

从 [Releases](https://github.com/shiyuanzheng/barq/releases) 下载 `barq.exe` 直接运行，无需安装。首次运行会常驻托盘，左键打开飞出面板，右键菜单打开主窗口。

部分硬件读数（CPU 温度/功耗等）需要系统装有 PawnIO 驱动；未装或未授权时对应读数显示 `—`，其余功能不受影响。

## 构建

需要 Rust 工具链（MSVC）与 Visual Studio Build Tools（C++ 桌面开发）。

```powershell
cargo test
cargo build --release
```

产物为 `target/release/barq.exe`。架构说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 兼容性

Barq 在作者的 ThinkBook 14 G4+ IAP（21CX，i5-12500H）上开发与实机验证。其他机型的固件接口可能不同，未验证机型请谨慎使用硬件写入功能。

## 参与

欢迎 Issue 与 PR，见 [CONTRIBUTING.md](CONTRIBUTING.md)；安全问题见 [SECURITY.md](SECURITY.md)。

## 许可

本项目采用 **GNU Affero General Public License v3.0 or later（AGPL-3.0-or-later）**，全文见 [LICENSE](LICENSE)，第三方声明见 [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES)。

## 免责声明

- 本项目为个人自用工具，与联想（Lenovo）、ThinkBook 品牌及其相关公司**无任何关联**，未获得其授权、认可或背书；文中出现的 Lenovo、ThinkBook、Dolby 等名称与商标归各自权利人所有，仅用于说明兼容对象。
- 本项目仅在作者自己的电脑（ThinkBook 14 G4+ IAP / 21CX，i5-12500H）上开发与测试，**不对其他型号、其他配置或其他 BIOS/驱动版本的电脑保证功能可用性、正确性或安全性**。
- 本项目涉及硬件控制（固件接口、MSR 读取、注册表与全局热键等），在其他设备上使用可能导致功能异常、系统不稳定、数据丢失或硬件损坏。使用者应自行评估风险并备份重要数据。
- 本软件按 AGPL-3.0-or-later「按原样」提供，不提供任何明示或暗示的担保；因使用本软件造成的任何直接或间接损失，作者不承担责任。
- 如需官方支持，请使用联想官方软件（Lenovo Vantage / 联想电脑管家）与官方驱动渠道。
