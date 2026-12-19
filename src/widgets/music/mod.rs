//! Music widget domain module (R01-A / R01-B / R01.1).

use crate::core::model::{AppEvent, AppState, MediaTrack, PanelMode, PanelTab, VisualState};
use crate::runtime::lifecycle::{resolve_lifecycle, LifecycleInput, WidgetLifecycle};
use crate::runtime::registry::{WidgetDescriptor, PRODUCTION_WIDGETS};
use crate::runtime::scheduler::TaskPriority;
use crate::widgets::{
    is_widget_panel_visible, CompactPresentation, IslandWidget, ScheduleContext, WidgetId,
    WidgetLayoutSpec, WidgetScheduleEntry, WidgetTaskAction,
};

pub use crate::core::layout::{
    COMPACT_HEIGHT_DIP as COMPACT_MUSIC_HEIGHT_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP,
    COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_MUSIC_WIDTH_DIP,
    EXPANDED_WIDTH_DIP as EXPANDED_MUSIC_WIDTH_DIP,
    MUSIC_LYRICS_HEIGHT_DIP as EXPANDED_MUSIC_LYRICS_HEIGHT_DIP,
    MUSIC_PANEL_HEIGHT_DIP as EXPANDED_MUSIC_HEIGHT_DIP,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct MusicWidget;

impl MusicWidget {
    pub const LOCAL_PLAYBACK: u16 = 1;
    pub const LOCAL_LYRIC: u16 = 2;

    pub const fn new() -> Self {
        Self
    }
}

/// Project current track playback position in whole seconds using monotonic anchor.
#[inline]
pub fn project_position_sec(media: &MediaTrack, now_ms: u64) -> u32 {
    if !media.playing || media.anchor_mono_ms == 0 {
        return media.position_sec;
    }
    let delta_sec = now_ms.saturating_sub(media.anchor_mono_ms) / 1000;
    let base = media.anchor_position_sec.saturating_add(delta_sec as u32);
    if media.duration_sec > 0 {
        base.min(media.duration_sec)
    } else {
        base
    }
}

/// Project current track playback position in milliseconds using monotonic anchor.
#[inline]
pub fn project_position_ms(media: &MediaTrack, now_ms: u64) -> u64 {
    if !media.playing || media.anchor_mono_ms == 0 {
        return media.position_sec as u64 * 1000;
    }
    let base =
        media.anchor_position_sec as u64 * 1000 + now_ms.saturating_sub(media.anchor_mono_ms);
    if media.duration_sec > 0 {
        base.min(media.duration_sec as u64 * 1000)
    } else {
        base
    }
}

impl IslandWidget for MusicWidget {
    fn id(&self) -> WidgetId {
        WidgetId("music")
    }

    fn metadata(&self) -> WidgetDescriptor {
        *PRODUCTION_WIDGETS
            .find_mode(PanelMode::Music)
            .expect("music widget registered")
    }

    fn lifecycle(&self, state: &AppState) -> WidgetLifecycle {
        let enabled = !state.tray_paused
            && !state.fullscreen_suppressed
            && !state.session_locked
            && !state.screen_off;
        let expanded = is_widget_panel_visible(state, PanelTab::Music);
        let compact = state.visual_state == VisualState::CompactMusic;
        let playing = state.media.as_ref().is_some_and(|m| m.playing);
        resolve_lifecycle(LifecycleInput {
            enabled,
            shell_visible: expanded || compact,
            selected: expanded || compact,
            background_work: playing,
            expanded,
        })
    }

    fn layout_spec(&self, state: &AppState) -> WidgetLayoutSpec {
        use crate::core::layout::{PAUSED_WIDTH_DIP, WIDE_LYRICS_WIDTH_DIP};
        let wide = state.lyrics_panel_open();
        WidgetLayoutSpec {
            compact_width: if state.signal() == crate::core::model::Signal::Pause {
                PAUSED_WIDTH_DIP
            } else {
                COMPACT_MUSIC_WIDTH_DIP
            },
            compact_height: COMPACT_MUSIC_HEIGHT_DIP,
            expanded_width: if wide {
                WIDE_LYRICS_WIDTH_DIP
            } else {
                EXPANDED_MUSIC_WIDTH_DIP
            },
            expanded_height: if wide {
                EXPANDED_MUSIC_LYRICS_HEIGHT_DIP
            } else {
                EXPANDED_MUSIC_HEIGHT_DIP
            },
        }
    }
    fn compact_presentation(&self, state: &AppState, _now_ms: u64) -> Option<CompactPresentation> {
        let media = state.media.as_ref()?;
        let lyric_text = if state.signal().lyrics(media.playing)
            && state.caller.is_none()
            && state.config.lyrics_enabled
            && matches!(
                state.lyrics.status,
                crate::core::model::LyricsStatus::Synced
                    | crate::core::model::LyricsStatus::Simulated
            ) {
            state
                .lyrics
                .lines
                .get(state.active_lyric_idx as usize)
                .map(|l| l.text.trim().to_string())
                .filter(|t| !t.is_empty())
        } else {
            None
        };
        let show_waveform =
            state.signal() == crate::core::model::Signal::Wave && state.hud.is_none();
        let primary_text = lyric_text.unwrap_or_else(|| state.clock_text.clone());
        Some(CompactPresentation {
            primary_text,
            secondary_text: String::new(),
            width_override_dip: None,
            show_waveform,
        })
    }

    fn compute_schedule(
        &self,
        state: &AppState,
        lifecycle: WidgetLifecycle,
        now_ms: u64,
        _ctx: ScheduleContext,
        out: &mut Vec<WidgetScheduleEntry>,
    ) {
        if !matches!(
            lifecycle,
            WidgetLifecycle::Compact | WidgetLifecycle::Expanded
        ) {
            return;
        }
        let Some(media) = state
            .media
            .as_ref()
            .filter(|m| m.playing && m.duration_sec > 0)
        else {
            return;
        };

        if lifecycle == WidgetLifecycle::Expanded {
            out.push(WidgetScheduleEntry::periodic_hint(
                Self::LOCAL_PLAYBACK,
                now_ms + 1000,
                TaskPriority::Background,
            ));
        }
        if state.config.lyrics_enabled
            && (lifecycle == WidgetLifecycle::Expanded
                || (state.caller.is_none() && state.signal().lyrics(media.playing)))
        {
            let pos = project_position_ms(media, now_ms);
            if let Some(next_line) = state.lyrics.lines.iter().find(|l| l.time_ms as u64 > pos) {
                out.push(WidgetScheduleEntry::new(
                    Self::LOCAL_LYRIC,
                    now_ms + next_line.time_ms as u64 - pos + 8,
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
            Self::LOCAL_PLAYBACK => Some(WidgetTaskAction::Dispatch(AppEvent::PlaybackTick1s)),
            Self::LOCAL_LYRIC => Some(WidgetTaskAction::Dispatch(AppEvent::LyricTick)),
            _ => None,
        }
    }

    fn handles_event(&self, event: &AppEvent) -> bool {
        matches!(
            event,
            AppEvent::PlayPauseClicked
                | AppEvent::PrevTrackClicked
                | AppEvent::NextTrackClicked
                | AppEvent::SeekRatio(_)
                | AppEvent::CycleMediaSession
                | AppEvent::SessionPrevClicked
                | AppEvent::SessionNextClicked
                | AppEvent::ToggleLyricsClicked
                | AppEvent::SetLyricsOnlineEnabled(_)
                | AppEvent::ToggleMusicVolumeClicked
                | AppEvent::LyricsUpdated(_)
                | AppEvent::LyricTick
                | AppEvent::PlaybackTick1s
                | AppEvent::RealMediaUpdated { .. }
                | AppEvent::ToggleSimulatedMedia
                | AppEvent::ClearMedia
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::{LyricLine, LyricsState};

    #[test]
    fn music_lifecycle_distinguishes_compact_expanded_background_and_disabled() {
        let widget = MusicWidget::new();
        let mut s = AppState::default();
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Hidden);

        let mut track = s.playlist[0].clone();
        track.playing = true;
        track.anchor_mono_ms = 1_000;
        track.anchor_position_sec = 10;
        s.media = Some(track);
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Background);

        s.visual_state = VisualState::CompactMusic;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Compact);

        s.visual_state = VisualState::Expanded;
        s.active_tab = PanelTab::Music;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Expanded);

        s.tray_paused = true;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Disabled);
    }

    #[test]
    fn hidden_music_does_not_schedule_ui_ticks() {
        let mut widget = MusicWidget::new();
        let mut s = AppState::default();
        let mut track = s.playlist[0].clone();
        track.playing = true;
        track.duration_sec = 120;
        track.position_sec = 0;
        track.anchor_position_sec = 0;
        track.anchor_mono_ms = 1_000;
        s.media = Some(track);
        s.config.lyrics_enabled = true;
        s.lyrics = LyricsState {
            lines: vec![LyricLine {
                time_ms: 5_000,
                text: "Hello".into(),
            }],
            ..LyricsState::default()
        };

        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Background,
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out.is_empty(), "hidden/background music must not tick UI");

        s.visual_state = VisualState::Expanded;
        s.active_tab = PanelTab::Music;
        widget.compute_schedule(
            &s,
            WidgetLifecycle::Expanded,
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(out
            .iter()
            .any(|e| e.local_id == MusicWidget::LOCAL_PLAYBACK));
        assert!(out.iter().any(|e| e.local_id == MusicWidget::LOCAL_LYRIC));
        assert_eq!(
            widget.on_scheduled_task(MusicWidget::LOCAL_PLAYBACK, &s, 2_000),
            Some(WidgetTaskAction::Dispatch(AppEvent::PlaybackTick1s))
        );
        assert_eq!(
            widget.on_scheduled_task(MusicWidget::LOCAL_LYRIC, &s, 6_000),
            Some(WidgetTaskAction::Dispatch(AppEvent::LyricTick))
        );
    }

    #[test]
    fn position_projection_clamps_to_duration() {
        let mut track = AppState::default().playlist[0].clone();
        track.playing = true;
        track.duration_sec = 20;
        track.anchor_position_sec = 18;
        track.anchor_mono_ms = 1_000;
        assert_eq!(project_position_sec(&track, 6_000), 20);
        assert_eq!(project_position_ms(&track, 6_000), 20_000);
    }

    #[test]
    fn mode_grid_covering_music_cancels_playback_and_lyric_ticks() {
        let widget = MusicWidget::new();
        let mut s = AppState::default();
        let mut track = s.playlist[0].clone();
        track.playing = true;
        track.duration_sec = 180;
        track.position_sec = 10;
        track.anchor_position_sec = 10;
        track.anchor_mono_ms = 1_000;
        s.media = Some(track);
        s.config.lyrics_enabled = true;
        s.lyrics = LyricsState {
            lines: vec![LyricLine {
                time_ms: 15_000,
                text: "Line".into(),
            }],
            ..LyricsState::default()
        };
        s.visual_state = VisualState::Expanded;
        s.active_tab = PanelTab::Music;

        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Expanded);
        let mut out = Vec::new();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert_eq!(out.len(), 2);

        // Mode Grid covers Music panel -> no playback or lyric ticks scheduled.
        s.mode_grid_open = true;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Background);
        out.clear();
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert!(
            out.is_empty(),
            "music must not schedule playback or lyric redraws behind Mode Grid"
        );

        // Closing Mode Grid resumes visual ticks cleanly.
        s.mode_grid_open = false;
        assert_eq!(widget.lifecycle(&s), WidgetLifecycle::Expanded);
        widget.compute_schedule(
            &s,
            widget.lifecycle(&s),
            1_000,
            ScheduleContext::default(),
            &mut out,
        );
        assert_eq!(out.len(), 2);
    }
}
