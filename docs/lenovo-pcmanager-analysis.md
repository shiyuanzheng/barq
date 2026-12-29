# 联想电脑管家功能分析与精简方案

> [!NOTE]
> 以下分析基于本机实测数据（2026-12-27 检测），安装版本为 **联想电脑管家 5.1.220.12152**。

## 1. 现状概览

| 项目 | 数据 |
|---|---|
| 安装位置 | `C:\Program Files (x86)\Lenovo\PCManager\5.1.220.12152\` |
| 磁盘占用 | **约 1275 MB**（其中 CEF 浏览器内核 `libcef.dll` 单文件约 200 MB，UI 本质是内嵌网页） |
| 常驻服务 | LenovoPcManagerService、HRWSCCtrl（联想安全中心）、LenovoServicePluginSvc |
| 常驻进程 | LenovoPcManagerService、LenovoSmartService、LenovoToolMonitoring、LenovoTray（托盘） |
| 内存占用 | 常驻合计约 **35 MB**（不高，主要成本在后台服务数量与联网行为） |
| 计划任务 | Lenovo UDC 诊断扫描（已被禁用） |

## 2. 组件功能分类

### 核心功能（建议保留）

| 组件 | 说明 |
|---|---|
| TVSU 目录 / 新驱动安装工具 | 驱动检测与自动更新（联想官方驱动源），这是管家最有价值的部分 |
| BatterySetting.exe / ThinkPowerPlugin.dll | 电池养护模式（充电阈值 55%~60%），需要 LenovoPcManagerService 支持 |
| LenovoFnAndFunctionKeys / LenovoHotkeyService / LITSSVC | Fn 功能键、热键、温控（ITS 散热策略）——**注意：这些是独立驱动级服务，即使卸载管家也会保留** |
| 硬件信息 / 保修查询 | 查看保修状态、机器配置，偶尔有用 |
| 磁盘清理工具 | 基础垃圾清理（Windows 存储感知可替代） |

### 可精简的附加功能

| 组件 | 说明 |
|---|---|
| HRWSCCtrl（wsctrl11.exe，安全中心） | 系统防护模块，与 Windows Defender 高度重复 |
| DesktopAssistant.exe / Appvant.exe / LecooPlatform.exe | 桌面助手、推广/广告分发、Lecoo 浏览器平台——纯推广性质 |
| SearchEngine.exe / widget / AIStickBar | 搜索引擎、桌面小组件、AI 桌边栏 |
| WSAppStorePlugin / LeAppTrans / AppMigration | 软件商店、应用搬家（winget/UniGetUI 已可替代） |
| 游戏加速（GameSettingsPlugin、LibScanGame、IntelOverclockingSDK） | 游戏模式、超频 SDK |
| PWBlockEngine / poprule.db3 | 弹窗拦截引擎（ ironic：管家自己也是弹窗来源之一） |
| PCMMCPPlugin / pcm_mcp_server / PCMXiaoLePlugin | 小乐语音助手、MCP/AI 插件链 |
| LenovoServicePluginSvc（智慧服务） | 当前已停止，Manual 启动 |
| SmartEngine / Udc（AppData 下） | 智能引擎与用户数据采集（telemetry） |

## 3. 精简方案（三档，按需选择）

### 方案 A：配置优化（最保守，不影响任何功能）

在管家「设置中心」内：
- 关闭开机自启动
- 关闭桌面助手、小组件、AI 桌边栏
- 关闭弹窗提醒、内容推荐/资讯推送
- 关闭游戏模式、软件商店自动运行

效果：后台仍有 2~3 个服务常驻，但推广类进程不再加载。适合还想用驱动更新 + 电池养护的人。

### 方案 B：禁用服务（推荐，功能保留按需启动）

保留管家本体，禁用推广与安全类后台：

```powershell
# 安全中心（Defender 已覆盖，重复）
Stop-Service HRWSCCtrl; Set-Service HRWSCCtrl -StartupType Disabled

# 智慧服务（本就未运行）
Set-Service LenovoServicePluginSvc -StartupType Disabled

# 主服务改为手动：驱动更新/电池养护时管家会自行拉起，
# 托盘与常驻监控不再开机加载
Set-Service LenovoPcManagerService -StartupType Manual
```

> [!TIP]
> 主服务改 Manual 后，打开管家主界面或插入外设触发驱动检测时服务会自动启动，功能不受影响；代价是开机后电池养护阈值由上次设置保持，仍有效。

不要手动删除安装目录里的文件——目录中大量 `.bak` 文件（LenovoTray.exe.bak、libSoftware.dll.bak 等）说明程序带自修复/热修复机制（hotfixplatform.dll），删文件会被自动还原，还可能触发反复重装。

### 方案 C：彻底卸载（最激进）

```powershell
# 官方卸载器
& 'C:\Program Files (x86)\Lenovo\PCManager\5.1.220.12152\uninst.exe'
```

卸载后：
- ✅ Fn 功能键、热键、温控服务（驱动级）**保留**，不受影响
- ❌ 失去联想官方驱动自动更新 → 用 [联想驱动下载页](https://support.lenovo.com) 按主机型号手动下载，或依赖 Windows Update
- ❌ 失去电池养护模式 → BIOS 里部分机型有类似选项，或接受 100% 充电
- 附带组件「联想服务主机编号检测插件」（`C:\ProgramData\LenovoIhd`）也建议一并卸载

## 4. 建议

- **想省心**：方案 A + B 组合——禁用安全中心和智慧服务，主服务改手动，保留驱动更新与电池养护能力，后台几乎归零。
- **有替代品**：如果驱动更新已改用 Windows Update / 联想官网手动下载，且不在意电池养护，直接方案 C 卸载最干净（可释放约 1.3 GB）。
- 无论哪种方案，**不要手动删安装目录文件**，自修复机制会还原甚至引发异常。

## 5. 自研替代应用的可行性（已实测验证）

> [!IMPORTANT]
> 关键结论：核心功能不依赖管家本体，卸载后自研应用仍可工作。

### 依赖边界（2026-12-27 实测）

| 功能 | 依赖 | 位置 | 卸载管家后 |
|---|---|---|---|
| 电池养护开关（BIOS 充电阈值） | ACPI BIOS WMI 接口 | BIOS 固件 + 系统自带 `wmiprov.dll` | ✅ 保留 |
| Fn 功能键 | LenovoFnAndFunctionKeys 服务 | DriverStore 驱动仓库 | ✅ 保留 |
| 热键 | LenovoHotkeyService | svchost 驱动服务组 | ✅ 保留 |
| 温控/散热策略 | LITSSVC | `C:\Windows\System32\LNBITSSvc.exe` | ✅ 保留 |
| 虚拟电源控制器 | ACPIVPC 驱动 | DriverStore | ✅ 保留 |
| 驱动更新 | TVSU 引擎 | 管家目录内 | ❌ 消失 → 自研改用联想官方支持 Web API |

**验证依据**：`Lenovo_BiosSetting` / `Lenovo_SetBiosSetting` 的 WMI Provider 为 `WMIProv`（Windows 系统自带 `wmiprov.dll`），限定符 `Dynamic: True` —— 这些 Lenovo BIOS 类由 ACPI BIOS 固件经 Windows WMI 桥接直接暴露，与管家文件无关。`root\wmi` 命名空间全部 5 个提供者均为系统组件。

### 自研方案（Rust）

- **功能最小集**：电池养护开关（WMI BIOS 写入 + UAC 提权 manifest）、电池状态显示（`Win32_Battery`）、驱动更新检查（联想官方支持 API，按型号 21CX 查询）
- **技术栈**：`wmi` crate（WMI 调用）+ `tray-icon`（托盘）+ 内嵌 UAC 提权 manifest，单 exe 约 2~5 MB
- **环境要求**：本机暂无 Rust 工具链，需安装 rustup + MSVC Build Tools（约 2.5 GB）；备选 Python 方案零新增依赖
- **风险点**：联想官网驱动 API 非公开接口，未来可能变化，是三模块中唯一可能需要适配的
- **验证方式**：在管家卸载前，先对比验证自研应用的养护开关写入与管家设置的一致性

### 注意

电池养护写入 BIOS 需管理员权限；本机当前 shell 为非管理员，BIOS 设置类查询返回空，需提权后读写。

## 6. 已实现的 Rust 替代应用：thinkbook-lite

位置：`C:\Users\kaori\.gemini\antigravity\scratch\thinkbook-lite\`，产物 `target\release\thinkbook-lite.exe`（零依赖、单文件）。

### 功能映射与本机验证（2026-12-27）

| 功能 | 命令 | 机制（不依赖管家） | 验证 |
|---|---|---|---|
| 性能模式 | `perf intelligent/saving/performance/geek` | LITSSVC 服务控制码(0x87/0x86+0x92/0x86+0x94) + 注册表 `LNBITS\IC\MMC` 读取；geek 叠加 EnergyDrv 全速 IOCTL | ✅ 读到 performance，与管家"野兽模式"一致 |
| 电池充电 | `battery conservation/normal/rapid` | EnergyDrv IOCTL 0x831020F8 | ✅ 读到 conservation |
| USB 常供电 | `usb off/sleep/always` | EnergyDrv IOCTL 0x831020E8 | ✅ 读到 always |
| 开盖开机 | `flip on/off` | UEFI 变量 `FBSWIF`（GUID D743491E-…），需管理员+SeSystemEnvironmentPrivilege | 读需管理员（非管理员 err1300 属预期） |
| 网络测速 | `speed [url]` | curl 下载测速 | 纯软件 |
| 网络修复 | `netrepair` | ipconfig/flushdns + netsh winsock/int ip reset | 纯软件 |
| 清理 | `clean [days]` | 用户/Windows Temp 安全清理 | 纯软件 |
| 状态 | `status` | 汇总以上读取 | ✅ 三项与管家一致 |
| 托盘界面 | `tray`（默认） | 纯 Win32 托盘+右键菜单，启动自动 UAC | ✅ 运行中，内存约13MB |

### 首期不做

- **开机画面定制**：依赖 Vantage addin `BiosUtility.dll`（本机未安装），无法用同样方式复刻。
- **风扇精确 RPM 控制**：2022 G4+ IAP 走 EC PWM（需 PawnIO 驱动），实验性，首期不纳入。

### 使用

写操作自动 UAC 提权。建议把 `target\release\thinkbook-lite.exe` 加入 PATH 或固定目录。卸载管家后上述驱动/UEFI/注册表通道均保留，功能不受影响。