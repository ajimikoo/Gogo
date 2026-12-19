# GogoIsland Architecture

## Decision Summary (ADR-001)

GogoIsland is implemented exclusively in **Rust (Edition 2021)** targeting native **Windows 10/11 (x64)** using **Win32**, **`Windows.UI.Composition`**, **Direct3D 11**, **Direct2D**, and **DirectWrite** via **`windows-rs`**.

Legacy C++20, Slint, and experimental raster-per-frame Native R04 renderers have been permanently removed.

## Module Architecture

| Module | Responsibility |
| --- | --- |
| `src/core/` | Pure deterministic state machine (`StateMachine`), layout geometry (`layout.rs`), spring math (`spring.rs`), color/contrast (`color.rs`), i18n (`i18n.rs`), LRC lyrics parser (`lyrics.rs`) |
| `src/shell/` | Shell contour geometry (`geometry.rs`), live morph bounds (`motion.rs`), hit-testing & keyboard focus routing (`interaction.rs`) |
| `src/runtime/` | Single-timer `DeadlineScheduler<TaskKey>`, `NativeTimerState` (guaranteed `KillTimer` on idle), refresh-rate-aware `FrameClock`, runtime metrics |
| `src/render/compositor/` | Retained `Windows.UI.Composition` visual tree (`mod.rs`), D3D11/D2D/DirectWrite device & caches (`d2d.rs`), pooled content layers (`content.rs`, `components.rs`), widget scene builders (`widgets.rs`), WGC/offscreen capture (`capture.rs`) |
| `src/ui/` | View-model projection (`view_model.rs`) and pure Win32 dark-mode Settings dialog (`settings_window.rs`) |
| `src/platform/` | Windows GSMTC media session bridge (`gsmtc.rs`), WASAPI + DXVA2 device monitor (`device.rs`), tray icon (`tray.rs`), JSON settings store (`settings_store.rs`), local `.lrc` + opt-in online lyrics (`lyrics_bridge.rs`) |
| `src/widgets/` | Music and Pomodoro (`time`) are the two registered pages. Device events supply HUD and Compact status. See [Laguna verification](LAGUNA.md). |
| `src/app.rs` & `src/app/` | Win32 message loop, input routing (`input.rs`), and diagnostic/benchmark harnesses (`audit.rs`) |

## Hard Architectural Guarantees

1. **Zero Per-Frame CPU Shell Rasterization**: Morphing between Idle, Compact, HUD, and Expanded states drives `Windows.UI.Composition` visual properties directly on DWM.
2. **Zero Idle Wakeups**: When no animation or deadline is active, `NativeTimerState` disarms the Win32 timer (`idle_deliveries=0`, `idle_renders=0`).
3. **Zero Focus Stealing**: The overlay uses `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP` and routes outside clicks via `SetWindowRgn` + `WM_NCHITTEST`.
4. **Minimal Dependency Footprint**: 4 direct crates (`windows`, `windows-numerics`, `serde`, `serde_json`), 0 build-dependencies, 32 total crates in `Cargo.lock`, and pure Windows OS DLL imports.
