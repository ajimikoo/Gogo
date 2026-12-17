> R03 update. Production waits for messages and a high-resolution one-shot timer. FrameClock supplies absolute millisecond deadlines to DeadlineScheduler. Due tasks batch one draw. No deadline means message-only waiting. [SetTimer](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-settimer) has a 10 ms floor in fallback mode. After three failed cancellations the app logs and attempts to replace the stale timer with the maximum period. High refresh hardware remains untested. The following R02 history is superseded.

# GogoIsland Frame Pacing & Display Timing (Sprint R02)

## 1. Architectural Separation: `FrameClock` vs. `DeadlineScheduler`

Prior to Sprint R02, animation frames shared the same generic deadline queue (`DeadlineScheduler<TaskKey>`) as coarse shell/widget timers. Commit `c5c1a6c` separates them cleanly:

- **`runtime::frame_clock::FrameClock`**:
  - Owns active animation pacing, refresh-period alignment, render-request coalescing, stall/backlog skipping, idle suspension, and resume phase reset (`on_resume`).
  - Produces `Option<Instant>` (`next_deadline()`) only while motion or an explicit frame request is active. Returns `None` immediately when settled.
- **`runtime::scheduler::DeadlineScheduler<TaskKey>`**:
  - Owns coarse non-frame shell deadlines (`Guard`, `Clock`, `StateMachineDeadline`) and widget-owned deadlines (`TaskKey::Widget { widget_id, local_id }`).
- **Single Win32 Timer Arbitration (`app.rs` / `app/input.rs`)**:
  - `sync_native_timer()` computes `min(frame_clock.next_deadline(), scheduler.next_deadline())` and drives a single Win32 `SCHEDULER_TIMER` via `NativeTimerState`.
  - When both return `None`, `NativeTimerState` disarms `SCHEDULER_TIMER` via `KillTimer` with `Result` checking and up to `MAX_NATIVE_TIMER_DISARM_RETRIES = 3` retries (`27eba24`).

## 2. Refresh-Rate Discovery (`runtime/frame_timing.rs`, commit `55e3798`)

`query_display_timing()` queries the active display's refresh interval dynamically without hardcoding 60 FPS:
1. **Primary**: `DwmGetCompositionTimingInfo` (`qpcRefreshPeriod` / `rateRefresh`) — reports exact compositor refresh period (measured **`99.998 Hz`**, `period_ms = 10.0002 ms` on the test laptop's primary `1920x1080` panel).
2. **Secondary fallback**: `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)` (`dmDisplayFrequency`) if DWM composition timing is unavailable.
3. **Safe fallback**: `60.0 Hz` (`16.6667 ms`) if both OS queries fail or return out-of-range values.

## 3. Pacing Guarantees & Battery Protections

- **Request coalescing**: Multiple state or pointer events arriving within one refresh interval coalesce into a single scheduled frame instead of stacking redundant renders.
- **Backlog skipping**: If the OS preempts the UI thread past one or more frame deadlines, `FrameClock` advances phase forward to the next upcoming slot rather than emitting a burst of catch-up frames.
- **Idle suspension**: Once `ShellMotionModel::is_settled()` returns `true` and no pending frame request exists, `FrameClock` disarms completely (`idle_deliveries = 0`, `idle_renders = 0`, `idle_presents = 0` over 30 s in `--idle-timer-test 30`, and `0.0043%` total system CPU over 60 s live idle).
- **Resume reset (`on_resume`)**: On power/display resume or after a long pause, `FrameClock::on_resume(now)` resets phase cleanly so the next animation starts without stale deadline debt.
- **1 ms `SetTimer` clamp**: Imminent deadlines clamp to a `1 ms` floor (`SetTimer` delay `>= 1 ms`), preventing zero-delay spin loops.
- **Zero battery anti-patterns**: No busy-waiting, no `Sleep(1)` spin loops, no permanent `timeBeginPeriod(1)`, no fixed 60 FPS timer, and no UI-thread blocking `DwmFlush`.

## 4. Honest Boundary: Win32 `SetTimer` vs. Vsync & Display Latency

- `FrameClock` aligns logical frame deadlines to the queried DWM refresh period (`10.0002 ms` at `99.998 Hz`), which eliminates fixed-60-Hz quantization and keeps CPU submit work tightly bounded (`P50 = 0.548 ms`, `P95 = 1.175 ms`, `0` CPU overruns).
- However, Win32 `SetTimer` wakeups are still governed by Windows' system timer resolution and OS timer coalescing (not a hardware vsync interrupt or `IDXGIOutput::WaitForVBlank`).
- R02 frame-zero latency estimates are withdrawn.
