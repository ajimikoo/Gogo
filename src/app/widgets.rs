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
    let layout = UiLayout::from_geometry(target, target.ui_scale);
    let mode_idx = PanelMode::ALL
        .iter()
        .position(|&m| m == s.active_mode)
        .unwrap_or(0);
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
                name: if mode == PanelMode::Focus {
                    "Pomodoro"
                } else {
                    strings.mode_names[m_idx]
                }
                .into(),
                accent: (acc.r, acc.g, acc.b),
                selected: mode == s.active_mode,
                focused: s.grid_keyboard_focus && s.grid_focus_idx == idx as i32,
                rect: UiRect::from_body_rel(target.grid_cells[idx], target_body),
            }
        })
        .collect();

    let mut ui = UiState {
        motion_state: s.into(),
        slow_motion: c.slow_motion,
        indonesian: c.language == Language::Id,
        break_mode: s.timer.mode == PomodoroMode::Break,
        break_minutes: s.timer.break_minutes,
        sessions_done: s.timer.sessions_done,
        daily_focus_minutes: s.config.daily_focus_minutes,
        daily_focus_sessions: s.config.daily_focus_sessions,
        timer_remaining_ms: s.timer.remaining_at(now),
        reduced_motion: s.effective_reduced_motion(),
        layout,
        high_contrast: s.high_contrast,
        pinned: s.panel_pinned,
        multi_session: s.has_multi_sessions(),
        mode_grid_open: s.mode_grid_open,
        pages_visible: s.pages_until.is_some_and(|end| now < end),
        active_mode_name: strings.mode_names[mode_idx].into(),
        skin: if s.high_contrast {
            SurfaceSkin::AppleOled
        } else {
            c.surface_skin
        },
        hover: s.hover_inside,
        hovered_zone: s.hovered_zone,
        active_mode_accent: (10, 132, 255),
        grid_items,
        music_volume_open: s.inline_volume(),
        hud_detail: crate::shell::geometry::hud_detail(s),
        caller: s.incoming.clone().or_else(|| s.caller.clone()),
        waiting: (usize::from(s.low_pending)
            + usize::from(s.timer.finished)
            + usize::from(s.incoming.is_some()))
        .saturating_sub(usize::from(
            s.hud.as_ref().is_some_and(|h| h.expires_ms == u64::MAX),
        )),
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
        clock_text: current_clock().2,
        show_mascot: c.show_mascot,
        show_battery: s.power_visible(),
        labels: UiLabels::from_ui_strings(strings),
        device: d.clone(),
        connected: s.connected.clone(),
        flash: s.flash_until.is_some(),

        hud: s.hud.as_ref().map(|h| HudView {
            kind: h.kind,
            flag: h.flag,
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

    if s.active_tab == PanelTab::Music || s.visual_state == VisualState::CompactMusic {
        if let Some(m) = &s.media {
            music(&mut ui, s, m, now);
        }
    }
    ui.accent = (10, 132, 255);
    time(&mut ui, s, now);
    let duration = s.timer.configured_sec.max(1) as u64 * 1000;
    ui.timer_progress = (s.timer.remaining_at(now).min(duration) * 100 / duration) as u8;
    if s.visual_state == VisualState::Expanded {
        let lt = unsafe { GetLocalTime() };
        let months = if c.language == Language::Id {
            [
                "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
            ]
        } else {
            [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ]
        };
        let weekdays = if c.language == Language::Id {
            ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"]
        } else {
            ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
        };
        ui.clock_text = format!(
            "{}, {} {}  {}",
            weekdays[lt.wDayOfWeek as usize],
            lt.wDay,
            months[lt.wMonth as usize - 1],
            ui.clock_text
        );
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
    let cover_accent = if m.accent.r == 0 && m.accent.g == 0 && m.accent.b == 0 {
        if m.cover_w > 0 && m.cover_h > 0 && !m.cover_rgba.is_empty() {
            crate::core::color::accent_from_rgba(&m.cover_rgba, m.cover_w, m.cover_h)
        } else {
            crate::core::color::FALLBACK_ACCENT
        }
    } else {
        m.accent
    };
    ui.cover_accent = (cover_accent.r, cover_accent.g, cover_accent.b);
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
    ui.lyric_index = s.active_lyric_idx;
    ui.lyric_track_key.clone_from(&s.lyrics.track_key);
    ui.lyrics_status = s.lyrics.status as i32;
    ui.lyrics_panel_open = s.lyrics_panel_open();
    if !s.lyrics.lines.is_empty() {
        let idx = if s.lyrics.status == LyricsStatus::Unsynced {
            0
        } else {
            (s.active_lyric_idx.max(0) as usize).min(s.lyrics.lines.len() - 1)
        };
        if s.active_lyric_idx < 0 && s.has_synced_lyrics() {
            ui.lyrics_next_line = s.lyrics.lines[0].text.clone();
        }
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

pub fn settings_with_update(
    c: &AppConfig,
    update: &crate::platform::updater::UpdateStatus,
) -> SettingsState {
    use crate::platform::updater::UpdateStatus;
    let monitors = refresh_monitors()
        .into_iter()
        .map(|m| {
            let label = monitor_label(&m);
            (m.device_name, label)
        })
        .collect();
    let en = c.language as i32 == 1;
    let labels = SettingsLabels::from_language(c.language as i32);
    let (update_button_text, update_status_text, update_button_enabled) = match update {
        UpdateStatus::Idle => (labels.about_check_update.clone(), String::new(), true),
        UpdateStatus::Checking => (
            if en {
                "Checking...".into()
            } else {
                "Memeriksa...".into()
            },
            if en {
                "Checking GitHub Releases for updates...".into()
            } else {
                "Memeriksa pembaruan di GitHub Releases...".into()
            },
            false,
        ),
        UpdateStatus::UpToDate { version } => (
            labels.about_check_update.clone(),
            if en {
                format!("GogoIsland is up to date (v{version}).")
            } else {
                format!("GogoIsland sudah versi terbaru (v{version}).")
            },
            true,
        ),
        UpdateStatus::Available(info) => {
            (
                if en {
                    format!("Install v{}", info.version)
                } else {
                    format!("Pasang v{}", info.version)
                },
                if en {
                    format!("New version v{} is available! Click to download, verify SHA-256, and restart.", info.version)
                } else {
                    format!("Versi baru v{} tersedia! Klik untuk mengunduh, verifikasi SHA-256, dan mulai ulang.", info.version)
                },
                true,
            )
        }
        UpdateStatus::Downloading { version } => (
            if en {
                "Installing...".into()
            } else {
                "Memasang...".into()
            },
            if en {
                format!("Downloading & verifying v{version}...")
            } else {
                format!("Mengunduh & memverifikasi v{version}...")
            },
            false,
        ),
        UpdateStatus::ReadyToRestart { version } => (
            if en {
                "Restarting...".into()
            } else {
                "Memulai ulang...".into()
            },
            if en {
                format!("v{version} installed. Restarting GogoIsland...")
            } else {
                format!("v{version} terpasang. Memulai ulang GogoIsland...")
            },
            false,
        ),
        UpdateStatus::ReadOnlyDir { version, .. } => (
            if en {
                "Open Release Page".into()
            } else {
                "Buka Halaman Rilis".into()
            },
            if en {
                format!("v{version} is available, but this folder is read-only. Click to open GitHub Releases.")
            } else {
                format!("v{version} tersedia, namun folder aplikasi tidak bisa ditulis. Klik untuk buka GitHub Releases.")
            },
            true,
        ),
        UpdateStatus::Error(msg) => (labels.about_check_update.clone(), msg.clone(), true),
    };
    SettingsState {
        shape: c.shape as i32,
        skin: c.surface_skin as i32,
        widget_order: c.widget_order,
        scale: c.scale as i32,
        language: c.language as i32,
        hide_when_idle: c.hide_when_idle,
        quiet_focus_mode: c.quiet_focus_mode,
        reduced_motion: c.reduced_motion,
        hotkey_enabled: c.hotkey_enabled,
        lyrics_enabled: c.lyrics_enabled,
        lyrics_online_enabled: c.lyrics_online_enabled,
        monitor_device: c.monitor_device.clone(),
        monitors,
        hover_open_delay_ms: c.hover_open_delay_ms,
        auto_hide_fullscreen: c.auto_hide_fullscreen,
        fullscreen_style: c.fullscreen_style,
        startup_enabled: is_startup_enabled(),
        auto_check_updates: c.auto_check_updates,
        update_status_text,
        update_button_text,
        update_button_enabled,
        labels,
    }
}

pub fn setting_event(a: SettingsAction, c: &AppConfig) -> Option<AppEvent> {
    use SettingsAction as A;
    Some(match a {
        A::SetSkin(v) => SetSurfaceSkin(
            *[
                SurfaceSkin::AppleOled,
                SurfaceSkin::FrostedGlass,
                SurfaceSkin::WarmPaper,
                SurfaceSkin::FrostLight,
            ]
            .get(v as usize)?,
        ),
        A::SetWidgetOrder(order) => SetWidgetOrder(order),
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
        A::SetQuietFocusMode(v) => SetQuietFocusMode(v),
        A::SetReducedMotion(v) => SetReducedMotion(v),
        A::SetHotkeyEnabled(v) => SetHotkeyEnabled(v),
        A::SetLyricsOnlineEnabled(v) => SetLyricsOnlineEnabled(v),
        A::SetAutoCheckUpdates(v) => SetAutoCheckUpdates(v),
        A::SetLyricsEnabled(v) if v != c.lyrics_enabled => ToggleLyricsClicked,
        A::SetMonitorDevice(dev) => SetMonitorDevice(dev),
        A::SetHoverOpenDelayMs(ms) => SetHoverOpenDelayMs(ms),
        A::SetAutoHideFullscreen(v) => SetAutoHideFullscreen(v),
        A::SetFullscreenStyle(style) => SetFullscreenStyle(style),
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
    fn brand_accent_is_independent_of_media_and_widget() {
        let mut state = AppState {
            active_mode: PanelMode::Music,
            ..Default::default()
        };
        let view_empty = snapshot(&state, &OverlayGeometry::default(), 0);
        assert_eq!(view_empty.active_mode_accent, (10, 132, 255));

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
        assert_eq!(view_playing.active_mode_accent, (10, 132, 255));

        state.active_mode = PanelMode::Device;
        let view_device = snapshot(&state, &OverlayGeometry::default(), 0);
        assert_eq!(view_device.active_mode_accent, (10, 132, 255));
    }
}
