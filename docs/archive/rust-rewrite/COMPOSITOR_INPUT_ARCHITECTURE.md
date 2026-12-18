# GogoIsland — Compositor Input Architecture (Sprint R04.1)

## R04.3A input evidence

The current host uses a polygon following the concave shoulders and rounded body. Enclosure now considers corner radii, with a conservative rectangular union for mixed changes. Unit tests cover equal bounds with unequal radii, symmetric shoulder points, expansion, reversal, deferred collapse and reduced-motion settlement.

In a Visual Studio developer shell, compile `rust/tests/receiver.cpp` with `cl /std:c++20 /EHsc receiver.cpp user32.lib`. Launch receiver.exe with the absolute compositor executable path on a dedicated interactive desktop. This opt-in test moves the cursor briefly. It validates the child HWND and the window under each click before SendInput, restores the cursor and requires a pause state change. The receiver is a separate native process immediately behind the island. The first click is in the transparent lower-left corner. The second targets the play control.

Both 100% and 125% passed with exactly one receiver click and overlay exit 0. See delivery/receiver.log and delivery/scale125/receiver.log. These are settled, reduced-motion results. During expansion the destination region can precede the visual. During collapse a pending shrink can still cover invisible space. [WM_NCHITTEST](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-nchittest) documents the same-thread scope of HTTRANSPARENT. Cross-process click-through during motion remains unverified. The following R04.1 implementation details are historical.

> **Backend**: `--renderer compositor` (`rust/src/render/compositor/mod.rs`)  
> **Status**: Experimental proof-of-concept (Sprint R04.1).

## 1. Separation of Visual Contour vs. Cross-Process Input Region

The experimental compositor backend strictly decouples:

1. **Visual shell contour (GPU-driven, zero CPU rasterization during motion)**:
   - `ShapeVisual` + `CompositionRoundedRectangleGeometry` bound via persistent `ExpressionAnimation`s to a shared `CompositionPropertySet` (`X`, `Y`, `W`, `H`, `R`, `S`, `Notch`, `Expand`, `CanvasW`, `CanvasH`).
   - Two DPI/theme-cached supersampled concave shoulder `SpriteVisual`s (`32 × dpi` px, bilinear downscale between `10 DIP` resting and `16 DIP` expanded).
   - `InsetClip` bound via `ExpressionAnimation`s to the animated shell bounds so retained content visuals never bleed outside the shell.
2. **Cross-process Win32 input routing (boundary-only `SetWindowRgn`)**:
   - Uses `CreateRoundRectRgn` + `SetWindowRgn(hwnd, Some(hrgn), false)` (`bRedraw = false` to avoid GDI repaint flicker).
   - Applied **only when `BoundaryRegionKey` changes at state-transition boundaries** — `1×` per expand or collapse submit, **`0×` during intermediate animation frames**.
   - On **collapse**, the target compact region is applied immediately on submit so the vacated expanded screen area immediately becomes click-through for underlying apps while the compact pill remains hover-reversible.
   - Deduplicated via `BoundaryRegionKey { x, y, w, h, r, s }`.

## 2. Verified Counter Proof (`--compositor-proof`)

From `build/audit-r04-1/compositor/compositor_proof.txt` (release binary):

| Phase | `app_render_calls` | `d2d_begin_draw` | `shell_raster_ops` | `geometry_recreations` | `set_window_rgn` | `animation_creations` |
|---|---:|---:|---:|---:|---:|---:|
| `init_compact` | 2 | 3 | 2 | 1 | 2 | 21 |
| `expand_submit` | 1 | 18 | **0** | **0** | **1** | 29 |
| `expand_in_flight` (100–300 ms) | **0** | **0** | **0** | **0** | **0** | **0** |
| `collapse_submit` | 1 | 1 | **0** | **0** | **1** | 13 |
| `collapse_in_flight` (80–260 ms) | **0** | **0** | **0** | **0** | **0** | **0** |
| `mid_flight_reversal` | 2 | 19 | **0** | **0** | 2 | 42 |
| `reduced_motion_snap` | 1 | 18 | **0** | **0** | 1 | **0** |

## 3. Known Limitations

- The rounded-rect boundary region approximates concave Notch shoulders slightly conservatively (~10–16 DIP at the top corners). Full pixel-exact hit testing remains handled in-process on hover/click events (`point_in_surface_contour`).
- Because the compositor host uses `SetWindowRgn` only at state boundaries, during the ~240 ms expand animation a user clicking in the destination corner before the visual arrives hits the overlay rather than the underlying window. Collapse click-through depends on the applied region and settlement.

---

## Sprint R04.3B In-Motion Cross-Process Click-Through Update

- Extended ust/src/app/input.rs (GOGO_RECEIVER_MOTION=1) and ust/tests/receiver.cpp (--motion) to probe mid-expand outside/shoulder/inside, mid-collapse vacated region, post-settle vacated region, and foreground focus preservation.
- Sandbox verification (uild\audit-r04-3b\receiver_settled.out, eceiver_motion.out):
  - WindowFromPoint confirmed control == island, corner == receiver, acated_during_collapse_is_island=1 (confirms intentional ~231 ms deferred SetWindowRgn hold during collapse to prevent visual clipping), and 
o_focus_steal=1.
  - Synthetic SendInput/SetCursorPos injection is blocked by UIPI in the sandbox (clicks=0); run .\build\audit-r04-3b\receiver.exe D:\GogoIsland\build\rust-compositor\GogoIsland.exe --motion from an interactive desktop session to verify live OS click delivery.
