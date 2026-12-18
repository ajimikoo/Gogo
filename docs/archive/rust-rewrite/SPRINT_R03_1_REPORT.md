# GogoIsland — Sprint R03.1 Report
## Native Composition Hardening, Motion Continuity & Visual Parity

- **Branch**: `feat/rust-rewrite`
- **Pull Request**: `#24` (Draft, `release:skip`) — https://github.com/ajimikoo/GogoIsland/pull/24
- **R03 Audited Baseline**: `bca76927df78c301efeeffda7844eecfb1508f45`
- **Rust Slint Visual Reference**: `c2f6129c1d70faaf7fe8442f52d1b8c1dfde9b5a`
- **Original C++ Reference**: `a9818f1` (preserved untouched)
- **Commits added in R03.1**:
  1. `37dd2bd` — `fix(native): improve shell geometry and edge antialiasing`
  2. `679c5d6` — `feat(native): add retained shared-element motion, Slint parity paint, and bounded recovery`
  3. `0927530` — `test(motion): validate post-interruption renderer outcomes`

---

## 1. Decision & Scope Status

No permanent renderer winner is selected. Slint remains intact and default. No Sprint R04 work, new product widgets, C++ edits, tags, merges, releases, or `VERSION` bumps were performed.

## 2. Summary of Completed Workstreams

- **R03.1-A (Shell Geometry & Edge Antialiasing — `37dd2bd`)**: Added `rust/src/render/native/shell_geom.rs` with a single continuous closed `ID2D1PathGeometry` for Notch concave shoulders/bottom corners, `FillRoundedRectangle` for Capsule, `D2D1_ANTIALIAS_MODE_PER_PRIMITIVE`, reusable `shell_surface`, and zero-alloc `fill_input_region_points` with a `1 px` AA pad so `SetWindowRgn` does not hard-clip antialiased edges.
- **R03.1-B/C (Retained Shared-Element Motion — `679c5d6`)**: Replaced flat positional layer arrays and the blanket `0.15 -> 1.0` `content` container fade with semantic `ElementId` retained matching (`animation.rs`, `paint.rs`), cubic-bezier `(0.22, 1.0, 0.36, 1.0)` shared-element glides for cover/title/header/playback controls, independent `160 ms` reveal for newly entering secondary layers, `motion_gen` ownership, and reduced-motion snap.
- **R03.1-D (Slint R02 Visual Parity — `679c5d6`)**: Updated native Header, Expanded Music/Lyrics, Device, Timer/Stopwatch, Mode Grid, typography, rounded D2D vector icons (`round_stroke` + `fill_triangle`), and rounded cover clipping (`CreateRoundedRectangleGeometry` + `PushLayer`).
- **R03.1-E (Caching & Allocations — `679c5d6`)**: Added cached `Device::round_stroke`, bounded `Device::text_formats` cache (`<= 64`), reusable `shell_surface`, and zero-alloc `region_points: Vec<POINT>`.
- **R03.1-F (Bounded Recovery & Fault Injection — `679c5d6`)**: Added `rust/src/render/native/recovery.rs` (`RecoveryController` + `run_with_recovery<T, E>`), preserving `dirty` and `geometry_dirty` on failed recovery with exponential backoff (`50 ms` to `1600 ms`), `DispatcherGuard` partial-init cleanup, and 3 unit tests covering `DeviceInit`, `SurfaceCreate`, `BeginDraw`, `EndDraw`, and `DeviceRemoved`.
- **R03.1-G (Benchmark Validation — `0927530`)**: Exposed `last_submitted_geometry()` on `OverlayHost` and `Backend`, tracked `pre_interrupt_submissions` and `post_interrupt_submissions` in `app/audit.rs`, required `post_interrupt_submissions > 0` for interrupted scenarios (`M09/M10/M11`), validated final submitted geometry within `<= 1.0 DIP`, kept `M14/M16` valid at 0 submissions, and added `motion_validation_rejects_missing_post_interrupt_submission_and_stale_geometry`.

## 3. Verification Results

| Check | Result | Notes |
|---|---|---|
| `cargo fmt --all` | PASS | Clean formatting |
| `cargo clippy --all-targets --locked -- -D warnings` | PASS | 0 warnings |
| `cargo test --locked` | PASS | 143 passed (92 lib + 48 core + 3 overlay), 1 ignored hardware test |
| `cargo test --locked --lib desktop_rebuild_and_input -- --ignored --nocapture` | PASS | 0.50 s on real desktop hardware |
| `rust/build-comparison.ps1` (release) | PASS | Both `build/rust-slint/GogoIsland.exe` and `build/rust-native/GogoIsland.exe` built and passed `--click-test` |
| `--idle-timer-test 10` (Native & Slint) | PASS | `idle_deliveries=0 idle_empty=0 idle_renders=0 idle_presents=0` on both |
| `--motion-benchmark --runs 30` | PASS (480/480) | 0 invalid across Native R03.1, Slint R03.1, and Baseline R03 Native |
| Native WGC Capture (`--snapshot-dir`, `--record-native`) | BLOCKED (Env) | `0x80070005` (`E_ACCESSDENIED`) on both Baseline R03 Native and R03.1 Native in this session |
| Remote GitHub `Rust CI` | PENDING | Local sandbox blocks `git push` / `gh pr edit` |

## 4. Measured Performance Comparison (100 Hz display, 100% DPI, 30 runs/scenario, `n = 10440` frames)

| Metric | Slint R03.1 | Baseline R03 Native | Native R03.1 | R03.1 Native Target |
|---|---:|---:|---:|---:|
| CPU P50 (ms) | 0.973 | 0.630 | 1.235 | — |
| CPU P95 (ms) | 1.838 | 1.649 | **3.659** | `<= 1.5` (missed) |
| CPU P99 (ms) | 2.358 | 4.838 | **6.756** | `<= 2.5` (missed) |
| CPU Mean (ms) | 0.989 | 0.699 | 1.657 | — |
| First-Submit P50 (ms) | 0.642 | 2.517 | 2.684 | — |
| First-Submit P95 (ms) | 1.979 | 6.895 | **8.618** | `<= 2.5` (missed) |
| First-Submit P99 (ms) | 2.332 | 8.282 | 10.248 | — |
| M01/M03/M11 Presented | 1110 / 1110 / 1080 | 720 / 720 / 660 | **1080 / 1080 / 1020** | Higher frame completeness |
| Working Set (MiB, `--perf-audit`) | 18.21 | 30.61 (R03) | 36.15 | — |
| Private WS (MiB, `--perf-audit`) | 2.81 | 6.32 (R03) | 12.10 | — |
| Private Commit (MiB, `--perf-audit`) | 3.52 | 11.86 (R03) | 20.80 | — |
| `static_extra_renders` / `presents` | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 (met) |

## 5. Honest Assessment & Open Gaps

- **CPU & Memory Regression on Native R03.1**: Native R03.1 **missed** its provisional optimization targets (`CPU P95 3.659 ms` vs `<= 1.5 ms`, `CPU P99 6.756 ms` vs `<= 2.5 ms`, `First-Submit P95 8.618 ms` vs `<= 2.5 ms`) and increased memory vs R03 baseline (`Private WS 12.10 MiB` vs `6.32 MiB`). The primary causes are per-frame `shell_surface` D2D redraws, full scene/layer rebuilds during morphs (`presented` increased from `720` to `1080` on M01/M03), and per-frame `PushLayer` rounded cover clipping plus rounded icon path construction.
- **Display/Visual Capture Limitation**: `Windows.Graphics.Capture` returned `0x80070005` (`E_ACCESSDENIED`) for **both** Baseline R03 Native and R03.1 Native during `--snapshot-dir` and `--record-native`. Native PNGs and side-by-side 3-way comparisons therefore could not be generated automatically in this session; they must be captured in an interactive desktop session with WGC capture access.
- **No Displayed-FPS Claim**: Benchmarks measure CPU/submission timings (`synthetic=true`). Displayed 60/100/120/144 FPS is **not** claimed.
- **Next Recommended Steps before Renderer Decision**:
  1. Cache immutable D2D geometries/layers (icon `ID2D1PathGeometry`, rounded cover mask) instead of rebuilding per frame.
  2. Avoid redrawing `shell_surface` unless contour geometry changes beyond tolerance.
  3. Capture interactive WGC snapshots (`Slint | Native R03 | Native R03.1`) and re-run 30-run `--motion-benchmark`.
  4. Push `feat/rust-rewrite` and confirm GitHub `Rust CI` green.
