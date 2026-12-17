# GogoIsland Rust Architecture (Sprint R01)

## 1. Architectural Overview & Dependency Boundaries

GogoIsland uses a strict layered architecture inside `rust/src/` with zero async runtime (no Tokio) and zero WebView:

| Layer | Module(s) | Responsibility | Allowed Dependencies |
| --- | --- | --- | --- |
| **Core** | `core/` | Pure-Rust domain state (`AppState`), state machine (`StateMachine`), geometry SSoT (`OverlayGeometry`), spring physics (`ShellMotionModel`), i18n, lyrics parser, color extraction. | `std` only (no Win32, no Slint) |
| **Runtime** | `runtime/` | `WidgetLifecycle`, `PRODUCTION_WIDGETS` registry, `DeadlineScheduler`, atomic `metrics`, event types. | `std`, `core` |
| **Widgets** | `widgets/` | `IslandWidget` trait, `BuiltInWidgets`, feature modules (`music/`, `time/`, `device/`) owning lifecycle, layout spec, and schedule requests. | `core`, `runtime` |
| **Shell** | `shell/` | Geometry helpers, unified hit-testing/focus/slider interaction (`interaction.rs`), navigation, motion re-exports. | `core`, `runtime` |
| **Platform & Services** | `platform/`, `services/` | Windows OS bridges (`windows` 0.101) and `ServiceBundle` lifecycle/shutdown owner. | `core`, `windows` |
| **UI** | `ui/` & `rust/ui/*.slint` | Slint software renderer (`MinimalSoftwareWindow`), DIBSection layered host (`OverlayHost`), `ViewModel`, PNG snapshot encoder. | `core`, `runtime`, `slint`, `windows` |
| **App Orchestration** | `app.rs`, `app/` | `AppController` wiring Win32 message loop, `DeadlineScheduler`, `ServiceBundle`, `BuiltInWidgets`, `OverlayHost`, and `--click-test` / `--snapshot-dir` / `--perf-audit`. | All layers |

## 2. Single Source of Truth (SSoT) for Geometry & Interaction

- `core::layout::compute_geometry*` computes `OverlayGeometry` (surface bounds, pill contour, header controls, music/time/device hit rects, seek/volume slider tracks, lyrics bounds, and `interactive_controls` focus order).
- `app/input.rs` has **no** hardcoded coordinate tables. Pointer hit-testing uses `hit_test_local_dip_with`, slider drags use `shell::interaction::slider_event`, keyboard `Tab` navigation uses `shell::interaction::step_focus`, and `--click-test` (`probe()`) targets centers computed directly from `OverlayGeometry`.
- `ui/view_model.rs` projects `OverlayGeometry` rects (`UiRect`) into `ui/island.slint` (`UiLayout`), binding visual controls directly to the same coordinates used for input.

## 3. Unified Scheduler (`DeadlineScheduler`)

- `runtime::scheduler::DeadlineScheduler` consolidates periodic and one-shot tasks (`FRAME`, `GUARD`, `PLAYBACK`, `WATCH`, `CLOCK`, `LYRIC`, `DEADLINE`) behind a single Win32 `SCHEDULER_TIMER`.
- `BuiltInWidgets::collect_schedule` lets each widget declare its next required wakeup (e.g., running Timer/Stopwatch ticks, playing media progress).
- When `WM_TIMER` fires for `SCHEDULER_TIMER`, `app/input.rs` calls `scheduler.take_due(now)`, dispatches due tasks, and rearms `SetTimer` to `scheduler.next_deadline()`. When idle and settled, no animation timer is armed.
- Note on Win32 `SetTimer`: `SetTimer` is coarse-grained (typically ~15.6 ms system timer resolution) and is **not** a guaranteed 60/120 Hz vsync clock.

## 4. Event-Driven Platform Services & Ownership (`ServiceBundle`)

`services::ServiceBundle` owns all background worker handles (`MediaBridge`, `DeviceBridge`, `LyricsBridge`, `TrayManager`) and guarantees deterministic `shutdown()` + thread join on `Drop`:

- **GSMTC (`platform/gsmtc.rs`)**: Registers WinRT media session/property callbacks and uses adaptive fallback polling (400 ms if event registration fails, 3 s active with events, 15 s idle with events). Unhooks handlers cleanly on stop.
- **Audio & Power (`platform/device.rs`)**: Registers WASAPI `IMMNotificationClient` and `IAudioEndpointVolumeCallback` via `windows-core` `implement_decl!`. Fallback polling is relaxed when callbacks are active (60 s endpoint rebind vs. 5 s without callbacks; 10 s power/brightness fallback when DDC/CI brightness is supported, 30 s otherwise). `app.rs` also registers `RegisterPowerSettingNotification` for 3 power GUIDs (`ACDC`, `BATTERY_PERCENTAGE`, `POWER_SAVING`).
- **Lyrics (`platform/lyrics_bridge.rs`)**: Reads local `.lrc` files first; only performs HTTPS lookup (`lrclib.net`) when the user explicitly opts in. Pending requests are cancelled immediately on consent revocation or track change.
- **Settings (`platform/settings_store.rs`)**: Versioned JSON schema with safe fallback on malformed or future-version files.

## 5. Rendering Pipeline

- `ui/slint_platform.rs` creates a `MinimalSoftwareWindow` with `RepaintBufferType::ReusedBuffer`.
- `ui/overlay.rs` implements `BgraPremultipliedPixel: slint::platform::software_renderer::TargetPixel` and renders directly into the Win32 `DIBSection` pixel slice.
- `UiState` diffing separates geometry, content, labels, mode grid, and artwork updates; decoded album art is cached in a 4-entry LRU `slint::Image` cache.
- Empty damaged regions skip `UpdateLayeredWindow`. When a change occurs, `UpdateLayeredWindow` presents the entire fixed-canvas layered surface (standard Win32 layered window behavior).

## 6. `unsafe` Invariants & Safety Boundaries

All `unsafe` code is isolated to `platform/` and `ui/overlay.rs` (Win32 FFI, COM/WinRT interop, DIBSection slice access):
- `platform/lyrics_bridge.rs`: `SendHandle` wraps a WinHTTP `HINTERNET` handle with documented ownership invariants (`Send` only, closed once via `WinHttpCloseHandle` on drop/cancel without concurrent mutation).
- `platform/device.rs`: COM callbacks hold weak/atomic state and never block audio threads; unregistered before worker teardown.
- `ui/overlay.rs`: DIBSection pointer lifetime is bound to `OverlaySurface` (`HBITMAP` + `HDC`) and only accessed on the Win32 UI thread.
