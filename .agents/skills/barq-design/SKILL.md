---
name: barq-design
description: "Use when a task changes Barq's Rust/GPUI pages, shared components, motion, charts, tray flyout, OSD, drawer, or settings for the ThinkBook 14+ system tool."
---

# Barq Design

Barq is a resident Windows system tool for one ThinkBook 14 G4+ IAP. Make it quiet, precise, aligned, and information dense. Premium quality comes from hierarchy and restraint, not decorative effects.

## Locked direction

- Follow Barq refined-v2 in `docs/PROMPT-barq-refined-v2.md` and `docs/barq-refined-v2.html` when present. The prompt is the acceptance source for exact layout and token choices.
- Use clean-room implementations. Argus and Arke are AGPL; reuse principles only, never code, assets, or copy.
- Match Lenovo PC Manager's useful function hierarchy: Fn+Q modes, 75–80% charge care, Dolby profiles, and hardware inventory. Do not add health scores, one-click acceleration, ads, stores, or floating balls.
- Keep CPU temperature in CPU context. Show `—` whenever a sensor value cannot be read.
- Preserve hardware and Dolby state during visual work. Preserve saved appearance values. If a test changes hardware state, restore its exact prior value.

## Visual tokens

Dark theme uses these six surfaces in order: frame `#1d2129`, sidebar `#222834`, paper `#272d38`, panel `#2c333f`, raised control `#313947`, inset `#242a35`. Keep the surface steps visibly distinct. Light theme lifts the same hierarchy with restrained grey-blue surfaces.

Use `rgba(255,255,255,.07)` hairlines and `.11` strong lines in dark mode, with ink equivalents in light mode. Panels use 14px radius; controls use 9–10px. Text roles are `#e9edf3`, `#a9b3c2`, and `#7f8a9b`. Page title is 18px Medium; subtitle is one line at 12px.

Use one restrained cyan accent `#6fc3df` with deep `#2f6076` and a 14% selection wash. Metric identity colors belong only on small dots and their curves. Never use them as card rules or large fills. Five low-saturation accent swatches appear in this order: cyan, mist blue, grey green, sand gold, grey purple. Keep the persisted accent index 2 mapped to grey purple; its swatch is the fifth dot. A separate small System choice may follow the five dots. No accent selection may become a saturated slab.

## Shell and shared controls

- Title bar: 46px; Barq/device identity at left, 210px command search with Ctrl+K, event log, and window controls at right. Do not put AC status in the title bar.
- Sidebar: 202px; 36px navigation rows, selected wash and a 3px leading accent marker. Keep one compact daemon/AC sampling status line at the bottom; put Settings there too.
- Main page titles are 18px Medium with one readable subtitle. Remove question-mark help icons and long explanatory paragraphs. Put essential context in the subtitle or a short row description.
- Switch: 42×24px track, 18px thumb, visible 开/关 label. On uses a pale track and dark thumb; off uses an inset track and light thumb.
- Segmented control: inset track, fixed item widths, selected panel2 surface with hairline and slight shadow. Avoid saturated fills.
- Radio row: plain when unselected; selected state is a light wash, accent ring, and small dot.
- Buttons use panel2 and hairline borders. Provide hover, pressed, focus-visible, disabled, and busy states. Busy hardware operations reject duplicate clicks; optimistic state must roll back on failure.
- Settings controls share a 248px right-aligned column. Settings rows are 56px high.

## Page composition

- Overview: one connected six-cell telemetry panel with hairline separators, values and units on one baseline, concise context, and a curve field directly below the context line that fills the cell's lower half. Show P/E cores as one row each: index, pale horizontal track, light fill, and percentage. Keep quick switches in three tight columns.
- Audio/video: one three-column Dolby panel with a graphite disc, visible mode-specific icon, state, toggle, one-line explanation, and five radio choices. Keep display and speaker features in compact rows below.
- Appearance settings: 142px sub-navigation, form, and a 292px live preview. The preview is a miniature real window with navigation, mode control, real current CPU/memory values, real curves, and a switch row. Accent selection is five low-saturation dots with a white selection ring.
- Performance: one mode panel with quiet cyan/graphite gauge, mode description, three radio rows, and four honest statistics. Put the current value in the CPU chart heading. Keep only non-duplicative policy rows below.
- Network, power, hardware, cleanup, other settings groups, drawer, command palette, and right rail use the same surface, typography, controls, spacing, and compact row rules. Battery care marks stay subtle; normal battery fill is neutral and never a saturated green block. A privacy-hidden hardware item is labeled hidden, not shown as a loading skeleton.

## Motion and charts

- High-frequency actions (typing, navigation, selection, hover, press) are immediate. Menus/tooltips fade in place near 80ms; switches about 120ms; drawer, flyout, and palette about 180ms; voluntary exits about 120ms.
- Animate transform and opacity only; never animate margins, width, or height. Honor reduced-motion settings. Preserve native flyout geometry, timing, and low-latency behavior.
- Live charts sample at the configured interval (normally 1s) and render continuously between real samples. Scroll the curve by time phase and interpolate the latest segment. Use a thin stroke, weak fill, and minimal grid. Run the frame driver only while a visible chart needs it. Report measured FPS and UI CPU from logs; do not present targets as measurements.
- The native Win32 flyout palette mirrors the same dark and light theme tokens, accent mapping, and selection wash. Keep its click-through, focus, daemon-memory, and timing behavior unchanged.

## Text metrics and vertical centering

- **Every text node must declare an explicit `line_height`.** GPUI's default is `phi()` (the golden ratio, 1.618x the font size), so a 52px hero without an explicit height reserves an 84px line box. `items_center` then centers that phantom box instead of the glyphs, which pushes the optical center off and can overlap neighbouring text. Use the shared `theme::lh` table (`META`/`SUB`/`BODY`/`SECTION`/`PAGE_TITLE`/`METRIC`/`HERO`/`SEGMENTED_ITEM`/`BTN_TEXT`) rather than inline numbers. The `theme::token_guard_tests::every_text_node_declares_an_explicit_line_height` test enforces this.
- A line height should match the control it sits in: button text 18px inside a 32px button, segmented item 16px inside a 28px item, badge text 20px inside a 20px badge.
- Page titles live OUTSIDE panels. `panel()` has no horizontal padding, so a `page_title` nested inside a panel is clipped by the panel edge (its glyphs start ~1 logical px from the border).
- Fixed-height cells must budget their content. Adding an extra row (e.g. a warning bar) to a `h(150px)` telemetry cell overflows it; put such a bar inline on the context line instead.

## Icons and assets

- `IconName` is only a name. A glyph renders only if its SVG is registered in the app's `AssetSource` (`CombinedAssets` = default `Assets` + `BarqIcons`). The default Kit set has ~101 icons; anything outside it compiles but draws nothing — the element renders as empty space.
- When adding a new glyph, register it in `icon_assets!(BarqIcons, [...])` in `src/barq/mod.rs` and add an asset-load assertion. A contrast test on the ink color proves nothing about whether pixels were drawn.

## Data and acceptance

- Use actual hardware, battery, process, and sampler values. Never invent temperature, power limits, health, or preview values.
- Before release, run `cargo test` and a release build. Quote exact results and warnings.
- Capture all requested pages at 1280×800 logical size / 175% DPI where the display supports it. The capture thread must be per-monitor DPI aware (`SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2)`) before `GetWindowRect`; otherwise it returns the virtualized logical size and the bitmap clips the physical window. Build the bitmap from the physical rect, set its DPI to `GetDpiForWindow`, and capture with `PrintWindow(hwnd, hdc, 2)`. Verify the saved PNG dimensions equal the physical rect and that its corner pixels are the window's own surfaces, never desktop background.
- For icon work, verify with pixels: probe the expected icon region of the saved PNG for pixels that differ from the surrounding surface. Color-contrast unit tests alone cannot show a missing asset. Inspect each screenshot for clipped context, missing Dolby icon, saturated selected fills, heavy titles, question marks, undersized curves, black core blocks, skeleton preview, and misaligned controls. Fix any found issue before reporting completion.
- Back up the default executable before deployment. Do not stop the daemon or UI unless deployment requires it; preserve the prior executable first.
- In reports, separate verified results, claims that were too strong, and unverified items. List changed files, accent mapping, screenshots, prototype comparison, measured FPS/CPU/cold start, executable size/time, and remaining issues.
