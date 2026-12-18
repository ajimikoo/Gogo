# Final Resource Comparison — Sprint R04.3B

## 1. Phase A 18-Checkpoint Memory Profile (Compositor Before vs After, 125% DPI, Release)

Raw CSVs: `build\audit-r04-3b\memory_checkpoints_before.csv` and `memory_checkpoints_after.csv`.

| Checkpoint | Before WS / Commit / DXGI (MiB) | After WS / Commit / DXGI (MiB) | Commit Delta |
|---|---:|---:|---:|
| `01_process_startup` | `11.355 / 2.254 / 0.000` | `11.348 / 2.254 / 0.000` | `0.000 MiB` |
| `04_d3d11_device` | `22.434 / 6.680 / 0.000` | `22.363 / 6.688 / 0.000` | `+0.008 MiB` |
| `08_persistent_animations` | `23.988 / 7.500 / 0.000` | `23.898 / 7.453 / 0.000` | `-0.047 MiB` |
| `09_first_idle` | `35.711 / 14.098 / 6.656` | `35.578 / 14.066 / 6.656` | `-0.032 MiB` |
| `10_first_compact_music` | `48.887 / 27.117 / 11.047` | **`40.219 / 17.375 / 8.363`** | **`-9.742 MiB (-35.9%)`** |
| `15_first_mode_grid` | `50.145 / 28.527 / 11.797` | **`41.535 / 18.828 / 9.113`** | **`-9.699 MiB (-34.0%)`** |
| `16_after_1000_transitions` | `50.586 / 28.898 / 11.859` | **`42.254 / 19.371 / 9.176`** | **`-9.527 MiB (-33.0%)`** |
| `18_after_prolonged_idle` | `50.664 / 28.988 / 11.859` | **`42.418 / 19.758 / 9.176`** | **`-9.230 MiB (-31.8%)`** |
| **Peak across all 18** | `50.723 / 30.023 / 11.859` | **`42.766 / 19.758 / 9.176`** | **`-10.265 MiB (-34.2%)`** |

### Root-Cause Attribution
1. **Eliminated D2D Layer Allocation (`-9.74 MiB` commit, `-2.68 MiB` DXGI)**: Replacing `dc.PushLayer` + `CreateRoundedRectangleGeometry` in `paint_cover_bitmap_dc` with `dc.CreateBitmapBrush` + `dc.FillRoundedRectangle` removed D2D's intermediate layer render-target pool allocation on the very first album cover render.
2. **Bounded Caches & Volatile In-Place Repaint**: `SurfaceCache` capped at `40` entries / `1.5 MiB` (observed `40` entries / `588.2 KiB` after 1,000 transitions vs `72` entries before); `CoverLru` capped at `3`; volatile clocks/timers/readouts repaint in-place without cache churn.
3. **Irreducible Structural Floor**: `04_d3d11_device` (`+4.05 MiB` Radeon D3D11 UMD) + `09_first_idle` (`+6.61 MiB` first `CreateDrawingSurface`/`BeginDraw` + `6.66 MiB` DXGI virtual atlas) + `10_first_compact_music` (`+3.31 MiB` DirectWrite glyph/font cache) establish a **~17.4 MiB private commit / ~40.2 MiB WS** floor independent of widget count. All 5 widgets combined add only **`+1.45 MiB`** commit.

## 2. Target Attainment & Slint vs Compositor Resource Table

| Metric | Target (Compositor) | Rust Slint (R04.3B) | Rust Compositor (R04.3B) | Target Status |
|---|---|---:|---:|---|
| `--perf-audit` Working Set | `<= 35 MiB` | `18.86 MiB` | `31.75 MiB` | **MET** (perf-audit) |
| Prolonged Idle Working Set | `<= 35 MiB` (pref `<= 30`) | `23.75 MiB` (R04.3A 15m) | `42.42 MiB` (18-cp) | **MISSED** (structural floor) |
| Idle Private Commit | `<= 12 MiB` | `3.85 MiB` (`perf-audit`) | `17.14–19.76 MiB` | **MISSED** (structural floor) |
| Stress Private Commit | `<= 18 MiB` | N/A | `20.06 MiB` (`35.02 MiB` WS) | **MISSED** (-4.06 MiB vs R04.3A) |
| Handles (Stress / Idle) | Stable, no leak | `192` (R04.3A 15m) | `325` stress / `330` 18-cp | **STABLE** (`0` GDI, `11` USER) |
| 60s Idle Timer Wakeups | `0` | `0` (`PASS`) | `0` (`PASS`) | **MET** (both) |
| GPU % / Battery mW / 4–8 GB Soak | — | `N/A` | `N/A` | **`N/A`** |
