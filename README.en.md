# Barq

[![CI](https://github.com/shiyuanzheng/barq/actions/workflows/ci.yml/badge.svg)](https://github.com/shiyuanzheng/barq/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/shiyuanzheng/barq)](https://github.com/shiyuanzheng/barq/releases)
[![License: AGPL-3.0-or-later](https://img.shields.io/badge/license-AGPL--3.0--or--later-blue.svg)](LICENSE)

[中文](README.md) | English

**Barq** comes from the Arabic **برق**, meaning "lightning"; the logo combines a feather and a lightning bolt — light and fast.

Barq is a lightweight Windows system tool built for the **ThinkBook 14+**: a small resident app that brings real-time telemetry, performance and power control, device controls, audio/video settings and network diagnostics into one clean interface, replacing the everyday hardware features of Lenovo PC Manager / Lenovo Vantage — no health scores, no one-click boosters, no store, no floating ball.

![Overview](docs/screenshots/overview.png)

## Why Barq

Vendor tools keep getting heavier, while the things you actually use every day are few: glance at temperatures and power, switch a performance mode, set a charge limit, change the refresh rate. Barq does only those things, and does them fast:

- **Light**: the background daemon stays resident with low memory; closing the main window exits only the UI. The tray flyout is a native window that never launches the main app.
- **Honest**: every reading comes from real hardware sampling; unavailable values show `—`. No fabricated numbers, no fake buttons. Every hardware write is read back and rolled back on failure.
- **Smooth**: 1-second sampling is decoupled from continuous chart rendering — curves scroll without stutter; toggles update optimistically without flicker.
- **Independent**: talks directly to firmware and system interfaces; never depends on or jumps to Lenovo PC Manager.

## Features

- **Real-time telemetry**: CPU, memory, disk, network, GPU and battery cards with live charts and drill-down details; per-disk temperature and health, per-adapter network stats (WLAN and virtual adapters listed separately).
- **Performance & power**: Eco / Balanced / Beast modes synced with Fn+Q, live CPU power and color-coded temperature alerts; battery conservation charging (75–80%), one-time full charge, always-on USB, auto Eco on unplug.
- **Device control**: keyboard backlight, FnLock, flip-to-boot, smart battery; display refresh-rate switching and Fn+R rotation, eye-care color temperature slider; scheduled system light/dark theme switching.
- **Audio/video**: real switching of all six Dolby modes (Dynamic/Game/Movie/Music/Voice/Custom), speaker noise cancellation, microphone mute indicator.
- **Network**: link topology with auto-recovery, speed test against mainland-China nodes (download/upload/latency), one-click diagnostics.
- **Hardware info**: live details, system configuration, driver update checks against the official catalog.
- **Cleanup**: system cleanup / dev caches / large files, deletions go to the Recycle Bin, risky items unchecked by default.
- **OSD & recording**: mode-switch and sensor OSD (selectable metrics, position/duration/opacity), sensor CSV recording, threshold alerts.
- **Command palette**: Ctrl+K to search every command and toggle.

| Performance | Network |
| --- | --- |
| ![Performance](docs/screenshots/performance.png) | ![Network](docs/screenshots/network.png) |
| Device control | |
| ![Device control](docs/screenshots/devices.png) | |

## Usage

Download `barq.exe` from [Releases](https://github.com/shiyuanzheng/barq/releases) and run it — no installation. It stays in the tray: left-click for the flyout, right-click for the main window.

Some readings (CPU temperature/power) require the PawnIO driver; without it those values show `—` and everything else keeps working.

## Build

Requires the Rust toolchain (MSVC) and Visual Studio Build Tools (Desktop development with C++).

```powershell
cargo test
cargo build --release
```

The binary is `target/release/barq.exe`. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the architecture.

## Compatibility

Barq is developed and tested on the author's ThinkBook 14 G4+ IAP (21CX, i5-12500H). Firmware interfaces may differ on other models; use hardware-write features with caution on unverified machines.

## Contributing

Issues and PRs are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md); for security issues see [SECURITY.md](SECURITY.md).

## License

Licensed under the **GNU Affero General Public License v3.0 or later (AGPL-3.0-or-later)**. See [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES).

## Disclaimer

- This is a personal-use tool with **no affiliation** with Lenovo or the ThinkBook brand, and no authorization, endorsement or sponsorship from them. Lenovo, ThinkBook, Dolby and other names/trademarks belong to their respective owners and are mentioned only to describe compatibility.
- It is developed and tested **only on the author's own machine** (ThinkBook 14 G4+ IAP / 21CX, i5-12500H). **No guarantee** of functionality, correctness or safety on other models, configurations, or BIOS/driver versions.
- It performs hardware control (firmware interfaces, MSR reads, registry and global hotkeys). On other devices this may cause malfunctions, instability, data loss or hardware damage. Evaluate the risk yourself and back up important data first.
- Provided "as is" under AGPL-3.0-or-later without warranty of any kind; the author is not liable for any direct or indirect damages.
- For official support, use Lenovo's official software (Lenovo Vantage / Lenovo PC Manager) and driver channels.
