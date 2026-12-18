# GogoIsland Technical Design

This document summarizes the production technical design of GogoIsland following the Sprint R05 Rust Native consolidation. For deep-dive specifications, see `docs/architecture/`.

## 1. System Overview

GogoIsland runs as a single native x64 Windows executable (`GogoIsland.exe`) with a clean separation between deterministic core logic, runtime scheduling, Win32 platform bridges, and the retained `Windows.UI.Composition` renderer:

```
Platform Bridges (GSMTC, WASAPI/DXVA2, Tray, Lyrics, Settings)
        │  Win32 custom messages (WM_APP + N)
        ▼
App Controller (src/app.rs, src/app/input.rs)
  ├── Core StateMachine (src/core/state_machine.rs)
  ├── Shell Geometry & Motion Model (src/shell/)
  ├── DeadlineScheduler + NativeTimerState + FrameClock (src/runtime/)
  ├── Widget Registry (src/widgets/)
  └── Windows.UI.Composition Host (src/render/compositor/)
        ├── D3D11 + Direct2D + DirectWrite device & bounded caches
        ├── Retained SpriteVisual / ContainerVisual layer pool
        └── Win32 Settings Dialog (src/ui/settings_window.rs)
```

## 2. Core Invariants

- **Single-Source-of-Truth Geometry**: `src/core/layout.rs` and `src/shell/geometry.rs` compute exact DIP and pixel bounds for Notch and Capsule shapes across all DPI scales (`100%`–`200%`), UI scales (`Small`, `Standard`, `Large`), and multi-monitor negative coordinates.
- **Event-Driven Idle**: `DeadlineScheduler<TaskKey>` aggregates all shell and widget deadlines into a single Win32 `SetTimer`. `NativeTimerState` guarantees `KillTimer` is invoked when no deadline remains (`0` idle timer wakeups).
- **Retained Compositor Shell**: During expand, collapse, and mid-flight reversal, `Windows.UI.Composition` animates visual offsets, scales, opacities, and clip geometry directly on the DWM compositor thread (`0` per-frame CPU shell rasterization).
- **Click-Through & Deferred Region Settle**: `SetWindowRgn` + `WM_NCHITTEST` pass clicks outside the live island contour directly to underlying windows without stealing focus (`WS_EX_NOACTIVATE`). During collapse, region tightening is deferred until the compositor animation settles (`ShellTaskId::CompositorSettle`) to prevent visual clipping.
- **Device-Loss Recovery**: `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET` triggers bounded exponential backoff scheduled via `TaskKey::Shell(ShellTaskId::Recovery)` on the production `DeadlineScheduler`, rebuilding D3D11/D2D/Composition resources automatically without user input.

## 3. Security & Privacy Boundaries

- Zero telemetry, zero crash-upload endpoints, zero microphone permissions.
- Online lyrics fetching (`src/platform/lyrics_bridge.rs`) is disabled by default, requires explicit user opt-in, and cancels in-flight HTTP requests immediately on track change or opt-out.
- All runtime DLL imports are standard Windows OS system libraries (`d3d11.dll`, `d2d1.dll`, `dwrite.dll`, `dwmapi.dll`, `coremessaging.dll`, `user32.dll`, `gdi32.dll`, `winhttp.dll`, etc.).
