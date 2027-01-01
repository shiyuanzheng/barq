# Barq Phase 1 (UI Unification & Functional Closure) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Establish a clean git/docs baseline aligned to the Batch 5 design direction, unify Barq's UI components and key pages (Performance, Audio/Video, Power, Cleanup, Hardware, Settings, OSD), and close remaining Lenovo PC Manager replacement gaps (21CX driver catalog, battery/GPU telemetry honesty, time-boxed Elevoc/fan probes) with full build, test, and DPI-aware visual verification.

**Architecture:** Clean-room Rust desktop toolbox using `gpui-kit = "=1.2.0"` with a split daemon/UI architecture (`src/daemon_ipc.rs`) and native Win32 tray flyout (`src/flyout_native.rs`). All UI surfaces, tokens, controls, and icons originate from `src/barq/theme.rs`, `src/barq/widgets.rs`, and `BarqIcons` in `src/barq/mod.rs`. Hardware writes execute daemon-side with readback verification and rollback on failure; unreadable sensors always render `—` or an explicit hardware-unreported reason.

**Tech Stack:** Rust (MSVC, edition 2021), `gpui-kit = "=1.2.0"`, `pawnio-rs = "0.1.0"`, `raw-window-handle = "0.6"`, Windows Win32/Core Audio/SetupAPI/EnergyDrv/WMI/DWM FFI.

**Spec:**
- Agreed `/grill-me` design consensus (2027-01-01)
- `docs/PROMPT-barq-20270101-batch5-ui-audit.md` (new UI SSOT direction)
- `docs/PROMPT-barq-20270101-batch4-fixes.md` (functional closure & P0/P1 list)
- `THIRD-PARTY-NOTICES` (AGPL-3.0-or-later + MPL-2.0 clean-room separation)

## Global Constraints

- Follow Batch 5 visual tokens and component rules across dark and light themes: `radius::CARD = 8.0`, surface luminance elevation instead of nested borders (at most one card surface per region), borderless `barq_switch` without redundant `开/关` text, unified `seg_enabled` / `step_slider` / `range_slider` / `choice_chip` / `empty_state` / `btn` / `danger_btn`.
- Every text node MUST declare an explicit `line_height` from `theme::lh` (enforced by `theme::token_guard_tests::every_text_node_declares_an_explicit_line_height`).
- Register every icon outside the default 101-icon kit in `icon_assets!(BarqIcons, [...])` in `src/barq/mod.rs` and assert asset loading + pixel rendering.
- Linear SVG icons only (14/16/20/24 ladder); geometric vector illustrations/micro-motion allowed only on key anchors (Perf 3 mode cards, Dolby modes, About logo, empty states). No bitmap GIF/APNG animations.
- Zero fake data, zero fake switches, zero Lenovo PC Manager launch links/fallbacks. Preserve exact hardware/Dolby/appearance state during visual tests and restore prior values afterward.
- Back up the existing `target\release\barq.exe` before replacing it. Keep `THIRD-PARTY-NOTICES` accurate for Argus (AGPL-3.0-or-later) and ThinkBook Toolkit (MPL-2.0 clean-room reference).
- Opportunistic modularization only: do NOT rewrite 1,500+ line files wholesale unless required by the task.

## Review Focus

- Missing icon SVGs compile cleanly but draw blank space -> verify both `BarqIcons.load(...)` unit assertions and saved-PNG pixel diffs in icon regions.
- Desktop sensor OSD overlapping the top-right corner of the main window -> default `sensor_osd_always_top = false` so the desktop sensor OSD hides while `VISIBLE` is true (main window open) and reappears when hidden to tray; test state transition logic directly.
- Mode-switch OSD or quick toggles showing stale/unreadable values (`NaN`, missing PL1, missing Core Audio device) -> unit-test formatting helpers with `NaN`/`None` inputs to assert `—` fallback and non-panicking behavior.
- Battery min/max power spikes (e.g., `-60.5W` transient spike) and missing firmware dates -> unit-test power extreme spike clamping/filtering and display rules for missing battery temp/dates.
- `driver_catalog.rs` leaking raw Rust `Debug` errors (e.g. `code=Some(22)`) or flagging incompatible/hidden packages for "Install All" -> unit-test error message formatter and `eligible_for_install_all()` rules.

---

### Task 1: Baseline Git Commit, Docs Archival & `barq-design` SSOT Update

**Files:**
- Modify: `.agents/skills/barq-design/SKILL.md`
- Move/Archive: stale `docs/*.log`, `docs/*-evidence/`? (keep latest needed evidence; move old build/test logs & superseded prompt drafts into `docs/archive/` without deleting history)
- Git baseline commit(s) of current 93 modified/untracked workspace items

**Interfaces:**
- Produces: clean git working tree with tagged/named baseline commit and updated `.agents/skills/barq-design/SKILL.md` matching Batch 5 SSOT.

- [ ] **Step 1: Verify current build & test baseline before committing**

Run: `cargo test --no-fail-fast`
Expected: record exact pass/fail count and any compiler warnings (do not claim pass if anything fails).

- [ ] **Step 2: Create logical baseline commits for existing uncommitted work**

Stage and commit in clear groups (telemetry/backend, clean module, UI pages/widgets, docs/notices) so future diffs are reviewable. Do NOT commit `target/`, `probe-out.txt`, or huge throwaway logs unless tracked intentionally (check `.gitignore` first).

- [ ] **Step 3: Archive superseded logs and prompt files into `docs/archive/`**

Move obsolete `*-build.log`, `*-test.log`, `argus-run.log`, and superseded `PROMPT-*.md` into `docs/archive/` (keeping `docs/PROMPT-barq-20270101-batch5-ui-audit.md`, `docs/PROMPT-barq-20270101-batch4-fixes.md`, `docs/superpowers/plans/`, and current reports at top level).

- [ ] **Step 4: Rewrite `.agents/skills/barq-design/SKILL.md` to Batch 5 SSOT**

Replace stale `refined-v2` rules (14px panel radius, `开/关` switch text, text-glyph mode OSD, banned card icons) with the locked Batch 5 rules:
- 8–10px card/control radius, luminance elevation (max 1 bordered panel per region, zero nested borders)
- Borderless `barq_switch` (no `开/关` label), unified `seg_enabled`, `step_slider` / `range_slider`, `choice_chip`, `btn` / `danger_btn`, `empty_state`
- Linear SVG icons (14/16/20/24 ladder) + geometric vector anchors only on Perf 3 mode cards, Dolby modes, About logo, empty states
- Iconified mode-switch & sensor OSD; sensor OSD hides by default when main window is open
- Keep mandatory `theme::lh` line-height rule, `BarqIcons` registration + pixel verification, clean-room licensing, and DPI-aware capture instructions intact.

- [ ] **Step 5: Commit docs archive and updated `barq-design`**

```bash
git add .agents/skills/barq-design/SKILL.md docs/
git commit -m "docs: archive superseded logs and update barq-design to Batch 5 SSOT"
```

---

### Task 2: Icon Asset Audit & Dead Code Cleanup

**Files:**
- Modify: `src/barq/mod.rs` (expand `icon_assets!(BarqIcons, [...])` and asset-load unit tests)
- Modify: `src/barq/widgets.rs` (remove unused `pending_tag` and verify `help_icon` callers)
- Modify: `src/media.rs` (remove dead `open_lenovo_pcmanager()`)

**Interfaces:**
- Produces: verified `BarqIcons` entries for all new UI icons (`Leaf`, `Flame`, `CircleDot` or `Scale`, `Sparkles` if needed — check availability in `gpui_kit::assets` first, or add clean local Lucide-compatible inline SVGs) and zero references to `pending_tag` or `open_lenovo_pcmanager`.

- [ ] **Step 1: Audit `src/` for all references to `pending_tag`, `help_icon`, `open_lenovo_pcmanager`, and `IconName::*`**

Run `Select-String` across `src/` to confirm every `IconName::*` used in UI code is either in `gpui_kit::assets::Assets` or registered in `BarqIcons`.

- [ ] **Step 2: Write unit test asserting all `BarqIcons` SVGs load non-empty bytes**

Add `#[test] fn all_barq_icons_load_non_empty()` in `src/barq/mod.rs` verifying `CombinedAssets.load(...)` returns `Ok(Some(bytes))` with `!bytes.is_empty()` for every icon used in `perf.rs`, `av.rs`, `osd`, `overview.rs`, `devices.rs`, and `power.rs`.

- [ ] **Step 3: Run test to verify baseline (fails if any new icon is missing)**

Run: `cargo test all_barq_icons_load_non_empty`

- [ ] **Step 4: Register missing icons in `BarqIcons` and delete `pending_tag` (`widgets.rs:98`) and `open_lenovo_pcmanager` (`media.rs:1370`)**

Check any callers of `help_icon` (e.g., `power.rs:288`) and replace them cleanly in Task 6 (or remove `help_icon` once callers are zero).

- [ ] **Step 5: Verify compilation and tests pass**

Run: `cargo test all_barq_icons_load_non_empty`
Expected: PASS.

---

### Task 3: Performance Page Redesign (`src/barq/pages/perf.rs`)

**Files:**
- Modify: `src/barq/pages/perf.rs`

**Interfaces:**
- Consumes: `actions::switch_mode`, `crate::monitor::pl1_watts()`, `overview::record_pl1` / cached PL1 helper, `BarqIcons` (`Leaf` / `CircleDot` or `Gauge` / `Flame`), `widgets::{stat_cell, step_slider, seg_enabled, big_chart_range}`.
- Produces: Single cohesive top panel featuring 3 horizontal mode cards (no duplicate left `mode_gauge` column), 5-stat strip (CPU %, Freq, Live Power, Color-coded Temp, PL1), full-width CPU chart, and clean policy rows (unplug-to-saving, temp threshold `step_slider` / `range_slider`, USB always-on `seg_enabled`).

- [ ] **Step 1: Add/verify helper test for mode card metadata & PL1 formatting**

Write unit test in `perf.rs` confirming `mode_meta(key)` returns distinct icon/title/desc for `"saving"` (节能 / Leaf), `"intelligent"` (均衡 / CircleDot or Gauge), `"performance"` (野兽 / Flame), and formats `f32::NAN` PL1 as `"—"`.

- [ ] **Step 2: Run test to confirm failure before implementing helper**

Run: `cargo test perf::`

- [ ] **Step 3: Refactor `perf::page()` layout**

- Replace the two-column `mode_gauge` + `perf-pill-*` layout with a 3-column horizontal row of compact mode cards (`saving` = 叶 / green tint, `intelligent` = 圆环 / accent tint, `performance` = 火焰 / amber tint), each showing: geometric icon container, mode name, one-line description, real measured PL1 value (or `—`), subtle selected wash + focus/hover/active states (zero nested heavy borders).
- Remove dead `mode_gauge` function if no longer used.
- Keep the 5-stat strip directly below with hairline top divider and explicit `theme::lh` line heights.
- Ensure CPU temperature uses consistent semantic coloring (`<80°C` green, `80–89°C` amber, `>=90°C` red, unreadable `tok::text()`).
- Ensure temp threshold uses the unified slider (`range_slider` / `step_slider` with 1°C step) and USB always-on uses `seg_enabled`.
- Add concise honest note under CPU chart or policy section if fan RPM is unavailable (no fabricated fan readout).

- [ ] **Step 4: Run tests**

Run: `cargo test perf::` and `cargo test every_text_node_declares_an_explicit_line_height`
Expected: PASS.

---

### Task 4: OSD Iconification & Auto-Hide Policy

**Files:**
- Modify: `src/barq/osd_state.rs`
- Modify: `src/barq/mod.rs` (`OsdView` / `SensorOsdView` rendering & visibility gating)
- Modify: `src/barq/pages/settings.rs` (add "主窗口打开时隐藏桌面传感器 OSD" / "始终置顶" toggle in Notifications/OSD group)

**Interfaces:**
- Produces:
  - `pub struct OsdState { ..., pub icon_kind: &'static str }` (or `OsdIcon` enum: `Saving`, `Intelligent`, `Performance`, `Dolby(String)`, `MicOn`, `MicMute`, `CapsOn`, `CapsOff`, `FnLock`, `Backlight`, `RefreshRate`, `Preview`) replacing single-character Chinese glyphs `"节"`/`"衡"`/`"兽"`.
  - `pub fn should_show_sensor_osd(enabled: bool, always_top: bool, main_window_visible: bool) -> bool`
  - Setting key: `sensor_osd_always_top` (bool, default `false`).

- [ ] **Step 1: Write unit tests in `src/barq/osd_state.rs`**

```rust
#[test]
fn sensor_osd_hides_when_main_window_open_unless_always_top() {
    assert!(!should_show_sensor_osd(false, true, false));
    assert!(!should_show_sensor_osd(true, false, true));
    assert!(should_show_sensor_osd(true, false, false));
    assert!(should_show_sensor_osd(true, true, true));
}

#[test]
fn mode_osd_maps_to_non_text_icon_kinds() {
    assert_eq!(mode_osd_icon("saving"), "saving");
    assert_eq!(mode_osd_icon("intelligent"), "intelligent");
    assert_eq!(mode_osd_icon("performance"), "performance");
}
```

- [ ] **Step 2: Run test to verify failure**

Run: `cargo test osd_state::`

- [ ] **Step 3: Implement `icon_kind` on `OsdState`, `should_show_sensor_osd`, and render real `BarqIcons` SVGs inside `OsdView` and `SensorOsdView`**

- Mode-switch OSD displays icon + single concise line (mode name + minimal context like `PL1 45W` if finite, never `"节"/"衡"/"兽"` glyph text).
- Keep click-through (`WS_EX_TRANSPARENT`), non-activating (`WS_EX_NOACTIVATE`), translucent rounded pill styling, and smooth fade/exit animation respecting `motion::enabled()`.
- Wire `should_show_sensor_osd` into the daemon/UI sensor OSD lifecycle in `src/barq/mod.rs` using `VISIBLE.load(Ordering::Relaxed)`.
- Expose `barq_switch` for `sensor_osd_always_top` in `src/barq/pages/settings.rs` under OSD settings.

- [ ] **Step 4: Run tests**

Run: `cargo test osd_state::` and `cargo test every_text_node_declares_an_explicit_line_height`
Expected: PASS.

---

### Task 5: Audio/Video Page Completion (`src/media.rs`, `src/barq/pages/av.rs`)

**Files:**
- Modify: `src/media.rs` (add read/write Core Audio default output/input device names + scalar volume 0..=100 + output mute; expose real Dolby subprofile/custom setting state if supported on this machine)
- Modify: `src/barq/state.rs` / `src/barq/actions.rs` / `src/barq/sampler.rs` (carry live audio endpoint names & volume levels safely with optimistic rollback)
- Modify: `src/barq/pages/av.rs` (surface output/input device panel, volume/mute controls, Dolby sub-profile/custom toggles only when actually supported)

**Interfaces:**
- Produces in `src/media.rs`:
  - `pub struct AudioEndpointState { pub name: String, pub volume_pct: u8, pub muted: bool }`
  - `pub fn default_output_state() -> Option<AudioEndpointState>`
  - `pub fn default_input_state() -> Option<AudioEndpointState>`
  - `pub fn set_default_output_volume(pct: u8) -> Result<(), String>`
  - `pub fn set_default_input_volume(pct: u8) -> Result<(), String>`
  - `pub fn set_default_output_muted(mute: bool) -> Result<(), String>`

- [ ] **Step 1: Inspect Core Audio COM interfaces already in `src/media.rs` (around `mic_muted` at line 1563)**

Reuse the existing `IMMDeviceEnumerator` / `IAudioEndpointVolume` helpers instead of duplicating COM boilerplate. Do not fabricate endpoints when absent.

- [ ] **Step 2: Implement endpoint name + scalar volume/mute read/write + unit test for volume clamping**

Ensure `pct` is clamped to `0..=100`, COM errors return readable Chinese messages (no raw Rust `Debug`), and failures roll back UI optimistic state.

- [ ] **Step 3: Update `src/barq/pages/av.rs` layout**

- Keep the cohesive top Dolby 6-mode panel (zero regressions to 6-profile read/write/readback).
- Directly inside/below Dolby panel, show real Dolby sub-profile/custom toggles only if `dolby_state()` reports them supported on this machine.
- Replace the sparse lower section with balanced rows/panel:
  1. 默认输出设备 (real device name + mute toggle + unified `range_slider` 0–100%)
  2. 默认输入设备 / 系统麦克风 (real device name + mute switch aligned cleanly with status word + unified `range_slider` 0–100%)
  3. 扬声器降噪 (`barq_switch`)
  4. 超级分辨率 (honest current state + Intel Graphics launch button)
- Zero empty half-page gap; zero Lenovo PC Manager links.

- [ ] **Step 4: Run tests and verify live Core Audio read**

Run: `cargo test media:: av::`
Expected: PASS.

---

### Task 6: Cross-Page Component Convergence & De-Boxing

**Files:**
- Modify: `src/barq/pages/power.rs` (remove `help_icon` call, convert charge-mode `pill(...)` to unified compact radio/selection row, tighten battery silhouette + care band 75–80% alignment, hide or clearly label missing firmware temp/dates)
- Modify: `src/barq/pages/cleanup.rs` & `src/barq/pages/cleanup_views.rs` (consistent scan → summary → check → recycle flow, fixed/prominent selected-size action bar, unified `barq_switch` / `seg_enabled` / `btn` / `danger_btn` / `empty_state`, icons replacing plain colored dots, disabled 0B rows aligned cleanly)
- Modify: `src/barq/pages/hardware.rs` & `src/barq/telemetry_detail.rs` (default detail tab to live overview if applicable, consistent icons in left list, clean `empty_state`/error state on driver updates without raw Rust `Debug` codes)
- Modify: `src/barq/pages/settings.rs` (right-align all control columns to consistent width, unify sub-nav selection indicator with main sidebar, formal About card, verify accent + Mica live preview updates)
- Modify: `src/barq/widgets.rs` (remove dead `help_icon` once `power.rs` drops it; audit and eliminate redundant nested `border_1()` calls)

**Interfaces:**
- Consumes: single canonical widgets in `src/barq/widgets.rs` (`barq_switch`, `seg_enabled`, `range_slider`, `step_slider`, `choice_chip`, `btn`, `danger_btn`, `ghost_btn`, `empty_state`, `status_badge`, `row_desc`).

- [ ] **Step 1: Update `power.rs`**

Remove `help_icon`, upgrade charge-mode selector to compact single-layer radio rows with clear active dot & low-opacity accent wash, refine `battery_viz` so 74%/75% conservation ticks align pixel-accurately, and show clear disable reason on "临时充满" when not in conservation mode or on battery.

- [ ] **Step 2: Update `cleanup.rs` & `cleanup_views.rs`**

Replace colored dots with linear SVG icons; unify tab switcher (`seg_enabled`), scan scope switch (`barq_switch`), `全选可清理` button (`ghost_btn`/`btn`), and Recycle Bin primary/danger action displaying real selected byte count. Fold/dim 0B rows consistently without breaking column alignment.

- [ ] **Step 3: Update `hardware.rs` / `telemetry_detail.rs` / `settings.rs` / `widgets.rs`**

Verify every control column in Settings shares a single right-aligned width, About page elevates version/license/source links cleanly while demoting runtime PID metadata, and `widgets.rs` removes unused `help_icon`.

- [ ] **Step 4: Run full unit tests including `token_guard_tests`**

Run: `cargo test`
Expected: PASS with zero regressions.

---

### Task 7: Functional Closure — 21CX Driver Catalog, Battery Extremes & GPU Honesty

**Files:**
- Modify: `src/driver_catalog.rs` (sanitize user-facing HTTP/XML errors so raw `code=Some(22)` never leaks; verify real Lenovo 21CX catalog URL/fallback behavior on this machine)
- Modify: `src/telemetry/battery.rs` (filter transient power-rate spikes before updating `batt_min_w` / `batt_max_w`; verify EnergyDrv extended battery temp/mfg/first-use date read paths on this machine)
- Modify: `src/telemetry/gpu.rs` & `src/barq/telemetry_detail.rs` (confirm real Intel GPU clock/power probing; render `—` honestly with reason when unavailable)

**Interfaces:**
- Produces:
  - `fn sanitize_catalog_error(raw: &str) -> String` in `src/driver_catalog.rs` (maps HTTP 404/403/timeout/DNS errors to readable Chinese copy with actionable retry/fallback guidance).
  - `fn update_battery_power_extremes(min_w: &mut Option<f32>, max_w: &mut Option<f32>, sample_w: f32)` rejecting non-finite or physically implausible spikes (`|w| > 150.0` or single-tick uncorroborated spikes).

- [ ] **Step 1: Write unit tests for error sanitization and battery spike filtering**

Add tests verifying:
- `sanitize_catalog_error("HTTP 请求失败 (code=Some(22)): https://...")` contains no `"Some("` or `"code="` substring.
- `update_battery_power_extremes` ignores `NaN`, `-200.0`, and single-sample `-60.5W` outliers when plausible readings exist.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test driver_catalog:: telemetry::battery::`

- [ ] **Step 3: Implement sanitization, spike filtering, and run real read-only verification on 21CX**

Run read-only live checks (no installs, no BIOS writes) for Lenovo 21CX catalog URL reachability (`21CX_Win11.xml` / fallback) and battery/GPU IOCTL outputs; record exact real outputs in the final report.

- [ ] **Step 4: Run tests**

Run: `cargo test driver_catalog:: telemetry::battery:: telemetry::gpu::`
Expected: PASS.

---

### Task 8: Time-Boxed Read-Only Probe — Elevoc Mic Denoise & Fan RPM

**Files:**
- Modify: only `docs/` findings report (and `src/barq/pages/av.rs` / `src/barq/pages/perf.rs` ONLY if a verified read-only path is cleanly hidden or surfaced; NO speculative hardware writes!)

- [ ] **Step 1: Time-boxed read-only probe for Elevoc APO/registry keys & driver service interfaces**

Check HKLM APO/AudioEngine/Elevoc keys and installed driver binaries read-only. If a deterministic, safe, non-PCManager path is found, record exact evidence for Phase 1b/2; otherwise confirm no fake row exists in `av.rs` and document what gap remains.

- [ ] **Step 2: Time-boxed read-only probe for EC PWM / PawnIO fan RPM registers on ThinkBook 14 G4+ IAP (21CX)**

Read-only only (never write EC PWM). Record exact result (`readable` vs `unavailable on current BIOS/driver`) and ensure `perf.rs` never shows fabricated RPM.

---

### Task 9: Final Acceptance, Release Build, Backup Deploy & Visual Matrix

**Files:**
- Backup: previous `target\release\barq.exe` -> `target\release\barq.exe.bak-<timestamp>`
- Build: `cargo build --release`
- Evidence: `docs/phase1-evidence/` (DPI-aware `PrintWindow(hwnd, hdc, 2)` screenshots at 1280×800 and 960/1646 widths for both dark and light themes)
- Report: `docs/PHASE1-report.md` (strictly separating Verified / Too-Strong-Claims / Unverified)

- [ ] **Step 1: Run full test suite and release build**

Run: `cargo test` and `cargo build --release`
Quote exact pass/fail counts, warnings, executable size, and build timestamp.

- [ ] **Step 2: Back up prior `target\release\barq.exe` and verify binary integrity**

Copy existing exe with timestamp suffix before deploying the new release build (only restart daemon/UI if needed, preserving user settings).

- [ ] **Step 3: Capture DPI-aware screenshots & pixel-probe icons**

Capture Dark & Light screenshots covering: Overview, Performance, Network, Power & Battery, Audio/Video, Device Control, Hardware (3 tabs), Cleanup (3 tabs), Settings (6 sub-pages), Command Palette, Tray Flyout, Mode OSD, Sensor OSD. Check PNG physical dimensions match `GetWindowRect`, corners show app surfaces (no desktop bleed), and probe icon regions for pixels differing from surrounding surface. Restore exact prior hardware, Dolby, theme, accent, and OSD settings immediately afterward.

- [ ] **Step 4: Write `docs/PHASE1-report.md` and run final diff review**

Document: changed files, component SSOT locations & deleted legacy helpers, Elevoc/fan probe outcomes, 21CX driver catalog live test results, measured FPS/UI CPU/cold start/hidden RAM (if measured — otherwise explicitly mark `未验证`), screenshots list, and remaining Phase 2 handoff items.
