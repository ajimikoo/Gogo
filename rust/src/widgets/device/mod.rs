//! Device & HUD widget domain module (R01-A / R01-B).

use crate::core::model::{AppEvent, AppState, PanelMode, PanelTab, VisualState};
use crate::runtime::lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle};
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::runtime::scheduler::TaskPriority;
use crate::widgets::{
    is_shell_expanded, CompactPresentation, IslandWidget, ScheduleContext, WidgetId,
    WidgetLayoutSpec,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceWidget;

impl DeviceWidget {
    pub const fn new() -> Self {
        Self
    }
}

impl IslandWidget for DeviceWidget {
    fn id(&self) -> WidgetId {
        WidgetId("device")
    }

    fn metadata(&self) -> WidgetDescriptor {
        *PRODUCTION_WIDGETS
            .find_mode(PanelMode::Device)
            .expect("device widget registered")
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let enabled = !state.tray_paused
            && !state.fullscreen_suppressed
            && !state.session_locked
            && !state.screen_off;
        let expanded = is_shell_expanded(state) && state.active_tab == PanelTab::Device;
        let compact = state.visual_state == VisualState::Hud;
        resolve_lifecycle(LifecycleInput {
            enabled,
            shell_visible: expanded || compact,
            selected: expanded || compact,
            background_work: false,
            expanded,
        })
    }

    fn layout_spec(&self, _state: &AppState) -> WidgetLayoutSpec {
        WidgetLayoutSpec {
            compact_width: 192.0,
            compact_height: 30.0,
            expanded_width: 392.0,
            expanded_height: 132.0,
        }
    }

    fn compact_presentation(&self, state: &AppState, _now_ms: u64) -> Option<CompactPresentation> {
        let hud = state.hud.as_ref()?;
        Some(CompactPresentation {
            primary_text: format!("{:?}", hud.kind),
            secondary_text: format!("{}%", hud.value_pct),
            width_override_dip: None,
            show_waveform: false,
        })
    }

    fn compute_schedule(
        &self,
        _state: &AppState,
        _lifecycle: WidgetLifecycle,
        _now_ms: u64,
        _ctx: ScheduleContext,
        _out: &mut Vec<(usize, u64, TaskPriority)>,
    ) {
        // Event-driven via Core Audio COM callbacks & Win32 power broadcast notifications.
    }

    fn handles_event(&self, event: &AppEvent) -> bool {
        matches!(
            event,
            AppEvent::RealDeviceUpdated { .. }
                | AppEvent::DeviceMuteToggleClicked
                | AppEvent::DeviceVolumeRatio(_)
                | AppEvent::DeviceVolumeDelta(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_widget_never_schedules_periodic_polling_tasks() {
        let widget = DeviceWidget::new();
        let mut s = AppState::default();
        s.visual_state = VisualState::Expanded;
        s.active_tab = PanelTab::Device;
        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Expanded,
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.is_empty());
    }
}
