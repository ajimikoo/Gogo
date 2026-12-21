//! Modular widget abstraction and built-in widget runtime (R01-A / R01-B / R01.1).
//!
//! Widgets own their identity, metadata, lifecycle classification, layout
//! requirements, presentation helpers, monotonic update scheduling, and
//! scheduled task dispatch. Widgets never own or manipulate the main Win32 HWND.

pub mod control_center;
pub mod device;
pub mod music;
pub mod notes;
pub mod time;
pub mod today;

use crate::core::model::{AppEffects, AppEvent, AppState, PanelMode, PanelTab, VisualState};
use crate::runtime::lifecycle::WidgetLifecycle;
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::runtime::scheduler::{DeadlineScheduler, TaskPriority};

pub use control_center::ControlCenterWidget;
pub use device::DeviceWidget;
pub use music::MusicWidget;
pub use notes::NotesWidget;
pub use time::TimeWidget;
pub use today::TodayWidget;

/// Win32 timer ID backing the unified `DeadlineScheduler`.
pub const SCHEDULER_TIMER_ID: usize = 8;

/// Stable, copyable, allocation-free widget identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WidgetId(pub &'static str);

/// Shell-owned task categories in the unified `DeadlineScheduler`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShellTaskId {
    Frame,
    Guard,
    HoverOpen,
    Clock,
    StateMachineDeadline,
    Recovery,
    CompositorSettle,
    PomodoroChime,
    SaveNote,
    TodayBoundary,
    CalendarSync,
}

/// Typed, collision-free scheduler task key for both shell and widget-owned work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TaskKey {
    Shell(ShellTaskId),
    Widget { widget_id: WidgetId, local_id: u16 },
}

/// Monotonic task scheduling priority for shell tasks.
pub fn shell_task_priority(id: ShellTaskId) -> TaskPriority {
    match id {
        ShellTaskId::Frame
        | ShellTaskId::Guard
        | ShellTaskId::HoverOpen
        | ShellTaskId::CompositorSettle => TaskPriority::Visual,
        ShellTaskId::Clock
        | ShellTaskId::StateMachineDeadline
        | ShellTaskId::Recovery
        | ShellTaskId::PomodoroChime
        | ShellTaskId::TodayBoundary
        | ShellTaskId::CalendarSync
        | ShellTaskId::SaveNote => TaskPriority::Background,
    }
}

/// A single monotonic deadline requested by a widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetScheduleEntry {
    pub local_id: u16,
    pub deadline_ms: u64,
    pub priority: TaskPriority,
    /// When `true`, keep an already-armed deadline for this key rather than
    /// pushing it forward on unrelated `schedule()` passes (used for fixed-cadence
    /// ticks like 1 s playback or 100 ms stopwatch refresh).
    pub keep_existing_deadline: bool,
}

impl WidgetScheduleEntry {
    pub const fn new(local_id: u16, deadline_ms: u64, priority: TaskPriority) -> Self {
        Self {
            local_id,
            deadline_ms,
            priority,
            keep_existing_deadline: false,
        }
    }

    pub const fn periodic_hint(local_id: u16, deadline_ms: u64, priority: TaskPriority) -> Self {
        Self {
            local_id,
            deadline_ms,
            priority,
            keep_existing_deadline: true,
        }
    }
}

/// Action returned by a widget when one of its scheduled tasks becomes due.
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetTaskAction {
    /// Dispatch a domain `AppEvent` through the application state machine.
    Dispatch(AppEvent),
    /// Trigger an immediate overlay redraw without mutating `StateMachine`.
    Redraw,
    /// Widget updated its own internal state cleanly; no shell event required.
    Handled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetLayoutSpec {
    pub compact_width: f32,
    pub compact_height: f32,
    pub expanded_width: f32,
    pub expanded_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompactPresentation {
    pub primary_text: String,
    pub secondary_text: String,
    pub width_override_dip: Option<f32>,
    pub show_waveform: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScheduleContext {
    pub next_clock_ms: Option<u64>,
    pub state_machine_deadline_ms: Option<u64>,
}

/// Unified widget interface for modular registration, scheduling, and dispatch.
pub trait IslandWidget {
    fn id(&self) -> WidgetId;
    fn metadata(&self) -> WidgetDescriptor;
    fn mode(&self) -> PanelMode {
        self.metadata().mode
    }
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
    /// Handle a due widget-owned task routed from the shared `DeadlineScheduler`.
    fn on_scheduled_task(
        &mut self,
        _local_id: u16,
        _state: &AppState,
        _now_ms: u64,
    ) -> Option<WidgetTaskAction> {
        None
    }
    fn handles_event(&self, _event: &AppEvent) -> bool {
        false
    }
}

/// Static compile-time production widget set (zero dynamic allocation).
#[derive(Debug, Default)]
pub struct BuiltInWidgets {
    pub music: MusicWidget,
    pub time: TimeWidget,
    pub device: DeviceWidget,
    pub today: TodayWidget,
    pub notes: NotesWidget,
    pub control_center: ControlCenterWidget,
}

impl BuiltInWidgets {
    pub const fn new() -> Self {
        Self {
            music: MusicWidget::new(),
            time: TimeWidget::new(),
            device: DeviceWidget::new(),
            today: TodayWidget::new(),
            notes: NotesWidget,
            control_center: ControlCenterWidget,
        }
    }

    pub fn descriptor(&self, mode: PanelMode) -> Option<&'static WidgetDescriptor> {
        PRODUCTION_WIDGETS.find_mode(mode)
    }

    pub fn registered_count(&self) -> usize {
        PRODUCTION_WIDGETS.entries().len()
    }

    pub fn as_refs(&self) -> [&dyn IslandWidget; 6] {
        [
            &self.music,
            &self.time,
            &self.device,
            &self.today,
            &self.notes,
            &self.control_center,
        ]
    }
}

/// Production widget runtime owning registered widgets, reusable scheduling
/// scratch buffers (avoiding per-frame heap allocation), and task dispatch.
pub struct WidgetRuntime {
    widgets: Vec<Box<dyn IslandWidget>>,
    scratch_entries: Vec<WidgetScheduleEntry>,
    scratch_active_locals: Vec<u16>,
}

impl WidgetRuntime {
    /// Production runtime populated exclusively with compile-time built-in widgets.
    pub fn production() -> Self {
        let mut rt = Self::empty();
        rt.register(Box::new(MusicWidget::new()));
        rt.register(Box::new(TimeWidget::new()));
        rt.register(Box::new(DeviceWidget::new()));
        rt.register(Box::new(TodayWidget::new()));
        rt.register(Box::new(NotesWidget));
        rt.register(Box::new(ControlCenterWidget));
        rt
    }

    /// Empty runtime (useful for isolated tests or custom widget sets).
    pub fn empty() -> Self {
        Self {
            widgets: Vec::with_capacity(6),
            scratch_entries: Vec::with_capacity(8),
            scratch_active_locals: Vec::with_capacity(8),
        }
    }

    /// Register a widget in the runtime. Duplicate `WidgetId` replaces the prior entry.
    pub fn register(&mut self, widget: Box<dyn IslandWidget>) {
        let id = widget.id();
        if let Some(slot) = self.widgets.iter_mut().find(|w| w.id() == id) {
            *slot = widget;
        } else {
            self.widgets.push(widget);
        }
    }

    /// Unregister a widget by ID and cancel all of its pending scheduler tasks.
    pub fn unregister(&mut self, id: WidgetId, scheduler: &mut DeadlineScheduler<TaskKey>) -> bool {
        let before = self.widgets.len();
        self.widgets.retain(|w| w.id() != id);
        scheduler.cancel_matching(
            |k| matches!(k, TaskKey::Widget { widget_id, .. } if *widget_id == id),
        );
        self.widgets.len() != before
    }

    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    pub fn get(&self, id: WidgetId) -> Option<&dyn IslandWidget> {
        self.widgets
            .iter()
            .find(|w| w.id() == id)
            .map(|w| w.as_ref())
    }

    /// Reconcile all registered widget schedules (and shell state-machine deadline)
    /// into the shared `DeadlineScheduler<TaskKey>`.
    ///
    /// - Disabled widgets have all pending tasks cancelled immediately.
    /// - Coalesces duplicate `(widget_id, local_id)` entries to their earliest deadline.
    /// - Cancels any stale widget-owned task no longer requested by its widget.
    /// - Reuses internal scratch buffers to avoid hot-path allocations.
    pub fn sync_schedules(
        &mut self,
        state: &AppState,
        now_ms: u64,
        ctx: ScheduleContext,
        scheduler: &mut DeadlineScheduler<TaskKey>,
    ) -> bool {
        let mut changed = false;

        // Reconcile state machine deadline (hover leave grace, HUD timeout, etc.).
        let sm_key = TaskKey::Shell(ShellTaskId::StateMachineDeadline);
        changed |= match ctx.state_machine_deadline_ms {
            Some(at) => scheduler.schedule(
                sm_key,
                at,
                shell_task_priority(ShellTaskId::StateMachineDeadline),
            ),
            None => scheduler.cancel(sm_key),
        };

        for widget in &self.widgets {
            let widget_id = widget.id();
            let lc = widget.lifecycle(state);
            if lc == WidgetLifecycle::Disabled {
                if scheduler.cancel_matching(
                    |k| matches!(k, TaskKey::Widget { widget_id: id, .. } if *id == widget_id),
                ) > 0
                {
                    changed = true;
                }
                continue;
            }

            self.scratch_entries.clear();
            self.scratch_active_locals.clear();
            widget.compute_schedule(state, lc, now_ms, ctx, &mut self.scratch_entries);

            // Coalesce duplicate local_ids from the same widget to earliest deadline
            // (preferring Visual priority on ties).
            let mut idx = 0;
            while idx < self.scratch_entries.len() {
                let entry = self.scratch_entries[idx];
                if self.scratch_active_locals.contains(&entry.local_id) {
                    idx += 1;
                    continue;
                }
                let mut best = entry;
                for other in &self.scratch_entries[idx + 1..] {
                    if other.local_id == best.local_id
                        && (other.deadline_ms < best.deadline_ms
                            || (other.deadline_ms == best.deadline_ms
                                && other.priority < best.priority))
                    {
                        best = *other;
                    }
                }
                self.scratch_active_locals.push(best.local_id);
                let key = TaskKey::Widget {
                    widget_id,
                    local_id: best.local_id,
                };
                if best.keep_existing_deadline && scheduler.deadline_ms(key).is_some() {
                    idx += 1;
                    continue;
                }
                changed |= scheduler.schedule(key, best.deadline_ms, best.priority);
                idx += 1;
            }

            // Cancel any previously scheduled local tasks for this widget that are no longer desired.
            let active_locals = &self.scratch_active_locals;
            if scheduler.cancel_matching(|k| match k {
                TaskKey::Widget {
                    widget_id: id,
                    local_id,
                } if *id == widget_id => !active_locals.contains(local_id),
                _ => false,
            }) > 0
            {
                changed = true;
            }
        }

        changed
    }

    /// Route a due widget-owned task back to its owning widget.
    ///
    /// Stale tasks for disabled or unregistered widgets are dropped safely.
    pub fn dispatch_due_task(
        &mut self,
        widget_id: WidgetId,
        local_id: u16,
        state: &AppState,
        now_ms: u64,
    ) -> Option<WidgetTaskAction> {
        let widget = self.widgets.iter_mut().find(|w| w.id() == widget_id)?;
        if widget.lifecycle(state) == WidgetLifecycle::Disabled {
            return None;
        }
        widget.on_scheduled_task(local_id, state, now_ms)
    }
}

/// Helper checking whether the island shell currently shows expanded content.
#[inline]
pub(crate) fn is_shell_expanded(state: &AppState) -> bool {
    state.visual_state == VisualState::Expanded
}

/// Helper checking whether the Mode Grid overlay is covering expanded widget panels.
#[inline]
pub(crate) fn is_mode_grid_visible(state: &AppState) -> bool {
    is_shell_expanded(state) && state.mode_grid_open
}

/// Helper checking whether a specific widget's expanded panel is actually visible
/// (shell expanded, Mode Grid closed, and the widget's tab active).
#[inline]
pub(crate) fn is_widget_panel_visible(state: &AppState, tab: PanelTab) -> bool {
    is_shell_expanded(state) && !is_mode_grid_visible(state) && state.active_tab == tab
}

/// Helper checking whether a widget can dispatch an event cleanly.
pub fn route_event_to_mode(widgets: &[&dyn IslandWidget], event: &AppEvent) -> Option<WidgetId> {
    widgets
        .iter()
        .find(|w| w.handles_event(event))
        .map(|w| w.id())
}

pub fn apply_handled_marker(fx: &mut AppEffects, changed: bool) {
    if changed {
        crate::runtime::metrics::record_widget_update();
        let _ = fx;
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;
    use crate::runtime::registry::RequiredService;

    /// Test-only student widget simulating an Assignment Deadline Reminder with
    /// multiple distinct widget-owned tasks (warning + final due).
    struct AssignmentReminderWidget {
        id: WidgetId,
        enabled: Rc<Cell<bool>>,
        warn_at_ms: u64,
        due_at_ms: u64,
        warnings_fired: Rc<Cell<u32>>,
        dues_fired: Rc<Cell<u32>>,
    }

    impl AssignmentReminderWidget {
        const LOCAL_WARN: u16 = 1;
        const LOCAL_DUE: u16 = 2;

        fn new(
            id: &'static str,
            enabled: Rc<Cell<bool>>,
            warn_at_ms: u64,
            due_at_ms: u64,
            warnings_fired: Rc<Cell<u32>>,
            dues_fired: Rc<Cell<u32>>,
        ) -> Self {
            Self {
                id: WidgetId(id),
                enabled,
                warn_at_ms,
                due_at_ms,
                warnings_fired,
                dues_fired,
            }
        }
    }

    impl IslandWidget for AssignmentReminderWidget {
        fn id(&self) -> WidgetId {
            self.id
        }

        fn metadata(&self) -> WidgetDescriptor {
            WidgetDescriptor::new(
                self.id.0,
                PanelMode::Weather,
                "Assignment Reminder",
                &[RequiredService::Time],
                true,
                true,
            )
        }

        fn lifecycle(&self, _state: &AppState) -> WidgetLifecycle {
            if self.enabled.get() {
                WidgetLifecycle::Background
            } else {
                WidgetLifecycle::Disabled
            }
        }

        fn layout_spec(&self, _state: &AppState) -> WidgetLayoutSpec {
            WidgetLayoutSpec {
                compact_width: 160.0,
                compact_height: 30.0,
                expanded_width: 392.0,
                expanded_height: 132.0,
            }
        }

        fn compact_presentation(
            &self,
            _state: &AppState,
            _now_ms: u64,
        ) -> Option<CompactPresentation> {
            None
        }

        fn compute_schedule(
            &self,
            _state: &AppState,
            lifecycle: WidgetLifecycle,
            _now_ms: u64,
            _ctx: ScheduleContext,
            out: &mut Vec<WidgetScheduleEntry>,
        ) {
            if lifecycle == WidgetLifecycle::Disabled {
                return;
            }
            if self.warnings_fired.get() == 0 {
                out.push(WidgetScheduleEntry::new(
                    Self::LOCAL_WARN,
                    self.warn_at_ms,
                    TaskPriority::Background,
                ));
            }
            if self.dues_fired.get() == 0 {
                out.push(WidgetScheduleEntry::new(
                    Self::LOCAL_DUE,
                    self.due_at_ms,
                    TaskPriority::Visual,
                ));
            }
        }

        fn on_scheduled_task(
            &mut self,
            local_id: u16,
            _state: &AppState,
            _now_ms: u64,
        ) -> Option<WidgetTaskAction> {
            match local_id {
                Self::LOCAL_WARN => {
                    self.warnings_fired.set(self.warnings_fired.get() + 1);
                    Some(WidgetTaskAction::Handled)
                }
                Self::LOCAL_DUE => {
                    self.dues_fired.set(self.dues_fired.get() + 1);
                    Some(WidgetTaskAction::Redraw)
                }
                _ => None,
            }
        }
    }

    /// Test-only student widget simulating a Study Break or Flashcard Review reminder.
    /// Uses `local_id = 1` intentionally to prove zero task-ID collisions across widgets.
    struct GenericReminderWidget {
        id: WidgetId,
        enabled: Rc<Cell<bool>>,
        next_deadline_ms: Rc<Cell<Option<u64>>>,
        fired_count: Rc<Cell<u32>>,
        priority: TaskPriority,
    }

    impl IslandWidget for GenericReminderWidget {
        fn id(&self) -> WidgetId {
            self.id
        }

        fn metadata(&self) -> WidgetDescriptor {
            WidgetDescriptor::new(
                self.id.0,
                PanelMode::Weather,
                self.id.0,
                &[RequiredService::Time],
                true,
                true,
            )
        }

        fn lifecycle(&self, _state: &AppState) -> WidgetLifecycle {
            if self.enabled.get() {
                WidgetLifecycle::Background
            } else {
                WidgetLifecycle::Disabled
            }
        }

        fn layout_spec(&self, _state: &AppState) -> WidgetLayoutSpec {
            WidgetLayoutSpec {
                compact_width: 140.0,
                compact_height: 30.0,
                expanded_width: 392.0,
                expanded_height: 132.0,
            }
        }

        fn compact_presentation(
            &self,
            _state: &AppState,
            _now_ms: u64,
        ) -> Option<CompactPresentation> {
            None
        }

        fn compute_schedule(
            &self,
            _state: &AppState,
            lifecycle: WidgetLifecycle,
            _now_ms: u64,
            _ctx: ScheduleContext,
            out: &mut Vec<WidgetScheduleEntry>,
        ) {
            if lifecycle == WidgetLifecycle::Disabled {
                return;
            }
            if let Some(at) = self.next_deadline_ms.get() {
                out.push(WidgetScheduleEntry::new(1, at, self.priority));
            }
        }

        fn on_scheduled_task(
            &mut self,
            local_id: u16,
            _state: &AppState,
            _now_ms: u64,
        ) -> Option<WidgetTaskAction> {
            if local_id == 1 {
                self.fired_count.set(self.fired_count.get() + 1);
                self.next_deadline_ms.set(None);
                Some(WidgetTaskAction::Handled)
            } else {
                None
            }
        }
    }

    #[test]
    fn production_runtime_schedules_and_dispatches_new_widget_end_to_end() {
        let mut rt = WidgetRuntime::production();
        assert_eq!(
            rt.len(),
            6,
            "production build includes the five picker widgets and the device HUD source"
        );

        let enabled = Rc::new(Cell::new(true));
        let warnings = Rc::new(Cell::new(0));
        let dues = Rc::new(Cell::new(0));
        rt.register(Box::new(AssignmentReminderWidget::new(
            "test.assignment_reminder",
            Rc::clone(&enabled),
            2_000,
            5_000,
            Rc::clone(&warnings),
            Rc::clone(&dues),
        )));

        // Also register Study Break + Flashcard Review sharing local_id=1 (no collision!).
        let break_enabled = Rc::new(Cell::new(true));
        let break_deadline = Rc::new(Cell::new(Some(3_000)));
        let break_fired = Rc::new(Cell::new(0));
        rt.register(Box::new(GenericReminderWidget {
            id: WidgetId("test.study_break"),
            enabled: Rc::clone(&break_enabled),
            next_deadline_ms: Rc::clone(&break_deadline),
            fired_count: Rc::clone(&break_fired),
            priority: TaskPriority::Background,
        }));

        let card_enabled = Rc::new(Cell::new(true));
        let card_deadline = Rc::new(Cell::new(Some(3_000)));
        let card_fired = Rc::new(Cell::new(0));
        rt.register(Box::new(GenericReminderWidget {
            id: WidgetId("test.flashcard_review"),
            enabled: Rc::clone(&card_enabled),
            next_deadline_ms: Rc::clone(&card_deadline),
            fired_count: Rc::clone(&card_fired),
            priority: TaskPriority::Visual,
        }));

        let state = AppState::default();
        let mut scheduler = DeadlineScheduler::<TaskKey>::default();
        assert!(rt.sync_schedules(&state, 1_000, ScheduleContext::default(), &mut scheduler));
        assert_eq!(scheduler.pending_count(), 4);
        assert_eq!(scheduler.next_deadline_ms(), Some(2_000));

        // Dispatch t=2_000 -> Assignment warning fires.
        let due_2s = scheduler.take_due(2_000);
        assert_eq!(due_2s.len(), 1);
        for task in due_2s {
            if let TaskKey::Widget {
                widget_id,
                local_id,
            } = task.key
            {
                assert_eq!(
                    rt.dispatch_due_task(widget_id, local_id, &state, 2_000),
                    Some(WidgetTaskAction::Handled)
                );
            }
        }
        assert_eq!(warnings.get(), 1);
        assert_eq!(dues.get(), 0);

        // Dispatch t=3_000 -> Flashcard (Visual) runs BEFORE Study Break (Background), no collision!
        let due_3s = scheduler.take_due(3_000);
        assert_eq!(due_3s.len(), 2);
        assert_eq!(
            due_3s[0].key,
            TaskKey::Widget {
                widget_id: WidgetId("test.flashcard_review"),
                local_id: 1
            }
        );
        assert_eq!(
            due_3s[1].key,
            TaskKey::Widget {
                widget_id: WidgetId("test.study_break"),
                local_id: 1
            }
        );
        for task in due_3s {
            if let TaskKey::Widget {
                widget_id,
                local_id,
            } = task.key
            {
                rt.dispatch_due_task(widget_id, local_id, &state, 3_000);
            }
        }
        assert_eq!(card_fired.get(), 1);
        assert_eq!(break_fired.get(), 1);

        // Disable Assignment widget before t=5_000 -> task cancelled & stale dispatch ignored.
        enabled.set(false);
        assert!(rt.sync_schedules(&state, 3_500, ScheduleContext::default(), &mut scheduler));
        assert_eq!(scheduler.pending_count(), 0);
        assert_eq!(
            rt.dispatch_due_task(
                WidgetId("test.assignment_reminder"),
                AssignmentReminderWidget::LOCAL_DUE,
                &state,
                5_000
            ),
            None
        );
        assert_eq!(dues.get(), 0);

        // Re-enable Assignment widget -> due task reschedules and executes cleanly without duplicates.
        enabled.set(true);
        assert!(rt.sync_schedules(&state, 4_000, ScheduleContext::default(), &mut scheduler));
        assert_eq!(scheduler.pending_count(), 1);
        let due_5s = scheduler.take_due(5_000);
        assert_eq!(due_5s.len(), 1);
        if let TaskKey::Widget {
            widget_id,
            local_id,
        } = due_5s[0].key
        {
            assert_eq!(
                rt.dispatch_due_task(widget_id, local_id, &state, 5_000),
                Some(WidgetTaskAction::Redraw)
            );
        }
        assert_eq!(dues.get(), 1);
    }

    #[test]
    fn widget_runtime_scales_to_3_10_20_and_50_widgets_with_disabled_zero_work() {
        const TEST_IDS: [&str; 50] = [
            "w00", "w01", "w02", "w03", "w04", "w05", "w06", "w07", "w08", "w09", "w10", "w11",
            "w12", "w13", "w14", "w15", "w16", "w17", "w18", "w19", "w20", "w21", "w22", "w23",
            "w24", "w25", "w26", "w27", "w28", "w29", "w30", "w31", "w32", "w33", "w34", "w35",
            "w36", "w37", "w38", "w39", "w40", "w41", "w42", "w43", "w44", "w45", "w46", "w47",
            "w48", "w49",
        ];
        let state = AppState::default();

        for count in [3usize, 10, 20, 50] {
            let mut rt = WidgetRuntime::empty();
            let mut flags = Vec::with_capacity(count);
            let mut fired = Vec::with_capacity(count);

            for (i, &id) in TEST_IDS.iter().take(count).enumerate() {
                let en = Rc::new(Cell::new(i % 2 == 0)); // half enabled, half disabled
                let dl = Rc::new(Cell::new(Some(2_000 + i as u64 * 10)));
                let fc = Rc::new(Cell::new(0));
                flags.push(Rc::clone(&en));
                fired.push(Rc::clone(&fc));
                rt.register(Box::new(GenericReminderWidget {
                    id: WidgetId(id),
                    enabled: en,
                    next_deadline_ms: dl,
                    fired_count: fc,
                    priority: TaskPriority::Background,
                }));
            }

            let mut scheduler = DeadlineScheduler::<TaskKey>::default();
            rt.sync_schedules(&state, 1_000, ScheduleContext::default(), &mut scheduler);
            let expected_enabled = count.div_ceil(2);
            assert_eq!(
                scheduler.pending_count(),
                expected_enabled,
                "disabled widgets must generate zero scheduled tasks (count={count})"
            );

            let due = scheduler.take_due(10_000);
            assert_eq!(due.len(), expected_enabled);
            for task in due {
                if let TaskKey::Widget {
                    widget_id,
                    local_id,
                } = task.key
                {
                    rt.dispatch_due_task(widget_id, local_id, &state, 10_000);
                }
            }
            for (i, fc) in fired.iter().enumerate() {
                let want = if i % 2 == 0 { 1 } else { 0 };
                assert_eq!(fc.get(), want);
            }
        }
    }

    #[test]
    fn hover_open_shell_task_has_visual_priority_and_preserves_dwell_deadline() {
        assert_eq!(
            shell_task_priority(ShellTaskId::HoverOpen),
            TaskPriority::Visual
        );
        assert_eq!(
            shell_task_priority(ShellTaskId::HoverOpen),
            shell_task_priority(ShellTaskId::Guard)
        );
        assert!(
            shell_task_priority(ShellTaskId::HoverOpen)
                < shell_task_priority(ShellTaskId::StateMachineDeadline)
        );

        let mut scheduler = DeadlineScheduler::<TaskKey>::default();
        let hover_key = TaskKey::Shell(ShellTaskId::HoverOpen);
        let sm_key = TaskKey::Shell(ShellTaskId::StateMachineDeadline);

        assert!(scheduler.schedule(
            hover_key,
            1_290,
            shell_task_priority(ShellTaskId::HoverOpen)
        ));
        assert!(scheduler.schedule(
            sm_key,
            1_290,
            shell_task_priority(ShellTaskId::StateMachineDeadline)
        ));

        // Guarded re-arm pattern used on WM_MOUSEMOVE keeps the original dwell deadline.
        if scheduler.deadline_ms(hover_key).is_none() {
            scheduler.schedule(
                hover_key,
                1_450,
                shell_task_priority(ShellTaskId::HoverOpen),
            );
        }
        assert_eq!(scheduler.deadline_ms(hover_key), Some(1_290));

        // Visual-priority HoverOpen fires ahead of Background StateMachineDeadline on ties.
        let due = scheduler.take_due(1_290);
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].key, hover_key);
        assert_eq!(due[1].key, sm_key);
        assert_eq!(scheduler.pending_count(), 0);

        // Cancelling HoverOpen leaves zero pending deadlines.
        assert!(scheduler.schedule(
            hover_key,
            2_290,
            shell_task_priority(ShellTaskId::HoverOpen)
        ));
        assert!(scheduler.cancel(hover_key));
        assert_eq!(scheduler.deadline_ms(hover_key), None);
        assert_eq!(scheduler.pending_count(), 0);
    }
}
