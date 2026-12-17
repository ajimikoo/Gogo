//! Modular widget abstraction and built-in widget modules (R01-A / R01-B).
//!
//! Widgets own their identity, metadata, lifecycle classification, layout
//! requirements, presentation helpers, and monotonic update scheduling.
//! Widgets never own or manipulate the main Win32 HWND directly.

pub mod device;
pub mod music;
pub mod time;

use crate::core::model::{AppEffects, AppEvent, AppState, PanelMode, VisualState};
use crate::runtime::lifecycle::WidgetLifecycle;
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::runtime::scheduler::{DeadlineScheduler, TaskPriority};

pub use device::DeviceWidget;
pub use music::MusicWidget;
pub use time::TimeWidget;

/// Shared scheduler task keys used by the shell and built-in widgets.
pub const TASK_FRAME: usize = 1;
pub const TASK_DEADLINE: usize = 2;
pub const TASK_GUARD: usize = 3;
pub const TASK_CLOCK: usize = 4;
pub const TASK_PLAYBACK: usize = 5;
pub const TASK_LYRIC: usize = 6;
pub const TASK_WATCH: usize = 7;
pub const SCHEDULER_TIMER_ID: usize = 8;

/// Monotonic task scheduling priority mapping for core task IDs.
pub fn task_priority(id: usize) -> TaskPriority {
    match id {
        TASK_FRAME | TASK_GUARD | TASK_WATCH | TASK_LYRIC => TaskPriority::Visual,
        _ => TaskPriority::Background,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WidgetId(pub &'static str);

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

/// Unified widget interface for modular registration and scheduling.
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
        out: &mut Vec<(usize, u64, TaskPriority)>,
    );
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
}

impl BuiltInWidgets {
    pub const fn new() -> Self {
        Self {
            music: MusicWidget::new(),
            time: TimeWidget::new(),
            device: DeviceWidget::new(),
        }
    }

    pub fn descriptor(&self, mode: PanelMode) -> Option<&'static WidgetDescriptor> {
        PRODUCTION_WIDGETS.find_mode(mode)
    }

    pub fn registered_count(&self) -> usize {
        PRODUCTION_WIDGETS.entries().len()
    }

    pub fn as_refs(&self) -> [&dyn IslandWidget; 3] {
        [&self.music, &self.time, &self.device]
    }

    /// Collect desired monotonic deadlines from all registered production widgets.
    pub fn collect_schedule(
        &self,
        state: &AppState,
        now_ms: u64,
        ctx: ScheduleContext,
    ) -> [(usize, Option<u64>, TaskPriority); 4] {
        let mut desired = Vec::with_capacity(6);
        for widget in self.as_refs() {
            let lc = widget.lifecycle(state);
            widget.compute_schedule(state, lc, now_ms, ctx, &mut desired);
        }

        let mut deadline = ctx.state_machine_deadline_ms;
        let mut playback = None;
        let mut lyric = None;
        let mut watch = None;
        for (task_id, at, _prio) in desired {
            match task_id {
                TASK_DEADLINE => {
                    deadline = Some(deadline.map_or(at, |cur| cur.min(at)));
                }
                TASK_PLAYBACK => playback = Some(playback.map_or(at, |cur: u64| cur.min(at))),
                TASK_LYRIC => lyric = Some(lyric.map_or(at, |cur: u64| cur.min(at))),
                TASK_WATCH => watch = Some(watch.map_or(at, |cur: u64| cur.min(at))),
                _ => {}
            }
        }

        [
            (TASK_DEADLINE, deadline, task_priority(TASK_DEADLINE)),
            (TASK_PLAYBACK, playback, task_priority(TASK_PLAYBACK)),
            (TASK_LYRIC, lyric, task_priority(TASK_LYRIC)),
            (TASK_WATCH, watch, task_priority(TASK_WATCH)),
        ]
    }
}

/// Apply widget lifecycle + scheduler updates without knowing concrete widget types.
pub fn schedule_widgets_into<'a>(
    widgets: &[&'a dyn IslandWidget],
    state: &AppState,
    now_ms: u64,
    ctx: ScheduleContext,
    scheduler: &mut DeadlineScheduler<usize>,
) -> bool {
    let mut changed = false;
    let mut entries = Vec::with_capacity(8);
    for widget in widgets {
        let lc = widget.lifecycle(state);
        if lc == WidgetLifecycle::Disabled {
            continue;
        }
        widget.compute_schedule(state, lc, now_ms, ctx, &mut entries);
    }

    for (task_id, deadline, priority) in entries {
        changed |= scheduler.schedule(task_id, deadline, priority);
    }
    changed
}

/// Helper checking whether the island shell currently shows expanded content.
#[inline]
pub(crate) fn is_shell_expanded(state: &AppState) -> bool {
    state.visual_state == VisualState::Expanded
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
    use super::*;
    use crate::runtime::registry::RequiredService;

    /// Test-only dummy widget proving a new widget can be registered and driven
    /// through `IslandWidget` + `DeadlineScheduler` without modifying Music,
    /// Time, or Device internals. Absent from production builds (`cfg(test)`).
    struct DummyWidget {
        enabled: bool,
        background_work: bool,
        received_events: usize,
    }

    impl DummyWidget {
        fn new(enabled: bool, background_work: bool) -> Self {
            Self {
                enabled,
                background_work,
                received_events: 0,
            }
        }
    }

    impl IslandWidget for DummyWidget {
        fn id(&self) -> WidgetId {
            WidgetId("test.dummy")
        }

        fn metadata(&self) -> WidgetDescriptor {
            WidgetDescriptor::new(
                "test.dummy",
                PanelMode::Weather,
                "Dummy",
                &[RequiredService::Time],
                true,
                true,
            )
        }

        fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
            crate::runtime::lifecycle::resolve_lifecycle(
                crate::runtime::lifecycle::LifecycleInput {
                    enabled: self.enabled,
                    shell_visible: matches!(
                        state.visual_state,
                        VisualState::Idle | VisualState::CompactMusic | VisualState::Expanded
                    ),
                    selected: state.active_mode == PanelMode::Weather,
                    background_work: self.background_work,
                    expanded: state.visual_state == VisualState::Expanded,
                },
            )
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
            self.enabled.then(|| CompactPresentation {
                primary_text: "28° Clear".into(),
                secondary_text: "Dummy".into(),
                width_override_dip: None,
                show_waveform: false,
            })
        }

        fn compute_schedule(
            &self,
            _state: &AppState,
            lifecycle: WidgetLifecycle,
            now_ms: u64,
            _ctx: ScheduleContext,
            out: &mut Vec<(usize, u64, TaskPriority)>,
        ) {
            match lifecycle {
                WidgetLifecycle::Disabled | WidgetLifecycle::Hidden => {}
                WidgetLifecycle::Background => {
                    out.push((901, now_ms + 5_000, TaskPriority::Background));
                }
                WidgetLifecycle::Compact | WidgetLifecycle::Expanded => {
                    out.push((901, now_ms + 1_000, TaskPriority::Visual));
                }
            }
        }

        fn handles_event(&self, event: &AppEvent) -> bool {
            matches!(event, AppEvent::SelectMode(PanelMode::Weather))
        }
    }

    #[test]
    fn dummy_widget_registers_alongside_builtin_widgets_without_modifying_them() {
        let builtin = BuiltInWidgets::new();
        let mut dummy = DummyWidget::new(true, true);
        let state = AppState {
            visual_state: VisualState::Expanded,
            active_mode: PanelMode::Weather,
            ..AppState::default()
        };

        if dummy.handles_event(&AppEvent::SelectMode(PanelMode::Weather)) {
            dummy.received_events += 1;
        }
        assert_eq!(dummy.received_events, 1);
        assert_eq!(dummy.lifecycle(&state), WidgetLifecycle::Expanded);

        let widgets: [&dyn IslandWidget; 4] =
            [&builtin.music, &builtin.time, &builtin.device, &dummy];
        assert_eq!(builtin.registered_count(), 3);
        assert_eq!(
            route_event_to_mode(&widgets, &AppEvent::SelectMode(PanelMode::Weather)),
            Some(WidgetId("test.dummy"))
        );

        let mut scheduler = DeadlineScheduler::default();
        assert!(schedule_widgets_into(
            &widgets,
            &state,
            1_000,
            ScheduleContext::default(),
            &mut scheduler
        ));
        assert_eq!(scheduler.deadline_ms(901), Some(2_000));

        // Disabled dummy schedules nothing and leaves built-ins intact.
        let disabled = DummyWidget::new(false, true);
        assert_eq!(disabled.lifecycle(&state), WidgetLifecycle::Disabled);
        let mut sched2 = DeadlineScheduler::default();
        let widgets2: [&dyn IslandWidget; 4] =
            [&builtin.music, &builtin.time, &builtin.device, &disabled];
        schedule_widgets_into(
            &widgets2,
            &state,
            1_000,
            ScheduleContext::default(),
            &mut sched2,
        );
        assert_eq!(sched2.deadline_ms(901), None);
    }
}
