//! Shell navigation model decoupling `WidgetRegistry` from header tabs (R01-E).
//!
//! Registering 20+ widgets in the registry never adds 20 header buttons; the
//! shell exposes a single Mode switcher pill that opens the Mode Grid, plus
//! optional stepping across active modes.

use crate::core::model::{AppState, PanelMode};
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavigationItem {
    pub index: usize,
    pub mode: PanelMode,
    pub implemented: bool,
    pub selected: bool,
}

/// Return navigation items currently visible in the shell's Mode Grid.
pub fn visible_grid_items(state: &AppState) -> Vec<NavigationItem> {
    state
        .grid_modes
        .iter()
        .enumerate()
        .map(|(index, &mode)| NavigationItem {
            index,
            mode,
            implemented: mode.implemented(),
            selected: mode == state.active_mode,
        })
        .collect()
}

pub fn registered_widgets() -> &'static [WidgetDescriptor] {
    PRODUCTION_WIDGETS.entries()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_many_modes_or_widgets_keeps_single_header_mode_pill() {
        let s = AppState {
            visual_state: crate::core::model::VisualState::Expanded,
            grid_modes: vec![PanelMode::Music; 20],
            ..Default::default()
        };
        let items = visible_grid_items(&s);
        assert_eq!(items.len(), 20);
        // V2 expanded header keeps only Pin + Date/Time (no HeaderMode click) + Settings,
        // and compact bottom switcher never balloons into a 20-button tab strip.
        let g = crate::core::layout::compute_geometry_for_state(
            &s,
            crate::core::layout::WorkAreaDip::default(),
            1.0,
        );
        let controls = crate::core::layout::interactive_controls(&g, &s);
        assert_eq!(
            controls
                .iter()
                .filter(|(z, _)| *z == crate::core::layout::HitZone::HeaderMode)
                .count(),
            0
        );
        assert!(controls.len() <= 12);
    }
}
