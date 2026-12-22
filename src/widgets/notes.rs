use crate::{
    core::model::AppState,
    runtime::{
        lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle},
        registry::{WidgetDescriptor, PRODUCTION_WIDGETS},
    },
    widgets::{
        CompactPresentation, IslandWidget, ScheduleContext, WidgetId, WidgetLayoutSpec,
        WidgetScheduleEntry,
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct NotesWidget;

impl IslandWidget for NotesWidget {
    fn id(&self) -> WidgetId {
        WidgetId("notes")
    }

    fn metadata(&self) -> WidgetDescriptor {
        PRODUCTION_WIDGETS.entries()[3]
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let expanded = state.notes_visible();
        resolve_lifecycle(LifecycleInput {
            enabled: !(state.tray_paused || state.session_locked || state.screen_off),
            shell_visible: expanded,
            selected: expanded,
            background_work: false,
            expanded,
        })
    }

    fn layout_spec(&self, state: &AppState) -> WidgetLayoutSpec {
        WidgetLayoutSpec {
            compact_width: 0.,
            compact_height: 0.,
            expanded_width: crate::core::layout::NOTES_WIDTH_DIP,
            expanded_height: crate::core::layout::notes_panel_height_dip(
                &state.notes,
                crate::core::notes::note_unwrapped_height(&state.notes.text),
            ),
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
