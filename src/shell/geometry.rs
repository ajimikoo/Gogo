//! Single Source of Truth for Dynamic Island geometry (R01-D).
//!
//! All surface bounds, control rects, focus rings, slider track ratios,
//! pointer hit-testing, and UI layout bindings derive from this module.

pub use crate::core::layout::{
    compute_geometry, compute_geometry_ext, hit_test_local_dip, hit_test_local_dip_with,
    interactive_controls, point_in_rounded_rect, point_in_surface_contour, tasks_panel_height_dip,
    HitZone, OverlayGeometry, PanelLayoutVariant, RectDip, RectPx, StateMetricsDip, WorkAreaDip,
    CAPSULE_TOP_GAP_DIP, COMPACT_HEIGHT_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP,
    COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_MUSIC_WIDTH_DIP, COVER_COMPACT_DIP, COVER_EXPANDED_DIP,
    EXPANDED_RADIUS_DIP, EXPANDED_WIDTH_DIP, GENERAL_PANEL_HEIGHT_DIP, HUD_HEIGHT_DIP,
    HUD_WIDTH_DIP, IDLE_WIDTH_DIP, MIN_BUTTON_TARGET_DIP, MUSIC_LYRICS_HEIGHT_DIP,
    MUSIC_PANEL_HEIGHT_DIP, NOTCH_EXPANDED_SHOULDER_DIP, NOTCH_SHOULDER_DIP, SHADOW_PADDING_DIP,
    TASKS_ACTIVE_HEIGHT_DIP, TASKS_ALL_DONE_HEIGHT_DIP, TASKS_BASE_HEIGHT_DIP,
    TASKS_EMPTY_HEIGHT_DIP, TASKS_ROW_HEIGHT_DIP, TASKS_WIDTH_DIP,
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
/// Measure only the current synchronized line. Clock mode uses the base width.
pub fn estimate_compact_width_dip(state: &AppState) -> f32 {
    use crate::core::model::LyricsStatus;
    if state.caller.is_some()
        || state.visual_state != VisualState::CompactMusic
        || !state
            .signal()
            .lyrics(state.media.as_ref().is_some_and(|m| m.playing))
        || !state.config.lyrics_enabled
        || !matches!(
            state.lyrics.status,
            LyricsStatus::Synced | LyricsStatus::Simulated
        )
    {
        return 0.;
    }
    let Some(text) = state
        .lyrics
        .lines
        .get(state.active_lyric_idx as usize)
        .map(|l| l.text.trim())
        .filter(|s| !s.is_empty())
    else {
        return 0.;
    };
    let width = measure_weighted(text, 13., 550)
        .or_else(|_| measure_line(text, 13.))
        .unwrap_or(296.)
        .ceil();
    (width + 100.).clamp(174., 390.) * state.config.scale.factor()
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
            return decision_hud_width(state, work_area_width);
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
        _ => return None,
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

pub(crate) fn pomodoro_done_copy(
    id: bool,
    break_mode: bool,
    configured_minutes: u32,
    break_minutes: u32,
    sessions_done: u8,
    daily_focus_sessions: u32,
) -> (String, String, String, String) {
    let lang = if id {
        crate::core::model::Language::Id
    } else {
        crate::core::model::Language::En
    };
    let (skip, primary, title, detail) = match (id, break_mode) {
        (true, false) => (
            "Lewati".to_string(),
            format!("Istirahat {break_minutes}m"),
            "Sesi fokus selesai".to_string(),
            crate::core::i18n::wellness_cue(lang, daily_focus_sessions).to_string(),
        ),
        (true, true) => (
            "Lewati".to_string(),
            "Mulai fokus".to_string(),
            "Istirahat selesai".to_string(),
            format!(
                "{configured_minutes} menit · Sesi {} dari 4",
                sessions_done.max(1)
            ),
        ),
        (false, false) => (
            "Skip".to_string(),
            format!("Break {break_minutes}m"),
            "Focus complete".to_string(),
            crate::core::i18n::wellness_cue(lang, daily_focus_sessions).to_string(),
        ),
        (false, true) => (
            "Skip".to_string(),
            "Start focus".to_string(),
            "Break complete".to_string(),
            format!(
                "{configured_minutes} min · Session {} of 4",
                sessions_done.max(1)
            ),
        ),
    };
    (skip, primary, title, detail)
}

fn decision_copy(state: &AppState) -> Option<(String, String, String, String)> {
    use crate::core::model::{HudKind, Language, PomodoroMode};
    let hud = state.hud.as_ref()?;
    let id = state.config.language == Language::Id;
    match hud.kind {
        HudKind::PomodoroDone => Some(pomodoro_done_copy(
            id,
            state.timer.mode == PomodoroMode::Break,
            state.timer.configured_minutes(),
            state.timer.break_minutes,
            state.timer.sessions_done,
            state.config.daily_focus_sessions,
        )),
        _ => None,
    }
}

fn decision_hud_width(state: &AppState, work_area_width: f32) -> Option<f32> {
    use crate::core::model::HudKind;
    let hud = state.hud.as_ref()?;
    let (skip, primary, title, detail) = decision_copy(state)?;
    let padding = if work_area_width <= 400. { 8. } else { 13. };
    let actions_width = measure_weighted(&skip, 13., 550).ok()?
        + measure_weighted(&primary, 13., 550).ok()?
        + padding * 4.
        + 7.;
    let row_width = match hud.kind {
        HudKind::PomodoroDone => {
            37. + 10.
                + measure_tracked(&title, 15., 625, -0.02)
                    .ok()?
                    .max(measure_weighted(&detail, 12., 550).ok()?)
        }
        _ => return None,
    };
    Some((actions_width.max(row_width).ceil() + 46.).max(144.))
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
    let Some((skip, _, _, _)) = decision_copy(state) else {
        return;
    };
    let padding = if work_area_width <= 400. { 8. } else { 13. } * f;
    let Ok(skip_text) = measure_weighted(&skip, 13. * f, 550) else {
        return;
    };
    let gap = 7. * f;
    let available = (g.local_body.width - 46. * f - gap).max(0.);
    let skip_width = (skip_text + padding * 2.).min(available * 0.5);
    let primary_width = available - skip_width;
    let y = g.local_body.y + 56. * f;
    let x = g.local_body.x + 23. * f;
    g.done_actions = [
        RectDip {
            x,
            y,
            width: skip_width,
            height: 28. * f,
        },
        RectDip {
            x: x + skip_width + gap,
            y,
            width: primary_width,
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
        for (kind, height, fixed_width) in [
            (HudKind::LowBattery, 44., 264.),
            (HudKind::PomodoroDone, 94., 284.),
        ] {
            let state = AppState {
                config: crate::core::model::AppConfig {
                    scale: crate::core::model::PanelScale::Standard,
                    ..Default::default()
                },
                visual_state: VisualState::Hud,
                hud: Some(HudState {
                    kind,
                    value_pct: 12,
                    flag: false,
                    expires_ms: 0,
                }),
                ..Default::default()
            };
            let g = compute_geometry_for_state(&state, area, 1.);
            assert_eq!(g.metrics.height, height);
            assert!(g.metrics.width < fixed_width);
            if kind == HudKind::LowBattery {
                assert!(g.done_actions.iter().all(|r| r.width == 0.));
                continue;
            }
            assert!(g.done_actions[0].width < 68.);
            assert!((g.done_actions[1].width - 96.).abs() > 0.1);
            let actions_center = (g.done_actions[0].x + g.done_actions[1].right()) * 0.5;
            assert!((actions_center - g.local_body.center_x()).abs() < 0.1);
        }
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
        assert!(g.pomodoro_modes[0].width < 68.);
        assert!(g.pomodoro_modes[1].width < 76.);
        assert!((g.pomodoro_modes[0].right() + 5. - g.pomodoro_modes[1].x).abs() < 0.1);
    }
}
