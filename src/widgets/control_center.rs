use crate::{
    core::model::{AppState, PanelMode, PanelTab},
    runtime::{
        lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle},
        registry::{WidgetDescriptor, PRODUCTION_WIDGETS},
    },
    widgets::{
        is_widget_panel_visible, CompactPresentation, IslandWidget, ScheduleContext, WidgetId,
        WidgetLayoutSpec, WidgetScheduleEntry,
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct ControlCenterWidget;

impl IslandWidget for ControlCenterWidget {
    fn id(&self) -> WidgetId {
        WidgetId("control_center")
    }

    fn metadata(&self) -> WidgetDescriptor {
        *PRODUCTION_WIDGETS
            .find_mode(PanelMode::ControlCenter)
            .unwrap()
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let expanded = is_widget_panel_visible(state, PanelTab::ControlCenter);
        resolve_lifecycle(LifecycleInput {
            enabled: state.config.is_widget_enabled(PanelMode::ControlCenter)
                && !(state.tray_paused || state.session_locked || state.screen_off),
            shell_visible: expanded,
            selected: expanded,
            background_work: false,
            expanded,
        })
    }

    fn layout_spec(&self, _state: &AppState) -> WidgetLayoutSpec {
        WidgetLayoutSpec {
            compact_width: 0.,
            compact_height: 0.,
            expanded_width: crate::core::layout::CONTROL_CENTER_WIDTH_DIP,
            expanded_height: crate::core::layout::CONTROL_CENTER_HEIGHT_DIP,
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
    }
}
