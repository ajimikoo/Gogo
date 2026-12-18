# Compositor Visual Parity Report (Sprint R04.2)

## R04.3A correction

The R04.2 AlphaMatchPct column is invalid for silhouette comparisons because the PNGs were already flattened. Its RGB deltas also include a missing offscreen body translation. Use [visual verification](COMPOSITOR_VISUAL_VERIFICATION.md) for the corrected method, live captures at two DPIs, remaining differences and inspection checklist. The older table below is retained for traceability.

## Implemented Modes (Zero Fallbacks)

`rust/src/render/compositor/widgets.rs` and `components.rs` implement all Slint UI modes declaratively using shared Direct2D/DirectWrite primitives:
- Idle Notch & Idle Capsule (mascot eyes, clock, battery)
- Compact Music & Compact Lyrics (artwork, visualizer bars, title/artist, lyric line)
- Expanded Header (mode pill, dot, chevron, clock, pin, settings)
- Expanded Music & Expanded Lyrics (artwork, source badge, multi-session arrows, seek bar, elapsed/duration, 5 playback controls, music volume slider, no-media card)
- Expanded Time / Focus (Timer & Stopwatch sub-tabs, main readout, controls, status badge)
- Expanded Device (output device, battery bar, brightness bar, volume slider & mute)
- Mode Grid (gradient icon tiles, selected/focused borders, checkmarks)
- HUD (Volume / Mute / Brightness) & Keyboard Focus Ring

## Capture Provenance

- Attempted live Windows Graphics Capture (`Direct3D11CaptureFramePool`) first.
- Result in non-interactive shell: `0x80070005 E_ACCESSDENIED` (`You do not have permission to capture the given window`).
- Fallback explicitly labeled in provenance output: `d2d_offscreen_scene_fallback(wgc_error=...)`, using the exact same `build_full_scene` and `paint_*_dc` primitives as live retained surfaces. Offscreen captures are **not** misrepresented as live DWM output.

## Pixel Diff: Slint vs Compositor R04.2 (13 Scenarios, stride 2)

Source: `D:\GogoIsland\build\audit-r04-2\visual_parity_diff.csv`

| Scenario | Dimensions | Alpha Match % | RGB MAE (0–255) | Close (<=12/255) % | Foreground Match (<=16) % |
| --- | --- | ---: | ---: | ---: | ---: |
| `01_idle_notch` | `168x44` | **100.00%** | `4.52` | `98.76%` | `98.76%` |
| `02_idle_capsule` | `148x54` | **100.00%** | `4.07` | `98.25%` | `98.35%` |
| `03_compact_music` | `240x44` | **100.00%** | `12.63` | `92.05%` | `92.16%` |
| `04_expanded_music` | `452x196` | **100.00%** | `18.47` | `83.37%` | `83.69%` |
| `05_expanded_music_lyrics` | `452x258` | **100.00%** | `22.69` | `68.23%` | `68.70%` |
| `06_compact_lyrics` | `340x44` | **100.00%** | `18.43` | `87.57%` | `87.83%` |
| `07_device` | `452x146` | **100.00%** | `22.31` | `47.61%` | `48.04%` |
| `08_multiple_media_sessions` | `452x196` | **100.00%** | `20.87` | `79.98%` | `80.33%` |
| `09_timer` | `452x146` | **100.00%** | `23.39` | `63.61%` | `63.86%` |
| `10_stopwatch` | `452x146` | **100.00%** | `24.80` | `57.32%` | `58.23%` |
| `11_volume_hud` | `292x62` | **100.00%** | `11.86` | `92.44%` | `92.60%` |
| `12_no_media` | `452x146` | **100.00%** | `16.25` | `50.39%` | `50.68%` |
| `extra_mode_grid` | `452x138` | **100.00%** | `28.64` | `58.34%` | `58.45%` |

## Analysis of Remaining Visual Differences

The R04.2 method cannot separate layout errors from antialiasing. The corrected R04.3A evidence above supersedes this analysis.
