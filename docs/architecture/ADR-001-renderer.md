# ADR-001: Permanent Rendering Architecture Selection

- **Status**: **ACCEPTED** (Project Owner Decision — Sprint R05)
- **Date**: 2026-12-18
- **Branch / PR**: `feat/rust-rewrite` / PR `#24`
- **Selected Production Stack**:
  - **Language**: Rust (2021 edition)
  - **Platform**: Native Windows 10/11 (x64)
  - **Window Management**: Win32 (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE`)
  - **Renderer**: `Windows.UI.Composition` (retained visual tree, formerly `--renderer compositor`, Sprint R04.3B)
  - **Graphics**: Direct3D 11, Direct2D, DirectWrite
  - **Motion**: Retained compositor-driven animations (`CompositionPropertySet` + persistent `ExpressionAnimation`s + reusable `ScalarKeyFrameAnimation` / `Vector2KeyFrameAnimation` templates)
  - **Windows Bindings**: `windows-rs`
  - **Visual Identity**: Laguna (Apple macOS and iOS inspired)
- **Superseded & Removed Implementations**:
  - Legacy C++20 Win32/Direct2D/C++/WinRT application (`src/`, `CMakeLists.txt`)
  - Experimental Rust Slint software renderer (`--renderer slint`)
  - Experimental legacy Rust Native raster-per-frame renderer (`--renderer native`, Sprint R04)

## 1. Context

GogoIsland is a lightweight, native Windows Dynamic Island desktop application targeting students and university students. Across Sprints R01–R04.3B, three candidate architectures were built and benchmarked head-to-head: the legacy C++20 baseline (`a9818f1`), Rust + Slint Software Renderer (`--renderer slint`), and Rust + Native Windows Composition (`--renderer compositor`, superseding the earlier `--renderer native` raster-per-frame prototype).

## 2. Historical Evaluation Results (Preserved Honestly)

Sprint R04.3B completed the final comparative audit (preserved in Git history at commit `1cb9858`: `SPRINT_R04_3B_REPORT.md`, `FINAL_RENDERER_EVALUATION.md`, `FINAL_RESOURCE_COMPARISON.md`, `RENDERER_DECISION_MATRIX.md`). Native Compositor did **not** win every quantitative category; those trade-offs are recorded faithfully below:

| Category | Rust Slint (R04.3B) | Rust Native Compositor (R04.3B) | Summary |
| --- | ---: | ---: | --- |
| Active animation CPU/frame (mean, 60 Hz) | `0.600–0.848 ms` | `0.082–0.181 ms` | **Compositor 3.3x–8.7x lower**; `0` per-frame shell rasterization |
| Input-to-first-submit latency (P50 / P95) | `0.388–0.539 / 1.156–1.733 ms` | `0.747–1.474 / 2.502–8.009 ms` | **Slint lower** first-submit latency |
| `--perf-audit` Working Set / Private Commit | `18.86 / 3.85 MiB` | `31.75 / 17.14 MiB` | **Slint 4.45x lower** private commit |
| Prolonged idle commit (18-checkpoint) | `~3.80 MiB` (R04.3A 15m) | `19.76 MiB` (`9.18 MiB` DXGI VRAM) | **Slint ~5.1x lower** (~86% of Compositor commit is structural D3D11/D2D/DWrite/Composition stack floor) |
| Idle timer wakeups (60s `--idle-timer-test`) | `0` (`PASS`) | `0` (`PASS`) | **Tie** (Compositor uses 4.6x fewer active-transition timer arms) |
| Weighted Matrix (R04.3B baseline weights) | `8.645` | `7.755` | R04.3B technical report recommended Outcome A (Slint) |

## 3. Decision & Rationale

After reviewing the R04.3B evidence, the project owner formally **accepted Rust Native Windows Composition (`R04.3B` compositor architecture)** as the sole permanent production implementation for GogoIsland, overriding the provisional Slint recommendation.

The accepted rationale is:

1. **Native Compositor-Driven Motion**: Retained `Windows.UI.Composition` animations run independently on DWM's compositor thread with zero per-frame shell rasterization, zero animation object allocations after warmup, and 3.3x–8.7x lower active CPU cost—matching the permanent product goal of smooth, natural Apple-inspired motion.
2. **Long-Term Visual Flexibility**: Direct access to `Windows.UI.Composition`, Direct2D, and DirectWrite unlocks native Windows visual primitives, exact Laguna contour geometry, shared-element transitions, and future high-refresh-rate / desktop-composited effects without software-renderer ceilings.
3. **Native Windows Integration**: Pure `windows-rs` integration with Win32, WinRT GSMTC, WASAPI, DPI Per-Monitor V2, and DWM without an embedded third-party UI runtime (no Slint, no WebView, no Electron, no Qt, no .NET).
4. **Explicit Trade-Off Acceptance**: The project owner explicitly accepts the higher engineering complexity of COM/D3D11/D2D/Composition resource lifecycle management and the current structural memory floor (~17–20 MiB private commit vs ~4 MiB for Slint) in exchange for native compositor motion and long-term visual capability.

## 4. Consequences

1. **Single Production Codebase**: Rust Native Compositor is promoted to the repository root (`D:\GogoIsland\`) as the sole production application.
2. **Removal of Superseded Implementations**: Legacy C++20 sources, Slint UI files and dependencies, legacy R04 `--renderer native` code, and `--renderer` / `renderer.txt` selection infrastructure are removed in Sprint R05.
3. **Widget Architecture Boundary**: Future widgets (targeting 20–30 student productivity widgets) build against declarative scene/component primitives (`src/renderer/`, `src/components/`, `src/widgets/`) without directly initializing D3D11 or managing raw COM lifecycles.
4. **Rollback Reference**: Pre-migration C++20 and multi-renderer history remains preserved in Git history (baseline commit `7437d57`, release tag `v0.2.0`).
