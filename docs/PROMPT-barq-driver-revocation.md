# Barq 单独修复：驱动安装包签名校验启用证书吊销检查

## 背景（已核实）
- PR #13（分支 `perf/native-verify-and-cache`）在 `src/driver_catalog.rs` 新增原生 Authenticode 校验 `verify_authenticode_signature`（`wintrust.dll::WinVerifyTrust`）。
- 其中 `fdw_revocation_checks: WTD_REVOKE_NONE`（该分支第 1698 行）关闭了证书吊销检查。Bluey 已逐行核实属实。
- 现有防线：安装前有 SHA-256 校验（联想描述符声明哈希时比对）。吊销检查防的是签名证书被盗用/吊销场景，驱动安装需管理员权限，必须补上。

## 要求
1. `fdw_revocation_checks` 改为 `WTD_REVOKE_WHOLECHAIN`（值 1），常量命名与现有风格一致。
2. 离线或吊销服务器（CRL/OCSP）不可达时：明确报错并阻止安装，错误信息要能区分“签名无效/证书已吊销”和“吊销状态查不到（网络）”；不得静默降级为不查，不得提供绕过开关。
3. 保留现有 SHA-256 校验与 `WTD_STATEACTION_CLOSE` 状态释放逻辑不变。
4. 代码在 PR #13 分支上：优先在该分支上提交修复并推送更新 PR #13；若 batch8 已基于 master 落地且与 #13 有冲突，先说明冲突再处理，不要覆盖 batch8 的改动。
5. 不回退已闭环项；不新增假按钮/假数据。

## 验证（逐条给证据）
- `cargo test` 全量通过，给实际通过数。
- 正常联想驱动包：签名校验通过（实机或真实包文件证据）。
- 断网/阻断吊销服务器时：校验按上述策略失败并阻止安装，附日志或界面提示证据。
- 汇报分属实/未验证；没测到的明说。
