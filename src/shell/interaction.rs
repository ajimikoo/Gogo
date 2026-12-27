//! Shell pointer, keyboard focus, and hit-test routing using `shell::geometry` (R01-D / R01-F).

use crate::core::model::{AppEvent, AppState};
use crate::shell::geometry::{
    interactive_controls, track_ratio, HitZone, OverlayGeometry, RectDip,
};

/// Ordered interactive control list derived directly from `OverlayGeometry`.
#[inline]
pub fn focus_controls(geom: &OverlayGeometry, state: &AppState) -> Vec<(HitZone, RectDip)> {
    interactive_controls(geom, state)
}

/// Compute next or previous keyboard focus zone from the canonical control list.
pub fn step_focus(
    geom: &OverlayGeometry,
    state: &AppState,
    current: HitZone,
    reverse: bool,
) -> HitZone {
    let order = focus_controls(geom, state);
    if order.is_empty() {
        return HitZone::Outside;
    }
    let n = order.len();
    let idx = order.iter().position(|(z, _)| *z == current);
    let next = if reverse {
        (idx.unwrap_or(0) + n - 1) % n
    } else {
        (idx.unwrap_or(n - 1) + 1) % n
    };
    order[next].0
}

/// Find the focus ring rectangle for a focused `HitZone`, if any.
pub fn focus_rect(geom: &OverlayGeometry, state: &AppState, focus: HitZone) -> Option<RectDip> {
    focus_controls(geom, state)
        .into_iter()
        .find(|(z, _)| *z == focus)
        .map(|(_, rect)| rect)
}

/// Compute a drag/click event for slider zones (`SeekBar`, `MusicVolumeTrack`, `DeviceVolumeBar`)
/// directly from `OverlayGeometry` tracks rather than hardcoded pixel constants.
pub fn slider_event(geom: &OverlayGeometry, zone: HitZone, local_dip_x: f32) -> Option<AppEvent> {
    match zone {
        HitZone::SeekBar => Some(AppEvent::SeekRatio(track_ratio(
            geom.seek_track,
            local_dip_x,
        ))),
        HitZone::MusicVolumeTrack => Some(AppEvent::DeviceVolumeRatio(track_ratio(
            geom.music_vol_track,
            local_dip_x,
        ))),
        HitZone::DeviceBrightness => Some(AppEvent::DeviceAction(
            crate::core::model::DeviceAction::Brightness(
                (track_ratio(geom.brightness_track, local_dip_x) * 100.).round() as i32,
            ),
        )),
        HitZone::DeviceVolumeBar => Some(AppEvent::DeviceVolumeRatio(track_ratio(
            geom.device_vol_track,
            local_dip_x,
        ))),
        _ => None,
    }
}

/// Map a clickable `HitZone` into its domain `AppEvent`.
pub fn zone_activation_event(zone: HitZone, state: &AppState) -> Option<AppEvent> {
    match zone {
        HitZone::TabMusic => Some(AppEvent::SelectTab(crate::core::model::PanelTab::Music)),
        HitZone::TabTime => Some(AppEvent::SelectTab(crate::core::model::PanelTab::Time)),
        HitZone::TabDevice => Some(AppEvent::SelectTab(crate::core::model::PanelTab::Device)),
        HitZone::TaskInput => Some(AppEvent::TaskInputFocus(true)),
        HitZone::TaskSubmit => Some(AppEvent::TaskDraftSubmit),
        HitZone::TaskClearDone => Some(AppEvent::TaskClearCompleted),
        HitZone::TaskRow(idx) => state
            .tasks
            .visible_ordered()
            .nth(idx as usize)
            .map(|item| AppEvent::TaskToggle(item.id)),
        HitZone::TaskDelete(idx) => state
            .tasks
            .visible_ordered()
            .nth(idx as usize)
            .map(|item| AppEvent::TaskDelete(item.id)),
        HitZone::HeaderMode => Some(AppEvent::ToggleModeGrid),
        HitZone::HeaderPin => Some(AppEvent::TogglePinClicked),
        HitZone::HeaderSettings => Some(AppEvent::SettingsClicked),
        zone if zone.is_grid_cell_zone() => state
            .grid_modes
            .get(zone.grid_cell_index() as usize)
            .copied()
            .map(AppEvent::SelectMode),
        HitZone::SessionPrev => Some(AppEvent::SessionPrevClicked),
        HitZone::SessionNext | HitZone::SessionCycle => Some(AppEvent::SessionNextClicked),
        HitZone::MusicLyric => Some(AppEvent::ToggleLyricsClicked),
        HitZone::Call(accept) => Some(AppEvent::ResolveCall(accept)),
        HitZone::Footer(0) => Some(AppEvent::SelectTab(crate::core::model::PanelTab::Music)),
        HitZone::Footer(1) => Some(AppEvent::SelectTab(crate::core::model::PanelTab::Time)),
        HitZone::Footer(_) => None,
        HitZone::LyricLine(offset) => {
            let m = state.media.as_ref()?;
            let line = state
                .lyrics
                .lines
                .get((state.active_lyric_idx + offset) as usize)?;
            (state.has_synced_lyrics() && m.can_seek && m.duration_sec > 0)
                .then(|| AppEvent::SeekRatio(line.time_ms as f32 / (1000. * m.duration_sec as f32)))
        }
        HitZone::MusicVolume | HitZone::MusicVolumeClose => {
            Some(AppEvent::ToggleMusicVolumeClicked)
        }
        HitZone::PlayPause => Some(AppEvent::PlayPauseClicked),
        HitZone::Prev => Some(AppEvent::PrevTrackClicked),
        HitZone::Next => Some(AppEvent::NextTrackClicked),
        HitZone::Device(action) => Some(AppEvent::DeviceAction(action)),
        HitZone::DeviceMute => Some(AppEvent::DeviceMuteToggleClicked),
        HitZone::FocusPreset(i) => {
            let presets = if state.timer.mode == crate::core::model::PomodoroMode::Break {
                &crate::core::model::BREAK_PRESETS
            } else {
                &crate::core::model::FOCUS_PRESETS
            };
            presets
                .get(i as usize)
                .copied()
                .map(AppEvent::TimerSetMinutes)
        }
        HitZone::FocusMode => Some(AppEvent::SelectPomodoroMode(
            crate::core::model::PomodoroMode::Focus,
        )),
        HitZone::BreakMode => Some(AppEvent::SelectPomodoroMode(
            crate::core::model::PomodoroMode::Break,
        )),
        HitZone::TimerReset => Some(AppEvent::TimerReset),
        HitZone::TimerExtend => Some(AppEvent::TimerExtendMinutes(5)),
        HitZone::TimerStepMinus => Some(AppEvent::TimerAddMinutes(-5)),
        HitZone::TimerStepPlus => Some(AppEvent::TimerAddMinutes(5)),
        HitZone::BreakSkip => Some(AppEvent::SelectPomodoroMode(
            crate::core::model::PomodoroMode::Focus,
        )),
        HitZone::TogglePresets => Some(AppEvent::TogglePresets),
        HitZone::TimerToggle => Some(AppEvent::TimerToggle),
        HitZone::PomodoroDismiss => Some(AppEvent::PomodoroDismiss),
        HitZone::PomodoroContinue => Some(AppEvent::PomodoroContinue),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::layout::WorkAreaDip;
    use crate::core::model::PanelTab;
    use crate::core::model::VisualState;

    #[test]
    fn slider_event_uses_geometry_track_bounds() {
        let mut s = AppState::default();
        s.visual_state = VisualState::Expanded;
        s.active_tab = PanelTab::Music;
        s.media = Some(s.playlist[0].clone());
        let g = crate::shell::geometry::compute_geometry_for_state(&s, WorkAreaDip::default(), 1.0);
        let mid_x = g.seek_track.x + g.seek_track.width * 0.5;
        match slider_event(&g, HitZone::SeekBar, mid_x) {
            Some(AppEvent::SeekRatio(r)) => assert!((r - 0.5).abs() < 0.01),
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn compact_has_no_focusable_controls() {
        let mut state = AppState {
            visual_state: VisualState::CompactMusic,
            ..Default::default()
        };
        state.media = Some(state.playlist[0].clone());
        let geometry =
            crate::shell::geometry::compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
        assert!(focus_controls(&geometry, &state).is_empty());
    }

    #[test]
    fn tab_focus_cycles_over_canonical_controls_and_returns_valid_rects() {
        let s = AppState {
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Device,
            ..Default::default()
        };
        let g = crate::shell::geometry::compute_geometry_for_state(&s, WorkAreaDip::default(), 1.0);
        let controls = focus_controls(&g, &s);
        assert!(controls.len() >= 5);
        let first = step_focus(&g, &s, HitZone::Outside, false);
        assert_eq!(first, controls[0].0);
        let rect = focus_rect(&g, &s, first).unwrap();
        assert_eq!(rect, controls[0].1);
    }
}
