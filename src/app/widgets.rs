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
                name: strings.mode_names[m_idx].into(),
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
            c.surface_skin.normalize_supported()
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
        tasks: s.tasks.clone(),
        compact_today: s.compact_today(),
        today: target.today,
        today_tab: s.today_tab,
        today_composer: s.today_composer.clone(),
        agenda: if s.visual_state == VisualState::Expanded && s.active_tab == PanelTab::Tasks {
            s.visible_agenda().to_vec()
        } else {
            s.agenda
                .iter()
                .take(crate::core::layout::AGENDA_VISIBLE_ROWS)
                .cloned()
                .collect()
        },
        agenda_scroll: s.agenda_scroll.min(s.agenda_max_scroll()),
        agenda_max_scroll: s.agenda_max_scroll(),
        agenda_now: s.agenda_now,
        calendar_syncing: s.calendar_syncing,
        calendar_status: s.calendar_status,
        calendar_synced_at: s.calendar_synced_at,
        notes: s.notes_visible().then(|| crate::ui::view_model::NotesView {
            state: s.notes.clone(),
            rects: target.notes,
            body: target_body,
            now_ms: now,
            keyboard_focus: HitZone::Outside,
        }),
        canvas_w: target.surface_dip.width,
        canvas_h: target.surface_dip.height,
        body_x: body.x,
        body_y: body.y,
        body_w: body.width,
        body_h: body.height,
        corner_radius: live.metrics.corner_radius,
        shoulder: live.metrics.shoulder,
        shoulder_height: live.metrics.shoulder_height,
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

    // Always project media live status so Dual Live and the bottom switcher
    // cyan live dot work regardless of the active expanded tab.
    if let Some(m) = &s.media {
        music(&mut ui, s, m, now);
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
    let controllable: Vec<&MediaSessionInfo> =
        s.sessions.iter().filter(|x| x.controllable).collect();
    ui.session_count = controllable.len();
    ui.session_index = if controllable.is_empty() {
        0
    } else {
        controllable
            .iter()
            .position(|x| x.id == m.session_id)
            .map(|i| i + 1)
            .unwrap_or(1)
    };
    ui.source_badge_kind = classify_source_badge(&m.source_app);
    ui.cover_seed = m.cover_seed;
    let cover_accent = if m.accent.r == 0 && m.accent.g == 0 && m.accent.b == 0 {
        if m.cover_w > 0 && m.cover_h > 0 && !m.cover_rgba.is_empty() {
            crate::core::color::cover_wave_accent_from_rgba(&m.cover_rgba, m.cover_w, m.cover_h)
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
    let (position_ms, position_anchor_us) = if !m.playing || m.anchor_mono_ms == 0 {
        let pos = if m.duration_sec > 0 {
            m.position_sec.min(m.duration_sec)
        } else {
            m.position_sec
        };
        let ms = pos as u64 * 1000 + m.anchor_fraction_ms as u64;
        let clamped = if m.duration_sec > 0 {
            ms.min(m.duration_sec as u64 * 1000)
        } else {
            ms
        };
        (clamped, m.anchor_mono_ms.saturating_mul(1_000))
    } else {
        let ms = m.anchor_position_sec as u64 * 1000 + m.anchor_fraction_ms as u64;
        let clamped = if !m.simulated && m.duration_sec > 0 {
            ms.min(m.duration_sec as u64 * 1000)
        } else {
            ms
        };
        (clamped, m.anchor_mono_ms.saturating_mul(1_000))
    };
    ui.position_ms = position_ms;
    ui.position_anchor_us = position_anchor_us;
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

pub(crate) fn format_focus_end_time(hh: u8, mm: u8, remaining_sec: u64) -> String {
    let end_min = ((hh as u64) * 60 + mm as u64 + remaining_sec.div_ceil(60)) % (24 * 60);
    format!("{:02}:{:02}", end_min / 60, end_min % 60)
}

fn time(ui: &mut UiState, s: &AppState, now: u64) {
    let is_ready = !s.timer.running
        && !s.timer.finished
        && s.timer.mode == PomodoroMode::Focus
        && s.timer.remaining_ms >= s.timer.configured_sec as u64 * 1000;
    let left = if is_ready {
        s.timer.configured_sec as u64
    } else {
        s.timer.remaining_at(now).div_ceil(1000)
    };
    let ms = s.stopwatch.elapsed_at(now);
    ui.time_show_stopwatch = s.time_subtab_stopwatch;
    ui.timer_text = format!("{:02}:{:02}", left / 60, left % 60);
    if !s.timer.finished {
        let (hh, mm, _) = current_clock();
        ui.focus_end_time = format_focus_end_time(hh, mm, left);
    } else {
        ui.focus_end_time.clear();
    }
    ui.timer_running = s.timer.running;
    ui.timer_finished = s.timer.finished;
    ui.timer_minutes = s.timer.configured_minutes() as i32;
    ui.stopwatch_text = format!("{:02}:{:02}.{}", ms / 60000, ms / 1000 % 60, ms / 100 % 10);
    ui.stopwatch_running = s.stopwatch.running;
}

/// Projected text, enablement, and tone for the About check control and sidebar update action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdatePresentation {
    pub manual_button_text: String,
    pub manual_button_enabled: bool,
    pub status_text: String,
    pub status_tone: crate::ui::settings_window::UpdateStatusTone,
    pub sidebar_button_text: String,
    pub sidebar_button_enabled: bool,
}

/// Map `UpdateStatus` into strictly separated manual-check and sidebar-action UI state.
///
/// The manual About button only ever triggers a release check; the sidebar button
/// stays disabled unless a native install (`Available`) or release link (`ReadOnlyDir`)
/// is actionable.
pub fn project_update_ui(
    update: &crate::platform::updater::UpdateStatus,
    en: bool,
    check_label: &str,
) -> UpdatePresentation {
    use crate::platform::updater::UpdateStatus;
    use crate::ui::settings_window::UpdateStatusTone as Tone;
    match update {
        UpdateStatus::Idle => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: true,
            status_text: if en {
                "Not checked in this session.".into()
            } else {
                "Belum diperiksa pada sesi ini.".into()
            },
            status_tone: Tone::Neutral,
            sidebar_button_text: if en {
                "Not checked".into()
            } else {
                "Belum diperiksa".into()
            },
            sidebar_button_enabled: false,
        },
        UpdateStatus::Checking => UpdatePresentation {
            manual_button_text: if en {
                "Checking...".into()
            } else {
                "Memeriksa...".into()
            },
            manual_button_enabled: false,
            status_text: if en {
                "Checking GitHub Releases...".into()
            } else {
                "Memeriksa rilis di GitHub...".into()
            },
            status_tone: Tone::Neutral,
            sidebar_button_text: if en {
                "Checking...".into()
            } else {
                "Memeriksa...".into()
            },
            sidebar_button_enabled: false,
        },
        UpdateStatus::UpToDate { version } => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: true,
            status_text: if en {
                format!("Up to date (v{version}).")
            } else {
                format!("Sudah terbaru (v{version}).")
            },
            status_tone: Tone::Success,
            sidebar_button_text: if en {
                "Up to date".into()
            } else {
                "Sudah terbaru".into()
            },
            sidebar_button_enabled: false,
        },
        UpdateStatus::Available(info) => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: true,
            status_text: if en {
                format!(
                    "v{} is available. Use Install v{} in the sidebar to download, verify, and restart.",
                    info.version, info.version
                )
            } else {
                format!(
                    "v{} tersedia. Klik Pasang v{} di bilah samping untuk mengunduh, verifikasi, dan mulai ulang.",
                    info.version, info.version
                )
            },
            status_tone: Tone::Warning,
            sidebar_button_text: if en {
                format!("Install v{}", info.version)
            } else {
                format!("Pasang v{}", info.version)
            },
            sidebar_button_enabled: true,
        },
        UpdateStatus::Downloading { version } => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: false,
            status_text: if en {
                format!("Downloading & verifying v{version}...")
            } else {
                format!("Mengunduh & memverifikasi v{version}...")
            },
            status_tone: Tone::Neutral,
            sidebar_button_text: if en {
                format!("Installing v{version}...")
            } else {
                format!("Memasang v{version}...")
            },
            sidebar_button_enabled: false,
        },
        UpdateStatus::ReadyToRestart { version } => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: false,
            status_text: if en {
                format!("v{version} installed. Restarting Gogo...")
            } else {
                format!("v{version} terpasang. Memulai ulang Gogo...")
            },
            status_tone: Tone::Success,
            sidebar_button_text: if en {
                "Restarting...".into()
            } else {
                "Memulai ulang...".into()
            },
            sidebar_button_enabled: false,
        },
        UpdateStatus::ReadOnlyDir { version, .. } => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: true,
            status_text: if en {
                format!(
                    "v{version} is available, but this folder is read-only. Open the release page from the sidebar."
                )
            } else {
                format!(
                    "v{version} tersedia, namun folder aplikasi hanya-baca. Buka halaman rilis dari bilah samping."
                )
            },
            status_tone: Tone::Warning,
            sidebar_button_text: if en {
                format!("View v{version} ↗")
            } else {
                format!("Lihat v{version} ↗")
            },
            sidebar_button_enabled: true,
        },
        UpdateStatus::Error(msg) => UpdatePresentation {
            manual_button_text: check_label.to_string(),
            manual_button_enabled: true,
            status_text: if msg.trim().is_empty() {
                if en {
                    "Could not check for updates.".into()
                } else {
                    "Gagal memeriksa pembaruan.".into()
                }
            } else {
                msg.clone()
            },
            status_tone: Tone::Error,
            sidebar_button_text: if en {
                "Check failed".into()
            } else {
                "Cek gagal".into()
            },
            sidebar_button_enabled: false,
        },
    }
}

#[cfg(test)]
pub fn settings_with_update(
    c: &AppConfig,
    update: &crate::platform::updater::UpdateStatus,
) -> SettingsState {
    settings_with_state(c, update, CalendarSettingsState::default())
}

pub fn settings_with_state(
    c: &AppConfig,
    update: &crate::platform::updater::UpdateStatus,
    calendar: CalendarSettingsState,
) -> SettingsState {
    let monitors = refresh_monitors()
        .into_iter()
        .map(|m| {
            let label = monitor_label(&m);
            (m.device_name, label)
        })
        .collect();
    let en = c.language as i32 == 1;
    let labels = SettingsLabels::from_language(c.language as i32);
    let upd = project_update_ui(update, en, &labels.about_check_update);
    let (available_update_version, available_update_notes) = match update {
        crate::platform::updater::UpdateStatus::Available(info) => {
            (Some(info.version.clone()), info.body.clone())
        }
        _ => (None, None),
    };
    let has_new_changelog = crate::core::changelog::has_unseen_changelog(
        &c.last_seen_changelog_version,
        env!("CARGO_PKG_VERSION"),
    );
    SettingsState {
        shape: c.shape as i32,
        skin: c.surface_skin.normalize_supported() as i32,
        widget_order: c.widget_order,
        picker_order: c.picker_modes(),
        disabled_widgets: AppConfig::sanitize_disabled_widgets(
            &c.disabled_widgets,
            &c.picker_modes(),
        ),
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
        hover_open_delay_ms: DEFAULT_HOVER_OPEN_DELAY_MS,
        open_mode: c.open_mode,
        auto_hide_fullscreen: c.auto_hide_fullscreen,
        auto_hide_maximized: c.auto_hide_maximized,
        fullscreen_style: c.fullscreen_style,
        startup_enabled: is_startup_enabled(),
        auto_check_updates: c.auto_check_updates,
        update_status_text: upd.status_text,
        update_status_tone: upd.status_tone,
        update_button_text: upd.manual_button_text,
        update_button_enabled: upd.manual_button_enabled,
        sidebar_update_text: upd.sidebar_button_text,
        sidebar_update_enabled: upd.sidebar_button_enabled,
        has_new_changelog,
        available_update_version,
        available_update_notes,
        calendar,
        labels,
    }
}

pub fn setting_event(a: SettingsAction, c: &AppConfig) -> Option<AppEvent> {
    use SettingsAction as A;
    Some(match a {
        A::SetSkin(v) => SetSurfaceSkin(
            (*[
                SurfaceSkin::AppleOled,
                SurfaceSkin::FrostedGlass,
                SurfaceSkin::WarmPaper,
                SurfaceSkin::FrostLight,
            ]
            .get(v as usize)?)
            .normalize_supported(),
        ),
        A::SetWidgetOrder(order) => SetWidgetOrder(order),
        A::MoveWidgetOrder(from, to) => MoveWidgetOrder(from, to),
        A::SetWidgetEnabled(mode, enabled) => SetWidgetEnabled(mode, enabled),
        A::SetShape(v) => SetShape(if v == 1 {
            OverlayShape::Capsule
        } else {
            OverlayShape::Notch
        }),
        A::SetScale(v) => SetScale(*PanelScale::ALL.get(v as usize)?),
        A::SetLanguage(v) => SetLanguage(if v == 1 { Language::En } else { Language::Id }),
        A::SetHideWhenIdle(v) => SetHideWhenIdle(v),
        A::SetQuietFocusMode(v) => SetQuietFocusMode(v),
        A::SetReducedMotion(v) => SetReducedMotion(v),
        A::SetHotkeyEnabled(v) => SetHotkeyEnabled(v),
        A::SetLyricsOnlineEnabled(v) => SetLyricsOnlineEnabled(v),
        A::SetAutoCheckUpdates(v) => SetAutoCheckUpdates(v),
        A::SetLyricsEnabled(v) if v != c.lyrics_enabled => ToggleLyricsClicked,
        A::SetMonitorDevice(dev) => SetMonitorDevice(dev),
        A::SetHoverOpenDelayMs(_) => SetHoverOpenDelayMs(DEFAULT_HOVER_OPEN_DELAY_MS),
        A::SetOpenMode(mode) => SetOpenMode(mode),
        A::SetAutoHideFullscreen(v) => SetAutoHideFullscreen(v),
        A::SetAutoHideMaximized(v) => SetAutoHideMaximized(v),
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

    #[test]
    fn project_update_ui_separates_manual_check_from_sidebar_action() {
        use crate::platform::updater::{ReleaseInfo, UpdateStatus};
        use crate::ui::settings_window::UpdateStatusTone as Tone;

        let sample_info = ReleaseInfo {
            version: "0.4.0".into(),
            html_url: "https://github.com/ajimikoo/GogoIsland/releases/tag/v0.4.0".into(),
            asset_name: "GogoIsland-v0.4.0-win-x64.zip".into(),
            is_zip: true,
            download_url: "https://github.com/ajimikoo/GogoIsland/releases/download/v0.4.0/GogoIsland-v0.4.0-win-x64.zip".into(),
            sha256: None,
            sha256_url: None,
            body: Some("• Add click mode".into()),
        };

        for (en, check_lbl, up_to_date_lbl, install_lbl, view_lbl) in [
            (
                false,
                "Cek pembaruan",
                "Sudah terbaru",
                "Pasang v0.4.0",
                "Lihat v0.4.0 ↗",
            ),
            (
                true,
                "Check for Updates",
                "Up to date",
                "Install v0.4.0",
                "View v0.4.0 ↗",
            ),
        ] {
            let idle = project_update_ui(&UpdateStatus::Idle, en, check_lbl);
            assert!(idle.manual_button_enabled);
            assert_eq!(idle.manual_button_text, check_lbl);
            assert!(!idle.sidebar_button_enabled);
            assert_eq!(idle.status_tone, Tone::Neutral);

            let checking = project_update_ui(&UpdateStatus::Checking, en, check_lbl);
            assert!(!checking.manual_button_enabled);
            assert!(!checking.sidebar_button_enabled);

            let current = project_update_ui(
                &UpdateStatus::UpToDate {
                    version: "0.3.6".into(),
                },
                en,
                check_lbl,
            );
            assert!(current.manual_button_enabled);
            assert_eq!(current.manual_button_text, check_lbl);
            assert!(!current.sidebar_button_enabled);
            assert_eq!(current.sidebar_button_text, up_to_date_lbl);
            assert_eq!(current.status_tone, Tone::Success);

            let avail =
                project_update_ui(&UpdateStatus::Available(sample_info.clone()), en, check_lbl);
            assert!(avail.manual_button_enabled);
            assert_eq!(avail.manual_button_text, check_lbl);
            assert!(avail.sidebar_button_enabled);
            assert_eq!(avail.sidebar_button_text, install_lbl);
            assert_eq!(avail.status_tone, Tone::Warning);

            let dl = project_update_ui(
                &UpdateStatus::Downloading {
                    version: "0.4.0".into(),
                },
                en,
                check_lbl,
            );
            assert!(!dl.manual_button_enabled);
            assert!(!dl.sidebar_button_enabled);

            let restart = project_update_ui(
                &UpdateStatus::ReadyToRestart {
                    version: "0.4.0".into(),
                },
                en,
                check_lbl,
            );
            assert!(!restart.manual_button_enabled);
            assert!(!restart.sidebar_button_enabled);
            assert_eq!(
                restart.status_text,
                if en {
                    "v0.4.0 installed. Restarting Gogo..."
                } else {
                    "v0.4.0 terpasang. Memulai ulang Gogo..."
                }
            );

            let ro = project_update_ui(
                &UpdateStatus::ReadOnlyDir {
                    version: "0.4.0".into(),
                    html_url: sample_info.html_url.clone(),
                },
                en,
                check_lbl,
            );
            assert!(ro.manual_button_enabled);
            assert_eq!(ro.manual_button_text, check_lbl);
            assert!(ro.sidebar_button_enabled);
            assert_eq!(ro.sidebar_button_text, view_lbl);
            assert_eq!(ro.status_tone, Tone::Warning);

            let err = project_update_ui(&UpdateStatus::Error("offline".into()), en, check_lbl);
            assert!(err.manual_button_enabled);
            assert_eq!(err.manual_button_text, check_lbl);
            assert!(!err.sidebar_button_enabled);
            assert_eq!(err.status_text, "offline");
            assert_eq!(err.status_tone, Tone::Error);
        }
    }

    #[test]
    fn scale_options_round_trip_through_settings() {
        for (index, scale) in PanelScale::ALL.into_iter().enumerate() {
            let cfg = AppConfig {
                scale,
                ..Default::default()
            };
            let ui = settings_with_update(&cfg, &UpdateStatus::Idle);
            assert_eq!(ui.scale, index as i32);
            assert_eq!(
                setting_event(SettingsAction::SetScale(ui.scale), &cfg),
                Some(AppEvent::SetScale(scale))
            );
        }
    }

    #[test]
    fn setting_event_leaves_update_and_repo_actions_to_app_handler() {
        let cfg = AppConfig::default();
        assert!(setting_event(SettingsAction::CheckUpdate, &cfg).is_none());
        assert!(setting_event(SettingsAction::ApplyUpdate, &cfg).is_none());
        assert!(setting_event(SettingsAction::OpenRepo, &cfg).is_none());
        assert!(setting_event(SettingsAction::OpenChangelog, &cfg).is_none());
        assert!(setting_event(SettingsAction::MarkChangelogSeen, &cfg).is_none());
        assert!(setting_event(
            SettingsAction::SetCalendarUrl("https://example.test/a.ics".into()),
            &cfg
        )
        .is_none());
        assert!(setting_event(SettingsAction::RemoveCalendarUrl, &cfg).is_none());
        assert!(setting_event(SettingsAction::SetCalendarAutoSync(true), &cfg).is_none());
        assert!(setting_event(SettingsAction::SyncCalendarNow, &cfg).is_none());
        assert!(setting_event(SettingsAction::ImportCalendarIcs, &cfg).is_none());
        assert!(setting_event(SettingsAction::ClearImportedCalendarEvents, &cfg).is_none());
        assert!(setting_event(SettingsAction::Close, &cfg).is_none());
        assert_eq!(
            setting_event(SettingsAction::SetOpenMode(IslandOpenMode::Click), &cfg),
            Some(AppEvent::SetOpenMode(IslandOpenMode::Click))
        );
        assert_eq!(
            setting_event(SettingsAction::SetAutoHideMaximized(true), &cfg),
            Some(AppEvent::SetAutoHideMaximized(true))
        );
    }

    #[test]
    fn settings_with_update_projects_changelog_badge_and_preview_from_existing_status() {
        use crate::platform::updater::{ReleaseInfo, UpdateStatus};
        let mut cfg = AppConfig::default();
        let st_first_run = settings_with_update(&cfg, &UpdateStatus::Idle);
        assert!(!st_first_run.has_new_changelog);
        assert_eq!(st_first_run.available_update_version, None);
        assert_eq!(st_first_run.available_update_notes, None);

        cfg.last_seen_changelog_version = "0.3.5".into();
        let avail = UpdateStatus::Available(ReleaseInfo {
            version: "0.4.0".into(),
            html_url: "https://github.com/ajimikoo/GogoIsland/releases/tag/v0.4.0".into(),
            asset_name: "GogoIsland-v0.4.0-win-x64.zip".into(),
            is_zip: true,
            download_url: "https://github.com/ajimikoo/GogoIsland/releases/download/v0.4.0/GogoIsland-v0.4.0-win-x64.zip".into(),
            sha256: None,
            sha256_url: None,
            body: Some("• Faster hover transitions".into()),
        });
        let st_upgrade = settings_with_update(&cfg, &avail);
        assert!(st_upgrade.has_new_changelog);
        assert_eq!(
            st_upgrade.available_update_version.as_deref(),
            Some("0.4.0")
        );
        assert_eq!(
            st_upgrade.available_update_notes.as_deref(),
            Some("• Faster hover transitions")
        );
    }

    #[test]
    fn snapshot_projects_continuous_seek_anchor_and_preserves_subsecond_pause() {
        let mut sm = crate::core::state_machine::StateMachine::default();
        sm.handle_event(&AppEvent::ToggleSimulatedMedia, 1_000);
        // Playing track anchored at 72s @ t=1000ms.
        let view = snapshot(sm.state(), &OverlayGeometry::default(), 1_450);
        assert_eq!(view.position_ms, 72_000);
        assert_eq!(view.position_anchor_us, 1_000_000);
        assert!(!view.is_scrubbing);

        // Pause at t=1450ms preserves 450ms fractional progress.
        sm.handle_event(&AppEvent::PlayPauseClicked, 1_450);
        let paused = snapshot(sm.state(), &OverlayGeometry::default(), 2_000);
        assert!(!paused.playing);
        assert_eq!(paused.position_ms, 72_450);
        assert_eq!(paused.position_anchor_us, 1_450_000);

        // Resume at t=2000ms carries the 450ms fraction onto the new anchor.
        sm.handle_event(&AppEvent::PlayPauseClicked, 2_000);
        let resumed = snapshot(sm.state(), &OverlayGeometry::default(), 2_200);
        assert!(resumed.playing);
        assert_eq!(resumed.position_ms, 72_450);
        assert_eq!(resumed.position_anchor_us, 2_000_000);

        // Seek resets fraction to 0 and re-anchors cleanly.
        sm.handle_event(&AppEvent::SeekRatio(0.5), 3_000);
        let sought = snapshot(sm.state(), &OverlayGeometry::default(), 3_000);
        assert_eq!(sought.position_ms, 111_000);
        assert_eq!(sought.position_anchor_us, 3_000_000);
    }

    #[test]
    fn focus_ready_projects_live_eta_and_daily_minutes() {
        assert_eq!(format_focus_end_time(14, 20, 25 * 60), "14:45");
        assert_eq!(format_focus_end_time(23, 45, 25 * 60), "00:10");

        let mut sm = crate::core::state_machine::StateMachine::default();
        sm.state_mut().active_tab = PanelTab::Time;
        sm.state_mut().visual_state = VisualState::Expanded;
        sm.state_mut().config.daily_focus_minutes = 50;
        let g = crate::core::layout::compute_geometry_for_state(
            sm.state(),
            crate::core::layout::WorkAreaDip::default(),
            1.0,
        );
        let view = snapshot(sm.state(), &g, 1_000);
        assert!(!view.focus_end_time.is_empty());
        assert_eq!(view.focus_end_time.len(), 5);
        assert_eq!(view.daily_focus_minutes, 50);

        let before = view.focus_end_time.clone();
        sm.state_mut().timer.set_minutes(50, 1_000);
        let view50 = snapshot(sm.state(), &g, 1_000);
        assert!(!view50.focus_end_time.is_empty());
        assert_ne!(view50.focus_end_time, before);
    }
}
