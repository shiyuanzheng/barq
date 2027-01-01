# 安全策略

## 报告漏洞

请不要开公开 Issue 报告安全漏洞。通过 GitHub 的
[Private vulnerability reporting](https://github.com/shiyuanzheng/barq/security/advisories/new)
私下报告，包含复现步骤、影响范围与机型信息。

## 范围说明

Barq 涉及硬件控制（EnergyDrv IOCTL、PawnIO MSR 读取、注册表主题切换、全局热键）与常驻 daemon 命名管道。管道仅允许当前用户连接并校验对方进程路径。硬件写入均回读验证、失败回滚。

请勿在 Issue/PR 中粘贴序列号、设备 ID、密钥等个人信息。
