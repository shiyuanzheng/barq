# Barq 架构

Barq 是单二进制、多进程的 Windows 系统工具：同一 `barq.exe` 按启动参数扮演不同角色。

## 进程模型

| 角色 | 职责 | 生命周期 |
| --- | --- | --- |
| daemon | 硬件采样、Fn+Q/热键监听、主题调度、OSD 触发、托盘 | 常驻，隐藏态低内存 |
| UI | GPUI 主窗口（概览/性能/网络/电源/音视频/设备控制/硬件信息/清理/设置） | 按需启动，关闭即退出 |
| 托盘飞出 | 原生 Win32/GDI 小窗，不拉起主窗口 | 点击托盘图标弹出 |
| OSD | 点击穿透、不抢焦点的状态浮层 | 事件触发，自动消失 |

UI 与 daemon 通过命名管道 `\\.\pipe\barq-hw-daemon-v1` 通信：管道 ACL 仅当前用户 SID、拒绝远程客户端、校验对方 exe 路径与自身一致。硬件写入只在 daemon 执行，UI 只发指令；无 daemon 时回落本地执行。

## 硬件通道

| 通道 | 用途 | 说明 |
| --- | --- | --- |
| `\\.\EnergyDrv` IOCTL → ACPI VPC2004 | 键盘背光、FnLock、电池养护/快充、关机 USB 充电、翻盖开机、Fn+Q 镜像 | 写后回读、失败回滚；不发未知功能号 |
| LITSSVC 注册表 | 性能模式（节能/均衡/野兽）当前档读取 | 与 Fn+Q 同步 |
| PawnIO MSR | CPU 温度、功耗、PL 读数（规划中） | 只读优先 |
| Dolby DAX API | 杜比六模式切换 | 定制档只留选项，调整在 Dolby Access |
| Win32 原生 | 刷新率、Gamma 色温、主题注册表、全局热键、EcoQoS（规划中） | 不依赖厂商软件 |
| Lenovo 公共目录 | 驱动/BIOS 更新检查 | 直读官方 catalog，安装需用户确认 |

原则：不依赖、不跳转联想电脑管家 / Lenovo Vantage；读不到的真实数据一律显示 `—`，不做假按钮、不编造数值。

## 遥测与图表

采样与渲染解耦：daemon/UI 以 1s 采样，图表按显示刷新率帧间插值连续滚动。遥测与图表渲染核心改编自 [Argus](https://github.com/Ray-lea/Argus)（AGPL-3.0-or-later），登记见 `THIRD-PARTY-NOTICES`；ThinkBook Toolkit（MPL-2.0）仅作功能思路参考，Rust clean-room 重写。

## 数据与隐私

全部本地运行：无账号、无云端、无遥测上报。配置与记录（传感器 CSV 等）存本机。网络测速直连测速节点；驱动检查直连 Lenovo 官方目录。

## 已知限制

- 仅在作者 ThinkBook 14 G4+ IAP（21CX）实测，见 README 免责声明。
- 风扇转速、电池温度/出厂日期等部分读数在该机型上固件未暴露，显示 `—`。
- 麦克风降噪（Elevoc）原生控制仍在定位中，见 Issue #5。
