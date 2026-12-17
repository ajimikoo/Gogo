# GogoIsland Rust Architecture (Sprint R01.1)

## 1. Architectural Overview & Dependency Boundaries

GogoIsland uses a strict layered modular-monolith architecture inside `rust/src/` with zero async runtime (no Tokio) and zero WebView:

| Layer | Module(s) | Responsibility | Allowed Dependencies |
| --- | --- | --- | --- |
| **Core** | `core/` | Pure-Rust domain state (`AppState`), state machine (`StateMachine`), geometry SSoT (`OverlayGeometry`), spring physics (`ShellMotionModel`), i18n, lyrics parser, color extraction. | `std` only (no Win32, no Slint) |
| **Runtime** | `runtime/` | `WidgetLifecycle`, `PRODUCTION_WIDGETS` registry, `DeadlineScheduler<K>`, `NativeTimerState`, atomic `metrics` (including native timer & worker wakeup counters), event types. | `std`, `core` |
| **Widgets** | `widgets/` | `IslandWidget` trait (`compute_schedule`, `on_scheduled_task`), typed `WidgetId` / `ShellTaskId` / `TaskKey`, `WidgetRuntime`, feature modules (`music/`, `time/`, `device/`). | `core`, `runtime` |
| **Shell** | `shell/` | Geometry helpers, unified hit-testing/focus/slider interaction (`interaction.rs`), navigation, motion re-exports. | `core`, `runtime` |
| **Platform & Services** | `platform/`, `services/` | Windows OS bridges (`windows` 0.101), native Win32 memory queries (`K32GetProcessMemoryInfo` + `K32QueryWorkingSet`), and `ServiceBundle` lifecycle/shutdown owner. | `core`, `runtime`, `windows` |
| **UI** | `ui/` & `rust/ui/*.slint` | Slint software renderer (`MinimalSoftwareWindow`), DIBSection layered host (`OverlayHost`), `ViewModel`, PNG snapshot encoder. | `core`, `runtime`, `slint`, `windows` |
| **App Orchestration** | `app.rs`, `app/` | `App` wiring Win32 message loop, `DeadlineScheduler<TaskKey>`, `NativeTimerState`, `WidgetRuntime`, `ServiceBundle`, `OverlayHost`, and audit modes (`--click-test`, `--snapshot-dir`, `--perf-audit`, `--idle-timer-test`). | All layers |

## 2. Single Source of Truth (SSoT) for Geometry & Interaction

- `core::layout::compute_geometry*` computes `OverlayGeometry` (surface bounds, pill contour, header controls, music/time/device hit rects, seek/volume slider tracks, lyrics bounds, and `interactive_controls` focus order).
- `app/input.rs` has **no** hardcoded coordinate tables. Pointer hit-testing uses `hit_test_local_dip_with`, slider drags use `shell::interaction::slider_event`, keyboard `Tab` navigation uses `shell::interaction::step_focus`, and `--click-test` (`probe()`) targets centers computed directly from `OverlayGeometry`.
- `ui/view_model.rs` projects `OverlayGeometry` rects (`UiRect`) into `ui/island.slint` (`UiLayout`), binding visual controls directly to the same coordinates used for input.

## 3. Unified Scheduler (`DeadlineScheduler<TaskKey>`) & Native Win32 Timer Lifecycle

- `runtime::scheduler::DeadlineScheduler<TaskKey>` consolidates all shell and widget tasks behind a single Win32 `SCHEDULER_TIMER`:
  - `TaskKey::Shell(ShellTaskId)`: `Frame`, `Guard`, `Clock`, `StateMachineDeadline`.
  - `TaskKey::Widget { widget_id: WidgetId, local_id: u16 }`: collision-free widget-owned task keys without central shell enums or hardcoded widget task IDs.
- **Win32 `SetTimer` / `KillTimer` correctness (`NativeTimerState`)**:
  - `SetTimer` on Windows is a **recurring** timer until explicitly cancelled with `KillTimer`.
  - `NativeTimerState` never clears its `armed` flag on `WM_TIMER` delivery; when the scheduler becomes empty after draining due tasks, `plan_sync(None, true)` returns `NativeTimerAction::Disarm`, forcing `KillTimer(hwnd, SCHEDULER_TIMER)`.
  - `App::drop` also disarms any active native timer on shutdown.
  - Note: Win32 `SetTimer` is coarse-grained (~15.6 ms typical system tick) and is **not** a guaranteed 60/120 Hz vsync clock.

## 4. Widget Runtime & Extensibility (`WidgetRuntime`)

- `widgets::WidgetRuntime` owns the registered `Box<dyn IslandWidget>` instances and reusable scheduling scratch buffers (`scratch_entries`, `scratch_active_locals`) to avoid per-frame heap allocations.
- `sync_schedules()` queries each widget's `lifecycle(state)`:
  - `WidgetLifecycle::Disabled` cancels all pending `TaskKey::Widget { widget_id, .. }` entries immediately (zero work).
  - Active widgets emit `WidgetScheduleEntry` values; duplicate `local_id` entries coalesce to earliest deadline; stale tasks no longer requested are cancelled.
- When a `TaskKey::Widget` task fires in `app/input.rs`, it routes directly to `WidgetRuntime::dispatch_due_task(widget_id, local_id, state, now)` which returns `WidgetTaskAction::{Dispatch(AppEvent), Redraw, Handled}`.

## 5. Event-Driven Platform Services & Ownership (`ServiceBundle`)

`services::ServiceBundle` owns all background worker handles (`MediaService`, `AudioPowerService`, `LyricsService`, `SettingsWriterService`, `TrayManager`) and guarantees deterministic `shutdown()` + thread join on `Drop`:

- **GSMTC (`platform/gsmtc.rs`)**: Registers WinRT media session/property callbacks with adaptive fallback polling (400 ms if registration fails, 3 s active with events, 15 s idle with events). Unhooks handlers cleanly on stop.
- **Audio & Power (`platform/device.rs`)**:
  - Registers WASAPI `IMMNotificationClient` and `IAudioEndpointVolumeCallback` via `windows-core` `implement_decl!`.
  - COM callbacks (`VolumeCallback::OnNotify`, `EndpointNotifyCallback::trigger_rebind`) are **100% lock-free**: they set atomic dirty flags (`AtomicBool`) and signal an auto-reset Win32 `WakeEvent` (`CreateEventW`/`SetEvent`), never acquiring any `Mutex`.
  - Fallback deadlines are computed **after** `handles.rebind()` and `query_power_and_brightness()` complete: 60 s when notification callbacks are healthy vs. 5 s on registration failure; 10 s when DDC/CI brightness is supported vs. 30 s power-only.
  - `app.rs` also registers `RegisterPowerSettingNotification` for 3 power GUIDs (`ACDC`, `BATTERY_PERCENTAGE`, `CONSOLE_DISPLAY_STATE`).
- **Lyrics (`platform/lyrics_bridge.rs`)**: Local `.lrc` first; HTTPS lookup (`lrclib.net`) strictly opt-in; cancels immediately on consent revocation or track change.
- **Settings (`platform/settings_store.rs`)**: Versioned JSON schema with safe read-only fallback on future or malformed files.

## 6. Rendering Pipeline

- `ui/slint_platform.rs` creates a `MinimalSoftwareWindow` with `RepaintBufferType::ReusedBuffer`.
- `ui/overlay.rs` implements `BgraPremultipliedPixel: slint::platform::software_renderer::TargetPixel` and renders directly into the Win32 `DIBSection` pixel slice.
- `UiState` diffing separates geometry, content, labels, mode grid, and artwork updates; decoded album art is cached in a 4-entry LRU `slint::Image` cache.
- Empty damaged regions skip `UpdateLayeredWindow`. When dirty, `UpdateLayeredWindow` presents the entire fixed-canvas layered surface (standard Win32 layered window behavior; not hardware partial-rect presentation).

## 7. `unsafe` Invariants & Safety Boundaries

All `unsafe` code is isolated to `platform/` and `ui/overlay.rs`:
- `platform/device.rs`: `WakeEvent` owns a single Win32 event `HANDLE` closed once in `Drop`; COM callbacks only touch `Weak<Shared>` + atomics + `SetEvent`, unregistered before COM teardown.
- `platform/lyrics_bridge.rs`: `SendHandle` wraps a WinHTTP `HINTERNET` handle closed once via `WinHttpCloseHandle`.
- `platform/win_util.rs`: `query_process_memory_metrics()` calls `K32GetProcessMemoryInfo` and `K32QueryWorkingSet` on `GetCurrentProcess()` with bounded retry buffers.
- `ui/overlay.rs`: DIBSection pointer lifetime is bound to `OverlaySurface` (`HBITMAP` + `HDC`) and only accessed on the Win32 UI thread.
