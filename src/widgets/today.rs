//! Today widget metadata and lifecycle.
//!
//! Purely event-driven with zero background polling or idle timer wakeups.

use crate::core::model::{AppState, PanelMode, VisualState};
use crate::runtime::lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle};
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::widgets::{
    CompactPresentation, IslandWidget, ScheduleContext, WidgetId, WidgetLayoutSpec,
    WidgetScheduleEntry,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct TodayWidget;

impl TodayWidget {
    pub const fn new() -> Self {
        Self
    }
}

impl IslandWidget for TodayWidget {
    fn id(&self) -> WidgetId {
        WidgetId("today")
    }

    fn metadata(&self) -> WidgetDescriptor {
        PRODUCTION_WIDGETS.entries()[2]
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let enabled = !state.tray_paused
            && !state.fullscreen_suppressed
            && !state.session_locked
            && !state.screen_off;
        let expanded = state.visual_state == VisualState::Expanded
            && !state.mode_grid_open
            && state.active_mode == PanelMode::Today;
        resolve_lifecycle(LifecycleInput {
            enabled,
            shell_visible: expanded,
            selected: expanded,
            background_work: false,
            expanded,
        })
    }

    fn layout_spec(&self, state: &AppState) -> WidgetLayoutSpec {
        WidgetLayoutSpec {
            compact_width: 190.0,
            compact_height: 36.0,
            expanded_width: 412.0,
            expanded_height: crate::core::layout::today_panel_height_dip(state),
        }
    }

    fn compact_presentation(&self, _state: &AppState, _now_ms: u64) -> Option<CompactPresentation> {
        None
    }

    fn compute_schedule(
        &self,
        _state: &AppState,
        _lifecycle: WidgetLifecycle,
        _now_ms: u64,
        _ctx: ScheduleContext,
        _out: &mut Vec<WidgetScheduleEntry>,
    ) {
        // Calendar deadlines are owned by the app alongside the calendar worker.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_widget_never_schedules_timers() {
        let widget = TodayWidget::new();
        let state = AppState {
            visual_state: VisualState::Expanded,
            active_mode: PanelMode::Today,
            ..Default::default()
        };
        let mut out = Vec::new();
        widget.compute_schedule(
            &state,
            widget.lifecycle(&state),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn today_widget_lifecycle_matches_today_panel_visibility() {
        let widget = TodayWidget::new();
        let mut state = AppState::default();
        assert_eq!(widget.lifecycle(&state), WidgetLifecycle::Hidden);

        state.visual_state = VisualState::Expanded;
        state.active_mode = PanelMode::Today;
        assert_eq!(widget.lifecycle(&state), WidgetLifecycle::Expanded);

        state.mode_grid_open = true;
        assert_eq!(widget.lifecycle(&state), WidgetLifecycle::Hidden);

        state.mode_grid_open = false;
        state.tray_paused = true;
        assert_eq!(widget.lifecycle(&state), WidgetLifecycle::Disabled);
    }
}
