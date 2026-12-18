# Compositor Motion & Input Validation (Sprint R04.2)

## R04.3A update

The proof now checks dynamic starts as well as creations for reduced motion. Its pivot values are still estimates. A separate WGC recording measures the live alpha silhouette of the owned HWND. Reversals at approximately 10%, 25%, 50%, 75% and 90% of the expansion duration all returned to 30 px at 100% DPI. This is time progress, distinct from distance along the easing curve. See [recorded trajectories](COMPOSITOR_VISUAL_VERIFICATION.md) for timing, capture limits and the normal grace-period sequence. The R04.2 figures below cannot establish velocity continuity.

## `--compositor-proof` Summary

Source: `D:\GogoIsland\build\audit-r04-2\compositor_proof.out.txt` (`exit=0`, `compositor_proof=PASS`)

- **DWM display timing**: `refresh_hz = 99.998`, `period_ms = 10.000`, `c_frames_missed = 0`, `c_frames_dropped = 0`.
- **Expand (app frame scheduling suspended)**:
  - `expand_submit`: `shell_raster_ops = 0`, `geometry_recreations = 0`, `set_window_rgn = 1`.
  - `expand_in_flight`: `app_render_calls = 0`, `d2d_begin_draw = 0`, `set_window_rgn = 0`.
  - Geometry: predicted start `(128.6x30.0)` -> mid `(377.0x173.1, anim=true)` -> final `(392.0x182.0)` == expected target `(392.0x182.0)`.
- **Collapse with Deferred Region Shrink**:
  - `collapse_submit`: `set_window_rgn = 0`, `clip_prevented = 1`, `pending_settle_ms = Some(231)`.
  - `collapse_settle_and_flight`: `settled_applied = true`, `deferred_rgn = 1`, `app_render_calls = 0`, `d2d_begin_draw = 0`.
  - Geometry: predicted mid `(201.8x37.5)` -> final `(192.0x30.0)` == target `(192.0x30.0)`.
- **Mid-Flight Reversal Continuity**:
  - Pivot `(362.8x159.8)` -> final `(192.0x30.0)` with **`reversal_retargets = 4`**, `shell_raster_ops = 0`, `geometry_recreations = 0`, `pool_reuses = 34`.
- **Reduced-Motion Snap**: `animation_creations = 0`, `d2d_begin_draw = 0`, `shell_raster_ops = 0`.
- **Device Rebuild Recovery**: `rebuilds = 1`, `d2d_begin_draw = 27 == d2d_end_draw = 27`.
- **Capture Provenance**: `w=480 h=282 bytes=541440 non_zero_alpha=71198 provenance=d2d_offscreen_scene_fallback(wgc_error=You do not have permission to capture the given window. (0x80070005))`.

## Limitations & Provenance Honesty

- Bounds reported above are **analytical predicted bounds** (`Vec3Track`/`Vec2Track`/`ShellAnimTrack`) and **submitted compositor properties**, not pixel-verified live DWM frames.
- Live DWM frame-by-frame pacing/FPS capture and real-monitor visual smoothness testing remain `N/A` in this non-interactive shell.
