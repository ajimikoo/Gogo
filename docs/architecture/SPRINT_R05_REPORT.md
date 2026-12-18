# Sprint R05 Verification Report — Rust Native Foundation & Full Migration

- **Branch**: `feat/rust-rewrite`
- **Pull Request**: https://github.com/ajimikoo/GogoIsland/pull/24 (Draft, `release:skip`)
- **Pre-R05 Baseline**: `7437d579afcc99129dfe488a77fbcd051637313a` (R04.3B)
- **Production Rollback Reference**: `v0.2.0` (`origin/main` `68da5d355d1cd99585734cf6dbd87ffb07c3feae`)
- **Accepted Architecture**: Rust (Edition 2021) + Win32 + `Windows.UI.Composition` + D3D11 + Direct2D + DirectWrite + `windows-rs` (ADR-001)

## 1. Before vs. After Migration Metrics

| Metric | Before R05 (R04.3B Dual/Slint) | After R05 (Rust Native Only) | Delta |
| --- | --- | --- | --- |
| Direct Cargo dependencies | 5 (`slint`, `windows`, `windows-numerics`, `serde`, `serde_json`) | 4 (`windows`, `windows-numerics`, `serde`, `serde_json`) | -1 (`slint` removed) |
| Build dependencies | 1 (`slint-build`) | 0 (direct Windows SDK `rc.exe`) | -1 |
| Total unique crates (`cargo tree`) | 304 | 32 | **-89.5%** |
| Release `GogoIsland.exe` size | 6,346,752 bytes (6.05 MiB) | **806,400 bytes (0.77 MiB)** | **-87.3%** |
| Portable `GogoIsland.zip` size | N/A (C++20 baseline ~0.4 MiB) | **464,848 bytes (0.44 MiB)** | Compact single-ZIP |
| Clean Release LTO build time | ~3m 11s+ (with Slint) | **1m 42s (102.55s)** | **-46.5%** |
| Motion benchmark mean CPU/frame (2,048 tx) | 0.181 ms | **0.117 ms** | **-35.4%** |
| Motion benchmark CPU P95 / P99 / Max | 0.886 / 5.666 / 61.160 ms | **0.015 / 4.133 / 19.489 ms** | Major tail reduction |
| Input-to-First-Submit P50 / P95 / P99 | 1.474 / 8.009 / 10.113 ms | **1.612 / 7.374 / 8.929 ms** | P95/P99 improved |
| `--perf-audit` Working Set / Private Commit | 31.75 MiB / 17.14 MiB | **31.57 MiB / 17.50 MiB** (Private WS 8.30 MiB) | Stable |
| `--compositor-stress` Peak WS / Commit / Handles | 35.02 MiB / 20.06 MiB / 325 | **34.72 MiB / 19.93 MiB / 328** (`rebuilds=0`, `d2d=602/602`) | Stable, zero leak |
| `--idle-timer-test 10` idle deliveries / renders | 0 / 0 | **0 / 0** (`PASS`) | Zero idle CPU |

## 2. Automated Test & Diagnostic Results

| Suite / Check | Result | Exit Code | Notes |
| --- | --- | --- | --- |
| `cargo fmt --all -- --check` | PASS | 0 | Zero formatting diffs |
| `cargo check --locked` | PASS | 0 | Clean compile at repo root |
| `cargo clippy --all-targets --locked -- -D warnings` | PASS | 0 | 0 warnings across lib, bin, tests, examples |
| `cargo test --locked` | **150 passed, 0 failed, 2 ignored** | 0 | 95 lib + 51 `core_tests` + 4 `overlay` |
| `cargo test --locked --lib -- --ignored --test-threads=1` | **2 passed, 0 failed** | 0 | `recover_via_production_event_loop` + `recover_without_input` |
| `node --test .github/scripts/pr-version.test.mjs` | **3 passed, 0 failed** | 0 | Verified `VERSION` + `Cargo.toml` + `Cargo.lock` + `CHANGELOG.md` sync |
| `.\build\GogoIsland.exe --click-test` | PASS | 0 | `overlay clicks passed` |
| `.\build\GogoIsland.exe --compositor-proof` | PASS | 0 | `expand_in_flight: d2d=0, shell_raster_ops=0`; recovery `24/24` |
| `.\build\GogoIsland.exe --compositor-stress` | PASS | 0 | 1,000 cycles, 500 reversals, 20 artwork switches, `rebuilds=0` |
| `.\build\GogoIsland.exe --idle-timer-test 10` | PASS | 0 | `idle_deliveries=0`, `idle_renders=0`, `idle_presents=0` |
| `.\build\GogoIsland.exe --perf-audit` | PASS | 0 | `static_extra_renders=0`, `artwork_cache_hits=39` |
| `.\build\GogoIsland.exe --snapshot-dir` | PASS | 0 | 13 PNG snapshots generated |
| `.\build\GogoIsland.exe --motion-benchmark --runs 128` | PASS | 0 | 2,048/2,048 valid transitions |
| `examples/click_receiver` (static & `--motion`) | **BLOCKED (UIPI)** | 2 | `WindowFromPoint` verified; `SetCursorPos`/`SendInput` blocked in sandboxed PowerShell (`clicks=0` explicitly reported as `STATUS=BLOCKED`, never false PASS) |

## 3. Binary & Packaging Verification

- `build/GogoIsland.exe`: `806,400` bytes (`0.77 MiB`), SHA-256 `AF4C2CA081F8E61F26245759807D3C518184349F681BCEF305A10A535D497B53`
- `build/GogoIsland.zip`: `464,848` bytes (`0.44 MiB`), SHA-256 `2EBEA0BB7E387224F5B5AACBE3187220655C7CDCA0FCCED82283D73B399666DE`
- PE DLL imports verified via `dumpbin /dependents`: 100% standard Windows OS libraries (`d3d11.dll`, `d2d1.dll`, `dwrite.dll`, `dwmapi.dll`, `coremessaging.dll`, `user32.dll`, `gdi32.dll`, `winhttp.dll`, `VCRUNTIME140.dll`, etc.).
- Extracted `GogoIsland.zip` launched independently outside the source tree (`--click-test` exit 0).
- `tools/release.ps1` verified for `version`, `prepare-version -DryRun`, `package-portable`, and `validate-release`.
