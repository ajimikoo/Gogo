use super::*;
use crate::core::lyrics::project_position_sec;

pub fn snapshot(s: &AppState, g: &OverlayGeometry, now: u64) -> UiState {
    let c = &s.config;
    let d = &s.device;
    let body = g.local_body;
    let mut ui = UiState {
        pinned: s.panel_pinned,
        multi_session: s.has_multi_sessions(),
        visible: g.visible,
        visual_state: if g.visible {
            (s.visual_state as i32).max(1)
        } else {
            0
        },
        shape: c.shape as i32,
        active_tab: s.active_tab as i32,
        canvas_w: g.surface_dip.width,
        canvas_h: g.surface_dip.height,
        body_x: body.x,
        body_y: body.y,
        body_w: body.width,
        body_h: body.height,
        corner_radius: g.metrics.corner_radius,
        shoulder: g.metrics.shoulder,
        top_gap: g.metrics.top_gap,
        clock_text: s.clock_text.clone(),
        show_mascot: c.show_mascot,
        show_battery: c.show_battery,
        labels: UiLabels::from_ui_strings(ui_strings(c.language)),
        hud: s.hud.as_ref().map(|h| HudView {
            kind: h.kind as i32,
            value_pct: h.value_pct,
        }),
        audio_available: d.audio_available,
        volume_pct: d.volume_pct,
        muted: d.muted,
        output_name: d.output_name.clone(),
        has_battery: d.has_battery,
        battery_pct: d.battery_pct,
        charging: d.charging,
        brightness_supported: d.brightness_supported,
        brightness_pct: d.brightness_pct,
        ..Default::default()
    };
    let mut accent = s.active_mode.accent();
    if s.active_tab == PanelTab::Music || s.visual_state == VisualState::CompactMusic {
        if let Some(m) = &s.media {
            accent = m.accent;
            music(&mut ui, s, m, now);
        }
    }
    ui.accent = (accent.r, accent.g, accent.b);
    time(&mut ui, s, now);
    if s.visual_state == VisualState::Idle {
        match s.active_tab {
            PanelTab::Time if s.timer.finished || s.timer.running || s.stopwatch.running => {
                ui.show_mascot = false;
                ui.show_battery = false;
                ui.clock_text = if s.timer.finished {
                    ui.labels.timer_finished.clone()
                } else if s.stopwatch.running && (s.time_subtab_stopwatch || !s.timer.running) {
                    ui.stopwatch_text.clone()
                } else {
                    ui.timer_text.clone()
                };
            }
            PanelTab::Device if d.audio_available => {
                ui.show_mascot = false;
                ui.clock_text = if d.muted {
                    ui.labels.hud_muted.clone()
                } else {
                    format_percent(d.volume_pct)
                };
            }
            _ => {}
        }
    }
    ui
}

fn music(ui: &mut UiState, s: &AppState, m: &MediaTrack, now: u64) {
    ui.has_media = true;
    ui.title = m.title.clone();
    ui.artist = m.artist.clone();
    ui.playing = m.playing;
    ui.duration_sec = m.duration_sec;
    ui.position_sec = if m.simulated {
        m.position_sec
    } else {
        project_position_sec(m, now)
    };
    ui.can_play_pause = m.can_play_pause;
    ui.can_prev = m.can_prev;
    ui.can_next = m.can_next;
    ui.can_seek = m.can_seek;
    ui.simulated = m.simulated;
    if m.cover_w > 0 && m.cover_h > 0 {
        ui.cover = Some(CoverImage {
            w: m.cover_w as u32,
            h: m.cover_h as u32,
            rgba8: m.cover_rgba.clone(),
        });
    }
    ui.lyrics_enabled = s.config.lyrics_enabled;
    ui.lyrics_status = s.lyrics.status as i32;
    ui.lyrics_panel_open = s.lyrics_panel_open();
    let i = if s.lyrics.status == LyricsStatus::Unsynced {
        0
    } else {
        s.active_lyric_idx as usize
    };
    if let Some(line) = s.lyrics.lines.get(i) {
        ui.lyrics_line = line.text.clone();
    }
}

fn time(ui: &mut UiState, s: &AppState, now: u64) {
    let left = s.timer.remaining_at(now).div_ceil(1000);
    let ms = s.stopwatch.elapsed_at(now);
    ui.time_show_stopwatch = s.time_subtab_stopwatch;
    ui.timer_text = format!("{:02}:{:02}", left / 60, left % 60);
    ui.timer_running = s.timer.running;
    ui.timer_finished = s.timer.finished;
    ui.timer_minutes = s.timer.configured_minutes() as i32;
    ui.stopwatch_text = format!("{:02}:{:02}.{}", ms / 60000, ms / 1000 % 60, ms / 100 % 10);
    ui.stopwatch_running = s.stopwatch.running;
}

pub fn settings(c: &AppConfig) -> SettingsState {
    SettingsState {
        shape: c.shape as i32,
        scale: c.scale as i32,
        language: c.language as i32,
        hide_when_idle: c.hide_when_idle,
        reduced_motion: c.reduced_motion,
        show_mascot: c.show_mascot,
        show_battery: c.show_battery,
        hotkey_enabled: c.hotkey_enabled,
        lyrics_enabled: c.lyrics_enabled,
        lyrics_online_enabled: c.lyrics_online_enabled,
        labels: SettingsLabels::from_language(c.language as i32),
    }
}

pub fn setting_event(a: SettingsAction, c: &AppConfig) -> Option<AppEvent> {
    use SettingsAction as A;
    Some(match a {
        A::SetShape(v) => SetShape(if v == 1 {
            OverlayShape::Capsule
        } else {
            OverlayShape::Notch
        }),
        A::SetScale(v) => SetScale(match v {
            0 => PanelScale::Small,
            2 => PanelScale::Large,
            _ => PanelScale::Standard,
        }),
        A::SetLanguage(v) => SetLanguage(if v == 1 { Language::En } else { Language::Id }),
        A::SetHideWhenIdle(v) => SetHideWhenIdle(v),
        A::SetReducedMotion(v) => SetReducedMotion(v),
        A::SetShowMascot(v) => SetShowMascot(v),
        A::SetShowBattery(v) => SetShowBattery(v),
        A::SetHotkeyEnabled(v) => SetHotkeyEnabled(v),
        A::SetLyricsOnlineEnabled(v) => SetLyricsOnlineEnabled(v),
        A::SetLyricsEnabled(v) if v != c.lyrics_enabled => ToggleLyricsClicked,
        A::ResetDefaults => ResetDefaults {
            language: c.language,
        },
        _ => return None,
    })
}
