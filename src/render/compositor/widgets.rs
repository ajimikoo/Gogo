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
                match u.active_tab {
                    0 => build_expanded_music(&mut b, u),
                    1 => build_expanded_time(&mut b, u),
                    2 => build_expanded_device(&mut b, u),
                    _ => build_expanded_music(&mut b, u),
                }
            }
        }
        _ => {}
    }

    build_focus_ring(&mut b, u);
    let mut items = b.finish();
    if u.skin == crate::core::model::SurfaceSkin::WarmPaper {
        for item in &mut items {
            if matches!(
                item.id,
                ElementId::ModeGridIcon(_) | ElementId::TimeBtnLabel(2) | ElementId::ConnectLabel
            ) {
                continue;
            }
            let color = match &mut item.ink {
                Ink::Text { color, .. }
                | Ink::Glyph(_, color)
                | Ink::Solid(color)
                | Ink::Pill { fill: color, .. } => color,
                _ => continue,
            };
            if matches!(item.id, ElementId::QuickIcon(_) | ElementId::QuickLabel(_))
                && *color == WHITE
            {
                continue;
            }
            if matches!(
                item.id,
                ElementId::DeviceVolMuteIcon
                    | ElementId::BrightIcon
                    | ElementId::DeviceVolPct
                    | ElementId::BrightPct
            ) && *color == (17, 17, 17, 255)
            {
                *color = WHITE;
                continue;
            }
            if *color == FG_SECONDARY || *color == FG_DIM {
                *color = (82, 81, 86, 255)
            } else if color.0 == 255 && color.1 == 255 && color.2 == 255 {
                *color = (28, 28, 30, color.3);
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
        .any(|p| p.battery.is_some_and(|v| v <= 15))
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
    let light = u.skin == crate::core::model::SurfaceSkin::WarmPaper;
    let (width, height, tint) = match mood(u) {
        Mood::Sleepy => (5.95, 3.45, (255, 255, 255, 153)),
        Mood::Focus => (5.95, 7.6, FOCUS_AMBER),
        Mood::Break => (6.15, 6.45, BATTERY_GREEN),
        Mood::Hover => (5.8, 12.6, WHITE),
        Mood::Music | Mood::Idle => (5.5, 11.5, WHITE),
    };
    let lyric = u.lyrics_enabled
        && matches!(
            u.lyrics_status,
            lyric_status::SYNCED | lyric_status::SIMULATED
        )
        && !u.lyrics_line.trim().is_empty();
    if u.show_mascot {
        let eye_w = width * f;
        let eye_h = height * f;
        let eye_pitch = 12.0 * f; // 5.5 DIP base width + 6.5 DIP gap
        for i in 0..2 {
            b.glyph(
                ElementId::MascotEye(i),
                UiRect {
                    x: (if lyric { 8. } else { 14. }) * f + i as f32 * eye_pitch,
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
    if !lyric {
        let cx = u.body_w * 0.5;
        let (hh, mm) = u.clock_text.split_once(':').unwrap_or(("00", "00"));
        for (id, x, w, text) in [
            (ElementId::ClockDigits(true), -21., 20., hh),
            (ElementId::CompactClock, -3., 6., ":"),
            (ElementId::ClockDigits(false), 1., 20., mm),
        ] {
            b.text(
                id,
                UiRect {
                    x: cx + x * f,
                    y: 0.,
                    w: w * f,
                    h: u.body_h,
                },
                text,
                14. * f,
                600,
                WHITE,
                TextAlign::Center,
                false,
                RevealGroup::Shared,
            );
        }
    } else {
        b.text(
            ElementId::CompactClock,
            UiRect {
                x: 32. * f,
                y: 0.,
                w: u.body_w - 64. * f,
                h: u.body_h,
            },
            u.lyrics_line.trim(),
            12. * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Shared,
        );
    }
    if u.timer_running {
        b.glyph(
            ElementId::MiniRing,
            UiRect {
                x: u.body_w - 28. * f,
                y: (u.body_h - 16. * f) / 2.,
                w: 16. * f,
                h: 16. * f,
            },
            GlyphKind::Ring(u.timer_progress),
            if u.break_mode {
                BATTERY_GREEN
            } else {
                FOCUS_AMBER
            },
            RevealGroup::Chrome,
        );
        return;
    }
    if lyric || !u.playing {
        return;
    }
    let bar_w = 2. * f;
    let bar_gap = 2. * f;
    let base_x = u.body_w - 28. * f;
    let heights = [0.5f32, 0.8, 1., 0.7, 0.4];
    let bar_col = (u.accent.0, u.accent.1, u.accent.2, 255);
    for (i, h_frac) in heights.iter().enumerate() {
        let bh = (u.body_h * 0.46 * h_frac).max(3.0);
        b.solid(
            ElementId::VisualizerBar(i as u8),
            UiRect {
                x: base_x + i as f32 * (bar_w + bar_gap),
                y: (u.body_h - bh) * 0.5,
                w: bar_w,
                h: bh,
            },
            bar_col,
            RevealGroup::Chrome,
        );
    }
}

fn build_hud(b: &mut SceneBuilder, u: &UiState) {
    let Some(ref hud) = u.hud else { return };
    let f = u.layout.ui_scale;
    if hud.kind == crate::core::model::HudKind::PomodoroDone {
        let (title, secondary, primary) = match (u.indonesian, u.break_mode) {
            (true, false) => ("Sesi Fokus Selesai", "Lewati", "Istirahat"),
            (true, true) => ("Istirahat Selesai", "Nanti", "Mulai Fokus"),
            (false, false) => ("Focus Complete", "Skip", "Break"),
            (false, true) => ("Break Complete", "Later", "Start Focus"),
        };
        let (symbol, color) = if u.break_mode {
            (GlyphKind::Clock, FOCUS_AMBER)
        } else {
            (GlyphKind::Check, BATTERY_GREEN)
        };
        b.glyph(
            ElementId::HudIcon,
            UiRect {
                x: 12. * f,
                y: 12. * f,
                w: 28. * f,
                h: 28. * f,
            },
            symbol,
            color,
            RevealGroup::Chrome,
        );
        b.text(
            ElementId::HudValue,
            UiRect {
                x: 44. * f,
                y: 0.,
                w: 161. * f,
                h: u.body_h,
            },
            title,
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        for (i, text) in [secondary, primary].into_iter().enumerate() {
            let rect = u.layout.done_actions[i];
            b.pill(
                ElementId::DoneAction(i as u8),
                rect,
                if i == 0 { CTRL_BG } else { FOCUS_BLUE },
                17. * f,
                None,
                RevealGroup::Controls,
            );
            b.text(
                ElementId::DoneLabel(i as u8),
                rect,
                text,
                12. * f,
                600,
                WHITE,
                TextAlign::Center,
                false,
                RevealGroup::Controls,
            );
        }
        return;
    }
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
    let on = hud.flag;
    let low = hud.kind == HudKind::LowBattery;
    let bt = hud.kind == HudKind::BluetoothConnected;
    let mic = hud.kind == HudKind::MicMute;
    if low || bt || mic || hud.kind == HudKind::CapsLock {
        let (icon, color, title, detail, status) = if low {
            (
                GlyphKind::Battery,
                BATTERY_LOW,
                format!(
                    "{} · {}%",
                    if id { "Baterai Lemah" } else { "Low Battery" },
                    hud.value_pct
                ),
                if id {
                    "Sambungkan pengisi daya"
                } else {
                    "Connect a charger"
                },
                if id { "Hemat Daya" } else { "Save Power" },
            )
        } else if bt {
            let Some(p) = u.connected.as_ref() else {
                return;
            };
            (
                if p.mouse {
                    GlyphKind::Mouse
                } else {
                    GlyphKind::Device
                },
                WHITE,
                p.name.clone(),
                if id {
                    "Terhubung · Bluetooth"
                } else {
                    "Connected · Bluetooth"
                },
                "",
            )
        } else if mic {
            (
                GlyphKind::Mic(on),
                if on { BATTERY_LOW } else { BATTERY_GREEN },
                match (id, on) {
                    (true, true) => "Mikrofon Bisu",
                    (true, false) => "Mikrofon Aktif",
                    (false, true) => "Microphone Muted",
                    _ => "Microphone Active",
                }
                .into(),
                if id { "Semua aplikasi" } else { "All apps" },
                if on {
                    "Muted"
                } else if id {
                    "Aktif"
                } else {
                    "Active"
                },
            )
        } else {
            (
                GlyphKind::Caps,
                if on { FOCUS_BLUE } else { FG_DIM },
                "Caps Lock".into(),
                match (id, on) {
                    (true, true) => "Huruf kapital aktif",
                    (true, false) => "Huruf normal",
                    (false, true) => "Uppercase enabled",
                    _ => "Normal typing",
                },
                if on { "ON" } else { "OFF" },
            )
        };
        let cy = u.body_h / (2. * f);
        b.glyph(HudIcon, rect(12., cy - 13., 26., 26.), icon, color, Chrome);
        let w = if low {
            158.
        } else if bt {
            174.
        } else {
            140.
        };
        b.text(
            HudValue,
            rect(44., cy - 18., w, 19.),
            title,
            14. * f,
            700,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.text(
            HudDetail,
            rect(44., cy + 1., w, 16.),
            detail,
            11. * f,
            500,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        if bt {
            let level = u.connected.as_ref().and_then(|p| p.battery);
            b.glyph(
                BatteryRing(0),
                rect(223., 13., 24., 24.),
                GlyphKind::Ring(level.unwrap_or(0)),
                battery_color(level),
                Primary,
            );
            b.text(
                HudStatus,
                rect(250., 0., 42., 50.),
                battery_label(level),
                12. * f,
                600,
                WHITE,
                TextAlign::Right,
                false,
                Primary,
            );
        } else {
            let badge = if low {
                u.layout.done_actions[1]
            } else {
                rect(190., 9., 62., 26.)
            };
            b.pill(HudBadge, badge, color, badge.h / 2., None, Controls);
            b.text(
                HudStatus,
                badge,
                status,
                12. * f,
                700,
                (16, 16, 18, 255),
                TextAlign::Center,
                false,
                Controls,
            );
            if low {
                b.text(
                    DoneLabel(0),
                    u.layout.done_actions[0],
                    "×",
                    17. * f,
                    600,
                    FG_SECONDARY,
                    TextAlign::Center,
                    false,
                    Controls,
                );
            }
        }
        return;
    }
    let charging = hud.kind == HudKind::Charging;
    if charging {
        b.text(
            HudDetail,
            rect(40., 0., 94., 44.),
            if id { "Mengisi Daya" } else { "Charging" },
            12. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
    }
    let (kind_glyph, accent) = match hud.kind {
        HudKind::Charging => (GlyphKind::Bolt, BATTERY_GREEN),
        HudKind::Mute => (GlyphKind::SpeakerMuted, BATTERY_LOW),
        HudKind::Brightness => (GlyphKind::Sun, FOCUS_AMBER),
        _ => (GlyphKind::Speaker, HUD_CYAN),
    };
    let icon_sz = 22.0 * f;
    let cy = u.body_h * 0.5;
    b.glyph(
        ElementId::HudIcon,
        UiRect {
            x: 12.0 * f,
            y: cy - icon_sz * 0.5,
            w: icon_sz,
            h: icon_sz,
        },
        kind_glyph,
        if charging { accent } else { WHITE },
        RevealGroup::Chrome,
    );
    let pct_str = format!("{}%", hud.value_pct.clamp(0, 100));
    let pct_w = 34.0 * f;
    b.text(
        ElementId::HudValue,
        UiRect {
            x: u.body_w - pct_w - 12.0 * f,
            y: 0.0,
            w: pct_w,
            h: u.body_h,
        },
        pct_str,
        12. * f,
        600,
        FG_SECONDARY,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
    let track_x = if charging { 136. } else { 42. } * f;
    let track_w = (u.body_w - track_x - pct_w - 18.0 * f).max(32.0);
    let track_h = 5.0 * f;
    let track_y = cy - track_h * 0.5;
    b.solid(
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
            TRACK_BG
        },
        RevealGroup::Primary,
    );
    let frac = (hud.value_pct.clamp(0, 100) as f32) / 100.0;
    if frac > 0.005 {
        b.solid(
            ElementId::HudFill,
            UiRect {
                x: track_x,
                y: track_y,
                w: (track_w * frac).max(2.0),
                h: track_h,
            },
            accent,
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
fn widget_label(kind: i32) -> &'static str {
    match kind {
        0 => "Music",
        1 => "Pomodoro",
        _ => "Device",
    }
}
fn build_expanded_header(b: &mut SceneBuilder, u: &UiState) {
    let l = &u.layout;
    let f = l.ui_scale;
    let muted_header = (255, 255, 255, 189);
    b.glyph(
        ElementId::HeaderSettingsIcon,
        centered(l.header_settings, 16.5 * f),
        GlyphKind::Settings,
        muted_header,
        RevealGroup::Shared,
    );
    b.glyph(
        ElementId::HeaderPinIcon,
        centered(l.header_pin, 16.5 * f),
        GlyphKind::Lock(u.pinned),
        if u.pinned { WHITE } else { muted_header },
        RevealGroup::Shared,
    );
    let pill_h = 24. * f;
    let (pill_w, text_w) = match u.active_tab {
        0 => (78.0 * f, 36.0 * f),
        1 => (104.0 * f, 62.0 * f),
        _ => (82.0 * f, 40.0 * f),
    };
    let mode_pill = UiRect {
        x: l.header_mode.x + l.header_mode.w - pill_w,
        y: l.header_mode.y + (l.header_mode.h - pill_h) * 0.5,
        w: pill_w,
        h: pill_h,
    };
    b.pill(
        ElementId::HeaderModePill,
        mode_pill,
        (255, 255, 255, 23),
        12. * f,
        None,
        RevealGroup::Shared,
    );
    let icon_sz = 13.5 * f;
    let gap = 5.0 * f;
    let group_w = icon_sz + gap + text_w;
    let start_x = mode_pill.x + (mode_pill.w - group_w) * 0.5;
    b.glyph(
        ElementId::HeaderModeIcon,
        UiRect {
            x: start_x,
            y: mode_pill.y + (mode_pill.h - icon_sz) * 0.5,
            w: icon_sz,
            h: icon_sz,
        },
        widget_icon(u.active_tab),
        WHITE,
        RevealGroup::Shared,
    );
    b.text(
        ElementId::HeaderModeLabel,
        UiRect {
            x: start_x + icon_sz + gap,
            y: mode_pill.y,
            w: (mode_pill.x + mode_pill.w - (start_x + icon_sz + gap)).max(1.),
            h: mode_pill.h,
        },
        widget_label(u.active_tab),
        12. * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Shared,
    );
    b.text(
        ElementId::HeaderClock,
        l.header_clock,
        &u.clock_text,
        12. * f,
        600,
        WHITE,
        TextAlign::Center,
        false,
        RevealGroup::Shared,
    );
    if !u.mode_grid_open {
        for (i, item) in u.grid_items.iter().enumerate() {
            b.pill(
                ElementId::HeaderModeDot(i as u8),
                UiRect {
                    x: u.body_w / 2. + (i as f32 - 1.) * 10. * f - 2. * f,
                    y: u.body_h - 7. * f,
                    w: 4. * f,
                    h: 4. * f,
                },
                if item.selected { FOCUS_BLUE } else { FG_DIM },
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
        // Device: Apple blue (#4BA3FF -> #0A66E0)
        6 => ((75, 163, 255, 255), (10, 102, 224, 255)),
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
        let icon_rect = match item.kind {
            0 => centered(tile, 38.0 * f),
            1 => centered(tile, 30.0 * f),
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
            &item.name,
            12. * f,
            if item.selected { 600 } else { 400 },
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
    }
}
fn build_expanded_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    if !u.has_media {
        b.glyph(
            ElementId::NoMediaNote,
            UiRect {
                x: u.body_w / 2. - 23. * f,
                y: 46. * f,
                w: 46. * f,
                h: 46. * f,
            },
            GlyphKind::MusicNote,
            FG_SECONDARY,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaTitle,
            UiRect {
                x: 24. * f,
                y: 92. * f,
                w: u.body_w - 48. * f,
                h: 26. * f,
            },
            &u.labels.no_media_prompt,
            14. * f,
            600,
            FG_SECONDARY,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
        transport(b, u);
        return;
    }

    // Shared album cover
    b.cover(
        ElementId::Cover,
        u.layout.cover,
        u.cover.clone(),
        u.accent,
        u.cover_seed,
        12.0 * f,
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
        17. * f,
        700,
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
        12. * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );

    // Expanded Lyrics panel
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
        let synced_ok =
            u.lyrics_status == lyric_status::SYNCED || u.lyrics_status == lyric_status::SIMULATED;
        if synced_ok
            && (!u.lyrics_line.is_empty()
                || !u.lyrics_prev_line.is_empty()
                || !u.lyrics_next_line.is_empty())
        {
            let line_h = lb.h / 3.;
            let pad_x = 10.0 * f;
            let lw = (lb.w - 2.0 * pad_x).max(20.0);
            b.text(
                ElementId::LyricsPrev,
                UiRect {
                    x: lb.x + pad_x,
                    y: lb.y,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_prev_line,
                11. * f,
                400,
                FG_DIM,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsActive,
                UiRect {
                    x: lb.x + pad_x,
                    y: lb.y + line_h,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_line,
                14. * f,
                700,
                WHITE,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsNext,
                UiRect {
                    x: lb.x + pad_x,
                    y: lb.y + 2.0 * line_h,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_next_line,
                11. * f,
                400,
                FG_DIM,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
        } else {
            let status_msg = match u.lyrics_status {
                lyric_status::LOADING => &u.labels.lyrics_loading,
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
        let track_h = 3.0 * f;
        let ty = st.y + (st.h - track_h) * 0.5;
        b.solid(
            ElementId::SeekTrack,
            UiRect {
                x: st.x,
                y: ty,
                w: st.w,
                h: track_h,
            },
            if u.high_contrast {
                TRACK_BG_HC
            } else {
                (255, 255, 255, 46)
            },
            RevealGroup::Controls,
        );
        let frac = if u.duration_sec > 0 {
            (u.position_sec as f32 / u.duration_sec as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = (st.w * frac).max(0.0);
        if fill_w > 0.5 {
            b.solid(
                ElementId::SeekFill,
                UiRect {
                    x: st.x,
                    y: ty,
                    w: fill_w,
                    h: track_h,
                },
                WHITE,
                RevealGroup::Controls,
            );
        }
        if u.can_seek {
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
        b.text(
            ElementId::TimeElapsed,
            UiRect {
                x: u.layout.time_elapsed_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 14.0 * f,
            },
            format_media_time(u.position_sec),
            11. * f,
            500,
            FG_DIM,
            TextAlign::Left,
            false,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::TimeDuration,
            UiRect {
                x: u.layout.time_duration_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 14.0 * f,
            },
            format_media_time(u.duration_sec),
            11. * f,
            500,
            FG_DIM,
            TextAlign::Right,
            false,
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
            HUD_CYAN
        } else if idx == 0 {
            FG_SECONDARY
        } else {
            WHITE
        };
        b.push(
            ElementId::PlaybackBtnIcon(idx),
            centered(rect, if idx == 2 { 28. * f } else { 22. * f }),
            Ink::Glyph(glyph, fg),
            if u.has_media { op } else { 0.28 },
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
    let color = if u.break_mode {
        BATTERY_GREEN
    } else {
        FOCUS_AMBER
    };
    let ring = UiRect {
        x: 20. * f,
        y: 52. * f,
        w: 100. * f,
        h: 100. * f,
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
            x: ring.x + (ring.w - 18. * f) * 0.5,
            y: ring.y + 28. * f,
            w: 18. * f,
            h: 18. * f,
        },
        if u.break_mode {
            GlyphKind::Break
        } else {
            GlyphKind::Clock
        },
        color,
        RevealGroup::Primary,
    );
    let session_num = (u.sessions_done + 1).min(4);
    let session_tag = if u.indonesian {
        format!("Sesi {session_num}/4")
    } else {
        format!("Session {session_num}/4")
    };
    b.text(
        ElementId::TimeSessionTag,
        UiRect {
            x: ring.x + 12. * f,
            y: ring.y + 50. * f,
            w: ring.w - 24. * f,
            h: 18. * f,
        },
        session_tag,
        11. * f,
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
        30. * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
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
    let status_text = match (u.indonesian, u.break_mode, u.timer_running) {
        (true, true, true) => "Istirahat berjalan",
        (true, true, false) => "Waktunya istirahat",
        (true, false, true) => "Fokus berjalan",
        (true, false, false) => "Siap fokus mendalam",
        (false, true, true) => "Break in progress",
        (false, true, false) => "Time for a break",
        (false, false, true) => "Focus in progress",
        (false, false, false) => "Ready for deep focus",
    };
    b.text(
        ElementId::TimeStatusText,
        UiRect {
            x: 136. * f,
            y: 92. * f,
            w: 206. * f,
            h: 20. * f,
        },
        status_text,
        12. * f,
        400,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    for i in 0..4 {
        b.pill(
            ElementId::SessionDot(i),
            UiRect {
                x: (353. + i as f32 * 11.) * f,
                y: 99. * f,
                w: 6. * f,
                h: 6. * f,
            },
            if i < u.sessions_done {
                FOCUS_AMBER
            } else {
                TRACK_BG
            },
            3. * f,
            None,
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
                (48, 209, 88, 46)
            } else {
                (255, 159, 10, 46)
            }
        } else {
            (255, 255, 255, 20)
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
            12. * f,
            600,
            if active { color } else { FG_SECONDARY },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
    }
    let toggle_bg = centered(u.layout.timer_toggle, 34. * f);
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
        centered(toggle_bg, 16. * f),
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
fn battery_color(level: Option<u8>) -> (u8, u8, u8, u8) {
    match level {
        None => FG_DIM,
        Some(0..=15) => BATTERY_LOW,
        Some(16..=25) => FOCUS_AMBER,
        _ => BATTERY_GREEN,
    }
}
fn build_expanded_device(b: &mut SceneBuilder, u: &UiState) {
    use ElementId::*;
    use RevealGroup::{Controls, Primary};
    let f = u.layout.ui_scale;
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * f,
        y: y * f,
        w: w * f,
        h: h * f,
    };
    let d = &u.device;
    b.pill(
        DeviceStripBg,
        rect(16., 38., 424., 48.),
        (255, 255, 255, 20),
        16. * f,
        None,
        Primary,
    );
    let laptop = u.has_battery.then_some(u.battery_pct.clamp(0, 100) as u8);
    let slots = std::iter::once(("Laptop", laptop, GlyphKind::Laptop)).chain(
        d.peripherals.iter().take(2).map(|p| {
            (
                p.name.as_str(),
                p.battery,
                if p.mouse {
                    GlyphKind::Mouse
                } else {
                    GlyphKind::Device
                },
            )
        }),
    );
    for (index, (name, level, icon)) in slots.enumerate() {
        let i = index as u8;
        let x = 24. + index as f32 * 138.;
        let charging = i == 0 && u.charging;
        b.glyph(
            BatteryRing(i),
            rect(x, 45., 34., 34.),
            GlyphKind::Ring(level.unwrap_or(0)),
            if charging {
                BATTERY_GREEN
            } else {
                battery_color(level)
            },
            Primary,
        );
        b.glyph(
            BatteryIcon(i),
            rect(x + 8., 53., 18., 18.),
            icon,
            WHITE,
            Primary,
        );
        b.text(
            BatteryValue(i),
            rect(x + 40., 45., 76., 18.),
            battery_label(level),
            14. * f,
            700,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        if charging {
            b.glyph(
                ChargingBolt,
                rect(x + 82., 48., 12., 12.),
                GlyphKind::Bolt,
                BATTERY_GREEN,
                Primary,
            );
        }
        b.text(
            BatteryName(i),
            rect(x + 40., 63., 92., 16.),
            name,
            11. * f,
            500,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
    }
    if d.peripherals.is_empty() {
        b.text(
            DeviceMeta,
            rect(164., 46., 160., 32.),
            if u.indonesian {
                "BT kosong / nonaktif"
            } else {
                "BT empty / disabled"
            },
            12. * f,
            500,
            FG_SECONDARY,
            TextAlign::Center,
            false,
            Primary,
        );
        b.pill(
            ConnectButton,
            u.layout.connect,
            FOCUS_BLUE,
            16. * f,
            None,
            Controls,
        );
        b.text(
            ConnectLabel,
            u.layout.connect,
            if u.indonesian {
                "Sambungkan"
            } else {
                "Connect"
            },
            12. * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            Controls,
        );
    }
    let dark_on_white = (17, 17, 17, 255);
    for (volume, track, pct, available, icon, ids) in [
        (
            true,
            u.layout.device_vol_track,
            u.volume_pct,
            u.audio_available,
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            [DeviceVolMuteIcon, DeviceVolTrack, DeviceVolPct],
        ),
        (
            false,
            u.layout.brightness,
            u.brightness_pct,
            u.brightness_supported,
            GlyphKind::Sun,
            [BrightIcon, BrightTrack, BrightPct],
        ),
    ] {
        let cy = track.y + track.h * 0.5;
        let radius = track.h * 0.5;
        let frac = if available && pct > 0 {
            (pct.min(100) as f32) / 100.
        } else {
            0.
        };
        let fill_w = track.w * frac;
        let white_fill = available && pct > 0 && !(volume && u.muted);
        let fill_color = if volume && u.muted {
            (255, 255, 255, 76)
        } else {
            WHITE
        };
        b.slider_pill(
            ids[1],
            track,
            (255, 255, 255, 31),
            fill_color,
            frac,
            radius,
            Controls,
        );
        let icon_fg = if !available {
            FG_DIM
        } else if white_fill {
            dark_on_white
        } else {
            WHITE
        };
        b.glyph(
            ids[0],
            UiRect {
                x: track.x + 10. * f,
                y: cy - 9. * f,
                w: 18. * f,
                h: 18. * f,
            },
            icon,
            icon_fg,
            Controls,
        );
        let flash = volume && u.flash;
        let pct_fg = if !available {
            FG_DIM
        } else if white_fill && fill_w >= track.w - 36. * f {
            dark_on_white
        } else {
            WHITE
        };
        b.text(
            ids[2],
            UiRect {
                x: track.x + 34. * f,
                y: cy - 10. * f,
                w: (track.w - 44. * f).max(1.),
                h: 20. * f,
            },
            if flash {
                u.output_name.clone()
            } else if available {
                format!("{pct}%")
            } else {
                "—".into()
            },
            12. * f,
            600,
            pct_fg,
            TextAlign::Right,
            false,
            Controls,
        );
    }
    let muted = d.mic_muted == Some(true);
    for (i, (label, icon, state)) in [
        ("Wi-Fi", GlyphKind::Wifi, d.wifi),
        ("BT", GlyphKind::Bluetooth, d.bluetooth),
        ("DND", GlyphKind::Moon, d.dnd),
        (
            if muted { "Muted" } else { "Mic" },
            GlyphKind::Mic(muted),
            d.mic_muted.map(|m| !m),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let r = u.layout.quick[i];
        let active_red = i == 3 && muted;
        let active_blue = !active_red && state == Some(true);
        let bg = if active_red {
            BATTERY_LOW
        } else if active_blue {
            FOCUS_BLUE
        } else {
            (255, 255, 255, 20)
        };
        let fg = if active_red || active_blue {
            WHITE
        } else if state.is_some() {
            FG_SECONDARY
        } else {
            FG_DIM
        };
        b.pill(QuickBg(i as u8), r, bg, r.h * 0.5, None, Controls);
        let icon_sz = 16. * f;
        let gap = 5. * f;
        let base_w = match label {
            "Wi-Fi" => 31.0,
            "BT" => 17.0,
            "DND" => 26.0,
            "Muted" => 37.0,
            _ => 22.0,
        };
        let est_text_w = (if state.is_none() {
            base_w + 15.0
        } else {
            base_w
        }) * f;
        let group_w = icon_sz + gap + est_text_w;
        let start_x = r.x + (r.w - group_w).max(0.0) * 0.5;
        b.glyph(
            QuickIcon(i as u8),
            UiRect {
                x: start_x,
                y: r.y + (r.h - icon_sz) * 0.5,
                w: icon_sz,
                h: icon_sz,
            },
            icon,
            fg,
            Controls,
        );
        b.text(
            QuickLabel(i as u8),
            UiRect {
                x: start_x + icon_sz + gap,
                w: (r.x + r.w - (start_x + icon_sz + gap)).max(1.),
                ..r
            },
            if state.is_none() {
                format!("{label} —")
            } else {
                label.into()
            },
            12. * f,
            600,
            fg,
            TextAlign::Left,
            false,
            Controls,
        );
    }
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
        assert!(!has(&u, ElementId::VisualizerBar(0)));
        assert!(!has(&u, ElementId::ClockDigits(true)));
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
            5
        );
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
        assert_eq!((g.metrics.height, g.cover_size), (232., 50.));
        assert!(
            g.music_vol_hit.x < g.prev_hit.x
                && g.lyric_hit.x > g.next_hit.x
                && g.lyric_rect.y >= g.play_hit.bottom()
        );
        assert!(items.iter().any(
            |i| matches!(&i.ink,Ink::Text{text,..}if text=="Lirik tidak tersedia untuk lagu ini")
        ));
        assert!(items
            .iter()
            .any(|i| i.id == ElementId::SeekThumb && i.rect.w == 9.5));
        assert!(!items
            .iter()
            .any(|i| matches!(i.id, ElementId::VisualizerBar(_))));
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
            let g = compute_geometry_for_state(&s, WorkAreaDip::default(), 1.);
            let scene = build_full_scene(&crate::app::widgets::snapshot(&s, &g, 0));
            assert!(scene.iter().any(|i| i.id == ElementId::HudIcon
                && matches!(i.ink,Ink::Glyph(k,(_,_,_,255)) if k==icon)));
            let status = if kind == HudKind::Charging {
                ElementId::HudFill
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

        // Expanded Device
        let mut u = base_ui(visual_state::EXPANDED);
        u.active_tab = 2;
        u.audio_available = true;
        u.volume_pct = 72;
        u.has_battery = true;
        u.battery_pct = 84;
        u.brightness_supported = true;
        u.brightness_pct = 65;
        u.layout.device_vol_track = UiRect {
            x: 56.0,
            y: 132.0,
            w: 260.0,
            h: 6.0,
        };
        let dev_scene = build_full_scene(&u);
        assert!(dev_scene.iter().any(|i| i.id == ElementId::DeviceVolTrack));
        assert!(dev_scene.iter().any(|i| i.id == ElementId::DeviceMeta));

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
