# GogoIsland — Sprint R04.1: Retained Compositor Architecture Hypothesis

**Status**: Active bounded experiment on `feat/rust-rewrite` (PR `#24`, Draft, `release:skip`)  
**Baseline**: R04 audited commit `377aff2cef1f9f23be144f03c8be05afcaebcd50`  
**Isolated Backend Flag**: `--renderer compositor` (executable: `build/rust-compositor/GogoIsland.exe` with `renderer.txt = compositor`)

## 1. Problem Statement (From R04 Profiling)

R04 profiling (`build/audit-r04/profiling/native_r04_profile_after.csv`) proved that two per-frame CPU/kernel operations account for **82.6%** of Rust Native R04's profiled component cost:

1. `region_apply` (`SetWindowRgn` called on every morph frame): **43.4%** (`0.845 ms` mean, `1.459 ms` P95).
2. `shell_paint` (Direct2D `BeginDraw`/`EndDraw` on a full-canvas `CompositionDrawingSurface` every morph frame): **39.2%** (`0.697 ms` mean, `1.227 ms` P95, isolated `208–264 ms` DWM/GPU stall).

Additionally, repeated surface creation/reclamation under 512-transition burst stress caused Native R04 to peak at `99.5–136.8 MiB` Private Commit and `3,597–3,625` handles (versus Slint's `6.96–7.83 MiB` and `173–179` handles).

## 2. Experiment Hypothesis

If the island shell and shared content elements are constructed as **retained `Windows.UI.Composition` visuals** whose intermediate geometry is driven by **compositor-owned `ExpressionAnimation`s** bound to a shared `CompositionPropertySet`, and HWND input regions are updated **only at state-transition boundaries** (1× per transition instead of 25–35× per transition), then:

- Per-frame Direct2D shell rasterization (`BeginDraw`/`EndDraw`) during expansion/collapse drops to **0**.
- Per-frame `SetWindowRgn` calls during steady intermediate animation drop to **0** (1× at transition boundary).
- Application-side per-frame animation scheduling (`ShellTaskId::Frame` ticks) during static-content expansion/collapse drops to **0** (compositor animates independently on DWM).
- Total application CPU work per completed transition drops materially below both Rust Native R04 and Rust Slint R04, while stabilizing handle and memory growth under stress.

## 3. Architectural Design

### 3.1 Retained Island Shell Geometry (Zero Per-Frame Rasterization)
- **Central Body**: A single GPU `ShapeVisual` containing a `CompositionSpriteShape` backed by a `CompositionRoundedRectangleGeometry` and `CompositionColorBrush` (`#030305`, or `#000000` in high contrast).
  - For **Notch** (`top_gap == 0`): `Offset.Y = -R`, `Size.Y = H + R`, clipped at `y = 0` by the root container (`TopInset = 0`), yielding a sharp top edge flush with the screen edge and smoothly animating GPU-antialiased bottom corners (`CornerRadius = (R, R)`) with zero seams or mask stretching.
  - For **Capsule** (`top_gap > 0`): `Offset.Y = Y`, `Size.Y = H`, `CornerRadius = (R, R)` on all four corners.
- **Concave Notch Shoulders**: Two retained `SpriteVisual`s (`left_shoulder`, `right_shoulder`) backed by two DPI-cached supersampled concave quarter-arc `CompositionDrawingSurface`s rasterized **once** at init / DPI / theme change (never during animation). Their `Offset`, `Size`, and `Opacity` are driven by persistent `ExpressionAnimation`s bound to `motion.X`, `motion.W`, `motion.S`, and `motion.Notch`.
- **Content Clip**: `InsetClip` on the content `ContainerVisual`, with `LeftInset`, `RightInset`, `TopInset`, and `BottomInset` driven continuously by persistent `ExpressionAnimation`s bound to `motion.X`, `motion.Y`, `motion.W`, `motion.H`.

### 3.2 Compositor-Owned vs CPU-Owned Split
- **Compositor-Owned (GPU/DWM)**:
  - `motion` `CompositionPropertySet` scalars (`X`, `Y`, `W`, `H`, `R`, `S`, `Notch`, `Expand`) animated once per transition via `ScalarKeyFrameAnimation` (cubic-bezier `(0.22, 1.0, 0.36, 1.0)`, `300 ms` expand / `240 ms` collapse / `220 ms` width adapt).
  - Shell body `Offset`, `Size`, `CornerRadius`; left/right shoulder `Offset`, `Size`, `Opacity`; content `InsetClip` insets.
  - Shared-element `Cover` `Offset` & `Size`; `TrackTitle` `Offset`; `TrackArtist`, `Header`, `Controls`, `Progress` `Offset` & `Opacity` reveal.
- **CPU-Owned (Event-Driven Only)**:
  - State machine transitions, layout target computation, analytical mid-flight retargeting (`eval_ease_out`), one-time D2D/DWrite surface paint when text/artwork/DPI/theme changes, and boundary-only `SetWindowRgn` updates.

### 3.3 Input Transparency Strategy (R04.1-E)
- **Boundary-Only Region Updates**: Update `SetWindowRgn(..., false)` **once** when a visual state boundary changes (settled Idle/Compact, Expand start → Expanded target, Collapse start → Compact/Idle target, DPI change).
- **Zero Per-Frame Region Rebuilds**: No `SetWindowRgn` during intermediate animation frames.
- **Collapse Reversal**: Setting the collapse boundary region to the Compact/Idle contour immediately restores cross-process click-through over the vacated expanded area while keeping the compact island responsive to pointer re-entry for instant reversal.

### 3.4 Falsification Criteria
If this architecture fails to eliminate per-frame shell rasterization, introduces visual seams/clipping/input regressions, fails to control handle/memory growth under 512-cycle stress, or fails to deliver a material advantage over Slint, the experiment will transparently report a negative result and recommend **Outcome B** or **Outcome C**.
