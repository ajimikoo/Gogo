# GogoIsland — Sprint R04.1 Report
# Final Native Compositor Experiment

> **Branch**: `feat/rust-rewrite` | **PR**: `#24` (Draft, `release:skip`) | **Date**: 2026-12-17  
> **Decision Status**: `ADR-001` remains `Proposed`. Default renderer remains unchanged.

## 1. Outcome Summary: **Outcome B — Keep Slint as Leading Production Candidate; Preserve Compositor R04.1 as Proven Reference**

Sprint R04.1 cleanly proved that a retained GPU-driven `ShapeVisual` + `ExpressionAnimation` shell with boundary-only `SetWindowRgn` **eliminates per-frame shell rasterization (`0`) and cuts total CPU work per Music transition by 5.35× vs. Slint and 6.10× vs. Native R04**.

However, for GogoIsland's target audience (4–8 GB RAM, integrated-GPU, battery-powered student laptops), **Rust + Slint Software Renderer remains the stronger balanced production candidate** because it uses **3.2× less idle Private Commit (`4.25 MiB` vs `13.81 MiB`)**, **4.9× less `--perf-audit` Private Commit (`3.50 MiB` vs `17.26 MiB`)**, **7.1× faster input-to-first-submit P50 (`0.398 ms` vs `2.811 ms`)**, and maintains full declarative widget parity across all modes.

## 2. Commits Landed in Sprint R04.1

- `81e5262` — `docs(experiment): define compositor-driven architecture hypothesis`
- `4fd2816` — `feat(compositor): add retained GPU shell and atomic operation counters`
- `8af8e30` — `feat(compositor): add retained shared-element content scene`
- `11e48cf` — `feat(compositor): add compositor backend host with boundary-only input regions`
- `bed7d33` — `feat(compositor): integrate zero-frame-tick scheduling and compositor-proof mode`
- (Docs commit follows)

## 3. Verification Gates

| Check | Status |
|---|---|
| `cargo clippy --all-targets --locked -- -D warnings` | **PASS** (0 warnings) |
| `cargo fmt --all -- --check` | **PASS** |
| `cargo test --locked` | **PASS** (99 lib + 48 core + 5 overlay = **152 passed, 0 failed**) |
| `build\rust-slint\GogoIsland.exe --click-test` | **PASS** (`overlay clicks passed`) |
| `build\rust-native\GogoIsland.exe --click-test` | **PASS** (`overlay clicks passed`) |
| `build\rust-compositor\GogoIsland.exe --click-test` | **PASS** (`overlay clicks passed`) |
| `build\rust-compositor\GogoIsland.exe --compositor-proof` | **PASS** (`compositor_proof=PASS`, `expand_in_flight` & `collapse_in_flight` all zero) |
| `--idle-timer-test 5` (`slint`, `native`, `compositor`) | **PASS** (`idle_deliveries=0` on all 3; Compositor reduced arms `117 → 22`) |
| 3-batch counterbalanced benchmark (`4,320` total transitions) | **PASS** (`1,440/1,440` valid per backend, `0` invalid) |
| C++ baseline (`build\GogoIsland.exe`) untouched | **PASS** (`759,808 B`, SHA256 `55957AA6...3631`) |

## 4. Corrected R04 Matrix Totals & R04.1 Provisional Comparison

R04 totals were independently recalculated and corrected from the previously mis-summed values (`6.82 / 8.99 / 6.63`):
- **C++ Baseline (`a9818f1`)**: **`6.745`**
- **Rust Slint (R04)**: **`8.960`**
- **Rust Native (R04)**: **`6.535`**
- **Rust Compositor (R04.1, experimental)**: **`7.925`** (**+1.390 vs. Native R04**, **-1.035 vs. Slint R04**)

## 5. Key Trade-Offs & Next Recommended Step

- **Win**: Compositor R04.1 proves GPU-driven shell motion works cleanly on Windows 11 with zero recurring shell rasterization and dramatically lower total transition CPU (`3.021 ms` vs `16.175 ms` Slint).
- **Gap**: New Direct2D text/glyph surfaces created on state expansion hurt first-submit latency (`2.811 ms` vs `0.398 ms`), and the Direct3D11/Direct2D/DirectComposition runtime adds `~9.6 MiB` baseline private commit over Slint.
- **Recommended Owner Verification**: Run all 4 executables (`build\GogoIsland.exe`, `build\rust-slint\GogoIsland.exe`, `build\rust-native\GogoIsland.exe`, `build\rust-compositor\GogoIsland.exe`) interactively on your target laptop to visually verify live 60/100 Hz motion feel and battery draw before approving `ADR-001`.
