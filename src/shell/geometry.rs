//! Single Source of Truth for Dynamic Island geometry (R01-D).
//!
//! All surface bounds, control rects, focus rings, slider track ratios,
//! pointer hit-testing, and UI layout bindings derive from this module.

pub use crate::core::layout::{
    compute_geometry, compute_geometry_ext, hit_test_local_dip, hit_test_local_dip_with,
    interactive_controls, point_in_rounded_rect, point_in_surface_contour, tasks_panel_height_dip,
    HitZone, OverlayGeometry, PanelLayoutVariant, RectDip, RectPx, StateMetricsDip, WorkAreaDip,
    CAPSULE_TOP_GAP_DIP, COMPACT_HEIGHT_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP,
    COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_MUSIC_WIDTH_DIP, COMPACT_TITLE_MAX_WIDTH_DIP,
    COVER_COMPACT_DIP, COVER_EXPANDED_DIP, EXPANDED_RADIUS_DIP, EXPANDED_WIDTH_DIP,
    GENERAL_PANEL_HEIGHT_DIP, HUD_HEIGHT_DIP, HUD_WIDTH_DIP, IDLE_WIDTH_DIP, MIN_BUTTON_TARGET_DIP,
    MUSIC_LYRICS_HEIGHT_DIP, MUSIC_PANEL_HEIGHT_DIP, NOTCH_EXPANDED_SHOULDER_DIP,
    NOTCH_SHOULDER_DIP, SHADOW_PADDING_DIP, TASKS_ACTIVE_HEIGHT_DIP, TASKS_ALL_DONE_HEIGHT_DIP,
    TASKS_BASE_HEIGHT_DIP, TASKS_EMPTY_HEIGHT_DIP, TASKS_ROW_HEIGHT_DIP, TASKS_WIDTH_DIP,
};

use crate::core::model::{AppState, VisualState};

/// Keep the DirectWrite dependency outside the deterministic layout engine.
pub fn compute_geometry_for_state(
    state: &AppState,
    area: WorkAreaDip,
    dpi: f32,
) -> OverlayGeometry {
    compute_geometry_for_state_with_width(state, area, dpi, estimate_compact_width_dip(state))
}
pub fn compute_geometry_for_state_with_width(
    state: &AppState,
    area: WorkAreaDip,
    dpi: f32,
    compact_width: f32,
) -> OverlayGeometry {
    let width = if state.visual_state == VisualState::Hud {
        hud_width(state, area.width).unwrap_or_default() * state.config.scale.factor()
    } else {
        compact_width
    };
    let mut geometry = crate::core::layout::compute_geometry_with_note_measurement(
        state,
        area,
        dpi,
        width,
        |text_width| crate::ui::note_layout::measured_height(&state.notes.text, text_width),
    );
    if state.visual_state == VisualState::Expanded
        && state.active_tab == crate::core::model::PanelTab::Time
        && area.width <= 400.
        && geometry.pomodoro_modes[0].width > 0.
    {
        narrow_pomodoro_modes(&mut geometry, state);
    }
    if state.visual_state == VisualState::Hud {
        decision_action_geometry(&mut geometry, state, area.width);
    }
    adjust_typographic_tab_hits(&mut geometry, state);
    geometry
}

/// Body-relative `(x, width)` spans for a two-item typographic tab bar
/// (14 DIP, measured at active weight 600 so switching tabs never reflows).
pub(crate) fn typographic_tab_spans(labels: [&str; 2]) -> [(f32, f32); 2] {
    let w = |text: &str| {
        measure_weighted(text, 14., 600)
            .unwrap_or_else(|_| text.chars().count() as f32 * 8.2)
            .ceil()
            .max(24.)
    };
    let w0 = w(labels[0]);
    let w1 = w(labels[1]);
    [(24., w0), (24. + w0 + 12., w1)]
}

fn adjust_typographic_tab_hits(geometry: &mut OverlayGeometry, state: &AppState) {
    use crate::core::model::{Language, PanelTab};
    let f = geometry.ui_scale;
    let body = geometry.local_body;
    let split = |spans: [(f32, f32); 2]| -> [RectDip; 2] {
        let [(x0, w0), (x1, w1)] = spans;
        let mid = x0 + w0 + 6.;
        let left = (x0 - 4.).max(0.);
        [
            RectDip {
                x: body.x + left * f,
                y: body.y + 40. * f,
                width: (mid - left) * f,
                height: 32. * f,
            },
            RectDip {
                x: body.x + mid * f,
                y: body.y + 40. * f,
                width: (x1 + w1 + 8. - mid) * f,
                height: 32. * f,
            },
        ]
    };
    if state.notes_visible() {
        let labels = crate::core::i18n::notes_strings(state.config.language);
        geometry.notes.tabs = split(typographic_tab_spans([
            labels.note_tab,
            labels.clipboard_tab,
        ]));
    }
    if state.visual_state == VisualState::Expanded
        && state.active_tab == PanelTab::Tasks
        && !state.mode_grid_open
        && !state.today_composer.is_open()
    {
        let tasks_label = if state.config.language == Language::Id {
            "Tugas"
        } else {
            "Tasks"
        };
        geometry.today.tabs = split(typographic_tab_spans(["Agenda", tasks_label]));
    }
}
/// Auto-hug compact width measurement for ALL compact states at 36 DIP height
/// (body width excluding notch shoulders, scaled by `state.config.scale.factor()`).
pub fn estimate_compact_width_dip(state: &AppState) -> f32 {
    use crate::core::model::{Language, LyricsStatus, PomodoroMode};
    let f = state.config.scale.factor();
    let id = state.config.language == Language::Id;

    if state.caller.is_some() {
        return 0.;
    }

    // Idle ("Diam"): Gogo mascot (22) + time (HH:MM)
    if state.visual_state == VisualState::Idle {
        let time_text = if state.clock_text.is_empty() {
            "00:00"
        } else {
            state.clock_text.as_str()
        };
        let time_w = measure_weighted(time_text, 14., 600)
            .or_else(|_| measure_line(time_text, 14.))
            .unwrap_or(39.)
            .ceil();
        let mascot = if state.config.show_mascot {
            22. + 8.
        } else {
            0.
        };
        return (28. + mascot + time_w).clamp(84., 140.) * f;
    }

    if state.visual_state != VisualState::CompactMusic {
        return 0.;
    }

    // Let compact Today activities keep their dedicated measured widths when active.
    if let Some(today) = state.compact_today() {
        if !state.timer.running {
            return today.width() * f;
        }
    }

    let media_playing = state.media.as_ref().is_some_and(|m| m.playing);
    let timer_active = state.timer.running;

    // Dual Live: 22x22 cover + MM:SS + 18x18 ring + divider + 12px EQ
    if timer_active && media_playing {
        let left_sec = state.timer.remaining_ms.div_ceil(1000);
        let time_str = format!("{:02}:{:02}", left_sec / 60, left_sec % 60);
        let time_w = measure_weighted(&time_str, 14., 600)
            .or_else(|_| measure_line(&time_str, 14.))
            .unwrap_or(39.)
            .ceil()
            + 2.;
        // 14 pad + 22 cover + 8 gap + time + 6 gap + 18 ring + 8 gap + 1 divider + 8 gap + 12 EQ + 14 pad
        return (111. + time_w).clamp(140., 240.) * f;
    }

    // Compact Focus: 18x18 ring + MM:SS + short tag (Fokus/Dijeda/Rehat or EN)
    if timer_active {
        let left_sec = state.timer.remaining_ms.div_ceil(1000);
        let time_str = format!("{:02}:{:02}", left_sec / 60, left_sec % 60);
        let time_w = measure_weighted(&time_str, 14., 600)
            .or_else(|_| measure_line(&time_str, 14.))
            .unwrap_or(39.)
            .ceil()
            + 2.;
        let tag = if state.timer.mode == PomodoroMode::Break {
            if id {
                "Rehat"
            } else {
                "Break"
            }
        } else if !state.timer.running
            && state.timer.remaining_ms < state.timer.configured_sec as u64 * 1000
        {
            if id {
                "Dijeda"
            } else {
                "Paused"
            }
        } else if id {
            "Fokus"
        } else {
            "Focus"
        };
        let tag_w = measure_weighted(tag, 12., 500)
            .or_else(|_| measure_line(tag, 12.))
            .unwrap_or(36.)
            .ceil()
            + 2.;
        // 14 pad + 18 ring + 8 gap + time + 6 gap + tag + 14 pad
        return (60. + time_w + tag_w).clamp(120., 220.) * f;
    }

    // Compact Music: 22x22 cover + measured title (or "Dijeda" when paused, or synced lyric) + 12px EQ
    if let Some(media) = state.media.as_ref() {
        let lyric_text = if state.signal().lyrics(media.playing)
            && state.config.lyrics_enabled
            && matches!(
                state.lyrics.status,
                LyricsStatus::Synced | LyricsStatus::Simulated
            ) {
            state
                .lyrics
                .lines
                .get(state.active_lyric_idx as usize)
                .map(|l| l.text.trim())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let (label, weight, extra_pad) = if let Some(line) = lyric_text {
            (line, 500, 0.)
        } else if !media.playing {
            (if id { "Dijeda" } else { "Paused" }, 500, 0.)
        } else if !media.title.trim().is_empty() {
            (media.title.trim(), 600, 2.5)
        } else {
            ("Audio", 600, 2.5)
        };
        let text_w = measure_weighted(label, 12., weight)
            .or_else(|_| measure_line(label, 12.))
            .unwrap_or(80.)
            .ceil();
        let max_width = if lyric_text.is_some() {
            COMPACT_LYRICS_MAX_WIDTH_DIP
        } else {
            COMPACT_TITLE_MAX_WIDTH_DIP
        };
        // 14 pad + 22 cover + 8 gap + text + 8 gap + 12 EQ + 14 pad = 78 + text_w
        return (78. + extra_pad + text_w).clamp(COMPACT_LYRICS_MIN_WIDTH_DIP, max_width) * f;
    }

    0.
}

pub fn status_label(kind: crate::core::model::HudKind, flag: bool, id: bool) -> &'static str {
    use crate::core::model::HudKind::*;
    match (kind, flag, id) {
        (MicMute, true, true) => "Mikrofon nonaktif",
        (MicMute, false, true) => "Mikrofon aktif",
        (MicMute, true, false) => "Microphone muted",
        (MicMute, false, false) => "Microphone active",
        (CapsLock, true, true) => "Caps Lock aktif",
        (CapsLock, false, true) => "Caps Lock nonaktif",
        (CapsLock, true, false) => "Caps Lock on",
        (CapsLock, false, false) => "Caps Lock off",
        (PowerSaver, _, true) => "Hemat daya aktif",
        (PowerSaver, _, false) => "Power saver on",
        (CallEnded, _, true) => "Panggilan selesai",
        (CallEnded, _, false) => "Call ended",
        (Charging, _, true) => "Mengisi daya",
        (Charging, _, false) => "Charging",
        _ => "",
    }
}
pub fn battery_warning(pct: i32, id: bool) -> String {
    if id {
        format!("{pct}% baterai tersisa")
    } else {
        format!("{pct}% battery remaining")
    }
}
pub fn hud_detail(state: &AppState) -> Option<String> {
    use crate::core::model::{HudKind, Language};
    match state.hud.as_ref()?.kind {
        HudKind::IncomingCall | HudKind::ConnectedCall => state.call_source.clone(),
        HudKind::PowerSaver if state.device.brightness_supported => {
            let prefix = if state.config.language == Language::Id {
                "Kecerahan layar"
            } else {
                "Brightness"
            };
            Some(format!("{prefix} {}%", state.device.brightness_pct))
        }
        _ => None,
    }
}
pub fn hud_width(state: &AppState, work_area_width: f32) -> Option<f32> {
    use crate::core::model::{HudKind::*, Language};
    let h = state.hud.as_ref()?;
    let id = state.config.language == Language::Id;
    let label = status_label(h.kind, h.flag, id);
    let w = |s: &str| measure_weighted(s, 14., 550).unwrap_or(180.);
    let width = match h.kind {
        Volume | Mute | Brightness => {
            // Speaker/sun icon (16) + 10 gap + 104 slider bar + 10 gap + XX% (measured) + 28 pad
            let value_label = if h.kind == Mute {
                if id {
                    "Bisu".to_string()
                } else {
                    "Mute".to_string()
                }
            } else {
                format!("{}%", h.value_pct.clamp(0, 100))
            };
            let val_w = measure_weighted(&value_label, 12., 600)
                .or_else(|_| measure_line(&value_label, 12.))
                .unwrap_or(32.)
                .ceil();
            return Some((28. + 16. + 10. + 104. + 10. + val_w).max(180.));
        }
        MicMute | CapsLock | CallEnded | PowerSaver => 36. + w(label),
        BatteryWarning | Charging => {
            let txt = if h.kind == Charging {
                label
            } else if id {
                "Baterai lemah"
            } else {
                "Low battery"
            };
            46. + w(txt) + measure_line(&format!("{}%", h.value_pct), 19.).unwrap_or(46.)
        }
        LowBattery => {
            let title = if id { "Baterai lemah" } else { "Low battery" };
            42. + measure_tracked(title, 15., 625, -0.02).ok()?
                + measure_weighted(&format!("{}%", h.value_pct), 16., 600).ok()?
        }
        PomodoroDone => {
            return Some(crate::core::layout::POMODORO_DONE_WIDTH_DIP);
        }
        IncomingCall => {
            return Some((call_content_width(state, work_area_width)?.ceil() + 46.).max(280.))
        }
        ConnectedCall => {
            let prefix = if id { "Terhubung · " } else { "Connected · " };
            w(&format!("{prefix}{}", state.caller.as_deref()?)) + 37.
        }
        BluetoothConnected => {
            let p = state.connected.as_ref()?;
            let sub = match (id, p.battery) {
                (true, Some(v)) => format!("Terhubung · {v}%"),
                (false, Some(v)) => format!("Connected · {v}%"),
                (true, None) => "Terhubung".into(),
                (false, None) => "Connected".into(),
            };
            36. + w(&p.name).max(measure_weighted(&sub, 12., 550).unwrap_or(96.))
        }
    };
    Some((width.ceil() + 46.).max(144.))
}

fn call_content_width(state: &AppState, screen: f32) -> Option<f32> {
    let name = measure_tracked(state.incoming.as_deref()?, 15., 625, -0.02).ok()?;
    let source =
        measure_weighted(state.call_source.as_deref().unwrap_or_default(), 12., 550).ok()?;
    let gap = if screen <= 400. { 12. } else { 24. };
    Some(38. + 10. + name.max(source) + gap + 36. + 10. + 36.)
}

fn decision_action_geometry(g: &mut OverlayGeometry, state: &AppState, work_area_width: f32) {
    use crate::core::model::HudKind;
    let Some(hud) = state.hud.as_ref() else {
        return;
    };
    let f = g.ui_scale;
    if hud.kind == HudKind::IncomingCall {
        if let Some(width) = call_content_width(state, work_area_width) {
            let end = g.local_body.center_x() + (width * f).min(g.local_body.width - 46. * f) * 0.5;
            g.done_actions[0].x = end - 82. * f;
            g.done_actions[1].x = end - 36. * f;
        }
        return;
    }
    if hud.kind != HudKind::PomodoroDone {
        return;
    }
    // Gogo v2 Fokus Selesai HUD: fixed 256 x 84 with Lewati (16,50,84x24) and
    // Istirahat Xm (108,50,132x24) inside >=28 DIP tall hit targets.
    g.done_actions = [
        RectDip {
            x: g.local_body.x + 16. * f,
            y: g.local_body.y + 48. * f,
            width: 84. * f,
            height: 28. * f,
        },
        RectDip {
            x: g.local_body.x + 108. * f,
            y: g.local_body.y + 48. * f,
            width: 132. * f,
            height: 28. * f,
        },
    ];
}

fn narrow_pomodoro_modes(g: &mut OverlayGeometry, state: &AppState) {
    use crate::core::model::Language;
    let f = g.ui_scale;
    let labels = if state.config.language == Language::Id {
        ["Fokus", "Istirahat"]
    } else {
        ["Focus", "Break"]
    };
    let Ok(first) = measure_weighted(labels[0], 12. * f, 550) else {
        return;
    };
    let Ok(second) = measure_weighted(labels[1], 12. * f, 550) else {
        return;
    };
    let widths = [first + 10. * f, second + 10. * f];
    let gap = 5. * f;
    let left = g.local_body.center_x() - (widths[0] + gap + widths[1]) * 0.5;
    g.pomodoro_modes[0].x = left;
    g.pomodoro_modes[0].width = widths[0];
    g.pomodoro_modes[1].x = left + widths[0] + gap;
    g.pomodoro_modes[1].width = widths[1];
}
// Natural DIP advances are independent of the destination monitor. Bound the
// cache and avoid retaining large or obsolete lyric strings indefinitely.
pub(crate) fn measure_line(text: &str, size: f32) -> windows::core::Result<f32> {
    measure_weighted(text, size, 600)
}
pub(crate) fn measure_weighted(text: &str, size: f32, weight: i32) -> windows::core::Result<f32> {
    measure_tracked(text, size, weight, 0.)
}
pub(crate) fn measure_tracked(
    text: &str,
    size: f32,
    weight: i32,
    tracking: f32,
) -> windows::core::Result<f32> {
    type AdvanceEntry = (String, f32, i32, i32, f32);
    type AdvanceCache = std::cell::RefCell<std::collections::VecDeque<AdvanceEntry>>;
    thread_local! {
        static ADVANCES: AdvanceCache = const {
            std::cell::RefCell::new(std::collections::VecDeque::new())
        };
    }
    let tracking_hundredths = (tracking * 100.).round() as i32;
    ADVANCES.with_borrow_mut(|cache| {
        if let Some((_, _, _, _, width)) = cache.iter().find(|(label, em, wt, tr, _)| {
            label == text && *em == size && *wt == weight && *tr == tracking_hundredths
        }) {
            return Ok(*width);
        }
        let width = directwrite_width(text, size, weight, tracking_hundredths as f32 / 100.)?;
        if text.len() <= 1024 {
            if cache.len() >= 32 {
                cache.pop_front();
            }
            cache.push_back((text.to_owned(), size, weight, tracking_hundredths, width));
        }
        Ok(width)
    })
}
pub(crate) fn apply_text_features(
    factory: &windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    layout: &windows::Win32::Graphics::DirectWrite::IDWriteTextLayout,
    text: &str,
    tracking_em: f32,
    font_size_px: f32,
) -> windows::core::Result<()> {
    use windows::Win32::Graphics::DirectWrite::*;
    unsafe {
        let utf16_len = text.encode_utf16().count();
        if utf16_len == 0 {
            return Ok(());
        }
        let range = DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: utf16_len as u32,
        };
        if text.bytes().any(|b| b.is_ascii_digit()) {
            // SetTypography replaces DirectWrite's default shaping features for
            // the layout; preserve kerning so measured and painted advances match
            // CSS tabular-nums text.
            let typography = factory.CreateTypography()?;
            typography.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                parameter: 1,
            })?;
            typography.AddFontFeature(DWRITE_FONT_FEATURE {
                nameTag: DWRITE_FONT_FEATURE_TAG_KERNING,
                parameter: 1,
            })?;
            layout.SetTypography(&typography, range)?;
        }
        if tracking_em != 0. {
            let layout1: IDWriteTextLayout1 = windows::core::Interface::cast(layout)?;
            layout1.SetCharacterSpacing(0., tracking_em * font_size_px, 0., range)?;
        }
    }
    Ok(())
}
fn directwrite_width(
    text: &str,
    size: f32,
    weight: i32,
    tracking: f32,
) -> windows::core::Result<f32> {
    use windows::{core::w, Win32::Graphics::DirectWrite::*};
    thread_local! {static FORMAT:windows::core::Result<(IDWriteFactory,IDWriteTextFormat)>=(||unsafe{
    let factory:IDWriteFactory=DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let format=factory.CreateTextFormat(w!("Segoe UI Variable"),None,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.,w!("en-us"))?;
    Ok((factory,format))})(); }
    FORMAT.with(|pair| unsafe {
        let (factory, format) = pair.as_ref().map_err(Clone::clone)?;
        let utf16 = text.encode_utf16().collect::<Vec<_>>();
        let layout = factory.CreateTextLayout(&utf16, format, 16384., 36.)?;
        layout.SetFontWeight(
            DWRITE_FONT_WEIGHT(weight),
            DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: utf16.len() as u32,
            },
        )?;
        layout.SetFontSize(
            size,
            DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: utf16.len() as u32,
            },
        )?;
        apply_text_features(factory, &layout, text, tracking, size)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        Ok(metrics.width)
    })
}

/// Convert a surface-local DIP X coordinate along `track` into a `[0.0, 1.0]` ratio.
pub fn track_ratio(track: RectDip, local_dip_x: f32) -> f32 {
    if track.width <= 1.0 {
        return 0.0;
    }
    ((local_dip_x - track.x) / track.width).clamp(0.0, 1.0)
}

#[cfg(test)]
mod detail_metrics {
    use super::*;
    use crate::core::model::{HudKind, HudState, PanelTab, Peripheral, VisualState};

    #[test]
    fn hud_text_metrics_preserve_kerning_with_tabular_digits() {
        for (text, size, weight, tracking, expected) in [
            ("Terhubung · 84%", 12., 550, 0., 91.625),
            ("Terhubung · 12%", 12., 550, 0., 91.625),
            ("Connected · 84%", 12., 550, 0., 91.422),
            ("84%", 12., 550, 0., 23.422),
            ("12%", 16., 600, 0., 31.219),
            ("Baterai lemah", 15., 625, -0.02, 89.453),
            ("Ayu", 15., 625, -0.02, 25.266),
            ("25 menit · Sesi 1 dari 4", 12., 550, 0., 123.109),
        ] {
            let actual = measure_tracked(text, size, weight, tracking).unwrap();
            assert!(
                (actual - expected).abs() < 0.05,
                "{text:?} @{size}/{weight} tracking={tracking}: got {actual}, expected {expected}"
            );
        }
        let state = AppState {
            hud: Some(HudState {
                kind: HudKind::BluetoothConnected,
                value_pct: 84,
                flag: true,
                expires_ms: 0,
            }),
            connected: Some(Peripheral {
                name: "AirPods Pro".into(),
                battery: Some(84),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(hud_width(&state, 1366.), Some(174.));
    }
    #[test]
    fn detail_uses_regular_text_advances() {
        let widths = ["Discord", "Kecerahan layar 45%"]
            .map(|s| measure_weighted(s, 12., 400).unwrap().round() as i32);
        assert_eq!(widths, [40, 109]);
    }

    #[test]
    fn narrow_decision_huds_size_and_center_actions_to_their_labels() {
        let area = WorkAreaDip {
            width: 320.,
            monitor_width: 320.,
            ..WorkAreaDip::default()
        };
        let low = AppState {
            config: crate::core::model::AppConfig {
                scale: crate::core::model::PanelScale::Standard,
                ..Default::default()
            },
            visual_state: VisualState::Hud,
            hud: Some(HudState {
                kind: HudKind::LowBattery,
                value_pct: 12,
                flag: false,
                expires_ms: 0,
            }),
            ..Default::default()
        };
        let g_low = compute_geometry_for_state(&low, area, 1.);
        assert_eq!(g_low.metrics.height, 44.);
        assert!(g_low.metrics.width < 264.);
        assert!(g_low.done_actions.iter().all(|r| r.width == 0.));

        // Gogo v2 Fokus Selesai HUD: fixed 256 x 84 (clamped to narrow work area),
        // Lewati (16, 48, 84x28) and Istirahat Xm (108, 48, 132x28).
        let done = AppState {
            config: crate::core::model::AppConfig {
                scale: crate::core::model::PanelScale::Standard,
                ..Default::default()
            },
            visual_state: VisualState::Hud,
            hud: Some(HudState {
                kind: HudKind::PomodoroDone,
                value_pct: 0,
                flag: false,
                expires_ms: 0,
            }),
            ..Default::default()
        };
        let g_done = compute_geometry_for_state(&done, WorkAreaDip::default(), 1.);
        assert_eq!(g_done.metrics.width, 256.);
        assert_eq!(g_done.metrics.height, 84.);
        assert_eq!(g_done.metrics.corner_radius, 20.);
        assert_eq!(g_done.metrics.shoulder, 14.);
        assert_eq!(g_done.metrics.shoulder_height, 16.);
        assert_eq!(g_done.done_actions[0].width, 84.);
        assert_eq!(g_done.done_actions[1].width, 132.);
        assert!(g_done.done_actions[0].height >= 28.);
        assert!(g_done.done_actions[1].height >= 28.);
    }

    #[test]
    fn narrow_pomodoro_mode_targets_follow_the_localized_labels() {
        let state = AppState {
            config: crate::core::model::AppConfig {
                scale: crate::core::model::PanelScale::Standard,
                ..Default::default()
            },
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Time,
            ..Default::default()
        };
        let area = WorkAreaDip {
            width: 320.,
            monitor_width: 320.,
            ..WorkAreaDip::default()
        };
        let g = compute_geometry_for_state(&state, area, 1.);
        assert!(g.timer_step_minus.width >= 28.);
        assert!(g.timer_step_plus.width >= 28.);
        assert!(g.pomodoro_modes[1].width >= 56.);
    }

    #[test]
    fn auto_hug_compact_widths_tightly_fit_each_state() {
        use crate::core::model::{HudKind, HudState, PomodoroMode};
        let mut s = AppState {
            visual_state: VisualState::Idle,
            clock_text: "09:41".into(),
            ..Default::default()
        };
        s.config.scale = crate::core::model::PanelScale::Standard;
        let idle_w = estimate_compact_width_dip(&s);
        assert!((84.0..=140.0).contains(&idle_w), "idle_w={idle_w}");

        // Compact Music (playing)
        s.visual_state = VisualState::CompactMusic;
        s.media = Some(s.playlist[0].clone());
        let playing_w = estimate_compact_width_dip(&s);
        assert!(
            (COMPACT_LYRICS_MIN_WIDTH_DIP..=COMPACT_LYRICS_MAX_WIDTH_DIP).contains(&playing_w),
            "playing_w={playing_w}"
        );

        // Compact Music (paused -> "Dijeda")
        s.media.as_mut().unwrap().playing = false;
        let paused_w = estimate_compact_width_dip(&s);
        assert!(
            (COMPACT_LYRICS_MIN_WIDTH_DIP..=COMPACT_LYRICS_MAX_WIDTH_DIP).contains(&paused_w),
            "paused_w={paused_w}"
        );

        // Compact Focus (running alone)
        s.media = None;
        s.timer.running = true;
        s.timer.mode = PomodoroMode::Focus;
        let focus_w = estimate_compact_width_dip(&s);
        assert!((120.0..=220.0).contains(&focus_w), "focus_w={focus_w}");

        // Dual Live (music + focus running)
        s.media = Some(s.playlist[0].clone());
        let dual_w = estimate_compact_width_dip(&s);
        assert!((140.0..=240.0).contains(&dual_w), "dual_w={dual_w}");

        // Compact Volume HUD
        s.visual_state = VisualState::Hud;
        s.hud = Some(HudState {
            kind: HudKind::Volume,
            value_pct: 64,
            flag: false,
            expires_ms: 1000,
        });
        let vol_w = hud_width(&s, 1920.0).unwrap();
        assert!((180.0..=240.0).contains(&vol_w), "vol_w={vol_w}");
    }

    #[test]
    fn compact_music_width_matches_rendered_12dip_font_metrics() {
        use crate::core::model::{LyricLine, LyricsState, LyricsStatus};

        let mut s = AppState {
            visual_state: VisualState::CompactMusic,
            ..Default::default()
        };
        s.config.scale = crate::core::model::PanelScale::Standard;
        s.config.lyrics_enabled = true;
        let mut track = s.playlist[0].clone();
        track.playing = true;
        s.media = Some(track);

        let short_lyric = "S'moga hidup kita t'rus begini-gini saja";
        s.lyrics = LyricsState {
            status: LyricsStatus::Synced,
            lines: vec![LyricLine {
                time_ms: 0,
                text: short_lyric.into(),
            }],
            ..Default::default()
        };
        s.active_lyric_idx = 0;
        let expected_short = (78. + measure_weighted(short_lyric, 12., 500).unwrap().ceil())
            .clamp(COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP);
        let actual_short = estimate_compact_width_dip(&s);
        assert_eq!(actual_short, expected_short);
        assert!(
            actual_short < 306.,
            "expected tighter hug than bloated 13 DIP width (got {actual_short})"
        );

        let long_lyric = "Walau sungai meluap dan kurs tak masuk logika";
        s.lyrics.lines[0].text = long_lyric.into();
        let expected_long = (78. + measure_weighted(long_lyric, 12., 500).unwrap().ceil())
            .clamp(COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP);
        let actual_long = estimate_compact_width_dip(&s);
        assert_eq!(actual_long, expected_long);
        let raw_long = measure_weighted(long_lyric, 12., 500).unwrap().ceil();
        assert!(
            78. + raw_long <= COMPACT_LYRICS_MAX_WIDTH_DIP,
            "raw_long={raw_long} (total={}) still exceeds cap {COMPACT_LYRICS_MAX_WIDTH_DIP}",
            78. + raw_long
        );

        // Playing title includes the 2.5 DIP pad_left painted for TrackTitle.
        s.lyrics.status = LyricsStatus::NotFound;
        let title = "Midnight Signals";
        s.media.as_mut().unwrap().title = title.into();
        let expected_title = (78. + 2.5 + measure_weighted(title, 12., 600).unwrap().ceil())
            .clamp(COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_TITLE_MAX_WIDTH_DIP);
        assert_eq!(estimate_compact_width_dip(&s), expected_title);
    }

    #[test]
    fn compact_title_width_caps_separately_from_synced_lyrics() {
        use crate::core::model::{LyricLine, LyricsState, LyricsStatus};

        let mut s = AppState {
            visual_state: VisualState::CompactMusic,
            ..Default::default()
        };
        s.config.scale = crate::core::model::PanelScale::Standard;
        s.config.lyrics_enabled = false;
        let mut track = s.playlist[0].clone();
        track.playing = true;
        track.title = "Ariana Grande - bye x Into You [Altare Remix] | Extended Remix".into();
        s.media = Some(track);

        // Long track title with lyrics disabled caps cleanly at COMPACT_TITLE_MAX_WIDTH_DIP.
        assert_eq!(estimate_compact_width_dip(&s), COMPACT_TITLE_MAX_WIDTH_DIP);

        // Short title still auto-hugs tightly below COMPACT_TITLE_MAX_WIDTH_DIP.
        s.media.as_mut().unwrap().title = "Halo".into();
        let short_w = estimate_compact_width_dip(&s);
        assert!(
            (COMPACT_LYRICS_MIN_WIDTH_DIP..COMPACT_TITLE_MAX_WIDTH_DIP).contains(&short_w),
            "short_w={short_w}"
        );

        // Long title with lyrics enabled but unavailable still caps at COMPACT_TITLE_MAX_WIDTH_DIP.
        s.media.as_mut().unwrap().title =
            "Ariana Grande - bye x Into You [Altare Remix] | Extended Remix".into();
        s.config.lyrics_enabled = true;
        s.lyrics.status = LyricsStatus::NotFound;
        assert_eq!(estimate_compact_width_dip(&s), COMPACT_TITLE_MAX_WIDTH_DIP);

        // Long active synced lyric line can still expand up to COMPACT_LYRICS_MAX_WIDTH_DIP.
        s.lyrics = LyricsState {
            status: LyricsStatus::Synced,
            lines: vec![LyricLine {
                time_ms: 0,
                text: "This is a deliberately very long synchronized lyric line that stretches beyond the compact title cap".into(),
            }],
            ..Default::default()
        };
        s.active_lyric_idx = 0;
        let lyric_w = estimate_compact_width_dip(&s);
        assert!(lyric_w > COMPACT_TITLE_MAX_WIDTH_DIP, "lyric_w={lyric_w}");
        assert_eq!(lyric_w, COMPACT_LYRICS_MAX_WIDTH_DIP);

        // Toggling lyrics off immediately shrinks back to <= COMPACT_TITLE_MAX_WIDTH_DIP.
        s.config.lyrics_enabled = false;
        assert_eq!(estimate_compact_width_dip(&s), COMPACT_TITLE_MAX_WIDTH_DIP);
    }

    #[test]
    fn compact_timer_and_idle_widths_match_rendered_14dip_font_metrics() {
        use crate::core::model::PomodoroMode;

        // Idle ("Diam") clock is rendered at 14 DIP SemiBold.
        let mut s = AppState {
            visual_state: VisualState::Idle,
            clock_text: "23:59".into(),
            ..Default::default()
        };
        s.config.scale = crate::core::model::PanelScale::Standard;
        let idle_clock = measure_weighted("23:59", 14., 600).unwrap();
        let idle_w = estimate_compact_width_dip(&s);
        let mascot = if s.config.show_mascot { 30. } else { 0. };
        assert!(
            idle_w - 28. - mascot >= idle_clock,
            "idle_w={idle_w} too narrow for {idle_clock}"
        );

        // Dual Live renders MM:SS at 14 DIP SemiBold with 111 DIP of chrome.
        s.visual_state = VisualState::CompactMusic;
        s.timer.running = true;
        s.timer.mode = PomodoroMode::Break;
        s.timer.remaining_ms = (4 * 60 + 59) * 1000;
        s.media = Some(s.playlist[0].clone());
        let timer_14 = measure_weighted("04:59", 14., 600).unwrap();
        let dual_w = estimate_compact_width_dip(&s);
        assert!(
            dual_w - 111. >= timer_14 + 1.0,
            "dual_w={dual_w} leaves {} DIP for timer {timer_14}",
            dual_w - 111.
        );

        // Compact Focus renders MM:SS at 14 DIP SemiBold and pads tag_w by +2 DIP.
        s.media = None;
        let tag_w = measure_weighted("Rehat", 12., 500).unwrap().ceil() + 2.;
        let focus_w = estimate_compact_width_dip(&s);
        assert!(
            focus_w - 60. - tag_w >= timer_14 + 1.0,
            "focus_w={focus_w} leaves {} DIP for timer {timer_14} (tag_w={tag_w})",
            focus_w - 60. - tag_w
        );
    }
}
