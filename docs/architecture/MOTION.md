# Motion & Animation Architecture

## Core Principle

GogoIsland uses **retained compositor-driven animation** (`Windows.UI.Composition`) paired with a deterministic analytical motion model (`ShellMotionModel`) for hit-testing and mid-flight reversal continuity.

## How Transitions Work

1. **State Change**: `App::dispatch` updates `StateMachine` and retargets `ShellMotionModel` with the new target `LayoutMetrics`.
2. **Single Submit**: The compositor backend (`src/render/compositor/mod.rs`) submits keyframe/easing animations to `Windows.UI.Composition` visual properties (`Offset`, `Size`, `Scale`, `Opacity`, clip geometry) in a single render pass.
3. **DWM Execution**: Once submitted, `App` calls `self.frame_clock.suspend()` (resetting `render_pending` per commit `7437d57`). DWM interpolates every frame at the display's native refresh rate (`60 Hz` – `165 Hz+`) with **zero per-frame CPU rasterization** (`app_render_calls=0`, `d2d_begin_draw=0`, `shell_raster_ops=0` in flight).
4. **Interruptible Reversals**: If the user hovers back in or switches modes mid-flight, `ShellMotionModel` samples the live analytical contour at `now()` so the new compositor animation begins smoothly from the exact current position without snapping or teleporting.
5. **Deferred Collapse Region Settle**: On collapse, `SetWindowRgn` is deferred via `ShellTaskId::CompositorSettle` until the collapse animation finishes, preventing visual clipping while keeping transparent corners click-through.
6. **Reduced Motion**: When Windows reduced motion or user `reduced_motion` is enabled, transitions snap immediately with zero animation duration.

## Laguna retargeting

The retained shell samples the analytical track into compositor keyframes at retarget time. The horizontal anchor stays at the canvas midpoint. Width, height, corner and shoulder geometry share the same time origin. See [Laguna verification](LAGUNA.md) for the current measurements. The R05 data below describes an earlier build.

## Verified R05 Motion Metrics (2,048 Transitions, 100 Hz Display)

- **Mean CPU per frame**: `0.117 ms`
- **CPU P50 / P95 / P99 / Max**: `0.000 / 0.015 / 4.133 / 19.489 ms`
- **Input-to-First-Submit P50 / P95 / P99**: `1.612 / 7.374 / 8.929 ms`
- **In-flight shell raster ops**: `0`
