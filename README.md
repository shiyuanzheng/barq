# Barq

Barq 是面向 ThinkBook 14+ 的轻量级 Windows 系统工具箱，基于 Rust 与 GPUI Kit 构建，采用 daemon / UI 分进程架构，保留原生 Win32 托盘飞出与隐藏态低内存驻留。

## 主要特性

- **实时遥测与设备详情**：CPU、内存、多物理磁盘（含 NVMe/ATA 温度与 SMART）、多网卡（WLAN / Tailscale / FlClash 分列）、GPU 与电池实时曲线与设备详情视图；1 秒硬件采样与连续曲线渲染分离。
- **硬件与电源控制**：性能模式（节能 / 均衡 / 野兽，Fn+Q 同步）、电池养护充电上限、USB 常供电、开盖开机、杜比音效与空间清理。
- **轻量化架构**：后台 daemon 常驻，关闭主窗口仅退出 UI 进程；原生托盘飞出不拉起主窗口。

## 构建

需要 Rust 工具链（MSVC）与 Visual Studio Build Tools（C++ 桌面开发）：

```powershell
cargo test
cargo build --release
```

## 开源许可与致谢

本项目整体采用 **GNU Affero General Public License v3.0 or later（AGPL-3.0-or-later）** 协议，完整协议文本见根目录 [LICENSE](LICENSE)。

- **遥测数据层部分改编自 [Argus](https://github.com/Ray-lea/Argus)（AGPL-3.0-or-later）**，逐文件来源与改动记录见 [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES) 及各源文件头部注释。
- **Barq 完整对应源码**：本地源码随发布包同步提供（包含 `src/`、`res/`、`Cargo.toml`、`Cargo.lock`、`build.rs` 与构建说明）。
