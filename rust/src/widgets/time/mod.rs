//! Time (Waktu) widget domain module: monotonic Timer + Stopwatch (R01-A / R01-B / R01.1).

use crate::core::model::{AppEvent, AppState, PanelMode, PanelTab, VisualState};
use crate::runtime::lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle};
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::runtime::scheduler::TaskPriority;
use crate::widgets::{
    is_widget_panel_visible, CompactPresentation, IslandWidget, ScheduleContext, WidgetId,
    WidgetLayoutSpec, WidgetScheduleEntry, WidgetTaskAction,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct TimeWidget;

impl TimeWidget {
    pub const LOCAL_WATCH: u16 = 1;
    pub const LOCAL_TIMER_COMPLETION: u16 = 2;
    pub const LOCAL_TIMER_TICK: u16 = 3;

    pub const fn new() -> Self {
        Self
    }
}

/// Format countdown remaining time as `MM:SS`.
pub fn format_timer_mmss(remaining_ms: u64) -> String {
    let sec = remaining_ms.div_ceil(1000);
    format!("{:02}:{:02}", sec / 60, sec % 60)
}

/// Format stopwatch elapsed time as `MM:SS.d`.
pub fn format_stopwatch_mmssd(elapsed_ms: u64) -> String {
    let tenths = (elapsed_ms / 100) % 10;
    let total_sec = elapsed_ms / 1000;
    format!("{:02}:{:02}.{tenths}", total_sec / 60, total_sec % 60)
}

impl IslandWidget for TimeWidget {
    fn id(&self) -> WidgetId {
        WidgetId("time")
    }

    fn metadata(&self) -> WidgetDescriptor {
        *PRODUCTION_WIDGETS
            .find_mode(PanelMode::Focus)
            .expect("time widget registered")
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let enabled = !state.tray_paused
            && !state.fullscreen_suppressed
            && !state.session_locked
            && !state.screen_off;
        let expanded = is_widget_panel_visible(state, PanelTab::Time);
        let compact = matches!(state.visual_state, VisualState::Idle)
            && !state.config.hide_when_idle
            && state.active_tab == PanelTab::Time
            && (state.timer.finished || state.timer.running || state.stopwatch.running);
        let background_work = state.timer.running || state.stopwatch.running;
        resolve_lifecycle(LifecycleInput {
            enabled,
            shell_visible: expanded || compact,
            selected: expanded || compact,
            background_work,
            expanded,
        })
    }

    fn layout_spec(&self, _state: &AppState) -> WidgetLayoutSpec {
        WidgetLayoutSpec {
            compact_width: 120.0,
            compact_height: 30.0,
            expanded_width: 392.0,
            expanded_height: 132.0,
        }
    }

    fn compact_presentation(&self, state: &AppState, now_ms: u64) -> Option<CompactPresentation> {
        if state.timer.running || state.timer.finished {
            Some(CompactPresentation {
                primary_text: format_timer_mmss(state.timer.remaining_at(now_ms)),
                secondary_text: "Timer".into(),
                width_override_dip: None,
                show_waveform: false,
            })
        } else if state.stopwatch.running || state.stopwatch.elapsed_ms > 0 {
            Some(CompactPresentation {
                primary_text: format_stopwatch_mmssd(state.stopwatch.elapsed_at(now_ms)),
                secondary_text: "Stopwatch".into(),
                width_override_dip: None,
                show_waveform: false,
            })
        } else {
            None
        }
    }

    fn compute_schedule(
        &self,
        state: &AppState,
        lifecycle: WidgetLifecycle,
        now_ms: u64,
        _ctx: ScheduleContext,
        out: &mut Vec<WidgetScheduleEntry>,
    ) {
        if lifecycle == WidgetLifecycle::Disabled {
            return;
        }

        let panel_visible = is_widget_panel_visible(state, PanelTab::Time);
        let visible = matches!(
            lifecycle,
            WidgetLifecycle::Compact | WidgetLifecycle::Expanded
        );
        let watch_visible = visible
            && state.stopwatch.running
            && (state.time_subtab_stopwatch || (!panel_visible && !state.timer.running));

        if watch_visible {
            out.push(WidgetScheduleEntry::periodic_hint(
                Self::LOCAL_WATCH,
                now_ms + 100,
                TaskPriority::Visual,
            ));
        }

        if state.timer.running {
            let remaining = state.timer.remaining_at(now_ms);
            // Monotonic timer completion deadline is ALWAYS scheduled even when Hidden/Background
            // so background timers complete accurately on time without polling per second.
            out.push(WidgetScheduleEntry::new(
                Self::LOCAL_TIMER_COMPLETION,
                now_ms + remaining,
                TaskPriority::Background,
            ));

            // Per-second UI digit redraw tick is only scheduled when the timer readout is visible.
            if visible && !watch_visible {
                let next_sec_tick = now_ms + 1 + remaining.saturating_sub(1) % 1000;
                out.push(WidgetScheduleEntry::new(
                    Self::LOCAL_TIMER_TICK,
                    next_sec_tick,
                    TaskPriority::Visual,
                ));
            }
        }
    }

    fn on_scheduled_task(
        &mut self,
        local_id: u16,
        _state: &AppState,
        _now_ms: u64,
    ) -> Option<WidgetTaskAction> {
        match local_id {
            Self::LOCAL_WATCH => Some(WidgetTaskAction::Redraw),
            Self::LOCAL_TIMER_COMPLETION | Self::LOCAL_TIMER_TICK => {
                Some(WidgetTaskAction::Dispatch(AppEvent::TickTimers))
            }
            _ => None,
        }
    }

    fn handles_event(&self, event: &AppEvent) -> bool {
        matches!(
            event,
            AppEvent::TimerToggle
                | AppEvent::TimerReset
                | AppEvent::TimerSetMinutes(_)
                | AppEvent::TimerAddMinutes(_)
                | AppEvent::StopwatchToggle
                | AppEvent::StopwatchReset
                | AppEvent::TimeSelectStopwatch(_)
                | AppEvent::TickTimers
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_timer_schedules_only_completion_deadline_without_per_second_ticks() {
        let mut widget = TimeWidget::new();
        let mut s = AppState::default();
        s.timer.running = true;
        s.timer.configured_sec = 60;
        s.timer.remaining_ms = 60_000;
        s.timer.anchor_mono_ms = 1_000;
        s.visual_state = VisualState::Idle;

        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Background);
        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Background,
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert_eq!(
            out,
            vec![WidgetScheduleEntry::new(
                TimeWidget::LOCAL_TIMER_COMPLETION,
                61_000,
                TaskPriority::Background
            )]
        );
        assert_eq!(
            widget.on_scheduled_task(TimeWidget::LOCAL_TIMER_COMPLETION, &s, 61_000),
            Some(WidgetTaskAction::Dispatch(AppEvent::TickTimers))
        );
    }

    #[test]
    fn hidden_stopwatch_schedules_zero_redraw_ticks() {
        let widget = TimeWidget::new();
        let mut s = AppState::default();
        s.stopwatch.running = true;
        s.stopwatch.anchor_mono_ms = 1_000;
        s.active_tab = PanelTab::Music;
        s.visual_state = VisualState::Expanded;

        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Background);
        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Background,
            2_500,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.is_empty(), "hidden stopwatch must not trigger redraws");

        // Monotonic elapsed time still remains accurate while hidden.
        assert_eq!(s.stopwatch.elapsed_at(4_500), 3_500);
    }

    #[test]
    fn expanded_stopwatch_schedules_visual_watch_ticks() {
        let mut widget = TimeWidget::new();
        let mut s = AppState::default();
        s.stopwatch.running = true;
        s.stopwatch.anchor_mono_ms = 1_000;
        s.time_subtab_stopwatch = true;
        s.active_tab = PanelTab::Time;
        s.visual_state = VisualState::Expanded;

        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Expanded,
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert_eq!(
            out,
            vec![WidgetScheduleEntry::periodic_hint(
                TimeWidget::LOCAL_WATCH,
                1_100,
                TaskPriority::Visual
            )]
        );
        assert_eq!(
            widget.on_scheduled_task(TimeWidget::LOCAL_WATCH, &s, 1_100),
            Some(WidgetTaskAction::Redraw)
        );
    }

    #[test]
    fn mode_grid_covering_time_cancels_visual_ticks_but_preserves_timer_deadline_and_stopwatch_elapsed(
    ) {
        let widget = TimeWidget::new();
        let mut s = AppState {
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Time,
            time_subtab_stopwatch: true,
            ..AppState::default()
        };
        s.stopwatch.running = true;
        s.stopwatch.anchor_mono_ms = 1_000;
        s.timer.running = true;
        s.timer.configured_sec = 60;
        s.timer.remaining_ms = 60_000;
        s.timer.anchor_mono_ms = 1_000;

        // Visible: stopwatch visual tick + timer completion are scheduled.
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Expanded);
        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.iter().any(|e| e.local_id == TimeWidget::LOCAL_WATCH));
        assert!(out
            .iter()
            .any(|e| e.local_id == TimeWidget::LOCAL_TIMER_COMPLETION));

        // Open Mode Grid -> panel is covered -> lifecycle drops to Background.
        s.mode_grid_open = true;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Background);
        out.clear();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            2_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(
            !out.iter().any(|e| e.local_id == TimeWidget::LOCAL_WATCH),
            "stopwatch visual tick must stop while covered by Mode Grid"
        );
        assert!(
            !out.iter()
                .any(|e| e.local_id == TimeWidget::LOCAL_TIMER_TICK),
            "timer per-second visual tick must stop while covered by Mode Grid"
        );
        assert_eq!(
            out,
            vec![WidgetScheduleEntry::new(
                TimeWidget::LOCAL_TIMER_COMPLETION,
                61_000,
                TaskPriority::Background
            )],
            "background timer completion deadline must remain scheduled"
        );

        // Close Mode Grid -> returning restores accurate monotonic elapsed time & visual ticks.
        s.mode_grid_open = false;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Expanded);
        assert_eq!(s.stopwatch.elapsed_at(5_250), 4_250);
        out.clear();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            5_250,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.iter().any(|e| e.local_id == TimeWidget::LOCAL_WATCH));
    }

    #[test]
    fn mode_grid_covering_timer_subtab_cancels_per_second_tick_but_keeps_completion() {
        let widget = TimeWidget::new();
        let mut s = AppState {
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Time,
            time_subtab_stopwatch: false,
            ..AppState::default()
        };
        s.timer.running = true;
        s.timer.configured_sec = 30;
        s.timer.remaining_ms = 30_000;
        s.timer.anchor_mono_ms = 1_000;

        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out
            .iter()
            .any(|e| e.local_id == TimeWidget::LOCAL_TIMER_TICK));

        s.mode_grid_open = true;
        out.clear();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_500,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(!out
            .iter()
            .any(|e| e.local_id == TimeWidget::LOCAL_TIMER_TICK));
        assert!(out
            .iter()
            .any(|e| e.local_id == TimeWidget::LOCAL_TIMER_COMPLETION));
    }
}
