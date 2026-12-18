# Resource Lifecycle & Device-Loss Recovery

## Bounded GPU & Memory Caches

All Direct2D, DirectWrite, and `Windows.UI.Composition` resources are strictly bounded and pooled in `src/render/compositor/`:

- **Pooled Retained Visual Layers** (`content.rs`): `SpriteVisual` layers are retained in `layers: HashMap<ElementId, _>` and toggled with `SetIsVisible(true/false)` across expand/collapse cycles instead of being destroyed and recreated.
- **Bounded Surface Cache**: Static icons, pills, and vector glyphs are cached in a bounded `SurfaceCache` (peaking at `40` surfaces under 1,000-cycle stress).
- **Cover Artwork LRU**: Album cover surfaces are capped in a 3-entry `CoverLru` (`peak_cover_lru=3`).
- **Volatile Text Isolation**: Clocks, timers, and HUD counters (`is_volatile_text()`) bypass persistent text caches so ticking values never grow cache memory.
- **Balanced Draw Invariant**: Every `ID2D1DeviceContext::BeginDraw` is paired 1:1 with `EndDraw` (`d2d_begin == d2d_end == 602` in 1,000-cycle stress).

## Device-Loss Recovery (`DXGI_ERROR_DEVICE_REMOVED`)

When a GPU driver reset, display mode switch, or RDP transition triggers `DXGI_ERROR_DEVICE_REMOVED` or `DXGI_ERROR_DEVICE_RESET`:

1. `Host` marks the graphics device lost, tears down stale D3D11/D2D/Composition surfaces cleanly, and attempts an immediate rebuild.
2. If the immediate rebuild fails (e.g., driver still resetting), `Host::next_recovery_delay_ms()` returns a bounded exponential backoff delay.
3. `App` schedules `TaskKey::Shell(ShellTaskId::Recovery)` on the production `DeadlineScheduler<TaskKey>`, armed via `NativeTimerState` onto the single Win32 `WM_TIMER`.
4. When `WM_TIMER` fires, recovery executes automatically **without requiring pointer or keyboard input**, restores the visual tree and animation bindings, and disarms the Win32 timer once presentation succeeds.

## Verified R05 Stress & Idle Numbers

- **1,000-cycle + 500-reversal + 20-artwork-switch stress (`--compositor-stress`)**:
  - Peak / Final Working Set: `34.72 MiB` / `34.72 MiB` (zero drift)
  - Peak / Final Private Commit: `19.93 MiB` / `19.93 MiB`
  - Peak Handles: `328`
  - `d2d_begin == d2d_end == 602`, `rebuilds=0`
- **Idle Timer Test (`--idle-timer-test 10`)**:
  - `idle_deliveries=0`, `idle_empty=0`, `idle_renders=0`, `idle_presents=0`
