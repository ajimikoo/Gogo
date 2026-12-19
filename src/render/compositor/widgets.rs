//! Retained scenes in body-local DIPs.
use super::components::*;
use super::d2d::TextAlign;
use crate::ui::{
    format_media_time,
    view_model::{lyric_status, visual_state},
    UiRect, UiState,
};

pub(super) fn build_full_scene(u: &UiState) -> Vec<SceneItem> {
    let mut b = SceneBuilder::with_capacity(42);
    if !u.visible
        || u.visual_state == visual_state::HIDDEN
        || u.visual_state == visual_state::SMART_PEEK
    {
        return b.finish();
    }

    match u.visual_state {
        visual_state::IDLE | visual_state::COMPACT_MUSIC => build_compact_music(&mut b, u),
        visual_state::HUD => build_hud(&mut b, u),
        visual_state::EXPANDED => {
            build_expanded_header(&mut b, u);
            if u.mode_grid_open {
                build_mode_grid(&mut b, u);
            } else {
                if u.active_tab == 1 {
                    build_expanded_time(&mut b, u)
                } else {
                    build_expanded_music(&mut b, u)
                }
            }
        }
        _ => {}
    }

    build_focus_ring(&mut b, u);
    let mut items = b.finish();
    if matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    ) {
        let incoming_call = u
            .hud
            .as_ref()
            .is_some_and(|h| h.kind == crate::core::model::HudKind::IncomingCall);
        for item in &mut items {
            if matches!(
                item.id,
                ElementId::ModeGridIcon(_) | ElementId::TimeBtnLabel(2) | ElementId::DoneLabel(_)
            ) || (incoming_call && item.id == ElementId::HudIcon)
            {
                continue;
            }
            let color = match &mut item.ink {
                Ink::Text { color, .. }
                | Ink::Glyph(_, color)
                | Ink::Solid(color)
                | Ink::Pill { fill: color, .. } => color,
                _ => continue,
            };
            if *color == SLIDER_TRACK {
                *color = (221, 217, 208, 255);
            } else if *color == RIM_DARK {
                *color = (29, 29, 31, 26);
            } else if *color == FG_SECONDARY || *color == FG_DIM {
                *color = (88, 88, 94, color.3);
            } else if (color.0 == 255 && color.1 == 255 && color.2 == 255)
                || (color.0 == WHITE.0 && color.1 == WHITE.1 && color.2 == WHITE.2)
            {
                *color = (29, 29, 31, color.3);
            }
        }
    }
    items
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mood {
    Idle,
    Hover,
    Music,
    Focus,
    Break,
    Sleepy,
}
pub(super) fn mood(u: &UiState) -> Mood {
    if u.device
        .peripherals
        .iter()
        .any(|p| p.battery.is_some_and(|v| v <= 20))
        || u.has_battery && !u.charging && u.battery_pct <= 15
    {
        Mood::Sleepy
    } else if u.hover {
        Mood::Hover
    } else if u.timer_running && !u.break_mode {
        Mood::Focus
    } else if u.timer_running && u.break_mode {
        Mood::Break
    } else if u.playing {
        Mood::Music
    } else if u.device.dnd == Some(true) {
        Mood::Sleepy
    } else {
        Mood::Idle
    }
}

fn build_compact_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    );
    let (width, height, tint) = match mood(u) {
        Mood::Sleepy => (6.5, 3.6, (255, 255, 255, 153)),
        Mood::Focus => (6.5, 8.2, FOCUS_AMBER),
        Mood::Break => (6.5, 7.0, BATTERY_GREEN),
        Mood::Hover => (6.8, 13.6, WHITE),
        Mood::Music | Mood::Idle => (6.5, 13.0, WHITE),
    };
    use crate::core::model::Signal;
    let signal = Signal::resolve(
        u.timer_running,
        u.show_battery,
        u.has_media || u.playing,
        u.playing,
    );
    let reverse = u.caller.is_none() && matches!(signal, Signal::Timer | Signal::Power);
    let eye_center = if reverse { u.body_w - 24. * f } else { 24. * f };
    let lyric = u.caller.is_none()
        && signal.lyrics(u.playing)
        && u.lyrics_enabled
        && matches!(
            u.lyrics_status,
            lyric_status::SYNCED | lyric_status::SIMULATED
        )
        && !u.lyrics_line.trim().is_empty();
    if u.caller.is_some() {
        b.glyph(
            ElementId::CallIcon,
            UiRect {
                x: 14. * f,
                y: 8. * f,
                w: 20. * f,
                h: 20. * f,
            },
            GlyphKind::Handset,
            BATTERY_LOW,
            RevealGroup::Shared,
        );
    } else if u.show_mascot {
        let eye_w = width * f;
        let eye_h = height * f;
        let eye_pitch = 10.0 * f; // 6.5 DIP base width + 3.5 DIP gap
        for i in 0..2 {
            b.glyph(
                ElementId::MascotEye(i),
                UiRect {
                    x: eye_center - eye_w * 0.5 + (i as f32 - 0.5) * eye_pitch,
                    y: (u.body_h - eye_h) * 0.5,
                    w: eye_w,
                    h: eye_h,
                },
                GlyphKind::Eye(light),
                tint,
                RevealGroup::Shared,
            );
        }
    }
    if !lyric && !u.timer_running {
        let (hh, mm) = u.clock_text.split_once(':').unwrap_or(("00", "00"));
        for (id, dx, w, text) in [
            (ElementId::ClockDigits(true), -22.5, 20., hh),
            (ElementId::CompactClock, -2.5, 5., ":"),
            (ElementId::ClockDigits(false), 2.5, 20., mm),
        ] {
            b.text(
                id,
                UiRect {
                    x: u.body_w / 2. + dx * f,
                    y: 0.,
                    w: w * f,
                    h: u.body_h,
                },
                text,
                14.5 * f,
                700,
                WHITE,
                TextAlign::Center,
                false,
                RevealGroup::Shared,
            );
        }
    } else {
        let text = if lyric {
            u.lyrics_line.trim()
        } else if u.timer_running {
            &u.timer_text
        } else {
            &u.clock_text
        };
        let inset = 44. * f;
        b.text(
            ElementId::CompactClock,
            UiRect {
                x: inset,
                y: 0.,
                w: u.body_w - 2. * inset,
                h: u.body_h,
            },
            text,
            if u.timer_running { 14. } else { 12. } * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Shared,
        );
    }
    let (glyph, size, col) = match signal {
        Signal::Timer => (
            GlyphKind::Ring(u.timer_progress),
            16.,
            if u.break_mode {
                BATTERY_GREEN
            } else {
                FOCUS_AMBER
            },
        ),
        Signal::Power => (
            GlyphKind::Battery,
            20.,
            if u.charging {
                BATTERY_GREEN
            } else if u.battery_pct <= 10 {
                BATTERY_LOW
            } else {
                FOCUS_AMBER
            },
        ),
        Signal::Pause => (GlyphKind::Pause, 14., FG_SECONDARY),
        Signal::Idle => return,
        Signal::Wave => {
            waveform(b, u, u.body_w - 24. * f, u.body_h / 2., f, 1.0);
            return;
        }
    };
    b.glyph(
        if signal == Signal::Timer {
            ElementId::MiniRing
        } else {
            ElementId::HudIcon
        },
        UiRect {
            x: (if reverse { 24. * f } else { u.body_w - 24. * f }) - size * f / 2.,
            y: (u.body_h - size * f) / 2.,
            w: size * f,
            h: size * f,
        },
        glyph,
        col,
        RevealGroup::Chrome,
    );
}
fn waveform(b: &mut SceneBuilder, u: &UiState, cx: f32, cy: f32, f: f32, scale: f32) {
    let light = matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    );
    let (mut r, mut g, mut bl) = u.cover_accent;
    if light {
        let lum = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * bl as f32) / 255.0;
        if lum > 0.52 {
            let dim = (0.50 / lum).clamp(0.55, 0.85);
            r = (r as f32 * dim).round() as u8;
            g = (g as f32 * dim).round() as u8;
            bl = (bl as f32 * dim).round() as u8;
        }
    }
    let s = f * scale;
    let bar_w = 2.0 * s;
    let bar_gap = 2.5 * s;
    let max_h = 12.0 * s;
    let bar_col = (r, g, bl, 238);
    let total_w = 4.0 * bar_w + 3.0 * bar_gap;
    let base_x = cx - total_w * 0.5;
    let heights = [0.55f32, 0.9, 1.0, 0.7];
    for (i, h_frac) in heights.iter().enumerate() {
        let bh = (max_h * h_frac).max(2.5 * s);
        b.pill(
            ElementId::VisualizerBar(i as u8),
            UiRect {
                x: base_x + i as f32 * (bar_w + bar_gap),
                y: cy - bh * 0.5,
                w: bar_w,
                h: bh,
            },
            bar_col,
            bar_w * 0.5,
            None,
            RevealGroup::Chrome,
        );
    }
}

fn build_hud(b: &mut SceneBuilder, u: &UiState) {
    let Some(ref hud) = u.hud else { return };
    let f = u.layout.ui_scale;
    use crate::core::model::HudKind;
    use ElementId::*;
    use RevealGroup::{Chrome, Controls, Primary};
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * f,
        y: y * f,
        w: w * f,
        h: h * f,
    };
    let id = u.indonesian;
    let w = u.body_w / f;
    let h = u.body_h / f;
    let on = hud.flag;
    if u.waiting > 0 {
        b.pill(
            PendingDot,
            rect(w - 19., 12., 5., 5.),
            FOCUS_AMBER,
            2.5 * f,
            None,
            Chrome,
        );
    }
    if matches!(
        hud.kind,
        HudKind::PowerSaver
            | HudKind::BatteryWarning
            | HudKind::CallEnded
            | HudKind::IncomingCall
            | HudKind::ConnectedCall
    ) {
        let (label, glyph, tint) = match hud.kind {
            HudKind::BatteryWarning => (
                crate::shell::geometry::battery_warning(hud.value_pct, id),
                GlyphKind::Battery,
                FOCUS_AMBER,
            ),
            HudKind::IncomingCall | HudKind::ConnectedCall => (
                u.caller.clone().unwrap_or_default(),
                GlyphKind::Handset,
                BATTERY_GREEN,
            ),
            HudKind::CallEnded => (
                crate::shell::geometry::status_label(hud.kind, on, id).into(),
                GlyphKind::Handset,
                BATTERY_LOW,
            ),
            _ => (
                crate::shell::geometry::status_label(hud.kind, on, id).into(),
                GlyphKind::Battery,
                FOCUS_AMBER,
            ),
        };
        if hud.kind == HudKind::IncomingCall {
            b.pill(
                HudAvatar,
                rect(22., (h - 36.) / 2., 36., 36.),
                BATTERY_GREEN,
                18. * f,
                None,
                Chrome,
            );
            b.glyph(
                HudIcon,
                rect(29.5, (h - 21.) / 2., 21., 21.),
                glyph,
                WHITE,
                Chrome,
            );
            let end = w - 108.;
            for (i, r) in u.layout.done_actions.iter().copied().enumerate() {
                b.pill(
                    DoneAction(i as u8),
                    r,
                    if i == 0 { BATTERY_LOW } else { BATTERY_GREEN },
                    18. * f,
                    None,
                    Controls,
                );
                b.glyph(
                    DoneLabel(i as u8),
                    centered(r, 19. * f),
                    GlyphKind::Handset,
                    WHITE,
                    Controls,
                );
            }
            if let Some(detail) = &u.hud_detail {
                b.text(
                    HudDetail,
                    rect(68., h / 2. + 4., end - 68., 17.),
                    detail,
                    13. * f,
                    400,
                    FG_SECONDARY,
                    TextAlign::Left,
                    false,
                    Primary,
                );
                b.text(
                    HudValue,
                    rect(68., h / 2. - 18.5, end - 68., 21.),
                    label,
                    16. * f,
                    600,
                    WHITE,
                    TextAlign::Left,
                    false,
                    Primary,
                );
            } else {
                b.text(
                    HudValue,
                    rect(68., 0., end - 68., h),
                    label,
                    16. * f,
                    600,
                    WHITE,
                    TextAlign::Left,
                    false,
                    Primary,
                );
            }
            return;
        }
        if hud.kind == HudKind::ConnectedCall {
            b.glyph(
                HudIcon,
                rect(27., (h - 16.) / 2., 16., 16.),
                glyph,
                tint,
                Chrome,
            );
            let end = w - 72.;
            b.text(
                HudStatus,
                rect(end + 4., 0., 46., h),
                "00:00",
                14. * f,
                600,
                BATTERY_GREEN,
                TextAlign::Right,
                false,
                Primary,
            );
            if let Some(detail) = &u.hud_detail {
                b.text(
                    HudDetail,
                    rect(58., h / 2. + 2.5, end - 58., 16.),
                    detail,
                    12. * f,
                    400,
                    FG_SECONDARY,
                    TextAlign::Left,
                    false,
                    Primary,
                );
                b.text(
                    HudValue,
                    rect(58., h / 2. - 17., end - 58., 19.),
                    label,
                    15. * f,
                    600,
                    WHITE,
                    TextAlign::Left,
                    false,
                    Primary,
                );
            } else {
                b.text(
                    HudValue,
                    rect(58., 0., end - 58., h),
                    label,
                    15. * f,
                    600,
                    WHITE,
                    TextAlign::Left,
                    false,
                    Primary,
                );
            }
            return;
        }
        b.glyph(
            HudIcon,
            rect(23., (h - 26.) / 2., 26., 26.),
            glyph,
            tint,
            Chrome,
        );
        let end = w - 22.;
        let title_rect = if let Some(detail) = &u.hud_detail {
            b.text(
                HudDetail,
                rect(59., h / 2. + 2., end - 59., 16.),
                detail,
                12. * f,
                400,
                FG_SECONDARY,
                TextAlign::Left,
                false,
                Primary,
            );
            rect(59., h / 2. - 18., end - 59., 19.)
        } else {
            rect(59., 0., end - 59., h)
        };
        b.text(
            HudValue,
            title_rect,
            label,
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        return;
    }
    let low = hud.kind == HudKind::LowBattery;
    if low || hud.kind == HudKind::PomodoroDone {
        let pct = hud.value_pct;
        let (title, detail, secondary, primary) = if low {
            if id {
                (
                    format!("{pct}% baterai tersisa"),
                    if pct <= 5 {
                        "Segera sambungkan pengisi daya"
                    } else {
                        "Sambungkan pengisi daya"
                    }
                    .to_string(),
                    "Nanti",
                    "Hemat Daya",
                )
            } else {
                (
                    format!("{pct}% battery remaining"),
                    "Connect a charger".into(),
                    "Later",
                    "Save Power",
                )
            }
        } else {
            match (id, u.break_mode) {
                (true, false) => (
                    "Fokus selesai".into(),
                    format!(
                        "Sesi {} dari 4 · {} menit",
                        u.sessions_done, u.timer_minutes
                    ),
                    "Nanti",
                    "Istirahat 5 menit",
                ),
                (true, true) => (
                    "Istirahat selesai".into(),
                    "Siap untuk sesi berikutnya?".into(),
                    "Nanti",
                    "Mulai fokus",
                ),
                (false, false) => (
                    "Focus complete".into(),
                    format!("Session {} of 4 · {} min", u.sessions_done, u.timer_minutes),
                    "Later",
                    "5 min break",
                ),
                (false, true) => (
                    "Break complete".into(),
                    "Ready for the next session?".into(),
                    "Later",
                    "Start focus",
                ),
            }
        };
        let color = if low && pct <= 10 {
            BATTERY_LOW
        } else if low {
            FOCUS_AMBER
        } else {
            BATTERY_GREEN
        };
        b.glyph(
            HudIcon,
            rect(18., 13.625, 32., 32.),
            if low {
                GlyphKind::Battery
            } else {
                GlyphKind::Check
            },
            color,
            Chrome,
        );
        b.text(
            HudValue,
            rect(62., 10., w - 76., 21.),
            title,
            16. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.text(
            HudDetail,
            rect(62., 32., w - 76., 18.),
            detail,
            13. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        for (i, text) in [secondary, primary].into_iter().enumerate() {
            let r = u.layout.done_actions[i];
            b.pill(
                DoneAction(i as u8),
                r,
                if i == 0 { (0, 0, 0, 0) } else { color },
                16. * f,
                None,
                Controls,
            );
            b.text(
                DoneLabel(i as u8),
                r,
                text,
                13. * f,
                600,
                if i == 0 {
                    (176, 176, 183, 255)
                } else if low {
                    (37, 22, 0, 255)
                } else {
                    (0, 0, 0, 255)
                },
                TextAlign::Center,
                false,
                Controls,
            );
        }
        return;
    }
    if matches!(hud.kind, HudKind::MicMute | HudKind::CapsLock) {
        let mic = hud.kind == HudKind::MicMute;
        b.glyph(
            HudIcon,
            rect(25., (h - 22.) / 2., 22., 22.),
            if mic {
                GlyphKind::Mic(on)
            } else {
                GlyphKind::Caps
            },
            if mic && !on { FOCUS_AMBER } else { WHITE },
            Chrome,
        );
        b.text(
            HudStatus,
            rect(59., 0., w - 81., h),
            crate::shell::geometry::status_label(hud.kind, on, id),
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        return;
    }
    if hud.kind == HudKind::BluetoothConnected {
        let Some(p) = &u.connected else { return };
        b.glyph(
            HudIcon,
            rect(22., (h - 26.) / 2., 26., 26.),
            if p.mouse {
                GlyphKind::Mouse
            } else {
                GlyphKind::Device
            },
            WHITE,
            Chrome,
        );
        b.text(
            HudValue,
            rect(59., 8., w - 155., 20.),
            &p.name,
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.text(
            HudDetail,
            rect(59., 28., w - 155., 18.),
            if id { "Terhubung" } else { "Connected" },
            12. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        b.glyph(
            BatteryRing(0),
            rect(w - 50., 13., 28., 28.),
            GlyphKind::Ring(p.battery.unwrap_or(0)),
            if p.battery.is_some_and(|v| v <= 25) {
                FOCUS_AMBER
            } else {
                BATTERY_GREEN
            },
            Primary,
        );
        b.text(
            HudStatus,
            rect(w - 96., 0., 40., h),
            battery_label(p.battery),
            14. * f,
            600,
            WHITE,
            TextAlign::Right,
            false,
            Primary,
        );
        return;
    }
    if hud.kind == HudKind::Charging {
        b.glyph(
            HudIcon,
            rect(23., 9., 26., 26.),
            GlyphKind::Bolt,
            BATTERY_GREEN,
            Chrome,
        );
        b.text(
            HudDetail,
            rect(58., 0., w - 120., 44.),
            crate::shell::geometry::status_label(hud.kind, on, id),
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.text(
            HudStatus,
            rect(w - 66., 0., 44., 44.),
            format!("{}%", hud.value_pct),
            16. * f,
            600,
            BATTERY_GREEN,
            TextAlign::Right,
            false,
            Primary,
        );
        return;
    }
    let (kind_glyph, fill_col) = match hud.kind {
        HudKind::Mute => (GlyphKind::SpeakerMuted, BATTERY_LOW),
        HudKind::Brightness => (GlyphKind::Sun, WHITE),
        _ => (GlyphKind::Speaker, WHITE),
    };
    let icon_sz = 22.0 * f;
    let cy = u.body_h * 0.5;
    b.glyph(
        ElementId::HudIcon,
        UiRect {
            x: 18.0 * f,
            y: cy - icon_sz * 0.5,
            w: icon_sz,
            h: icon_sz,
        },
        kind_glyph,
        WHITE,
        RevealGroup::Chrome,
    );
    let pct_str = format!("{}%", hud.value_pct.clamp(0, 100));
    let pct_w = 34.0 * f;
    b.text(
        ElementId::HudValue,
        UiRect {
            x: u.body_w - pct_w - 16.0 * f,
            y: 0.0,
            w: pct_w,
            h: u.body_h,
        },
        pct_str,
        13. * f,
        600,
        WHITE,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
    let track_x = 64. * f;
    let track_w = (u.body_w - track_x - pct_w - 28.0 * f).max(64.0 * f);
    let track_h = 4.5 * f;
    let track_y = cy - track_h * 0.5;
    b.pill(
        ElementId::HudTrack,
        UiRect {
            x: track_x,
            y: track_y,
            w: track_w,
            h: track_h,
        },
        if u.high_contrast {
            TRACK_BG_HC
        } else {
            SLIDER_TRACK
        },
        track_h * 0.5,
        None,
        RevealGroup::Primary,
    );
    let frac = (hud.value_pct.clamp(0, 100) as f32) / 100.0;
    if frac > 0.005 {
        b.pill(
            ElementId::HudFill,
            UiRect {
                x: track_x,
                y: track_y,
                w: (track_w * frac).max(track_h),
                h: track_h,
            },
            fill_col,
            track_h * 0.5,
            None,
            RevealGroup::Primary,
        );
    }
}

fn widget_icon(kind: i32) -> GlyphKind {
    match kind {
        0 => GlyphKind::MusicNote,
        1 => GlyphKind::Clock,
        _ => GlyphKind::Device,
    }
}
fn build_expanded_header(b: &mut SceneBuilder, u: &UiState) {
    let l = &u.layout;
    let f = l.ui_scale;
    let muted_header = (FG_SECONDARY.0, FG_SECONDARY.1, FG_SECONDARY.2, 148);
    let active_lock = (WHITE.0, WHITE.1, WHITE.2, 148);
    b.glyph(
        ElementId::HeaderSettingsIcon,
        centered(l.header_settings, 16. * f),
        GlyphKind::Settings,
        muted_header,
        RevealGroup::Shared,
    );
    b.glyph(
        ElementId::HeaderPinIcon,
        centered(l.header_pin, 16. * f),
        GlyphKind::Lock(u.pinned),
        if u.pinned { active_lock } else { muted_header },
        RevealGroup::Shared,
    );
    let glyph = match u.hud.as_ref().map(|h| (h.kind, h.flag)) {
        Some((crate::core::model::HudKind::MicMute, on)) => GlyphKind::Mic(on),
        Some((crate::core::model::HudKind::CapsLock, _)) => GlyphKind::Caps,
        Some((crate::core::model::HudKind::Volume | crate::core::model::HudKind::Mute, _))
            if !u.music_volume_open =>
        {
            GlyphKind::Speaker
        }
        _ if u.mode_grid_open => GlyphKind::Close,
        _ => GlyphKind::Grid,
    };
    b.glyph(
        ElementId::HeaderModeIcon,
        centered(l.header_mode, 16. * f),
        glyph,
        FG_SECONDARY,
        RevealGroup::Shared,
    );
    let mut clock = l.header_clock;
    let time = if let Some((date, time)) = u.clock_text.split_once("  ") {
        let width = |s, size| crate::shell::geometry::measure_line(s, size).unwrap_or(38.) * f;
        let date_width = width(date, 12.);
        let time_width = width(time, 13.);
        let gap = 8. * f;
        let split = clock.x + (clock.w + date_width - time_width - gap) / 2.;
        b.text(
            ElementId::HeaderDate,
            UiRect {
                w: split - clock.x,
                ..clock
            },
            date,
            12. * f,
            500,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            RevealGroup::Shared,
        );
        clock.w -= split + gap - clock.x;
        clock.x = split + gap;
        time
    } else {
        &u.clock_text
    };
    b.text(
        ElementId::HeaderClock,
        clock,
        time,
        13. * f,
        600,
        WHITE,
        if clock.x == l.header_clock.x {
            TextAlign::Center
        } else {
            TextAlign::Left
        },
        false,
        RevealGroup::Shared,
    );
    if !u.mode_grid_open {
        for (i, item) in u.grid_items.iter().enumerate() {
            b.pill(
                ElementId::HeaderModeDot(i as u8),
                UiRect {
                    x: u.body_w / 2. + (i as f32 - 0.5) * 24. * f
                        - if item.selected { 6.5 } else { 2.5 } * f,
                    y: u.body_h - 14.5 * f,
                    w: if item.selected { 13. } else { 5. } * f,
                    h: 5. * f,
                },
                if item.selected {
                    (255, 255, 255, 170)
                } else {
                    FG_DIM
                },
                2. * f,
                None,
                RevealGroup::Chrome,
            );
        }
    }
}
fn picker_tile_gradient(kind: i32, fallback: (u8, u8, u8)) -> (super::d2d::Rgba, super::d2d::Rgba) {
    match kind {
        // Music: crimson-rose (#FA5C7C -> #D91E48)
        0 => ((250, 92, 124, 255), (217, 30, 72, 255)),
        // Pomodoro: amber (#FFB340 -> #F06D00)
        1 => ((255, 179, 64, 255), (240, 109, 0, 255)),

        _ => {
            let c = (fallback.0, fallback.1, fallback.2, 255);
            (c, c)
        }
    }
}
fn build_mode_grid(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    for item in &u.grid_items {
        let idx = item.kind as u8;
        let r = item.rect;
        let tile = UiRect {
            x: r.x + r.w / 2. - 21. * f,
            y: r.y + 5. * f,
            w: 42. * f,
            h: 42. * f,
        };
        let (top, bottom) = picker_tile_gradient(item.kind, item.accent);
        b.gradient_tile(
            ElementId::ModeGridTile(idx),
            tile,
            top,
            bottom,
            11. * f,
            item.focused.then_some(WHITE),
            RevealGroup::Primary,
        );
        if item.selected {
            b.pill(
                ElementId::PickerMark,
                UiRect {
                    x: tile.x + 36. * f,
                    y: tile.y - 2. * f,
                    w: 8. * f,
                    h: 8. * f,
                },
                BATTERY_GREEN,
                4. * f,
                Some(super::shell::surface_color(u.skin)),
                RevealGroup::Primary,
            );
        }
        let icon_rect = match item.kind {
            0 | 1 => centered(tile, 20. * f),
            _ => centered(tile, 34.0 * f),
        };
        b.glyph(
            ElementId::ModeGridIcon(idx),
            icon_rect,
            widget_icon(item.kind),
            WHITE,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::ModeGridLabel(idx),
            UiRect {
                x: r.x,
                y: tile.y + 46. * f,
                w: r.w,
                h: 18. * f,
            },
            if item.kind == 0 { "Music" } else { "Pomodoro" },
            11. * f,
            if item.selected { 600 } else { 500 },
            if item.selected { WHITE } else { FG_SECONDARY },
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
    }
    b.text(
        ElementId::PickerHint,
        UiRect {
            x: 8. * f,
            y: 116.5 * f,
            w: u.body_w - 16. * f,
            h: 15. * f,
        },
        if u.indonesian {
            "Tahan klik kiri & geser untuk ubah urutan"
        } else {
            "Hold and drag to reorder"
        },
        11. * f,
        400,
        FG_SECONDARY,
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
}
fn build_expanded_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    if !u.has_media {
        let hint = if u.indonesian {
            "Putar musik di Spotify atau browser"
        } else {
            "Play music in Spotify or your browser"
        };
        let title_w = crate::shell::geometry::measure_line(&u.labels.no_media_prompt, 18.)
            .unwrap_or(140.)
            * f;
        let hint_w = crate::shell::geometry::measure_line(hint, 14.).unwrap_or(218.) * f;
        let text_w = title_w.max(hint_w).min(u.body_w - 92. * f);
        let icon_sz = 36. * f;
        let gap = 16. * f;
        let total_w = icon_sz + gap + text_w;
        let start_x = ((u.body_w - total_w) * 0.5).max(16. * f);
        let text_x = start_x + icon_sz + gap;
        let top_y = u.layout.cover.y + 10.45 * f;
        b.glyph(
            ElementId::NoMediaNote,
            UiRect {
                x: start_x,
                y: u.layout.cover.y + (u.layout.cover.h - icon_sz) * 0.5,
                w: icon_sz,
                h: icon_sz,
            },
            GlyphKind::MusicNote,
            FG_SECONDARY,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaTitle,
            UiRect {
                x: text_x,
                y: top_y,
                w: text_w + 4. * f,
                h: 22. * f,
            },
            &u.labels.no_media_prompt,
            18. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaHint,
            UiRect {
                x: text_x,
                y: top_y + 24.5 * f,
                w: text_w + 4. * f,
                h: 18. * f,
            },
            hint,
            14. * f,
            500,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
    }
    if u.has_media {
        // Shared album cover
        let cover_radius = if u.layout.cover_radius > 0.0 {
            u.layout.cover_radius
        } else {
            12.0 * f
        };
        b.cover(
            ElementId::Cover,
            u.layout.cover,
            u.cover.clone(),
            u.accent,
            u.cover_seed,
            cover_radius,
        );

        // Track title & artist (extra 2.5 DIP left clip padding prevents glyph overhang clipping)
        let title_pad = 2.5 * f;
        b.text(
            ElementId::TrackTitle,
            UiRect {
                x: u.layout.title.x - title_pad,
                w: u.layout.title.w + title_pad,
                ..u.layout.title
            },
            &u.title,
            if u.body_w < 390. * f { 17. } else { 18. } * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Shared,
        );
        b.text(
            ElementId::TrackArtist,
            UiRect {
                x: u.layout.title.x,
                y: u.layout.subtitle_y,
                w: u.layout.title.w,
                h: 18.0 * f,
            },
            &u.artist,
            14. * f,
            500,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        if u.playing && !u.is_music_lyrics_open() {
            waveform(
                b,
                u,
                u.body_w - 22.5 * f,
                u.layout.cover.y + u.layout.cover.h * 0.5,
                f,
                0.82,
            );
        }
    } // Expanded Lyrics panel
    if u.is_music_lyrics_open() && u.layout.lyric_box.h > 10.0 {
        let lb = u.layout.lyric_box;
        b.pill(
            ElementId::LyricsBoxBg,
            lb,
            if u.high_contrast {
                CARD_BG_HC
            } else {
                (0, 0, 0, 0)
            },
            10.0 * f,
            if u.high_contrast {
                Some(BORDER_HC)
            } else {
                None
            },
            RevealGroup::Primary,
        );
        let wide = lb.y < 100. * f;
        if wide {
            b.solid(
                ElementId::LyricsDivider,
                UiRect {
                    x: lb.x,
                    y: lb.y,
                    w: 1.0 * f,
                    h: lb.h,
                },
                RIM_DARK,
                RevealGroup::Primary,
            );
        }
        let has_lyrics = matches!(
            u.lyrics_status,
            lyric_status::SYNCED | lyric_status::SIMULATED | lyric_status::UNSYNCED
        );
        if has_lyrics
            && (!u.lyrics_line.is_empty()
                || !u.lyrics_prev_line.is_empty()
                || !u.lyrics_next_line.is_empty())
        {
            let align = if wide {
                TextAlign::Left
            } else {
                TextAlign::Center
            };
            let pad_l = if wide { 19.0 * f } else { 10.0 * f };
            let pad_r = if wide { 4.0 * f } else { 10.0 * f };
            let lw = (lb.w - pad_l - pad_r).max(20.0);
            let (prev_y, prev_h, active_y, active_h, next_y, next_h) = if wide {
                (
                    lb.y,
                    17.0 * f,
                    lb.y + 23.0 * f,
                    39.0 * f,
                    lb.y + 69.0 * f,
                    17.0 * f,
                )
            } else {
                let lh = lb.h / 3.;
                (lb.y, lh, lb.y + lh, lb.h - 2. * lh, lb.y + lb.h - lh, lh)
            };
            b.text(
                ElementId::LyricsPrev,
                UiRect {
                    x: lb.x + pad_l,
                    y: prev_y,
                    w: lw,
                    h: prev_h,
                },
                &u.lyrics_prev_line,
                12. * f,
                500,
                FG_SECONDARY,
                align,
                false,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsActive,
                UiRect {
                    x: lb.x + pad_l,
                    y: active_y,
                    w: lw,
                    h: active_h,
                },
                &u.lyrics_line,
                if wide { 15. } else { 14. } * f,
                600,
                WHITE,
                align,
                wide,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsNext,
                UiRect {
                    x: lb.x + pad_l,
                    y: next_y,
                    w: lw,
                    h: next_h,
                },
                &u.lyrics_next_line,
                12. * f,
                500,
                FG_SECONDARY,
                align,
                false,
                RevealGroup::Primary,
            );
        } else {
            let status_msg = match u.lyrics_status {
                lyric_status::LOADING => &u.labels.lyrics_loading,
                lyric_status::LOCAL_ONLY => &u.labels.lyrics_local_only,
                lyric_status::OFFLINE => &u.labels.lyrics_offline,
                _ => &u.labels.lyrics_not_found,
            };
            b.text(
                ElementId::LyricsActive,
                UiRect {
                    x: lb.x + 10.0 * f,
                    y: lb.y,
                    w: (lb.w - 20.0 * f).max(20.0),
                    h: lb.h,
                },
                status_msg.as_str(),
                12. * f,
                500,
                FG_SECONDARY,
                TextAlign::Center,
                true,
                RevealGroup::Primary,
            );
        }
    }

    // Inline Music Volume slider OR Seek progress bar
    if u.music_volume_open {
        let vm = u.layout.music_vol_mute;

        b.glyph(
            ElementId::MusicVolMuteIcon,
            vm,
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            if u.muted { BATTERY_LOW } else { WHITE },
            RevealGroup::Controls,
        );
        let vt = u.layout.music_vol_track;
        let track_h = 4.0 * f;
        let ty = vt.y + (vt.h - track_h) * 0.5;
        b.solid(
            ElementId::MusicVolTrack,
            UiRect {
                x: vt.x,
                y: ty,
                w: vt.w,
                h: track_h,
            },
            if u.high_contrast {
                TRACK_BG_HC
            } else {
                TRACK_BG
            },
            RevealGroup::Controls,
        );
        let frac = if u.muted {
            0.0
        } else {
            (u.volume_pct.clamp(0, 100) as f32) / 100.0
        };
        let fill_w = (vt.w * frac).max(0.0);
        if fill_w > 0.5 {
            b.solid(
                ElementId::MusicVolFill,
                UiRect {
                    x: vt.x,
                    y: ty,
                    w: fill_w,
                    h: track_h,
                },
                HUD_CYAN,
                RevealGroup::Controls,
            );
        }
        let thumb_sz = 10.0 * f;
        b.pill(
            ElementId::MusicVolThumb,
            UiRect {
                x: vt.x + fill_w - thumb_sz * 0.5,
                y: ty + track_h * 0.5 - thumb_sz * 0.5,
                w: thumb_sz,
                h: thumb_sz,
            },
            WHITE,
            thumb_sz * 0.5,
            None,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::MusicVolPct,
            UiRect {
                x: vt.x + vt.w + 6.0 * f,
                y: vt.y,
                w: 34.0 * f,
                h: vt.h,
            },
            format!("{}%", u.volume_pct.clamp(0, 100)),
            11. * f,
            600,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            RevealGroup::Controls,
        );
    } else {
        // Seek bar + elapsed/remaining times
        let st = u.layout.seek_track;
        let track_h = 4. * f;
        let ty = st.y + (st.h - track_h) * 0.5;
        let scrub_op = if u.has_media { 1.0 } else { 0.34 };
        b.push(
            ElementId::SeekTrack,
            UiRect {
                x: st.x,
                y: ty,
                w: st.w,
                h: track_h,
            },
            Ink::Pill {
                fill: if u.high_contrast {
                    TRACK_BG_HC
                } else {
                    SLIDER_TRACK
                },
                radius: track_h * 0.5,
                border: None,
                border_width: 0.0,
            },
            scrub_op,
            RevealGroup::Controls,
        );
        let frac = if u.duration_sec > 0 {
            (u.position_sec as f32 / u.duration_sec as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = (st.w * frac).max(0.0);
        if fill_w > 0.5 {
            let mix = |a: u8, b: u8| (a as f32 * 0.72 + b as f32 * 0.28).round() as u8;
            let fill_col = (
                mix(WHITE.0, u.accent.0),
                mix(WHITE.1, u.accent.1),
                mix(WHITE.2, u.accent.2),
                255,
            );
            b.push(
                ElementId::SeekFill,
                UiRect {
                    x: st.x,
                    y: ty,
                    w: fill_w.max(track_h),
                    h: track_h,
                },
                Ink::Pill {
                    fill: fill_col,
                    radius: track_h * 0.5,
                    border: None,
                    border_width: 0.0,
                },
                scrub_op,
                RevealGroup::Controls,
            );
        }
        if u.hover && u.can_seek && u.has_media {
            let thumb_sz = 9.5 * f;
            b.pill(
                ElementId::SeekThumb,
                UiRect {
                    x: st.x + fill_w - thumb_sz * 0.5,
                    y: ty + track_h * 0.5 - thumb_sz * 0.5,
                    w: thumb_sz,
                    h: thumb_sz,
                },
                WHITE,
                thumb_sz * 0.5,
                None,
                RevealGroup::Controls,
            );
        }
        b.push(
            ElementId::TimeElapsed,
            UiRect {
                x: u.layout.time_elapsed_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 16.0 * f,
            },
            Ink::Text {
                text: format_media_time(u.position_sec),
                size: 12. * f,
                weight: 500,
                color: FG_SECONDARY,
                align: TextAlign::Left,
                wrap: false,
            },
            scrub_op,
            RevealGroup::Controls,
        );
        let remain_text = if u.has_media {
            format!(
                "−{}",
                format_media_time(u.duration_sec.saturating_sub(u.position_sec))
            )
        } else {
            "0:00".into()
        };
        b.push(
            ElementId::TimeDuration,
            UiRect {
                x: u.layout.time_duration_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 16.0 * f,
            },
            Ink::Text {
                text: remain_text,
                size: 12. * f,
                weight: 500,
                color: FG_SECONDARY,
                align: TextAlign::Right,
                wrap: false,
            },
            scrub_op,
            RevealGroup::Controls,
        );
    }

    transport(b, u);
}
fn transport(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;

    let buttons = [
        (0, u.layout.lyric_btn, GlyphKind::Lyrics, 1.),
        (
            1,
            u.layout.prev_btn,
            GlyphKind::Prev,
            if u.can_prev { 1. } else { 0.42 },
        ),
        (
            2,
            u.layout.play_btn,
            if u.playing {
                GlyphKind::Pause
            } else {
                GlyphKind::Play
            },
            1.,
        ),
        (
            3,
            u.layout.next_btn,
            GlyphKind::Next,
            if u.can_next { 1. } else { 0.42 },
        ),
        (
            4,
            u.layout.music_vol_btn,
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            1.,
        ),
    ];
    for (idx, rect, glyph, op) in buttons {
        let active =
            u.has_media && ((idx == 0 && u.lyrics_enabled) || (idx == 4 && u.music_volume_open));
        let fg = if active {
            WHITE
        } else if idx == 0 || idx == 4 {
            FG_SECONDARY
        } else {
            WHITE
        };
        let btn_op = if u.has_media {
            op
        } else if idx == 2 {
            0.72
        } else {
            0.34
        };
        b.push(
            ElementId::PlaybackBtnIcon(idx),
            centered(
                rect,
                if idx == 2 {
                    33. * f
                } else if idx == 0 || idx == 4 {
                    16. * f
                } else {
                    24. * f
                },
            ),
            Ink::Glyph(glyph, fg),
            btn_op,
            RevealGroup::Controls,
        );
    }
}

fn centered(r: UiRect, size: f32) -> UiRect {
    let side = size.min(r.w).min(r.h);
    UiRect {
        x: r.x + (r.w - side) * 0.5,
        y: r.y + (r.h - side) * 0.5,
        w: side,
        h: side,
    }
}
fn build_expanded_time(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let color = if u.break_mode { POMO_GREEN } else { POMO_AMBER };
    let ring = UiRect {
        ..centered(
            UiRect {
                x: if u.body_w < 360. * f { 2. } else { 25. } * f,
                y: 53.5 * f,
                w: 100. * f,
                h: 100. * f,
            },
            if u.body_w < 360. * f { 80. } else { 100. } * f,
        )
    };
    b.glyph(
        ElementId::TimeRing,
        ring,
        GlyphKind::Ring(u.timer_progress),
        color,
        RevealGroup::Primary,
    );
    b.glyph(
        ElementId::TimeSymbol,
        UiRect {
            x: ring.x + (ring.w - 24. * f) * 0.5,
            y: ring.y + 28.5 * f,
            w: 24. * f,
            h: 24. * f,
        },
        if u.break_mode {
            GlyphKind::Break
        } else {
            GlyphKind::Clock
        },
        color,
        RevealGroup::Primary,
    );
    let session_num = u.sessions_done % 4 + 1;
    let session_tag = if u.indonesian {
        format!("Sesi {session_num}/4")
    } else {
        format!("Session {session_num}/4")
    };
    b.text(
        ElementId::TimeSessionTag,
        UiRect {
            x: ring.x + 12. * f,
            y: ring.y + 55.5 * f,
            w: ring.w - 24. * f,
            h: 18. * f,
        },
        session_tag,
        12. * f,
        500,
        FG_SECONDARY,
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
    b.text(
        ElementId::TimeMainDisplay,
        u.layout.timer_display,
        &u.timer_text,
        if u.layout.timer_display.w < 112. * f {
            32.
        } else if u.body_w < 412. * f {
            36.
        } else {
            42.
        } * f,
        500,
        WHITE,
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
    b.glyph(
        ElementId::ResetIcon,
        centered(u.layout.timer_reset, 15. * f),
        GlyphKind::Reset,
        FG_SECONDARY,
        RevealGroup::Controls,
    );
    if u.layout.presets[0].w > 0. {
        for (i, minutes) in crate::core::model::FOCUS_PRESETS.into_iter().enumerate() {
            let hit = u.layout.presets[i];
            let pill_h = 24. * f;
            let rect = UiRect {
                x: hit.x,
                y: hit.y + (hit.h - pill_h) * 0.5,
                w: hit.w,
                h: pill_h,
            };
            let active = !u.break_mode && minutes as i32 == u.timer_minutes;
            b.pill(
                ElementId::TimePreset(i as u8),
                rect,
                if active {
                    (255, 255, 255, 41)
                } else {
                    (0, 0, 0, 0)
                },
                pill_h * 0.5,
                None,
                RevealGroup::Controls,
            );
            b.text(
                ElementId::TimePresetText(i as u8),
                rect,
                format!("{minutes}m"),
                11.5 * f,
                if active { 600 } else { 500 },
                if active { WHITE } else { FG_SECONDARY },
                TextAlign::Center,
                false,
                RevealGroup::Controls,
            );
        }
    } else {
        let status_text = match (u.indonesian, u.break_mode, u.timer_running) {
            (true, true, true) => "Istirahat berjalan",
            (true, true, false) => "Waktunya istirahat",
            (true, false, true) => "Sedang fokus",
            (true, false, false) => "Waktu fokus",
            (false, true, true) => "Break in progress",
            (false, true, false) => "Time for a break",
            (false, false, true) => "Focus in progress",
            (false, false, false) => "Ready for deep focus",
        };
        b.text(
            ElementId::TimeStatusText,
            UiRect {
                x: u.layout.timer_display.x,
                y: 90. * f,
                w: u.layout.timer_display.w,
                h: 22. * f,
            },
            status_text,
            12. * f,
            400,
            FG_SECONDARY,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
    }
    let labels = if u.indonesian {
        ["Fokus", "Istirahat"]
    } else {
        ["Focus", "Break"]
    };
    for (i, label) in labels.into_iter().enumerate() {
        let hit = u.layout.pomodoro_modes[i];
        let pill_h = 30. * f;
        let rect = UiRect {
            x: hit.x,
            y: hit.y + (hit.h - pill_h) * 0.5,
            w: hit.w,
            h: pill_h,
        };
        let active = (i == 1) == u.break_mode;
        let pill_bg = if active {
            if u.break_mode {
                (50, 213, 131, 31)
            } else {
                (255, 170, 51, 33)
            }
        } else {
            (0, 0, 0, 0)
        };
        b.pill(
            ElementId::TimeModePill(i as u8),
            rect,
            pill_bg,
            pill_h * 0.5,
            None,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::TimeBtnLabel(i as u8),
            rect,
            label,
            13. * f,
            if active { 600 } else { 500 },
            if active { color } else { FG_SECONDARY },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
    }
    let toggle_bg = centered(u.layout.timer_toggle, 36. * f);
    b.pill(
        ElementId::TimeToggleBg,
        toggle_bg,
        color,
        toggle_bg.h * 0.5,
        None,
        RevealGroup::Controls,
    );
    b.glyph(
        ElementId::TimeBtnLabel(2),
        centered(toggle_bg, 14. * f),
        if u.timer_running {
            GlyphKind::Pause
        } else {
            GlyphKind::Play
        },
        (0, 0, 0, 255),
        RevealGroup::Controls,
    );
}
fn battery_label(level: Option<u8>) -> String {
    level.map_or_else(|| "—".into(), |p| format!("{p}%"))
}
fn build_focus_ring(b: &mut SceneBuilder, u: &UiState) {
    if u.focus.width > 1.0 && u.focus.height > 1.0 {
        let f = u.layout.ui_scale;
        b.push(
            ElementId::FocusRing,
            UiRect {
                x: u.focus.x - 2.0 * f,
                y: u.focus.y - 2.0 * f,
                w: u.focus.width + 4.0 * f,
                h: u.focus.height + 4.0 * f,
            },
            Ink::Pill {
                fill: (0, 0, 0, 0),
                radius: 8.0 * f,
                border: Some(FOCUS_BLUE),
                border_width: 2.0,
            },
            1.0,
            RevealGroup::Chrome,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::view_model::{GridModeView, HudView};

    fn base_ui(vs: i32) -> UiState {
        UiState {
            visible: true,
            visual_state: vs,
            body_w: 392.0,
            body_h: 182.0,
            clock_text: "21:43".into(),
            active_mode_name: "Music".into(),
            ..Default::default()
        }
    }

    #[test]
    fn laguna_moods_prioritize_low_battery_and_pause_when_charging() {
        let mut u = base_ui(visual_state::IDLE);
        assert!(mood(&u) == Mood::Idle);
        u.playing = true;
        assert!(mood(&u) == Mood::Music);
        u.timer_running = true;
        assert!(mood(&u) == Mood::Focus);
        u.break_mode = true;
        assert!(mood(&u) == Mood::Break);
        u.hover = true;
        assert!(mood(&u) == Mood::Hover);
        u.has_battery = true;
        u.battery_pct = 15;
        assert!(mood(&u) == Mood::Sleepy);
        u.charging = true;
        assert!(mood(&u) == Mood::Hover);
    }
    #[test]
    fn compact_slots_follow_priority_and_keep_lyrics_single_line() {
        let mut u = base_ui(visual_state::COMPACT_MUSIC);
        u.layout.ui_scale = 1.;
        u.body_w = 196.;
        u.body_h = 36.;
        u.playing = true;
        let has = |u: &UiState, id| build_full_scene(u).iter().any(|i| i.id == id);
        assert!(has(&u, ElementId::VisualizerBar(0)));
        u.lyrics_enabled = true;
        u.lyrics_status = lyric_status::SYNCED;
        u.lyrics_line = "Laguna".into();
        assert!(has(&u, ElementId::VisualizerBar(0)));
        assert!(!has(&u, ElementId::VisualizerBar(4)));
        assert_eq!(
            build_full_scene(&u)
                .iter()
                .filter(|i| i.id == ElementId::CompactClock)
                .count(),
            1
        );
        u.timer_running = true;
        let scene = build_full_scene(&u);
        let ring = scene.iter().find(|i| i.id == ElementId::MiniRing).unwrap();
        assert_eq!((ring.rect.w, ring.rect.h), (16., 16.));
        assert!(matches!(ring.ink, Ink::Glyph(GlyphKind::Ring(_), _)));
        u.lyrics_enabled = false;
        assert!(!has(&u, ElementId::VisualizerBar(0)));
        u.visual_state = visual_state::HUD;
        u.hud = Some(HudView {
            kind: crate::core::model::HudKind::Volume,
            flag: false,
            value_pct: 45,
        });
        assert!(has(&u, ElementId::HudIcon));
        assert!(!has(&u, ElementId::MiniRing));
    }

    #[test]
    fn music_empty_and_missing_lyrics_are_frameless_and_localized() {
        use crate::core::{layout::*, model::*};
        let mut state = AppState {
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        state.config.scale = PanelScale::Standard;
        let scene = |s: &AppState| {
            let g = compute_geometry_for_state(s, WorkAreaDip::default(), 1.);
            let ui = crate::app::widgets::snapshot(s, &g, 0);
            (g, build_full_scene(&ui))
        };
        let (g, items) = scene(&state);
        assert_eq!((g.metrics.width, g.metrics.height), (412., 190.));
        assert!(items
            .iter()
            .any(|i| matches!(&i.ink,Ink::Text{text,..}if text=="Tidak Ada Media")));
        assert_eq!(
            items
                .iter()
                .filter(|i| matches!(i.id, ElementId::PlaybackBtnIcon(_)) && i.opacity < 0.4)
                .count(),
            4
        );
        assert!(items
            .iter()
            .any(|i| i.id == ElementId::PlaybackBtnIcon(2) && (i.opacity - 0.72).abs() < 0.01));
        assert_eq!(
            hit_test_local_dip(
                &g,
                g.play_hit.center_x(),
                g.play_hit.center_y(),
                PanelTab::Music
            ),
            HitZone::Body
        );
        state.media = Some(MediaTrack {
            can_seek: true,
            ..Default::default()
        });
        state.config.lyrics_enabled = true;
        state.lyrics.status = LyricsStatus::NotFound;
        let (g, items) = scene(&state);
        assert_eq!((g.metrics.height, g.cover_size), (214., 64.));
        assert!(
            g.music_vol_hit.x < g.prev_hit.x
                && g.lyric_hit.x > g.next_hit.x
                && g.lyric_rect.x >= g.next_hit.right()
        );
        assert!(items.iter().any(
            |i| matches!(&i.ink,Ink::Text{text,..}if text=="Lirik tidak tersedia untuk lagu ini")
        ));
        assert!(!items.iter().any(|i| i.id == ElementId::SeekThumb));
        let mut hovered_ui = crate::app::widgets::snapshot(&state, &g, 0);
        hovered_ui.hover = true;
        let hovered_items = build_full_scene(&hovered_ui);
        assert!(hovered_items
            .iter()
            .any(|i| i.id == ElementId::SeekThumb && i.rect.w == 9.5));
        assert!(!items
            .iter()
            .any(|i| matches!(i.id, ElementId::VisualizerBar(_))));
        // Expanded Music must never show waveform bars even when playing with lyrics off.
        state.config.lyrics_enabled = false;
        if let Some(m) = state.media.as_mut() {
            m.playing = true;
            m.accent = Rgb {
                r: 255,
                g: 92,
                b: 138,
            };
        }
        let (_, expanded_playing) = scene(&state);
        let exp_bar = expanded_playing
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(2))
            .expect("expanded playing must include VisualizerBar(2)");
        assert!(exp_bar.rect.h < 11.0);
        // Compact Music wave uses the dynamic dominant color from cover art.
        state.visual_state = VisualState::CompactMusic;
        state.panel_open = false;
        let (_, compact_playing) = scene(&state);
        let bar = compact_playing
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(0))
            .expect("compact playing must include VisualizerBar(0)");
        assert!(matches!(
            bar.ink,
            Ink::Pill {
                fill: (255, 92, 138, _),
                ..
            }
        ));
    }
    #[test]
    fn contextual_huds_have_distinct_solid_symbols_and_status() {
        use crate::core::{layout::*, model::*};
        for (kind, icon) in [
            (HudKind::Charging, GlyphKind::Bolt),
            (HudKind::BluetoothConnected, GlyphKind::Mouse),
            (HudKind::LowBattery, GlyphKind::Battery),
            (HudKind::CapsLock, GlyphKind::Caps),
            (HudKind::MicMute, GlyphKind::Mic(true)),
        ] {
            let s = AppState {
                visual_state: VisualState::Hud,
                hud: Some(HudState {
                    kind,
                    value_pct: 12,
                    flag: true,
                    expires_ms: 5000,
                }),
                connected: Some(Peripheral {
                    name: "Mouse".into(),
                    mouse: true,
                    ..Default::default()
                }),
                ..Default::default()
            };
            let g =
                crate::shell::geometry::compute_geometry_for_state(&s, WorkAreaDip::default(), 1.);
            let scene = build_full_scene(&crate::app::widgets::snapshot(&s, &g, 0));
            assert!(scene.iter().any(|i| i.id == ElementId::HudIcon
                && matches!(i.ink,Ink::Glyph(k,(_,_,_,255)) if k==icon)));
            let status = if kind == HudKind::LowBattery {
                ElementId::DoneLabel(1)
            } else {
                ElementId::HudStatus
            };
            assert!(scene.iter().any(|i| i.id == status));
        }
    }
    #[test]
    fn all_modes_build_complete_non_empty_scenes() {
        // Idle Notch
        let mut u = base_ui(visual_state::IDLE);
        u.body_w = 120.0;
        u.body_h = 30.0;
        u.show_mascot = true;
        assert!(build_full_scene(&u).len() >= 2);

        // Compact Music
        let mut u = base_ui(visual_state::COMPACT_MUSIC);
        u.body_w = 192.0;
        u.body_h = 30.0;
        u.has_media = true;
        u.title = "Track".into();
        u.playing = true;
        assert!(build_full_scene(&u).len() >= 5);

        // Expanded Music (active + lyrics)
        let mut u = base_ui(visual_state::EXPANDED);
        u.active_tab = 0;
        u.has_media = true;
        u.title = "Song".into();
        u.artist = "Artist".into();
        u.lyrics_enabled = true;
        u.lyrics_panel_open = true;
        u.lyrics_status = lyric_status::SYNCED;
        u.lyrics_line = "Active line".into();
        u.layout.lyric_box = UiRect {
            x: 16.0,
            y: 100.0,
            w: 360.0,
            h: 54.0,
        };
        let scene = build_full_scene(&u);
        assert!(scene.iter().any(|i| i.id == ElementId::LyricsActive));
        assert!(scene.iter().any(|i| i.id == ElementId::Cover));

        // Pomodoro (focus and break)
        let mut u = base_ui(visual_state::EXPANDED);
        u.active_tab = 1;
        u.timer_text = "25:00".into();
        u.layout.timer_display = UiRect {
            x: 24.0,
            y: 78.0,
            w: 344.0,
            h: 44.0,
        };
        assert!(build_full_scene(&u)
            .iter()
            .any(|i| i.id == ElementId::TimeMainDisplay));
        u.break_mode = true;
        u.timer_text = "05:00".into();
        assert!(build_full_scene(&u)
            .iter()
            .any(|i| i.id == ElementId::TimeMainDisplay));

        // Legacy page ids cannot expose a third page or device actions.
        let state = crate::core::model::AppState {
            visual_state: crate::core::model::VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        let geometry =
            crate::shell::geometry::compute_geometry_for_state(&state, Default::default(), 1.);
        let mut legacy = crate::app::widgets::snapshot(&state, &geometry, 0);
        legacy.active_tab = 2;
        legacy.has_media = false;
        let scene = build_full_scene(&legacy);
        assert!(scene.iter().any(|i| i.id == ElementId::NoMediaTitle));
        assert_eq!(
            scene
                .iter()
                .filter(|i| matches!(i.id, ElementId::PlaybackBtnIcon(_)))
                .count(),
            5
        );

        // Mode Grid
        let mut u = base_ui(visual_state::EXPANDED);
        u.mode_grid_open = true;
        u.grid_items = vec![GridModeView {
            kind: 0,
            name: "Music".into(),
            accent: (255, 80, 120),
            selected: true,
            focused: false,
            rect: UiRect {
                x: 16.0,
                y: 66.0,
                w: 112.0,
                h: 92.0,
            },
        }];
        assert!(build_full_scene(&u)
            .iter()
            .any(|i| i.id == ElementId::ModeGridTile(0)));

        // HUD
        let mut u = base_ui(visual_state::HUD);
        u.body_w = 240.0;
        u.body_h = 34.0;
        u.hud = Some(HudView {
            kind: crate::core::model::HudKind::Volume,
            flag: false,
            value_pct: 72,
        });
        assert!(build_full_scene(&u)
            .iter()
            .any(|i| i.id == ElementId::HudFill));
    }
}
