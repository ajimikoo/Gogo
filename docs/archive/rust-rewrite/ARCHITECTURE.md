> R03 update. The controller now supplies UiState and UiLayout to render::Backend. See [the current architecture](RENDERER_BACKENDS.md). The following R02 history is superseded.

# GogoIsland Rust Architecture (Sprint R02)

## 1. Architectural Overview & Dependency Boundaries

GogoIsland uses a strict layered modular-monolith architecture inside `rust/src/` with zero async runtime (no Tokio) and zero WebView:

| Layer | Module(s) | Responsibility | Allowed Dependencies |
| --- | --- | --- | --- |
| **Core** | `core/` | Pure-Rust domain state (`AppState`), state machine (`StateMachine`), geometry SSoT (`OverlayGeometry`), spring physics (`ShellMotionModel`, `MotionTokens` / `MOTION_TOKENS`), i18n, lyrics parser, color extraction. | `std` only (no Win32, no Slint) |
| **Runtime** | `runtime/` | `WidgetLifecycle`, `PRODUCTION_WIDGETS` registry, `DeadlineScheduler<K>`, `FrameClock`, `NativeTimerState`, `FrameTimingRecorder`, `query_display_timing`, atomic `metrics`, event types. | `std`, `core` |
| **Widgets** | `widgets/` | `IslandWidget` trait (`compute_schedule`, `on_scheduled_task`), typed `WidgetId` / `ShellTaskId` / `TaskKey`, `WidgetRuntime`, feature modules (`music/`, `time/`, `device/`). | `core`, `runtime` |
| **Shell** | `shell/` | Geometry helpers, unified hit-testing/focus/slider interaction (`interaction.rs`), navigation, motion re-exports. | `core`, `runtime` |
| **Platform & Services** | `platform/`, `services/` | Windows OS bridges (`windows` 0.101), native Win32 memory queries (`K32GetProcessMemoryInfo` + `K32QueryWorkingSet`), DWM display timing queries (`DwmGetCompositionTimingInfo` + `EnumDisplaySettingsW`), and `ServiceBundle` lifecycle/shutdown owner. | `core`, `runtime`, `windows` |
| **UI** | `ui/` & `rust/ui/*.slint` | Slint software renderer (`MinimalSoftwareWindow`), DIBSection layered host (`OverlayHost` with fast-path `apply_morph_geometry`), `ViewModel`, PNG snapshot encoder. | `core`, `runtime`, `slint`, `windows` |
| **App Orchestration** | `app.rs`, `app/` | `App` wiring Win32 message loop, `FrameClock`, `DeadlineScheduler<TaskKey>`, `NativeTimerState`, `WidgetRuntime`, `ServiceBundle`, `OverlayHost`, and audit modes (`--click-test`, `--snapshot-dir`, `--perf-audit`, `--idle-timer-test`, `--motion-benchmark`). | All layers |

## 2. Single Source of Truth (SSoT) for Geometry & Interaction

- `core::layout::compute_geometry*` computes `OverlayGeometry` (surface bounds, pill contour, header controls, music/time/device hit rects, seek/volume slider tracks, lyrics bounds, and `interactive_controls` focus order).
- `app/input.rs` has **no** hardcoded coordinate tables. Pointer hit-testing uses `hit_test_local_dip_with`, slider drags use `shell::interaction::slider_event`, keyboard `Tab` navigation uses `shell::interaction::step_focus`, and `--click-test` (`probe()`) targets centers computed directly from `OverlayGeometry`.
- `ui/view_model.rs` projects `OverlayGeometry` rects (`UiRect`) into `ui/island.slint` (`UiLayout`), binding visual controls directly to the same coordinates used for input.

## 3. Separated Frame Pacing (`FrameClock`) & Coalesced Scheduler (`DeadlineScheduler<TaskKey>`)

Sprint R02 separates high-frequency animation frame scheduling from coarse background/widget deadlines while preserving a single Win32 `SCHEDULER_TIMER`:

- **`runtime::frame_clock::FrameClock`**:
  - Tracks the active display refresh period (`refresh_period_ns`) queried via `DwmGetCompositionTimingInfo` with `EnumDisplaySettingsW` and 60 Hz fallback.
  - Coalesces multiple render/motion requests within a single frame interval, skips accumulated backlog frames on stalls (never plays catch-up bursts), suspends completely when idle, and resets its phase cleanly on `on_resume`.
- **`runtime::scheduler::DeadlineScheduler<TaskKey>`**:
  - Consolidates all non-frame shell tasks (`TaskKey::Shell(ShellTaskId)`: `Guard`, `Clock`, `StateMachineDeadline`) and collision-free widget tasks (`TaskKey::Widget { widget_id: WidgetId, local_id: u16 }`).
  - The Win32 `SCHEDULER_TIMER` is armed for the earliest deadline across `FrameClock::next_deadline()` and `DeadlineScheduler::next_deadline()`.
- **Win32 `SetTimer` / `KillTimer` Hardening (`NativeTimerState`)**:
  - `SetTimer` on Windows is recurring until explicitly cancelled via `KillTimer`.
  - `NativeTimerState` inspects `KillTimer`'s `Result`, retains armed state on failure, and retries disarming up to `MAX_NATIVE_TIMER_DISARM_RETRIES = 3` so an idle timer cannot silently leak.
  - `SetTimer` delay is clamped to a `1 ms` floor when a deadline is imminent, avoiding zero-delay busy spin.
  - `App::drop` disarms any active native timer on shutdown.

## 4. Widget Runtime & Visibility-Aware Scheduling (`WidgetRuntime`)

- `widgets::WidgetRuntime` owns the registered `Box<dyn IslandWidget>` instances and reusable scheduling scratch buffers (`scratch_entries`, `scratch_active_locals`) to avoid per-frame heap allocations.
- **Visibility suspension (R02-A1)**:
  - `is_mode_grid_visible` and `is_widget_panel_visible` suspend purely visual ticks (`LOCAL_WATCH`, `LOCAL_TIMER_TICK`, `LOCAL_PLAYBACK`, `LOCAL_LYRIC`) whenever the Mode Grid covers the active widget panel or the surface is hidden.
  - Non-visual background logic—such as Timer completion notifications and global HUD triggers—continues unaffected.
- `sync_schedules()` cancels all pending `TaskKey::Widget { widget_id, .. }` entries immediately when a widget returns `WidgetLifecycle::Disabled`.

## 5. Event-Driven Platform Services & Ownership (`ServiceBundle`)

`services::ServiceBundle` owns all background worker handles (`MediaService`, `AudioPowerService`, `LyricsService`, `SettingsWriterService`, `TrayManager`) and guarantees deterministic `shutdown()` + thread join on `Drop`:

- **GSMTC (`platform/gsmtc.rs`)**: Registers WinRT media session/property callbacks with adaptive fallback polling (400 ms if registration fails, 3 s active with events, 15 s idle with events). Unhooks handlers cleanly on stop.
- **Audio & Power (`platform/device.rs`)**:
  - Registers WASAPI `IMMNotificationClient` and `IAudioEndpointVolumeCallback` via `windows-core` `implement_decl!`.
  - **Callback-before-read ordering (R02-A3)**: `register_then_read_volume()` registers `IAudioEndpointVolumeCallback` before reading initial volume/mute state, eliminating the startup race window.
  - **Demand-driven DDC/CI brightness polling (R02-A4)**: `set_device_panel_visible(bool)` gates expensive DDC/CI monitor brightness queries so they only poll when the Device panel is visible, avoiding background I2C/DDC wakeups during idle.
  - COM callbacks remain **100% lock-free** (atomic dirty flags + Win32 `WakeEvent`).
  - `app.rs` also registers `RegisterPowerSettingNotification` for `ACDC`, `BATTERY_PERCENTAGE`, and `CONSOLE_DISPLAY_STATE`.
- **Lyrics (`platform/lyrics_bridge.rs`)**: Local `.lrc` first; HTTPS lookup (`lrclib.net`) strictly opt-in; cancels immediately on consent revocation or track change.
- **Settings (`platform/settings_store.rs`)**: Versioned JSON schema with safe read-only fallback on future or malformed files.

## 6. Rendering Pipeline & Fast-Path Morphing

- `ui/slint_platform.rs` creates a `MinimalSoftwareWindow` with `RepaintBufferType::ReusedBuffer`.
- `ui/overlay.rs` implements `BgraPremultipliedPixel: slint::platform::software_renderer::TargetPixel` and renders directly into the Win32 `DIBSection` pixel slice.
- **Fast-path geometry morph (`OverlayHost::can_fast_morph()` + `apply_morph_geometry()`)**:
  - During spring-animated morph frames where `ui_content_dirty == false`, `app.rs` bypasses full `ViewModel` reconstruction and string/image diffing, pushing only the updated `UiLayout` geometry directly into Slint with zero heap allocations.
  - In the R02 motion benchmark (`n = 8,610` frames), **93.4%** (`8,040` frames) executed on the fast morph path.
- `UiState` diffing separates geometry, content, labels, mode grid, and artwork updates; decoded album art is cached in a 4-entry LRU `slint::Image` cache.
- Empty damaged regions skip `UpdateLayeredWindow`. When dirty, `UpdateLayeredWindow` presents the fixed-canvas layered surface.

## 7. `unsafe` Invariants & Safety Boundaries

All `unsafe` code is isolated to `platform/` and `ui/overlay.rs`:
- `platform/device.rs`: `WakeEvent` owns a single Win32 event `HANDLE` closed once in `Drop`; COM callbacks only touch `Weak<Shared>` + atomics + `SetEvent`, unregistered before COM teardown.
- `platform/lyrics_bridge.rs`: `SendHandle` wraps a WinHTTP `HINTERNET` handle closed once via `WinHttpCloseHandle`.
- `platform/win_util.rs`: `query_process_memory_metrics()` calls `K32GetProcessMemoryInfo` and `K32QueryWorkingSet` on `GetCurrentProcess()` with bounded retry buffers.
- `runtime/frame_timing.rs`: `query_display_timing()` calls `DwmGetCompositionTimingInfo` and `EnumDisplaySettingsW` with zero-initialized structs and explicit size headers, falling back safely to 60 Hz on failure.
- `ui/overlay.rs`: DIBSection pointer lifetime is bound to `OverlaySurface` (`HBITMAP` + `HDC`) and only accessed on the Win32 UI thread.

## Sprint R04 Architecture Evaluation Update

- Added autonomous graphics recovery (ShellTaskId::Recovery in DeadlineScheduler) and independent RenderedOutcome reporting across both OverlayHost (Slint) and 
ative::Host.
- Completed three-way comparative benchmarking across C++ (9818f1), Rust Slint, and Rust Native.
- Published ADR-001-RENDERER-SELECTION.md (Status: Proposed — pending project owner approval) recommending Rust Slint (8.99 / 10) while preserving all three implementations until project owner sign-off.
