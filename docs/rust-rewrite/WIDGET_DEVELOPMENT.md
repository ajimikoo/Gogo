# GogoIsland Widget Development Guide (Sprint R01.1)

This guide defines how to add a new student productivity widget (e.g., Pomodoro, Assignment Reminder, Schedule, Tasks, Quick Notes, Weather) without modifying the Win32 window host, `app/input.rs`, or the central scheduler task enums.

## 1. Widget Contract (`IslandWidget`)

Every widget implements `crate::widgets::IslandWidget` in `rust/src/widgets/<name>/mod.rs`:

```rust
pub trait IslandWidget {
    fn id(&self) -> WidgetId;
    fn metadata(&self) -> WidgetDescriptor;
    fn mode(&self) -> PanelMode { self.metadata().mode }
    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle;
    fn layout_spec(&self, state: &AppState) -> WidgetLayoutSpec;
    fn compact_presentation(&self, state: &AppState, now_ms: u64) -> Option<CompactPresentation>;
    fn compute_schedule(
        &self,
        state: &AppState,
        lifecycle: WidgetLifecycle,
        now_ms: u64,
        ctx: ScheduleContext,
        out: &mut Vec<WidgetScheduleEntry>,
    );
    fn on_scheduled_task(
        &mut self,
        _local_id: u16,
        _state: &AppState,
        _now_ms: u64,
    ) -> Option<WidgetTaskAction> {
        None
    }
    fn handles_event(&self, _event: &AppEvent) -> bool { false }
}
```

### Mandatory Lifecycle Rules
- **`WidgetLifecycle::Disabled`**: Must schedule **zero** tasks (`WidgetRuntime::sync_schedules` automatically cancels all pending `TaskKey::Widget` entries for disabled widgets).
- **`WidgetLifecycle::Hidden`**: Must schedule **zero** visual/UI redraw ticks.
- **`WidgetLifecycle::Background`**: May schedule only coarse completion/reminder deadlines (`TaskPriority::Background`), never per-second UI redraw loops.
- **`WidgetLifecycle::Compact` / `Expanded`**: May emit visual update entries (`TaskPriority::Visual`) only while actively animating or changing visible readouts.

## 2. Widget-Owned Scheduled Tasks (`TaskKey`)

Widgets define their own `local_id: u16` constants (e.g., `pub const LOCAL_DUE: u16 = 1;`). `WidgetRuntime` namespaces every entry as:

```rust
TaskKey::Widget {
    widget_id: widget.id(),
    local_id: entry.local_id,
}
```

- **Zero task ID collisions**: Two widgets can both use `local_id = 1` without colliding.
- **Zero shell coupling**: `app.rs` and `app/input.rs` never inspect widget-specific task IDs; due tasks route directly to `WidgetRuntime::dispatch_due_task(widget_id, local_id, state, now_ms)` -> `WidgetTaskAction::{Dispatch(AppEvent), Redraw, Handled}`.
- **Zero threads per widget**: All widgets share the single `DeadlineScheduler<TaskKey>` and OS services in `ServiceBundle`.

## 3. Registration Checklist

1. Create `rust/src/widgets/<name>/mod.rs` implementing `IslandWidget`.
2. Add a `WidgetDescriptor` entry to `PRODUCTION_WIDGETS` in `rust/src/runtime/registry.rs` when promoting to production.
3. Register the widget in `WidgetRuntime::production()` in `rust/src/widgets/mod.rs`.
4. Add presentational Slint components under `rust/ui/widgets/<name>/` consuming `OverlayGeometry` bounds.
5. Add unit tests covering:
   - `Disabled` / `Hidden` / `Background` / `Compact` / `Expanded` lifecycle transitions.
   - `compute_schedule` + `on_scheduled_task` end-to-end execution through `WidgetRuntime` and `DeadlineScheduler<TaskKey>`.
   - Cancellation when disabled or unregistered.

## 4. Verified Extensibility Reference

See `rust/src/widgets/mod.rs` tests (`production_runtime_schedules_and_dispatches_new_widget_end_to_end` and `widget_runtime_scales_to_3_10_20_and_50_widgets_with_disabled_zero_work`) for complete examples (`AssignmentReminderWidget`, `StudyBreak`, `FlashcardReview`) verified across 3, 10, 20, and 50 registered widgets.
