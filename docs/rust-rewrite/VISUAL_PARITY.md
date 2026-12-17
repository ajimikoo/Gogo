# Visual Parity Audit (Sprint R01)

## 1. Baseline & Methodology

- **C++ Visual Baseline**: Commit `a9818f1` (`feat(ui): keep dynamic-width Compact lyrics visible and sharpen DirectWrite text`). Reference PNGs from `D:\GogoIsland\build\selat05-s02-after\` were copied to `D:\GogoIsland\build\audit-r01\cpp\`.
  - *Note*: The existing `D:\GogoIsland\build\GogoIsland.exe` C++ binary was not overwritten or re-run; verified `a9818f1` reference PNGs from `selat05-s02-after/` were used for direct side-by-side comparison.
- **Rust Native Captures**: Generated via `D:\GogoIsland\rust\target\release\GogoIsland.exe --snapshot-dir D:\GogoIsland\build\audit-r01\rust` (11 PNGs: 10 required scenarios + `extra_mode_grid.png`).
- **Side-by-Side Comparisons**: Generated in `D:\GogoIsland\build\audit-r01\comparison\` (`*_compare.png` plus contact sheets `_sheet_1_01_to_05.png` and `_sheet_2_06_to_grid.png`) and visually inspected.

## 2. Scenario-by-Scenario Comparison

| # | Scenario | C++ Reference (`a9818f1`) | Rust Result & Visual Assessment |
| --- | --- | --- | --- |
| 01 | **Idle Notch** | `cpp_notch_idle.png` | **Parity achieved.** Concave top shoulders, pill proportions, and center blue mascot match C++ baseline. |
| 02 | **Idle Capsule** | `cpp_capsule_idle.png` | **Parity achieved.** Floating rounded capsule contour, top gap, and mascot alignment match C++. |
| 03 | **Compact Music** | `cpp_notch_compact_lightbg.png` | **Parity achieved.** Album art, track title, and animated waveform bars align cleanly. Minor font-weight difference (Slint software renderer vs. DirectWrite ClearType bold). |
| 04 | **Expanded Music** | `cpp_notch_expanded_lightbg.png` | **Parity achieved.** Header chrome, artwork + note badge, title/artist, elapsed/remaining (`−M:SS`) seek bar, lyrics toggle, transport controls, and volume button match layout. Music header icon uses Selat-05 coral accent. |
| 05 | **Expanded Music + Lyrics** | `cpp_notch_music_lyrics.png` | **Parity achieved.** Multi-session `<` / `>` arrows, Spotify source badge, 3-line synced lyrics (prev/current/next) with zero clipping or overlap against seek bar, active cyan lyrics ring. |
| 06 | **Compact Lyrics** | `cpp_notch_compact_lyrics_wide.png` | **Parity achieved.** Dynamic-width notch expands smoothly to fit full lyric line without truncation alongside album art and waveform bars. |
| 07 | **Device** | `cpp_notch_device_tab.png` | **Parity achieved + fixed overflow.** Initial capture truncated `Battery: 84% · Charging · Bright...` on the right of the card header. Fixed in `rust/ui/widgets/device/expanded.slint` to compact `Battery 84% ↑ · Brightness 65%` so both battery and brightness remain fully legible while long output device names elide cleanly. |
| 08 | **Multiple Media Sessions** | `cpp_notch_music_multisession.png` | **Parity achieved.** Session arrows (`<` / `>`) appear cleanly flanking the artwork/metadata when 2+ controllable sessions exist. |
| 09 | **Timer** *(Rust-only)* | *No C++ equivalent* | **Matches Selat-05 design system.** Amber Focus accent, Timer/Stopwatch segmented pill switcher, preset badge (`25 min`), bold countdown (`25:00`), `−` / Play / `+` / Reset controls with zero overlap. |
| 10 | **Stopwatch** *(Rust-only)* | *No C++ equivalent* | **Matches Selat-05 design system.** Active Stopwatch pill, tabular `00:14.5` readout, amber Pause ring + Reset icon aligned inside card. |
| + | **Mode Grid** | `cpp_notch_mode_grid.png` | **Parity achieved + Focus tile.** `< All modes` back pill and 3 centered mode tiles (Music, Focus, Device) with active highlight card and green checkmark. |

## 3. Known Minor Visual Differences (Non-Blocking)

- **Text Rasterization**: Slint's CPU software renderer produces slightly lighter anti-aliased strokes than DirectWrite on Windows (`03_compact_music`, `06_compact_lyrics`). Legibility remains crisp at 100% DPI.
- **Drop Shadow**: Rust renders a slightly more visible soft outer shadow halo under the dark pill on white backgrounds (`02_idle_capsule`, `04_expanded_music`, `07_device`).
- **Source Badge Glyph**: In `08_multiple_media_sessions`, the green badge uses the generic/app badge glyph when the simulated session app ID does not match Spotify's exact AUMID string (Spotify badge renders in `05_expanded_music_lyrics`).
