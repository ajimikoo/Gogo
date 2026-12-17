//! Full-parity widget scene builders for Sprint R04.2 (`--renderer compositor`).
//!
//! Zero fallback views: every Slint & Native mode is ported cleanly using
//! `SceneBuilder` primitives and exact `UiLayout` single-source-of-truth geometry:
//! - Idle Notch & Idle Capsule (Laguna mascot eyes / compact clock + battery)
//! - Compact Music & Compact Lyrics (artwork, title/lyric, solid equalizer bars)
//! - Expanded Header (mode pill, mascot eyes, clock, pin, settings)
//! - Mode Grid (gradient icon tiles, selected/focused borders, checkmarks)
//! - Expanded Music (artwork, source badge, multi-session arrows, title/artist,
//!   lyrics panel, seek bar, music volume slider, 5 playback controls, No Media)
//! - Expanded Time/Focus (Timer + Stopwatch sub-tabs, tabular display, controls)
//! - Expanded Device (Output, Battery, Brightness, Volume + mute)
//! - HUD (Volume, Mute, Brightness)
//! - Keyboard Focus Ring

use super::components::*;
use super::d2d::TextAlign;
use crate::ui::{
    format_media_time, format_remaining_time,
    view_model::{lyric_status, visual_state},
    UiRect, UiState,
};

pub(super) fn build_full_scene(u: &UiState) -> Vec<SceneItem> {
    let mut b = SceneBuilder::with_capacity(42);
    if !u.visible || u.visual_state == visual_state::HIDDEN {
        return b.finish();
    }

    match u.visual_state {
        visual_state::IDLE => build_idle(&mut b, u),
        visual_state::COMPACT_MUSIC => build_compact_music(&mut b, u),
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
    b.finish()
}

fn build_idle(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    if u.show_mascot {
        let eye_w = 5.0 * f;
        let eye_h = (6.0 * f).max(1.2);
        let gap = 8.0 * f;
        let cy = u.body_h * 0.5;
        let cx = u.body_w * 0.5;
        let eye_color = if u.high_contrast {
            WHITE
        } else {
            (236, 240, 248, 245)
        };
        for (idx, sign) in [(0u8, -1.0f32), (1u8, 1.0f32)] {
            b.solid(
                ElementId::MascotEye(idx),
                UiRect {
                    x: cx + sign * (gap * 0.5) - eye_w * 0.5,
                    y: cy - eye_h * 0.5,
                    w: eye_w,
                    h: eye_h,
                },
                eye_color,
                RevealGroup::Shared,
            );
        }
    } else {
        b.text(
            ElementId::CompactClock,
            UiRect {
                x: 10.0 * f,
                y: 0.0,
                w: (u.body_w - 42.0 * f).max(36.0),
                h: u.body_h,
            },
            &u.clock_text,
            11.5 * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Chrome,
        );
        if u.has_battery {
            let bw = 18.0 * f;
            let bh = 9.0 * f;
            let bx = u.body_w - bw - 12.0 * f;
            let by = (u.body_h - bh) * 0.5;
            b.pill(
                ElementId::CompactBatteryBody,
                UiRect {
                    x: bx,
                    y: by,
                    w: bw,
                    h: bh,
                },
                (0, 0, 0, 0),
                2.5 * f,
                Some(FG_SECONDARY),
                RevealGroup::Chrome,
            );
            b.solid(
                ElementId::CompactBatteryTip,
                UiRect {
                    x: bx + bw + 1.0,
                    y: by + bh * 0.28,
                    w: 2.0 * f,
                    h: bh * 0.44,
                },
                FG_SECONDARY,
                RevealGroup::Chrome,
            );
            let frac = (u.battery_pct.clamp(0, 100) as f32) / 100.0;
            let col = if u.charging {
                BATTERY_GREEN
            } else if u.battery_pct <= 20 {
                BATTERY_LOW
            } else {
                WHITE
            };
            b.solid(
                ElementId::CompactBatteryFill,
                UiRect {
                    x: bx + 2.0 * f,
                    y: by + 2.0 * f,
                    w: ((bw - 4.0 * f) * frac).max(1.5),
                    h: (bh - 4.0 * f).max(2.0),
                },
                col,
                RevealGroup::Chrome,
            );
        }
    }
}

fn build_compact_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let cover_sz = (u.body_h - 10.0 * f).clamp(16.0, 24.0 * f);
    let cover_x = 10.0 * f;
    let cover_y = (u.body_h - cover_sz) * 0.5;

    b.cover(
        ElementId::Cover,
        UiRect {
            x: cover_x,
            y: cover_y,
            w: cover_sz,
            h: cover_sz,
        },
        u.cover.clone(),
        u.accent,
        u.cover_seed,
        5.0 * f,
    );

    let eq_w = 18.0 * f;
    let text_x = cover_x + cover_sz + 8.0 * f;
    let text_w = (u.body_w - text_x - eq_w - 10.0 * f).max(24.0);
    let compact_text = if u.lyrics_enabled && !u.lyrics_line.is_empty() {
        u.lyrics_line.clone()
    } else if !u.title.is_empty() {
        u.title.clone()
    } else {
        u.labels.tab_music.clone()
    };
    b.text(
        ElementId::TrackTitle,
        UiRect {
            x: text_x,
            y: 0.0,
            w: text_w,
            h: u.body_h,
        },
        compact_text,
        11.5 * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Shared,
    );

    let bar_w = 2.5 * f;
    let bar_gap = 2.5 * f;
    let base_x = u.body_w - 10.0 * f - (3.0 * bar_w + 2.0 * bar_gap);
    let heights = if u.playing {
        [0.42f32, 0.85, 0.58]
    } else {
        [0.24f32, 0.24, 0.24]
    };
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
    let (kind_glyph, label, accent) = match hud.kind {
        1 => (GlyphKind::SpeakerMuted, &u.labels.hud_muted, FOCUS_AMBER),
        2 => (GlyphKind::Sun, &u.labels.hud_brightness, FOCUS_AMBER),
        _ => (GlyphKind::Speaker, &u.labels.hud_volume, HUD_CYAN),
    };
    let icon_sz = 18.0 * f;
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
        accent,
        RevealGroup::Chrome,
    );
    b.text(
        ElementId::HudLabel,
        UiRect {
            x: 34.0 * f,
            y: 0.0,
            w: 72.0 * f,
            h: u.body_h,
        },
        label.as_str(),
        11.5 * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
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
        11.5 * f,
        600,
        FG_SECONDARY,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
    let track_x = 108.0 * f;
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

fn build_expanded_header(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
    let border = if u.high_contrast {
        Some(BORDER_HC)
    } else {
        None
    };

    // Mode pill button
    let hm = u.layout.header_mode;
    b.pill(
        ElementId::HeaderModePill,
        hm,
        if u.mode_grid_open {
            CTRL_BG_ACTIVE
        } else {
            ctrl_bg
        },
        hm.h * 0.5,
        border,
        RevealGroup::Chrome,
    );
    let dot_sz = 6.0 * f;
    b.pill(
        ElementId::HeaderModeDot,
        UiRect {
            x: hm.x + 8.0 * f,
            y: hm.y + (hm.h - dot_sz) * 0.5,
            w: dot_sz,
            h: dot_sz,
        },
        (
            u.active_mode_accent.0,
            u.active_mode_accent.1,
            u.active_mode_accent.2,
            255,
        ),
        dot_sz * 0.5,
        None,
        RevealGroup::Chrome,
    );
    b.text(
        ElementId::HeaderModeText,
        UiRect {
            x: hm.x + 17.0 * f,
            y: hm.y,
            w: (hm.w - 31.0 * f).max(20.0),
            h: hm.h,
        },
        &u.active_mode_name,
        11.0 * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Chrome,
    );
    b.glyph(
        ElementId::HeaderModeChevron,
        UiRect {
            x: hm.x + hm.w - 15.0 * f,
            y: hm.y + (hm.h - 10.0 * f) * 0.5,
            w: 10.0 * f,
            h: 10.0 * f,
        },
        GlyphKind::ChevronDown,
        FG_SECONDARY,
        RevealGroup::Chrome,
    );

    // Centered mini mascot eyes in header
    if u.show_mascot && u.layout.header_eyes.w > 4.0 {
        let er = u.layout.header_eyes;
        let eye_w = 4.0 * f;
        let eye_h = (5.0 * f).max(1.2);
        let cx = er.x + er.w * 0.5;
        let cy = er.y + er.h * 0.5;
        let gap = 7.0 * f;
        for (idx, sign) in [(0u8, -1.0f32), (1u8, 1.0f32)] {
            b.solid(
                ElementId::MascotEye(idx),
                UiRect {
                    x: cx + sign * (gap * 0.5) - eye_w * 0.5,
                    y: cy - eye_h * 0.5,
                    w: eye_w,
                    h: eye_h,
                },
                (232, 236, 246, 235),
                RevealGroup::Shared,
            );
        }
    }

    // Header clock
    b.text(
        ElementId::HeaderClock,
        u.layout.header_clock,
        &u.clock_text,
        11.0 * f,
        500,
        FG_SECONDARY,
        TextAlign::Right,
        false,
        RevealGroup::Chrome,
    );

    // Pin button
    let pin_r = u.layout.header_pin;
    b.pill(
        ElementId::HeaderPinBg,
        pin_r,
        if u.pinned { FOCUS_BLUE } else { ctrl_bg },
        pin_r.h * 0.5,
        border,
        RevealGroup::Chrome,
    );
    b.glyph(
        ElementId::HeaderPinIcon,
        pin_r,
        GlyphKind::Pin,
        if u.pinned { DARK_GLYPH } else { FG_SECONDARY },
        RevealGroup::Chrome,
    );

    // Settings button
    let set_r = u.layout.header_settings;
    b.pill(
        ElementId::HeaderSettingsBg,
        set_r,
        ctrl_bg,
        set_r.h * 0.5,
        border,
        RevealGroup::Chrome,
    );
    b.glyph(
        ElementId::HeaderSettingsIcon,
        set_r,
        GlyphKind::Settings,
        FG_SECONDARY,
        RevealGroup::Chrome,
    );
}

fn build_mode_grid(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    b.text(
        ElementId::ModeGridTitle,
        UiRect {
            x: 18.0 * f,
            y: 44.0 * f,
            w: (u.body_w - 36.0 * f).max(60.0),
            h: 18.0 * f,
        },
        &u.labels.all_modes_title,
        11.5 * f,
        600,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );

    for (i, item) in u.grid_items.iter().take(8).enumerate() {
        let idx = i as u8;
        let r = item.rect;
        let accent = item.accent;
        let card_bg = if u.high_contrast {
            CARD_BG_HC
        } else if item.selected {
            (accent.0, accent.1, accent.2, 34)
        } else {
            CARD_BG
        };
        let border = if item.focused {
            Some(FOCUS_BLUE)
        } else if item.selected {
            Some((accent.0, accent.1, accent.2, 210))
        } else if u.high_contrast {
            Some(BORDER_HC)
        } else {
            Some(BORDER_SUBTLE)
        };
        b.pill(
            ElementId::ModeGridCardBg(idx),
            r,
            card_bg,
            14.0 * f,
            border,
            RevealGroup::Primary,
        );

        let tile_sz = (r.h * 0.44).clamp(24.0, 36.0 * f);
        let tile_r = UiRect {
            x: r.x + (r.w - tile_sz) * 0.5,
            y: r.y + 10.0 * f,
            w: tile_sz,
            h: tile_sz,
        };
        let top = (
            accent.0.saturating_add(28),
            accent.1.saturating_add(28),
            accent.2.saturating_add(28),
            255,
        );
        let bottom = (
            (accent.0 as f32 * 0.65) as u8,
            (accent.1 as f32 * 0.65) as u8,
            (accent.2 as f32 * 0.65) as u8,
            255,
        );
        b.gradient_tile(
            ElementId::ModeGridTile(idx),
            tile_r,
            top,
            bottom,
            10.0 * f,
            None,
            RevealGroup::Primary,
        );
        let glyph = match item.kind {
            0 => GlyphKind::MusicNote,
            1 => GlyphKind::Clock,
            _ => GlyphKind::Device,
        };
        b.glyph(
            ElementId::ModeGridIcon(idx),
            tile_r,
            glyph,
            WHITE,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::ModeGridLabel(idx),
            UiRect {
                x: r.x + 6.0 * f,
                y: tile_r.y + tile_r.h + 6.0 * f,
                w: (r.w - 12.0 * f).max(20.0),
                h: 18.0 * f,
            },
            &item.name,
            11.5 * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );

        if item.selected {
            let ck = 16.0 * f;
            let ck_r = UiRect {
                x: r.x + r.w - ck - 7.0 * f,
                y: r.y + 7.0 * f,
                w: ck,
                h: ck,
            };
            b.pill(
                ElementId::ModeGridCheckBg(idx),
                ck_r,
                (accent.0, accent.1, accent.2, 255),
                ck * 0.5,
                None,
                RevealGroup::Controls,
            );
            b.glyph(
                ElementId::ModeGridCheckIcon(idx),
                ck_r,
                GlyphKind::Check,
                DARK_GLYPH,
                RevealGroup::Controls,
            );
        }
    }
}

fn build_expanded_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    if !u.has_media {
        let tile_sz = 42.0 * f;
        let tile_r = UiRect {
            x: (u.body_w - tile_sz) * 0.5,
            y: 54.0 * f,
            w: tile_sz,
            h: tile_sz,
        };
        b.gradient_tile(
            ElementId::NoMediaTile,
            tile_r,
            (58, 66, 86, 255),
            (30, 34, 46, 255),
            12.0 * f,
            Some(BORDER_SUBTLE),
            RevealGroup::Primary,
        );
        b.glyph(
            ElementId::NoMediaIcon,
            tile_r,
            GlyphKind::MusicNote,
            FG_SECONDARY,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaTitle,
            UiRect {
                x: 20.0 * f,
                y: tile_r.y + tile_r.h + 10.0 * f,
                w: (u.body_w - 40.0 * f).max(60.0),
                h: 22.0 * f,
            },
            &u.labels.no_media_prompt,
            12.5 * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaHint,
            UiRect {
                x: 20.0 * f,
                y: tile_r.y + tile_r.h + 32.0 * f,
                w: (u.body_w - 40.0 * f).max(60.0),
                h: 18.0 * f,
            },
            "Spotify, YouTube, Apple Music",
            10.5 * f,
            400,
            FG_DIM,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
        return;
    }

    let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
    let border = if u.high_contrast {
        Some(BORDER_HC)
    } else {
        None
    };

    // Shared album cover
    b.cover(
        ElementId::Cover,
        u.layout.cover,
        u.cover.clone(),
        u.accent,
        u.cover_seed,
        12.0 * f,
    );

    // Source badge tucked at bottom-right of cover
    if u.layout.badge.w > 4.0 {
        let (badge_bg, badge_glyph) = match u.source_badge_kind {
            1 => ((30, 215, 96, 255), GlyphKind::Spotify),
            2 => ((255, 59, 48, 255), GlyphKind::Video),
            _ => ((42, 46, 58, 255), GlyphKind::MusicNote),
        };
        b.pill(
            ElementId::SourceBadgeBg,
            u.layout.badge,
            badge_bg,
            u.layout.badge.h * 0.5,
            Some((3, 3, 5, 255)),
            RevealGroup::Primary,
        );
        b.glyph(
            ElementId::SourceBadgeIcon,
            u.layout.badge,
            badge_glyph,
            if u.source_badge_kind == 1 {
                DARK_GLYPH
            } else {
                WHITE
            },
            RevealGroup::Primary,
        );
    }

    // Multi-session arrows
    if u.multi_session {
        b.pill(
            ElementId::SessionPrevBg,
            u.layout.session_prev,
            ctrl_bg,
            u.layout.session_prev.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::SessionPrevIcon,
            u.layout.session_prev,
            GlyphKind::ChevronLeft,
            WHITE,
            RevealGroup::Controls,
        );
        b.pill(
            ElementId::SessionNextBg,
            u.layout.session_next,
            ctrl_bg,
            u.layout.session_next.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::SessionNextIcon,
            u.layout.session_next,
            GlyphKind::ChevronRight,
            WHITE,
            RevealGroup::Controls,
        );
    }

    // Track title & artist
    b.text(
        ElementId::TrackTitle,
        u.layout.title,
        &u.title,
        14.0 * f,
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
        11.5 * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Shared,
    );

    if u.simulated {
        let badge_w = 88.0 * f;
        let badge_r = UiRect {
            x: u.layout.title.x,
            y: u.layout.subtitle_y + 19.0 * f,
            w: badge_w,
            h: 15.0 * f,
        };
        b.pill(
            ElementId::SimulatedBadgeBg,
            badge_r,
            (255, 255, 255, 22),
            badge_r.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::SimulatedBadgeText,
            badge_r,
            &u.labels.simulated_badge,
            9.5 * f,
            500,
            FG_DIM,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
    }

    // Expanded Lyrics panel
    if u.is_music_lyrics_open() && u.layout.lyric_box.h > 10.0 {
        let lb = u.layout.lyric_box;
        b.pill(
            ElementId::LyricsBoxBg,
            lb,
            if u.high_contrast { CARD_BG_HC } else { CARD_BG },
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
        if synced_ok && (!u.lyrics_line.is_empty() || !u.lyrics_prev_line.is_empty()) {
            let line_h = (lb.h - 8.0 * f) / 3.0;
            let pad_x = 10.0 * f;
            let lw = (lb.w - 2.0 * pad_x).max(20.0);
            b.text(
                ElementId::LyricsPrev,
                UiRect {
                    x: lb.x + pad_x,
                    y: lb.y + 4.0 * f,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_prev_line,
                10.5 * f,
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
                    y: lb.y + 4.0 * f + line_h,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_line,
                12.0 * f,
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
                    y: lb.y + 4.0 * f + 2.0 * line_h,
                    w: lw,
                    h: line_h,
                },
                &u.lyrics_next_line,
                10.5 * f,
                400,
                FG_DIM,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
        } else {
            let status_msg = match u.lyrics_status {
                lyric_status::LOADING => &u.labels.lyrics_loading,
                lyric_status::UNSYNCED => &u.labels.lyrics_unsynced,
                lyric_status::LOCAL_ONLY => &u.labels.lyrics_local_only,
                lyric_status::OFFLINE => &u.labels.lyrics_offline,
                lyric_status::DISABLED => &u.labels.lyrics_disabled,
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
                11.0 * f,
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
        b.pill(
            ElementId::MusicVolMuteBg,
            vm,
            if u.muted { FOCUS_AMBER } else { ctrl_bg },
            vm.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::MusicVolMuteIcon,
            vm,
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            if u.muted { DARK_GLYPH } else { WHITE },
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
            10.5 * f,
            600,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            RevealGroup::Controls,
        );
    } else {
        // Seek bar + elapsed/remaining times
        let st = u.layout.seek_track;
        let track_h = 4.0 * f;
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
                TRACK_BG
            },
            RevealGroup::Shared,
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
                (u.accent.0, u.accent.1, u.accent.2, 255),
                RevealGroup::Shared,
            );
        }
        if u.can_seek {
            let thumb_sz = 9.0 * f;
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
                RevealGroup::Shared,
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
            10.0 * f,
            500,
            FG_DIM,
            TextAlign::Left,
            false,
            RevealGroup::Shared,
        );
        b.text(
            ElementId::TimeDuration,
            UiRect {
                x: u.layout.time_duration_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 14.0 * f,
            },
            format_remaining_time(u.position_sec, u.duration_sec),
            10.0 * f,
            500,
            FG_DIM,
            TextAlign::Right,
            false,
            RevealGroup::Shared,
        );
    }

    // 5 Playback controls: Lyrics, Prev, Play/Pause, Next, Volume
    let accent_btn = (u.accent.0, u.accent.1, u.accent.2, 255);
    let buttons = [
        (
            0u8,
            u.layout.lyric_btn,
            if u.lyrics_enabled {
                accent_btn
            } else {
                ctrl_bg
            },
            GlyphKind::Lyrics,
            if u.lyrics_enabled { DARK_GLYPH } else { WHITE },
            1.0f32,
        ),
        (
            1u8,
            u.layout.prev_btn,
            ctrl_bg,
            GlyphKind::Prev,
            WHITE,
            if u.can_prev { 1.0 } else { 0.42 },
        ),
        (
            2u8,
            u.layout.play_btn,
            WHITE,
            if u.playing {
                GlyphKind::Pause
            } else {
                GlyphKind::Play
            },
            DARK_GLYPH,
            if u.can_play_pause { 1.0 } else { 0.45 },
        ),
        (
            3u8,
            u.layout.next_btn,
            ctrl_bg,
            GlyphKind::Next,
            WHITE,
            if u.can_next { 1.0 } else { 0.42 },
        ),
        (
            4u8,
            u.layout.music_vol_btn,
            if u.music_volume_open {
                HUD_CYAN
            } else {
                ctrl_bg
            },
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            if u.music_volume_open {
                DARK_GLYPH
            } else {
                WHITE
            },
            1.0f32,
        ),
    ];

    for (idx, rect, bg, glyph, fg, op) in buttons {
        b.push(
            ElementId::PlaybackBtnBg(idx),
            rect,
            Ink::Pill {
                fill: bg,
                radius: rect.h * 0.5,
                border,
                border_width: 1.5,
            },
            op,
            RevealGroup::Shared,
        );
        b.push(
            ElementId::PlaybackBtnIcon(idx),
            rect,
            Ink::Glyph(glyph, fg),
            op,
            RevealGroup::Shared,
        );
    }
}

fn build_expanded_time(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
    let border = if u.high_contrast {
        Some(BORDER_HC)
    } else {
        None
    };

    // Sub-tab segmented control (Timer | Stopwatch)
    let t_tab = u.layout.time_subtab_timer;
    let s_tab = u.layout.time_subtab_stopwatch;
    let track_r = UiRect {
        x: t_tab.x.min(s_tab.x) - 2.0 * f,
        y: t_tab.y - 2.0 * f,
        w: (s_tab.x + s_tab.w - t_tab.x) + 4.0 * f,
        h: t_tab.h + 4.0 * f,
    };
    b.pill(
        ElementId::TimeSubtabTrack,
        track_r,
        if u.high_contrast { CARD_BG_HC } else { CARD_BG },
        track_r.h * 0.5,
        border,
        RevealGroup::Primary,
    );
    b.pill(
        ElementId::TimeSubtabTimerBg,
        t_tab,
        if !u.time_show_stopwatch {
            FOCUS_AMBER
        } else {
            (0, 0, 0, 0)
        },
        t_tab.h * 0.5,
        None,
        RevealGroup::Primary,
    );
    b.text(
        ElementId::TimeSubtabTimerText,
        t_tab,
        &u.labels.time_subtab_timer,
        11.0 * f,
        600,
        if !u.time_show_stopwatch {
            DARK_GLYPH
        } else {
            FG_SECONDARY
        },
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
    b.pill(
        ElementId::TimeSubtabStopwatchBg,
        s_tab,
        if u.time_show_stopwatch {
            FOCUS_AMBER
        } else {
            (0, 0, 0, 0)
        },
        s_tab.h * 0.5,
        None,
        RevealGroup::Primary,
    );
    b.text(
        ElementId::TimeSubtabStopwatchText,
        s_tab,
        &u.labels.time_subtab_stopwatch,
        11.0 * f,
        600,
        if u.time_show_stopwatch {
            DARK_GLYPH
        } else {
            FG_SECONDARY
        },
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );

    if !u.time_show_stopwatch {
        // Timer display
        let disp = u.layout.timer_display;
        let disp_color = if u.timer_finished { FOCUS_AMBER } else { WHITE };
        b.text(
            ElementId::TimeMainDisplay,
            disp,
            &u.timer_text,
            34.0 * f,
            700,
            disp_color,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
        if u.timer_finished {
            b.text(
                ElementId::TimeStatusBadge,
                UiRect {
                    x: disp.x,
                    y: disp.y + disp.h - 4.0 * f,
                    w: disp.w,
                    h: 15.0 * f,
                },
                &u.labels.timer_finished,
                10.5 * f,
                600,
                FOCUS_AMBER,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
        }

        // Timer controls: Minus, Start/Pause/Again, Plus, Reset
        let minus_r = u.layout.timer_minus;
        b.pill(
            ElementId::TimeBtnBg(0),
            minus_r,
            ctrl_bg,
            minus_r.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::TimeBtnLabel(0),
            minus_r,
            GlyphKind::Minus,
            WHITE,
            RevealGroup::Controls,
        );

        let toggle_r = u.layout.timer_toggle;
        let toggle_lbl = if u.timer_finished {
            &u.labels.timer_again
        } else if u.timer_running {
            &u.labels.timer_pause
        } else {
            &u.labels.timer_start
        };
        b.pill(
            ElementId::TimeBtnBg(1),
            toggle_r,
            FOCUS_AMBER,
            toggle_r.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::TimeBtnLabel(1),
            toggle_r,
            toggle_lbl.as_str(),
            12.0 * f,
            700,
            DARK_GLYPH,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );

        let plus_r = u.layout.timer_plus;
        b.pill(
            ElementId::TimeBtnBg(2),
            plus_r,
            ctrl_bg,
            plus_r.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::TimeBtnLabel(2),
            plus_r,
            GlyphKind::Plus,
            WHITE,
            RevealGroup::Controls,
        );

        let reset_r = u.layout.timer_reset;
        b.pill(
            ElementId::TimeBtnBg(3),
            reset_r,
            ctrl_bg,
            reset_r.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::TimeBtnLabel(3),
            reset_r,
            GlyphKind::Reset,
            FG_SECONDARY,
            RevealGroup::Controls,
        );
    } else {
        // Stopwatch display
        b.text(
            ElementId::TimeMainDisplay,
            u.layout.timer_display,
            &u.stopwatch_text,
            34.0 * f,
            700,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );

        let sw_toggle = u.layout.stopwatch_toggle;
        b.pill(
            ElementId::TimeBtnBg(1),
            sw_toggle,
            FOCUS_AMBER,
            sw_toggle.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::TimeBtnLabel(1),
            sw_toggle,
            if u.stopwatch_running {
                u.labels.timer_pause.as_str()
            } else {
                u.labels.timer_start.as_str()
            },
            12.0 * f,
            700,
            DARK_GLYPH,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );

        let sw_reset = u.layout.stopwatch_reset;
        b.pill(
            ElementId::TimeBtnBg(3),
            sw_reset,
            ctrl_bg,
            sw_reset.h * 0.5,
            border,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::TimeBtnLabel(3),
            sw_reset,
            &u.labels.timer_reset,
            11.5 * f,
            600,
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
    }
}

fn build_expanded_device(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let ctrl_bg = if u.high_contrast { CTRL_BG_HC } else { CTRL_BG };
    let track_bg = if u.high_contrast {
        TRACK_BG_HC
    } else {
        TRACK_BG
    };
    let border = if u.high_contrast {
        Some(BORDER_HC)
    } else {
        None
    };

    let pad_x = 18.0 * f;
    let row_w = (u.body_w - 2.0 * pad_x).max(80.0);

    // Row 1: Output device
    let row1_y = 46.0 * f;
    b.glyph(
        ElementId::DeviceOutputIcon,
        UiRect {
            x: pad_x,
            y: row1_y,
            w: 16.0 * f,
            h: 16.0 * f,
        },
        GlyphKind::Device,
        HUD_CYAN,
        RevealGroup::Primary,
    );
    b.text(
        ElementId::DeviceOutputLabel,
        UiRect {
            x: pad_x + 22.0 * f,
            y: row1_y,
            w: 62.0 * f,
            h: 16.0 * f,
        },
        &u.labels.device_output,
        11.0 * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    let out_name = if u.output_name.is_empty() {
        u.labels.device_unavailable.as_str()
    } else {
        u.output_name.as_str()
    };
    b.text(
        ElementId::DeviceOutputName,
        UiRect {
            x: pad_x + 86.0 * f,
            y: row1_y,
            w: (row_w - 86.0 * f).max(40.0),
            h: 16.0 * f,
        },
        out_name,
        11.5 * f,
        600,
        WHITE,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );

    // Row 2: Battery
    let row2_y = 74.0 * f;
    let bat_col = if u.charging {
        BATTERY_GREEN
    } else if u.battery_pct <= 20 {
        BATTERY_LOW
    } else {
        BATTERY_GREEN
    };
    b.glyph(
        ElementId::DeviceBatteryIcon,
        UiRect {
            x: pad_x,
            y: row2_y,
            w: 16.0 * f,
            h: 16.0 * f,
        },
        GlyphKind::Battery,
        bat_col,
        RevealGroup::Primary,
    );
    let bat_lbl = if u.charging {
        format!("{} · {}", u.labels.device_battery, u.labels.device_charging)
    } else {
        u.labels.device_battery.clone()
    };
    b.text(
        ElementId::DeviceBatteryLabel,
        UiRect {
            x: pad_x + 22.0 * f,
            y: row2_y,
            w: 130.0 * f,
            h: 16.0 * f,
        },
        bat_lbl,
        11.0 * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    let bat_pct_str = if u.has_battery {
        format!("{}%", u.battery_pct.clamp(0, 100))
    } else {
        u.labels.device_unavailable.clone()
    };
    b.text(
        ElementId::DeviceBatteryPct,
        UiRect {
            x: pad_x + row_w - 64.0 * f,
            y: row2_y,
            w: 64.0 * f,
            h: 16.0 * f,
        },
        bat_pct_str,
        11.5 * f,
        600,
        WHITE,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
    if u.has_battery {
        let bar_y = row2_y + 20.0 * f;
        let bar_h = 4.0 * f;
        b.solid(
            ElementId::DeviceBatteryTrack,
            UiRect {
                x: pad_x,
                y: bar_y,
                w: row_w,
                h: bar_h,
            },
            track_bg,
            RevealGroup::Primary,
        );
        let frac = (u.battery_pct.clamp(0, 100) as f32) / 100.0;
        if frac > 0.005 {
            b.solid(
                ElementId::DeviceBatteryFill,
                UiRect {
                    x: pad_x,
                    y: bar_y,
                    w: (row_w * frac).max(2.0),
                    h: bar_h,
                },
                bat_col,
                RevealGroup::Primary,
            );
        }
    }

    // Row 3: Brightness
    let row3_y = 104.0 * f;
    b.glyph(
        ElementId::DeviceBrightIcon,
        UiRect {
            x: pad_x,
            y: row3_y,
            w: 16.0 * f,
            h: 16.0 * f,
        },
        GlyphKind::Sun,
        FOCUS_AMBER,
        RevealGroup::Primary,
    );
    b.text(
        ElementId::DeviceBrightLabel,
        UiRect {
            x: pad_x + 22.0 * f,
            y: row3_y,
            w: 120.0 * f,
            h: 16.0 * f,
        },
        &u.labels.device_brightness,
        11.0 * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    let br_str = if u.brightness_supported {
        format!("{}%", u.brightness_pct.clamp(0, 100))
    } else {
        u.labels.device_unavailable.clone()
    };
    b.text(
        ElementId::DeviceBrightPct,
        UiRect {
            x: pad_x + row_w - 64.0 * f,
            y: row3_y,
            w: 64.0 * f,
            h: 16.0 * f,
        },
        br_str,
        11.5 * f,
        600,
        WHITE,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
    if u.brightness_supported {
        let bar_y = row3_y + 20.0 * f;
        let bar_h = 4.0 * f;
        b.solid(
            ElementId::DeviceBrightTrack,
            UiRect {
                x: pad_x,
                y: bar_y,
                w: row_w,
                h: bar_h,
            },
            track_bg,
            RevealGroup::Primary,
        );
        let frac = (u.brightness_pct.clamp(0, 100) as f32) / 100.0;
        if frac > 0.005 {
            b.solid(
                ElementId::DeviceBrightFill,
                UiRect {
                    x: pad_x,
                    y: bar_y,
                    w: (row_w * frac).max(2.0),
                    h: bar_h,
                },
                FOCUS_AMBER,
                RevealGroup::Primary,
            );
        }
    }

    // Row 4: Interactive Volume slider + Mute button (aligned with exact layout hit rects)
    let mute_r = u.layout.device_mute;
    b.pill(
        ElementId::DeviceVolMuteBg,
        mute_r,
        if u.muted { FOCUS_AMBER } else { ctrl_bg },
        mute_r.h * 0.5,
        border,
        RevealGroup::Controls,
    );
    b.glyph(
        ElementId::DeviceVolMuteIcon,
        mute_r,
        if u.muted {
            GlyphKind::SpeakerMuted
        } else {
            GlyphKind::Speaker
        },
        if u.muted { DARK_GLYPH } else { WHITE },
        RevealGroup::Controls,
    );

    let vt = u.layout.device_vol_track;
    b.text(
        ElementId::DeviceVolLabel,
        UiRect {
            x: vt.x,
            y: vt.y - 13.0 * f,
            w: 110.0 * f,
            h: 14.0 * f,
        },
        if u.muted {
            u.labels.device_muted.as_str()
        } else {
            u.labels.device_volume.as_str()
        },
        10.5 * f,
        500,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Controls,
    );
    let vol_pct = if u.audio_available {
        format!("{}%", u.volume_pct.clamp(0, 100))
    } else {
        u.labels.device_unavailable.clone()
    };
    b.text(
        ElementId::DeviceVolPct,
        UiRect {
            x: vt.x + vt.w - 54.0 * f,
            y: vt.y - 13.0 * f,
            w: 54.0 * f,
            h: 14.0 * f,
        },
        vol_pct,
        10.5 * f,
        600,
        WHITE,
        TextAlign::Right,
        false,
        RevealGroup::Controls,
    );
    let track_h = 5.0 * f;
    let ty = vt.y + (vt.h - track_h) * 0.5;
    b.solid(
        ElementId::DeviceVolTrack,
        UiRect {
            x: vt.x,
            y: ty,
            w: vt.w,
            h: track_h,
        },
        track_bg,
        RevealGroup::Controls,
    );
    let frac = if !u.audio_available || u.muted {
        0.0
    } else {
        (u.volume_pct.clamp(0, 100) as f32) / 100.0
    };
    let fill_w = (vt.w * frac).max(0.0);
    if fill_w > 0.5 {
        b.solid(
            ElementId::DeviceVolFill,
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
    let thumb_sz = 11.0 * f;
    b.pill(
        ElementId::DeviceVolThumb,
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

        // Expanded Time (Timer & Stopwatch)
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
        u.time_show_stopwatch = true;
        u.stopwatch_text = "00:14.5".into();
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
        assert!(dev_scene
            .iter()
            .any(|i| i.id == ElementId::DeviceBatteryFill));
        assert!(dev_scene
            .iter()
            .any(|i| i.id == ElementId::DeviceBrightFill));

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
            kind: 0,
            value_pct: 72,
        });
        assert!(build_full_scene(&u)
            .iter()
            .any(|i| i.id == ElementId::HudFill));
    }
}
