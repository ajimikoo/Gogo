# Laguna native implementation and verification

## Ownership and changes

- The old Music, Time and Device page set has been reduced to Music and Pomodoro in the runtime registry and picker. Device state remains available to status indicators and notifications. Settings exposes Apple OLED, Warm Paper, Frost Dark and Frost Light.
- Core layout owns the centered body, symmetric shoulders, breakpoint calculations, transport hit areas and contour. Shell geometry supplies cached DirectWrite measurements for dynamic labels. Compact uses left, centered clock and right regions. The expanded header places date and clock together and uses separate text weights or colors.
- The application projects media, lyrics, timer and device events into retained scenes. Music supports no media, transport, seek, volume and lyrics. Wide lyrics switch to a stacked layout below 650 DIP. The countdown takes priority over charging. A visible countdown receives second boundaries.
- The compositor retains the shell and content layers. The analytical model supplies keyframe samples on a target change and a matching contour for pointer interaction. Reduced motion snaps to the target. Windows Graphics Capture is the source of the release images.
- Changes span src/core, src/shell, src/app.rs, src/app, src/render/compositor, src/platform/device.rs, src/runtime/registry.rs, src/ui and src/widgets. Tests are in tests/laguna.rs, tests/core_tests.rs and module tests. No change to release version or design sources.

## Reference interpretation

The HTML shell includes two 14 DIP notch shoulders. The Indonesian microphone body widths of 172 and 206 therefore produce external widths of 200 and 234. Capsule has no shoulder. Available width leaves 10 DIP per side. At 649 the lyrics panel measures 440 × 302 and at 650 it measures 630 × 214. At 320 the Music shell measures 300 × 208. These are CSS measurements from the local reference. Native breakpoint tests use logical work areas.

## Verification method

Use GOGO_VISIBLE_SNAPSHOTS=1 with the Release executable and --snapshot-dir artifacts/laguna/native. Save stderr to artifacts/laguna/capture.log. Run node tools/laguna-compare.cjs 1 from the repository root at 100% scale. Chrome uses an isolated profile only for the reference. The --reuse option recomputes against existing reference PNGs at the same scale. Comparison aligns the top and midpoint without stretching. The comparison directory contains raw screenshots, element geometry, reference crops, overlays, absolute RGB differences and results.json. These local artifacts are excluded from Git.

Native dimensions come from the layout log. The center check independently finds the two outer dark edges on one interior scanline of the OLED capture. RGB error includes background, font rendering, clock, track position, album art and fixture differences. It cannot certify visual equivalence.

The contour suite covers both shapes, 14 widths from 320 to 3840 and scales of 100, 125, 150, 175 and 200 percent. It checks center rounding within half a physical pixel and clock alignment within one pixel. The interruption test changes targets 120 times at 40 ms intervals, samples seven instants per interval and checks continuity and final width. Other tests cover microphone reversals, timeout renewal, expanded state, timer priority, decision restoration, stale actions, missing artwork and long lyrics.

## Open verification and integration limits

Physical mixed-DPI monitor moves, every device and media provider, frame-by-frame ghosting, GPU utilization and a long idle soak remain unverified. The call examples and power-saver confirmation are fixtures. No call provider or fabricated OS confirmation is installed. Power saving opens Windows settings. Frost surfaces use translucency without a live backdrop blur. The clipped overlay lacks the HTML exterior shadow. Glyphs, artwork, accent extraction, text rasterization and hover feedback still differ. A matching rectangle does not imply a matching image.

## Release evidence at 100% scale

Formatting, locked check, all-target Clippy with warnings denied, 177 regular tests, three separately run hardware tests and build.ps1 -Config Release -Package passed. The archived executable matched the standalone SHA-256. All 29 native snapshots reported WgcLiveWindow. The 20 paired states below use the 1366 DIP browser viewport. MAE is the mean absolute RGB channel difference on a 0–255 scale.

| Case | HTML DIP | Native DIP | Center error px | RGB MAE |
|---|---:|---:|---:|---:|
| 04_expanded_music | 440 × 208 | 440 × 208 | 0 | 45.76 |
| 05_expanded_music_lyrics | 652 × 214 | 652 × 214 | 0 | 40.62 |
| extra_mode_grid | 324 × 156 | 324 × 156 | 0 | 52.72 |
| 09_timer | 462 × 190 | 462 × 190 | 0 | 45.19 |
| 12_no_media | 440 × 208 | 440 × 208 | 0 | 43.78 |
| 01_idle_notch | 176 × 36 | 176 × 36 | 0 | 103.42 |
| 03_compact_music | 218 × 36 | 218 × 36 | 0 | 97.05 |
| mic_live | 200 × 40 | 200 × 40 | 0 | 94.97 |
| mic_muted | 234 × 40 | 234 × 40 | 0 | 91.09 |
| mic_live_again | 200 × 40 | 200 × 40 | 0 | 94.97 |
| caps | 205 × 38 | 205 × 38 | 0 | 100.33 |
| 11_volume_hud | 274 × 38 | 274 × 38 | 0 | 93.48 |
| charging | 244 × 44 | 244 × 44 | 0 | 86.38 |
| bluetooth | 277 × 54 | 277 × 54 | 0 | 85.46 |
| warning | 230 × 44 | 230 × 44 | 0 | 88.87 |
| battery | 374 × 100 | 374 × 100 | 0 | 57.80 |
| saver | 219 × 44 | 219 × 44 | 0 | 101.16 |
| focus_done | 374 × 100 | 374 × 100 | 0 | 60.20 |
| incoming | 308 × 66 | 308 × 66 | 0 | 82.54 |
| connected | 203 × 46 | 203 × 46 | 0 | 100.34 |

The performance probe used two synthetic runs per scenario without warmup. These are short local measurements.

    idle_timer_test=PASS observe_secs=10 idle_deliveries=0 idle_empty=0 idle_renders=0 idle_presents=0 total_arms=50 total_cancels=3 total_deliveries=25 total_empty=1
    compositor_stress=PASS cycles=1000 reversals=500 artwork_switches=20 peak_ws_mib=45.80 peak_commit_mib=18.36 final_ws_mib=45.81 final_commit_mib=18.36 peak_handles=1188 peak_surface_cache=32 peak_cover_lru=3 final_active_layers=7 final_pooled_layers=45 d2d_begin=587 d2d_end=587 rebuilds=0
    synthetic=true attempted=32 valid=32 invalid=0 required=28 without_submit=2 latency_n=30
    display_hz=99.998 period_ms=10.0002 source=dwm_composition_timing dpi_scale=1.00 dwm_timing=true
    overall_cpu_ms: p50=0.000 p90=0.000 p95=0.001 p99=0.642 max=9.054 mean=0.025 (n=1220)
