use super::*;
use crate::core::lyrics::project_position_sec;

#[cfg(test)]
pub fn snapshot(s: &AppState, g: &OverlayGeometry, now: u64) -> UiState {
    snapshot_with_target(s, g, g, now)
}

pub fn snapshot_with_target(
    s: &AppState,
    target: &OverlayGeometry,
    live: &OverlayGeometry,
    now: u64,
) -> UiState {
    let c = &s.config;
    let d = &s.device;
    let strings = ui_strings(c.language);
    let body = live.local_body;
    let target_body = target.local_body;
    let layout = UiLayout::from_geometry(target, c.scale.factor());
    let mode_idx = PanelMode::ALL
        .iter()
        .position(|&m| m == s.active_mode)
        .unwrap_or(0);
    let mode_acc = if s.active_mode == PanelMode::Music {
        s.media.as_ref().map_or_else(
            || Rgb {
                r: 0x39,
                g: 0xBC,
                b: 0xFF,
            },
            |m| m.accent,
        )
    } else {
        s.active_mode.accent()
    };
    let grid_items = s
        .grid_modes
        .iter()
        .enumerate()
        .take(8)
        .map(|(idx, &mode)| {
            let m_idx = PanelMode::ALL.iter().position(|&x| x == mode).unwrap_or(0);
            let acc = mode.accent();
            GridModeView {
                kind: mode as i32,
                name: strings.mode_names[m_idx].into(),
                accent: (acc.r, acc.g, acc.b),
                selected: mode == s.active_mode,
                focused: s.grid_keyboard_focus && s.grid_focus_idx == idx as i32,
                rect: UiRect::from_body_rel(target.grid_cells[idx], target_body),
            }
        })
        .collect();

    let mut ui = UiState {
        reduced_motion: s.effective_reduced_motion(),
        layout,
        high_contrast: s.high_contrast,
        pinned: s.panel_pinned,
        multi_session: s.has_multi_sessions(),
        mode_grid_open: s.mode_grid_open,
        active_mode_name: strings.mode_names[mode_idx].into(),
        active_mode_accent: (mode_acc.r, mode_acc.g, mode_acc.b),
        grid_items,
        music_volume_open: s.music_volume_open,
        visible: live.visible,
        visual_state: if live.visible {
            (s.visual_state as i32).max(1)
        } else {
            0
        },
        shape: c.shape as i32,
        active_tab: s.active_tab as i32,
        canvas_w: target.surface_dip.width,
        canvas_h: target.surface_dip.height,
        body_x: body.x,
        body_y: body.y,
        body_w: body.width,
        body_h: body.height,
        corner_radius: live.metrics.corner_radius,
        shoulder: live.metrics.shoulder,
        top_gap: live.metrics.top_gap,
        clock_text: s.clock_text.clone(),
        show_mascot: c.show_mascot,
        show_battery: c.show_battery,
        labels: UiLabels::from_ui_strings(strings),
        hud: s.hud.as_ref().map(|h| HudView {
            kind: h.kind as i32,
            value_pct: h.value_pct,
        }),
        audio_available: d.audio_available,
        volume_pct: d.volume_pct,
        muted: d.muted,
        output_name: format_compact_output_name(&d.output_name),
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
    ui.source_app = m.source_app.clone();
    ui.source_badge_kind = classify_source_badge(&m.source_app);
    ui.cover_seed = m.cover_seed;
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
            hash: m.cover_hash,
            rgba8: std::sync::Arc::clone(&m.cover_rgba),
        });
    }
    ui.lyrics_enabled = s.config.lyrics_enabled;
    ui.lyrics_status = s.lyrics.status as i32;
    ui.lyrics_panel_open = s.lyrics_panel_open();
    if !s.lyrics.lines.is_empty() {
        let idx = if s.lyrics.status == LyricsStatus::Unsynced {
            0
        } else {
            (s.active_lyric_idx.max(0) as usize).min(s.lyrics.lines.len() - 1)
        };
        if s.active_lyric_idx >= 0 || s.lyrics.status == LyricsStatus::Unsynced {
            ui.lyrics_line = s.lyrics.lines[idx].text.clone();
        }
        if matches!(
            s.lyrics.status,
            LyricsStatus::Synced | LyricsStatus::Simulated
        ) && s.active_lyric_idx >= 0
        {
            if idx > 0 {
                ui.lyrics_prev_line = s.lyrics.lines[idx - 1].text.clone();
            }
            if idx + 1 < s.lyrics.lines.len() {
                ui.lyrics_next_line = s.lyrics.lines[idx + 1].text.clone();
            }
        }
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

/// Compact verbose Windows WASAPI friendly names (e.g. "Speakers (Realtek(R) Audio)")
/// into clean display names that fit the Device card header without awkward truncation.
pub fn format_compact_output_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() <= 20 {
        return trimmed.to_string();
    }
    if let (Some(open), Some(close)) = (trimmed.find('('), trimmed.rfind(')')) {
        if open > 0 && close > open {
            let head = trimmed[..open].trim();
            let inner = trimmed[open + 1..close].trim();
            let cleaned_inner = inner
                .replace("(R)", "")
                .replace("(TM)", "")
                .replace("High Definition Audio", "")
                .replace("Audio Device", "")
                .replace("Audio", "")
                .replace("Stereo", "")
                .replace("Hands-Free", "");
            let cleaned_inner = cleaned_inner
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '-' || c == ' ')
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !cleaned_inner.is_empty() {
                let compact = format!("{head} ({cleaned_inner})");
                if compact.chars().count() <= 22 {
                    return compact;
                }
            }
            if !head.is_empty() {
                return head.to_string();
            }
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn snapshot_shares_immutable_cover_pixels() {
        let pixels: Arc<[u8]> = vec![0; 16].into();
        let media = MediaTrack {
            cover_w: 2,
            cover_h: 2,
            cover_hash: 42,
            cover_rgba: Arc::clone(&pixels),
            ..Default::default()
        };

        let state = AppState {
            media: Some(media),
            ..Default::default()
        };
        let view = snapshot(&state, &OverlayGeometry::default(), 0);
        let cover = view.cover.expect("media cover should be projected");

        assert_eq!(cover.hash, 42);
        assert!(Arc::ptr_eq(&cover.rgba8, &pixels));
    }

    #[test]
    fn compact_output_name_avoids_awkward_wasapi_truncation() {
        assert_eq!(
            format_compact_output_name("Speakers (Realtek(R) Audio)"),
            "Speakers (Realtek)"
        );
        assert_eq!(
            format_compact_output_name("Speakers (Realtek High Definition Audio)"),
            "Speakers (Realtek)"
        );
        assert_eq!(
            format_compact_output_name("Headphones (2- Sony WH-1000XM5 Stereo)"),
            "Headphones"
        );
        assert_eq!(format_compact_output_name("AirPods Pro"), "AirPods Pro");
    }

    #[test]
    fn music_header_accent_uses_media_or_cyan_instead_of_coral() {
        let mut state = AppState {
            active_mode: PanelMode::Music,
            ..Default::default()
        };
        let view_empty = snapshot(&state, &OverlayGeometry::default(), 0);
        assert_eq!(view_empty.active_mode_accent, (0x39, 0xBC, 0xFF));

        let media = MediaTrack {
            accent: Rgb {
                r: 0x05,
                g: 0xCE,
                b: 0xEC,
            },
            ..Default::default()
        };
        state.media = Some(media);
        let view_playing = snapshot(&state, &OverlayGeometry::default(), 0);
        assert_eq!(view_playing.active_mode_accent, (0x05, 0xCE, 0xEC));

        state.active_mode = PanelMode::Device;
        let view_device = snapshot(&state, &OverlayGeometry::default(), 0);
        assert_eq!(view_device.active_mode_accent, (0x5B, 0xEF, 0xB1));
    }
}
