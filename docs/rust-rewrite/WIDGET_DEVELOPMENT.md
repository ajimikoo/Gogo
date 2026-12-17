# Widget Development Guide

This guide explains how to add a new built-in widget to GogoIsland without adding per-widget threads or breaking geometry/input consistency.

## 1. Core Principles

- **No thread per widget**: Widgets are pure state/logic modules driven by `AppEvent`, `ServiceBundle`, and `DeadlineScheduler`.
- **Single Source of Truth (SSoT)**: Interactive control rectangles are computed once in `core::layout` (`OverlayGeometry`) and consumed by both `app/input.rs` (hit-testing, focus, sliders) and `ui/*.slint` (rendering).
- **Zero idle wakeups**: Only request a `DeadlineScheduler` task when the widget actively needs timed updates (e.g., a running countdown or live playback).

## 2. Implementing `IslandWidget`

Create a module under `rust/src/widgets/<name>/mod.rs` implementing `crate::widgets::IslandWidget`:

```rust
use crate::core::model::{AppState, PanelTab};
use crate::runtime::lifecycle::WidgetLifecycle;
use crate::runtime::registry::WidgetDescriptor;
use crate::runtime::scheduler::DeadlineScheduler;
use std::time::Instant;

pub struct MyWidget;

impl IslandWidget for MyWidget {
    fn descriptor(&self) -> WidgetDescriptor { /* id, tab, title */ }
    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle { /* Active / Background / Dormant */ }
    fn schedule(&self, state: &AppState, now: Instant, scheduler: &mut DeadlineScheduler) {
        // Arm a deadline only if active/running.
    }
}
```

## 3. Registering the Widget

1. Add the tab/mode enum variant in `rust/src/core/model.rs` (`PanelTab`) and i18n strings in `rust/src/core/i18n.rs`.
2. Export the widget module in `rust/src/widgets/mod.rs` and include it in `BuiltInWidgets` and `runtime::registry::PRODUCTION_WIDGETS`.
3. Handle widget-specific `AppEvent` actions in `rust/src/core/state_machine.rs`.

## 4. Geometry, Interaction & View Projection

1. **Layout (`rust/src/core/layout.rs`)**:
   - Add hit-rect fields to `OverlayGeometry` for any interactive controls.
   - Update `interactive_controls()` so keyboard `Tab` focus visits the new controls in logical order.
   - Update `hit_test_local_dip_with()` so pointer clicks map to the appropriate `HitZone`.
2. **Interaction (`rust/src/shell/interaction.rs`)**:
   - Map `HitZone` activations to `AppEvent` in `zone_activation_event()`.
3. **ViewModel (`rust/src/ui/view_model.rs` & `rust/src/app/widgets.rs`)**:
   - Project state fields and `UiRect` bounds into `UiState` / `UiLayout`.
4. **Slint UI (`rust/ui/widgets/<name>/expanded.slint`)**:
   - Import `Tokens` and `UiRect` from `../../foundations/tokens.slint`.
   - Bind interactive controls directly to the `UiRect` properties passed from `island.slint`.
   - Wire the panel into `rust/ui/island.slint` and `rust/ui/shell/mode_grid.slint`.

## 5. Verification Checklist

- Add unit tests in `rust/src/widgets/<name>/mod.rs` covering lifecycle transitions and `DeadlineScheduler` registration (including zero wakeups when idle).
- Add geometry, hit-test, and state transition tests in `rust/tests/core_tests.rs`.
- Add a deterministic scenario in `rust/src/app/audit.rs` (`--snapshot-dir`) and visually inspect the rendered PNG.
- Run:
  ```powershell
  cd rust
  cargo fmt --all -- --check
  cargo check --locked
  cargo clippy --all-targets --locked
  cargo test --locked
  cargo build --release --locked
  ```
