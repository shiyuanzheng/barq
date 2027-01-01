---
name: barq-design
description: "Use when a task changes Barq's Rust/GPUI pages, shared components, motion, charts, tray flyout, OSD, drawer, or settings for the ThinkBook 14+ system tool."
---

# Barq Design (Batch 5 SSOT)

Barq is a resident Windows system tool for ThinkBook 14 G4+ IAP (`21CX`). Make it quiet, precise, aligned, and information-dense. Premium quality comes from surface luminance hierarchy, restraint, and honest telemetry—never decorative boxes or fabricated readouts.

## Locked Direction & Licensing

- **SSOT**: Follow Batch 5 UI audit rules (`docs/PROMPT-barq-20270101-batch5-ui-audit.md`) and Phase 1 closure plan (`docs/superpowers/plans/2027-01-01-barq-phase1-polish-and-closure.md`).
- **Clean-room compliance**: Argus / Arke (AGPL-3.0-or-later) and ThinkBook Toolkit (MPL-2.0) are reference-only; reuse UX principles and documented hardware protocols in clean-room Rust, never copy source code, assets, or prose. Keep `THIRD-PARTY-NOTICES` accurate.
- **Zero fluff & zero PC Manager fallbacks**: Match useful hardware controls (Fn+Q modes, 75–80% charge care, Dolby 6 profiles, Core Audio output/input, display Hz/EyeCare, hardware inventory, 21CX driver catalog, Light Switch). Never add health scores, one-click boosters, ads, stores, floating balls, fake switches, or Lenovo PC Manager launch links.
- **Honest telemetry**: Keep CPU temperature in CPU context. Always show `—` or an explicit hardware-unreported note when a sensor (fan RPM, battery temp/mfg date, GPU power/clock) cannot be read.
- **State preservation**: Preserve hardware, Dolby, theme, accent, and OSD state during visual tests; if a test toggles hardware state, restore its exact prior value immediately afterward.

## Visual Tokens

- **Surface elevation over borders**: Use luminance steps instead of nested wireframes (at most one bordered panel per region; **zero nested `border_1()` frames**).
  - Dark theme: `bg #161a20`, `window/sidebar #1a1f26`, `paper #171b22`, `panel/card #222730`, `panel2 #292f3b`, `inset #1b2028`.
  - Light theme: `bg #f4f6f9`, `window/sidebar #edf1f6`, `paper #f5f7fa`, `panel/card #ffffff`, `panel2 #f7f9fc`, `inset #eaf0f6`.
- **Radius scale**: Cards and panels `8px` (`radius::CARD = 8.0`), controls `6–8px` (`radius::SM = 6.0`, `radius::MD = 8.0`), nested pills `4px` (`radius::XS = 4.0`), overlays/OSD `12px` (`radius::LG = 12.0`).
- **Typography & contrast**: WCAG-AA muted/faint text tokens from `theme::tok`. Page title `20px` Medium (`fs::PAGE_TITLE`), section heading `15px` (`fs::SECTION`), body `13px` (`fs::BODY`), secondary `12px` (`fs::SUB`), meta/mono `11px` (`fs::META`). Never hardcode `rgb(0x...)` outside `src/barq/theme.rs`.
- **Restrained accents & fixed metric colors**: Five low-saturation accent swatches (cyan, mist blue, grey green, sand gold, grey purple; persisted index `2` stays grey purple) plus a separate `系统` (Windows DWM) option. Selected states use `tok::wash_selected()` + accent ink—never saturated slabs. Metric identity hues (`metric_cpu`/`mem`/`disk`/`net`/`gpu`/`batt`) belong only on small dots, curve strokes, and compact meters.

## Canonical Shared Controls (`src/barq/widgets.rs`)

Keep exactly **one** canonical implementation per control family—no page-local duplicates:

- **Switch (`barq_switch`)**: Borderless spring-sliding pill track (42×24px, 18px thumb) with **no redundant `开/关` text**. On = pale/slate neutral track + contrasting thumb; Off = muted track + thumb.
- **Segmented control (`seg` / `seg_enabled`)**: Borderless `tok::inset()` tray; selected item lifts with `tok::panel()` + `shadow_xs()` + `tok::accent()` ink.
- **Multi-select / compact choice (`choice_chip`)**: Borderless pill; selected uses `tok::wash_selected()` + `IconName::Check` + `tok::accent()`.
- **Numeric sliders (`step_slider` / `range_slider`)**: Clickable bar + `−`/`+` step buttons + current value badge (used for temp thresholds, OSD opacity/duration, Light Switch times/offsets, Core Audio volume, retention days).
- **Buttons (`btn`, `danger_btn`, `ghost_btn`, `ghost_icon_btn_tip`)**: Clear hover, active, focus-visible, disabled, and busy states; optimistic hardware ops reject duplicate clicks and roll back on failure.
- **Empty & error states (`empty_state`, `status_badge`)**: Unified icon + title + concise actionable copy; never leak raw Rust `Debug` strings (`Some(...)`, `code=...`).
- **No question-mark help icons**: Put concise context in row subtitles or descriptions instead of `?` icons.

## Page Composition & OSD

- **Overview**: Connected 6-cell telemetry panel with hairline separators, live scrolling curves, P/E core bars, and 3-column quick toggles (with linear icons). Deduplicate alerts.
- **Performance**: Single top panel with 3 horizontal compact mode cards (`saving` = Leaf / green, `intelligent` = CircleDot or Gauge / accent, `performance` = Flame / amber) showing real measured PL1—no duplicate left `mode_gauge` column. Below: 5-stat strip, full-width CPU chart, and non-duplicative policy rows with honest fan-RPM note if unavailable.
- **Audio/Video**: Top Dolby 6-mode panel (plus real sub-profile/custom toggles only when supported on-device). Below: real Core Audio default output/input device names + volume sliders (0–100%) + mute toggles, speaker denoise, and Intel Super Resolution.
- **Power & Battery**: No device-control entry block; balanced 2-column layout with accurate battery silhouette & 75–80% care band alignment, compact single-layer charge-mode radio rows, and honest labels for unreported firmware temp/dates.
- **Cleanup**: Scan → summary → check → recycle flow with linear SVG icons (no plain colored dots), aligned 0B rows, and prominent selected-size recycle action bar.
- **Hardware & Settings**: Consistent left-nav selection indicator, right-aligned control columns in Settings, formal About card (version/license/source elevated, runtime PID demoted). System-level Light Switch belongs in **Device Control** (`src/barq/pages/devices.rs`), never inside Barq's own Settings → Appearance.
- **OSD**:
  - Mode-switch OSD uses `BarqIcons` SVGs mapped from semantic `icon_kind` (never single-character Chinese text glyphs `"节"/"衡"/"兽"`).
  - Desktop Sensor OSD renders a compact iconized pill; `sensor_osd_always_top` defaults to `false` so it auto-hides while the main window is visible (`VISIBLE == true`) and reappears when minimized to tray.

## Motion & Charts

- High-frequency interactions (navigation, selection, hover, press, typing) are immediate (`0ms`). Menus/tooltips ~100ms, switches/inline ~120ms, overlays/OSD ~180ms.
- **Animate opacity/transform only**: NEVER animate `.mt()`, `.mb()`, `.ml()`, `.mr()`, width, or height inside `with_animation` (enforced by `token_guard_tests`). Honor reduced-motion settings.
- Preserve native Win32 flyout (`src/flyout_native.rs`) low-latency (≤150ms), click-through, and idle memory baseline; mirror light/dark tokens and accent mapping.

## Text Metrics & Vertical Centering

- **Every text node MUST declare an explicit `line_height`** from `theme::lh` (`META`/`SUB`/`BODY`/`SECTION`/`PAGE_TITLE`/`METRIC`/`HERO`/`SEGMENTED_ITEM`/`BTN_TEXT`). Enforced by `theme::token_guard_tests::every_text_node_declares_an_explicit_line_height`.
- Page titles live outside `panel()`. Fixed-height cells must budget content so nothing clips.

## Icons & Assets

- Linear SVG icons only (`14`/`16`/`20`/`24` ladder); geometric vector anchors/micro-motion allowed only on key anchors (Perf 3 mode cards, Dolby modes, About logo, empty states). No bitmap GIF/APNG animations.
- `IconName` is only a name: any icon outside the default 101-icon kit compiles cleanly but draws blank space unless registered in `icon_assets!(BarqIcons, [...])` in `src/barq/mod.rs`. Always cover new icons in `all_barq_icons_load_non_empty` and verify with pixel probes on saved screenshots.

## Data & Acceptance

- Before release, run `cargo test` and `cargo build --release`, quoting exact pass/fail counts and warnings.
- Back up existing `target\release\barq.exe` with a timestamp suffix before deploying.
- Capture Dark & Light screenshots at `1280×800` logical size / `175%` DPI using per-monitor DPI awareness (`SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2)`) before `GetWindowRect`, and `PrintWindow(hwnd, hdc, 2)`. Verify saved PNG physical dimensions match `GetWindowRect`, corners show app surfaces (no desktop bleed), and probe icon regions for non-background pixels.
- In reports, strictly separate Verified, Too-Strong-Claims, and Unverified items.
