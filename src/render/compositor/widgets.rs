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
            if let Some(view) = &u.control_center {
                super::control_center::build(&mut b, u, view);
            } else {
                build_expanded_header(&mut b, u);
                if u.mode_grid_open {
                    build_mode_grid(&mut b, u);
                } else if u.active_tab == 1 {
                    build_expanded_time(&mut b, u);
                    build_footer_switcher(&mut b, u);
                } else if u.active_tab == 3 {
                    super::today::build(&mut b, u);
                } else if u.active_tab == crate::core::model::PanelTab::Notes as i32 {
                    super::notes::build(&mut b, u);
                } else {
                    build_expanded_music(&mut b, u);
                    build_footer_switcher(&mut b, u);
                }
            }
        }
        _ => {}
    }

    build_focus_ring(&mut b, u);
    let mut items = b.finish();
    if u.skin.is_light() {
        let fg = u.skin.material().fg_primary;
        for item in &mut items {
            if matches!(
                item.id,
                ElementId::GogoMascot
                    | ElementId::FooterLiveDot
                    | ElementId::TimeToggleBg
                    | ElementId::TimeToggleIcon
                    | ElementId::TimeBtnLabel(2)
                    | ElementId::TimePresetUnderline
                    | ElementId::TimeProgressFill
                    | ElementId::TimeRing
                    | ElementId::TimeStatusDot
                    | ElementId::TimeSessionPip(_)
                    | ElementId::VisualizerBar(_)
                    | ElementId::DoneAction(_)
                    | ElementId::DoneLabel(_)
                    | ElementId::HudAvatarContent
                    | ElementId::TaskRowCheck(_)
                    | ElementId::TodayIcon(_)
                    | ElementId::TodayLabel(_)
                    | ElementId::TodayPlate(_)
                    | ElementId::TodayTabSelected
                    | ElementId::ModeGridTile(_)
                    | ElementId::ModeGridIcon(_)
                    | ElementId::ModeGridLabel(_)
                    | ElementId::ControlCenter(..)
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
            if *color == HOVER_SUBTLE {
                *color = HOVER_SUBTLE_LIGHT;
            } else if *color == FOOTER_PILL_ACTIVE {
                *color = FOOTER_PILL_ACTIVE_LIGHT;
            } else if *color == DIVIDER_SUBTLE {
                *color = (fg.0, fg.1, fg.2, 26);
            } else if *color == RING_TRACK {
                *color = RING_TRACK_LIGHT;
            } else if *color == SLIDER_TRACK {
                *color = (fg.0, fg.1, fg.2, 34);
            } else if *color == SURFACE_CONTROL {
                *color = (226, 232, 240, 255);
            } else if *color == RIM_DARK {
                *color = (fg.0, fg.1, fg.2, 26);
            } else if *color == LAGUNA_CYAN {
                *color = (2, 132, 199, color.3);
            } else if *color == LAGUNA_BLUE {
                continue;
            } else if *color == EMERALD_BREAK || *color == EMERALD_TAG_DARK {
                *color = (
                    EMERALD_TEXT_LIGHT.0,
                    EMERALD_TEXT_LIGHT.1,
                    EMERALD_TEXT_LIGHT.2,
                    color.3,
                );
            } else if *color == FOCUS_AMBER {
                *color = (170, 80, 0, color.3);
            } else if *color == BATTERY_GREEN {
                *color = (18, 119, 75, color.3);
            } else if *color == FG_SECONDARY {
                *color = (71, 85, 105, color.3);
            } else if *color == FG_MUTED {
                *color = (51, 65, 85, color.3);
            } else if *color == FG_DIM {
                *color = (100, 116, 139, color.3);
            } else if (color.0 == 255 && color.1 == 255 && color.2 == 255)
                || (color.0 == WHITE.0 && color.1 == WHITE.1 && color.2 == WHITE.2)
            {
                *color = (fg.0, fg.1, fg.2, color.3);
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

fn build_compact_today(
    b: &mut SceneBuilder,
    u: &UiState,
    activity: crate::core::today::CompactToday,
) {
    use crate::core::today::{local_label, CompactToday::*};
    let f = u.layout.ui_scale;
    let p = WidgetPalette::for_skin(u.skin.is_light());
    let tr = |en, id| if u.indonesian { id } else { en };
    let next = u
        .agenda
        .iter()
        .filter(|event| event.start - u.agenda_now <= 86400)
        .min_by_key(|event| {
            (
                !event.can_join(u.agenda_now),
                event.all_day,
                event.start,
                event.end,
            )
        })
        .or_else(|| u.agenda.first());
    let progress = (u.tasks.progress_ratio() * 100.).round() as u8;
    let task_count = format!("{}/{}", u.tasks.completed_count(), u.tasks.total_count());
    let remaining = |secs: i64| {
        if secs <= 0 {
            tr("Now", "Kini").into()
        } else if secs <= 3600 {
            format!("{}{}", (secs + 59) / 60, tr("m", " mnt"))
        } else if secs <= 86400 {
            format!("{}{}", (secs + 3599) / 3600, tr("h", " j"))
        } else {
            format!("{}{}", (secs + 86399) / 86400, tr("d", " hr"))
        }
    };
    let light = u.skin.is_light();
    let danger = if light {
        (192, 47, 43, 255)
    } else {
        (232, 91, 87, 255)
    };
    let mut trailing_color = p.secondary;
    let (icon, color, text, trailing) = match activity {
        TimerAgenda => (
            GlyphKind::Ring(u.timer_progress),
            if light {
                if u.break_mode {
                    (18, 119, 75, 255)
                } else {
                    (170, 80, 0, 255)
                }
            } else if u.break_mode {
                POMO_GREEN
            } else {
                POMO_AMBER
            },
            u.timer_text.clone(),
            next.map(|e| local_label(e.start, "%H:%M"))
                .unwrap_or_default(),
        ),
        Join | Agenda | AgendaMusic | AgendaBattery => {
            let Some(event) = next else { return };
            let started = event.start <= u.agenda_now;
            let when = if event.all_day {
                tr("All day", "Seharian").into()
            } else if started {
                remaining(event.end - u.agenda_now)
            } else {
                remaining(event.start - u.agenda_now)
            };
            let content = if activity == Join || started {
                event.title.clone()
            } else {
                local_label(event.start, "%H:%M")
            };
            let paired = matches!(activity, AgendaMusic | AgendaBattery);
            (
                if activity == Join {
                    GlyphKind::MeetingCamera
                } else {
                    GlyphKind::Calendar
                },
                if started { p.green } else { p.primary },
                if paired {
                    format!("{content} · {when}")
                } else {
                    content
                },
                if paired { String::new() } else { when },
            )
        }
        Due => {
            let Some(task) = u
                .tasks
                .items
                .iter()
                .filter(|t| !t.done && t.due.is_some())
                .min_by_key(|t| t.due)
            else {
                return;
            };
            let due = task.due.unwrap_or_default();
            let due_text = if due < u.agenda_now {
                trailing_color = danger;
                tr("Overdue", "Terlambat").into()
            } else {
                remaining(due.saturating_sub(u.agenda_now))
            };
            (
                GlyphKind::Flag,
                if due < u.agenda_now {
                    danger
                } else {
                    p.primary
                },
                task.title.clone(),
                due_text,
            )
        }
        Tasks | TasksMusic | Done => {
            let icon = if activity == Done {
                GlyphKind::CheckCircle
            } else {
                GlyphKind::TaskRing {
                    pct: progress,
                    track_alpha: p.compact_track_alpha,
                }
            };
            let label = if activity == Done {
                tr("Done", "Selesai").into()
            } else if activity == TasksMusic {
                format!("{task_count} {}", tr("tasks", "tugas"))
            } else {
                tr("Tasks", "Tugas").into()
            };
            (
                icon,
                if activity == Done { p.green } else { p.primary },
                label,
                if activity == TasksMusic {
                    String::new()
                } else {
                    task_count
                },
            )
        }
    };
    let icon_s = 17. * f;
    b.glyph(
        ElementId::TodayIcon(1),
        UiRect {
            x: 26. * f - icon_s * 0.5,
            y: (u.body_h - icon_s) * 0.5,
            w: icon_s,
            h: icon_s,
        },
        icon,
        color,
        RevealGroup::Shared,
    );
    let (leading, trailing_w) = match activity {
        AgendaMusic | TasksMusic => (36. * f, 36. * f),
        AgendaBattery => (52. * f, 52. * f),
        TimerAgenda | Tasks | Done => (52. * f, 52. * f),
        Agenda | Join => (36. * f, 68. * f),
        Due => (36. * f, 78. * f),
    };
    let (text_size, text_weight) = if activity == TimerAgenda {
        (16.0 * f, 600)
    } else {
        (13.0 * f, 550)
    };
    b.text(
        ElementId::TodayLabel(20),
        UiRect {
            x: leading,
            y: 0.,
            w: (u.body_w - leading - trailing_w).max(1.),
            h: u.body_h,
        },
        text,
        text_size,
        text_weight,
        p.primary,
        TextAlign::Center,
        false,
        RevealGroup::Shared,
    );
    if activity == AgendaBattery {
        let pct_col = if light {
            (18, 105, 61, 255)
        } else {
            (68, 217, 143, 255)
        };
        b.text(
            ElementId::TodayLabel(21),
            UiRect {
                x: u.body_w - 52. * f,
                y: 0.,
                w: 36. * f,
                h: u.body_h,
            },
            format!("{}%", u.battery_pct),
            12. * f,
            700,
            pct_col,
            TextAlign::Right,
            false,
            RevealGroup::Shared,
        );
    } else if !trailing.is_empty() {
        b.text(
            ElementId::TodayLabel(21),
            UiRect {
                x: u.body_w - trailing_w,
                y: 0.,
                w: (trailing_w - 16. * f).max(1.),
                h: u.body_h,
            },
            trailing,
            12. * f,
            550,
            trailing_color,
            TextAlign::Right,
            false,
            RevealGroup::Shared,
        );
    }
    if matches!(activity, AgendaMusic | TasksMusic) {
        waveform(b, u, u.body_w - 26. * f, u.body_h * 0.5, f, 1.0, true);
    }
}

fn emit_compact_clock(b: &mut SceneBuilder, cx: f32, body_h: f32, f: f32, clock_text: &str) {
    let (hh, mm) = clock_text.split_once(':').unwrap_or(("00", "00"));
    for (id, dx, w, text) in [
        (ElementId::ClockDigits(true), -22., 20., hh),
        (ElementId::CompactColon, -2., 4., ":"),
        (ElementId::ClockDigits(false), 2., 20., mm),
    ] {
        b.text(
            id,
            UiRect {
                x: cx + dx * f,
                y: 0.,
                w: w * f,
                h: body_h,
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
}

fn build_compact_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = u.skin.is_light();
    use crate::core::model::Signal;
    let signal = Signal::resolve(
        u.timer_running,
        u.show_battery,
        u.has_media || u.playing,
        u.playing,
    );
    if let Some(activity) = u.compact_today {
        if !u.timer_running {
            build_compact_today(b, u, activity);
            return;
        }
    }

    // Incoming/active call keeps caller icon + clock
    if u.caller.is_some() {
        b.glyph(
            ElementId::CallIcon,
            UiRect {
                x: 14. * f,
                y: (u.body_h - 20. * f) * 0.5,
                w: 20. * f,
                h: 20. * f,
            },
            GlyphKind::Handset,
            (255, 86, 86, 255),
            RevealGroup::Shared,
        );
        emit_compact_clock(b, u.body_w * 0.5, u.body_h, f, &u.clock_text);
        return;
    }

    let pad = 14. * f;

    // Dual Live: 22x22 cover + MM:SS + 18x18 ring + 1x12 divider + 12px 3-bar EQ
    if u.timer_running && u.playing {
        let cover_sz = 22. * f;
        b.cover(
            ElementId::Cover,
            UiRect {
                x: pad,
                y: (u.body_h - cover_sz) * 0.5,
                w: cover_sz,
                h: cover_sz,
            },
            u.cover.clone(),
            u.accent,
            u.cover_seed,
            8. * f,
        );
        let eq_cx = u.body_w - pad - 6. * f;
        let div_x = u.body_w - pad - 12. * f - 8. * f - 1. * f;
        let ring_sz = 18. * f;
        let ring_x = div_x - 8. * f - ring_sz;
        let time_x = pad + cover_sz + 8. * f;
        let time_w = (ring_x - 6. * f - time_x).max(28. * f);
        b.text(
            ElementId::TimeMainDisplay,
            UiRect {
                x: time_x,
                y: 0.,
                w: time_w,
                h: u.body_h,
            },
            &u.timer_text,
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Shared,
        );
        let ring_col = if u.break_mode {
            EMERALD_BREAK
        } else {
            LAGUNA_CYAN
        };
        b.glyph(
            ElementId::MiniRing,
            UiRect {
                x: ring_x,
                y: (u.body_h - ring_sz) * 0.5,
                w: ring_sz,
                h: ring_sz,
            },
            if u.break_mode {
                GlyphKind::Ring(u.timer_progress)
            } else {
                GlyphKind::RingLaguna(u.timer_progress)
            },
            ring_col,
            RevealGroup::Chrome,
        );
        b.solid(
            ElementId::DualDivider,
            UiRect {
                x: div_x,
                y: (u.body_h - 12. * f) * 0.5,
                w: 1. * f,
                h: 12. * f,
            },
            DIVIDER_SUBTLE,
            RevealGroup::Chrome,
        );
        waveform(b, u, eq_cx, u.body_h * 0.5, f, 1.0, true);
        return;
    }

    match signal {
        Signal::Idle => {
            // Idle ("Diam"): Gogo mascot (22x22) + HH:MM (14 DIP SemiBold tabular)
            let mascot_sz = 22. * f;
            let text_x = if u.show_mascot {
                b.glyph(
                    ElementId::GogoMascot,
                    UiRect {
                        x: pad,
                        y: (u.body_h - mascot_sz) * 0.5,
                        w: mascot_sz,
                        h: mascot_sz,
                    },
                    GlyphKind::GogoMascot,
                    WHITE,
                    RevealGroup::Shared,
                );
                pad + mascot_sz + 8. * f
            } else {
                pad
            };
            let text_w = (u.body_w - pad - text_x).max(28. * f);
            emit_compact_clock(b, text_x + text_w * 0.5, u.body_h, f, &u.clock_text);
        }
        Signal::Timer => {
            // Compact Focus: 18x18 ring + MM:SS + short tag (Fokus/Dijeda/Rehat or EN)
            let ring_sz = 18. * f;
            let configured_ms = (u.timer_minutes.max(1) as u64) * 60_000;
            let is_paused = !u.break_mode
                && !u.timer_running
                && u.timer_remaining_ms > 0
                && u.timer_remaining_ms < configured_ms;
            let ring_col = if u.break_mode {
                EMERALD_BREAK
            } else if is_paused {
                SLATE_BLUE_PAUSED
            } else {
                LAGUNA_CYAN
            };
            b.glyph(
                ElementId::MiniRing,
                UiRect {
                    x: pad,
                    y: (u.body_h - ring_sz) * 0.5,
                    w: ring_sz,
                    h: ring_sz,
                },
                if u.break_mode || is_paused {
                    GlyphKind::Ring(u.timer_progress)
                } else {
                    GlyphKind::RingLaguna(u.timer_progress)
                },
                ring_col,
                RevealGroup::Chrome,
            );
            let time_x = pad + ring_sz + 8. * f;
            let tag = if u.break_mode {
                if u.indonesian {
                    "Rehat"
                } else {
                    "Break"
                }
            } else if is_paused {
                if u.indonesian {
                    "Dijeda"
                } else {
                    "Paused"
                }
            } else if u.indonesian {
                "Fokus"
            } else {
                "Focus"
            };
            let tag_col = if u.break_mode {
                EMERALD_TAG_DARK
            } else {
                FG_SECONDARY
            };
            let tag_w = (crate::shell::geometry::measure_weighted(tag, 12., 500)
                .unwrap_or(36.)
                .ceil()
                + 2.)
                * f;
            let tag_x = (u.body_w - pad - tag_w).max(time_x + 38. * f);
            let time_w = (tag_x - 6. * f - time_x).max(32. * f);
            b.text(
                ElementId::TimeMainDisplay,
                UiRect {
                    x: time_x,
                    y: 0.,
                    w: time_w,
                    h: u.body_h,
                },
                &u.timer_text,
                14. * f,
                600,
                WHITE,
                TextAlign::Left,
                false,
                RevealGroup::Shared,
            );
            b.text(
                ElementId::CompactTag,
                UiRect {
                    x: tag_x,
                    y: 0.,
                    w: tag_w,
                    h: u.body_h,
                },
                tag,
                12. * f,
                500,
                tag_col,
                TextAlign::Right,
                false,
                RevealGroup::Chrome,
            );
        }
        Signal::Power => {
            let bat_col = if u.charging {
                BATTERY_GREEN
            } else if u.battery_pct <= 10 {
                BATTERY_LOW
            } else {
                FOCUS_AMBER
            };
            let bat_sz = 20. * f;
            b.glyph(
                ElementId::HudIcon,
                UiRect {
                    x: pad,
                    y: (u.body_h - bat_sz) * 0.5,
                    w: bat_sz,
                    h: bat_sz,
                },
                GlyphKind::Battery,
                bat_col,
                RevealGroup::Chrome,
            );
            let clock_w = (u.body_w - 94. * f).max(32. * f);
            emit_compact_clock(b, 42. * f + clock_w * 0.5, u.body_h, f, &u.clock_text);
            let pct_col = if light {
                EMERALD_TEXT_LIGHT
            } else {
                EMERALD_TAG_DARK
            };
            b.text(
                ElementId::HudStatus,
                UiRect {
                    x: u.body_w - pad - 36. * f,
                    y: 0.,
                    w: 36. * f,
                    h: u.body_h,
                },
                format!("{}%", u.battery_pct),
                12. * f,
                600,
                pct_col,
                TextAlign::Right,
                false,
                RevealGroup::Chrome,
            );
        }
        Signal::Wave | Signal::Pause => {
            // Auto-Hug Compact Music: 14 pad + 22 cover (r=8) + 8 gap + label + 8 gap + 12 EQ + 14 pad
            let cover_sz = 22. * f;
            b.cover(
                ElementId::Cover,
                UiRect {
                    x: pad,
                    y: (u.body_h - cover_sz) * 0.5,
                    w: cover_sz,
                    h: cover_sz,
                },
                u.cover.clone(),
                u.accent,
                u.cover_seed,
                8. * f,
            );
            let lyric = signal.lyrics(u.playing)
                && u.lyrics_enabled
                && matches!(
                    u.lyrics_status,
                    lyric_status::SYNCED | lyric_status::SIMULATED
                )
                && !u.lyrics_line.trim().is_empty();
            let text = if lyric {
                u.lyrics_line.trim()
            } else if !u.playing {
                if u.indonesian {
                    "Dijeda"
                } else {
                    "Paused"
                }
            } else if !u.title.trim().is_empty() {
                u.title.trim()
            } else {
                "Audio"
            };
            let text_col = if !u.playing && !lyric {
                FG_SECONDARY
            } else {
                WHITE
            };
            let text_x = pad + cover_sz + 8. * f;
            let text_w = (u.body_w - 78. * f).max(20. * f);
            b.text(
                if lyric {
                    ElementId::CompactLyric
                } else {
                    ElementId::TrackTitle
                },
                UiRect {
                    x: text_x,
                    y: 0.,
                    w: text_w,
                    h: u.body_h,
                },
                text,
                12. * f,
                if lyric || !u.playing { 500 } else { 600 },
                text_col,
                TextAlign::Left,
                false,
                RevealGroup::Shared,
            );
            waveform(
                b,
                u,
                u.body_w - pad - 6. * f,
                u.body_h * 0.5,
                f,
                1.0,
                signal == Signal::Wave,
            );
        }
    }
}
fn waveform_bar_color(u: &UiState, playing: bool) -> super::d2d::Rgba {
    use crate::core::color::{contrast_ratio, SURFACE_BLACK};
    use crate::core::model::Rgb;

    let light = u.skin.is_light();
    let fallback = if light { ICE_CYAN_LIGHT } else { ICE_CYAN };
    let (r, g, b) = u.cover_accent;
    let rgb = if r == 0 && g == 0 && b == 0 {
        return if playing {
            fallback
        } else if light {
            (100, 116, 139, 170)
        } else {
            (148, 163, 184, 150)
        };
    } else {
        Rgb { r, g, b }
    };

    let resolved = if light {
        let surface_light = Rgb {
            r: 245,
            g: 245,
            b: 247,
        };
        let mut c = rgb;
        for _ in 0..8 {
            if contrast_ratio(c, surface_light) >= 3.0 {
                break;
            }
            c.r = (c.r as i32 - 18).max(0) as u8;
            c.g = (c.g as i32 - 18).max(0) as u8;
            c.b = (c.b as i32 - 18).max(0) as u8;
        }
        if contrast_ratio(c, surface_light) >= 3.0 {
            (c.r, c.g, c.b)
        } else {
            (fallback.0, fallback.1, fallback.2)
        }
    } else if contrast_ratio(rgb, SURFACE_BLACK) >= 3.0 {
        (rgb.r, rgb.g, rgb.b)
    } else {
        let mut c = rgb;
        for _ in 0..8 {
            if contrast_ratio(c, SURFACE_BLACK) >= 3.0 {
                break;
            }
            c.r = (c.r as i32 + 16).min(255) as u8;
            c.g = (c.g as i32 + 16).min(255) as u8;
            c.b = (c.b as i32 + 16).min(255) as u8;
        }
        if contrast_ratio(c, SURFACE_BLACK) >= 3.0 {
            (c.r, c.g, c.b)
        } else {
            (fallback.0, fallback.1, fallback.2)
        }
    };

    let alpha = if playing {
        255
    } else if light {
        170
    } else {
        150
    };
    (resolved.0, resolved.1, resolved.2, alpha)
}

fn waveform(
    b: &mut SceneBuilder,
    u: &UiState,
    cx: f32,
    cy: f32,
    f: f32,
    scale: f32,
    playing: bool,
) {
    // Dynamic 3-bar EQ tinted by the track's dominant cover accent (dimmed when paused).
    let s = f * scale;
    let bar_w = 2.4 * s;
    let bar_gap = 2.4 * s;
    let heights = if playing {
        [9., 14., 10.]
    } else {
        [4., 6., 4.]
    };
    let bar_col = waveform_bar_color(u, playing);
    let total_w = 3.0 * bar_w + 2.0 * bar_gap;
    let base_x = cx - total_w * 0.5;
    for (i, height) in heights.iter().enumerate() {
        let bh = height * s;
        if bh == 0. {
            continue;
        }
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
    use super::d2d::Rgba;
    use crate::core::layout::HitZone;
    const POSITIVE: Rgba = (53, 204, 128, 255); // #35cc80
    const NEGATIVE: Rgba = (255, 101, 93, 255); // #ff655d
    const BT_BLUE: Rgba = (65, 159, 255, 255); // #419fff
    const CALL_ACCEPT: Rgba = (40, 201, 101, 255);
    const CALL_ACCEPT_HOVER: Rgba = (33, 182, 93, 255); // #21b65d
    const CALL_DECLINE: Rgba = (255, 69, 66, 255); // #ff4542
    const CALL_DECLINE_HOVER: Rgba = (232, 56, 53, 255);
    let cell = GlyphKind::Cell(
        hud.value_pct.clamp(0, 100) as u8,
        hud.kind == HudKind::Charging,
    );
    let light = matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    );
    if matches!(
        hud.kind,
        HudKind::PowerSaver
            | HudKind::Charging
            | HudKind::BatteryWarning
            | HudKind::CallEnded
            | HudKind::IncomingCall
            | HudKind::ConnectedCall
    ) {
        if hud.kind == HudKind::IncomingCall {
            let label = u.caller.clone().unwrap_or_default();
            let initial = label
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "?".into());
            let inset = w - (u.layout.done_actions[1].x + u.layout.done_actions[1].w) / f;
            let avatar = rect(inset, 14., 38., 38.);
            b.gradient_tile(
                HudAvatar,
                avatar,
                (178, 163, 217, 255),
                (98, 81, 146, 255),
                19. * f,
                None,
                Chrome,
            );
            b.text(
                HudAvatarContent,
                avatar,
                initial,
                18. * f,
                550,
                WHITE,
                TextAlign::Center,
                false,
                Chrome,
            );
            let start = inset + 48.;
            let text_w = (u.layout.done_actions[0].x / f - start - 12.).max(1.);
            for (i, r) in u.layout.done_actions.iter().copied().enumerate() {
                let hovered = u.hovered_zone == HitZone::Call(i == 1);
                let fill = match (i == 1, hovered) {
                    (false, false) => CALL_DECLINE,
                    (false, true) => CALL_DECLINE_HOVER,
                    (true, false) => CALL_ACCEPT,
                    (true, true) => CALL_ACCEPT_HOVER,
                };
                b.pill(DoneAction(i as u8), r, fill, 18. * f, None, Controls);
                b.glyph(
                    DoneLabel(i as u8),
                    centered(r, 19. * f),
                    if i == 0 {
                        GlyphKind::Decline
                    } else {
                        GlyphKind::Handset
                    },
                    WHITE,
                    Controls,
                );
            }
            if let Some(detail) = &u.hud_detail {
                b.text(
                    HudDetail,
                    rect(start, h / 2. + 2.5, text_w, 16.),
                    detail,
                    12. * f,
                    550,
                    FG_SECONDARY,
                    TextAlign::Left,
                    false,
                    Primary,
                );
                b.text(
                    HudValue,
                    rect(start, h / 2. - 18.5, text_w, 20.),
                    label,
                    15. * f,
                    625,
                    WHITE,
                    TextAlign::Left,
                    false,
                    Primary,
                );
                b.track_last(-0.02);
            } else {
                b.text(
                    HudValue,
                    rect(start, 0., text_w, h),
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
        if hud.kind == HudKind::ConnectedCall {
            let caller = u.caller.clone().unwrap_or_default();
            let text = if id {
                format!("Terhubung · {caller}")
            } else {
                format!("Connected · {caller}")
            };
            b.pill(
                HudAvatar,
                rect(23., (h - 27.) / 2., 27., 27.),
                (39, 185, 101, 255), // #27b965
                13.5 * f,
                None,
                Chrome,
            );
            b.glyph(
                HudAvatarContent,
                rect(28., (h - 17.) / 2., 17., 17.),
                GlyphKind::Handset,
                WHITE,
                Chrome,
            );
            b.text(
                HudValue,
                rect(60., 0., w - 79., h),
                text,
                14. * f,
                550,
                WHITE,
                TextAlign::Left,
                false,
                Primary,
            );
            return;
        }
        if matches!(hud.kind, HudKind::BatteryWarning | HudKind::Charging) {
            let pct = format!("{}%", hud.value_pct);
            let pct_w = crate::shell::geometry::measure_line(&pct, 19.).unwrap_or(46.);
            b.glyph(HudIcon, rect(23., 13., 26., 18.), cell, WHITE, Chrome);
            b.text(
                HudDetail,
                rect(59., 0., w - 84. - pct_w, h),
                if hud.kind == HudKind::Charging {
                    crate::shell::geometry::status_label(hud.kind, on, id)
                } else if id {
                    "Baterai lemah"
                } else {
                    "Low battery"
                },
                14. * f,
                550,
                WHITE,
                TextAlign::Left,
                false,
                Primary,
            );
            b.text(
                HudStatus,
                rect(w - 27. - pct_w, 0., pct_w + 4., h),
                pct,
                19. * f,
                600,
                WHITE,
                TextAlign::Right,
                false,
                Primary,
            );
            return;
        }
        let (label, glyph, tint) = if hud.kind == HudKind::CallEnded {
            (
                crate::shell::geometry::status_label(hud.kind, on, id),
                GlyphKind::Handset,
                NEGATIVE,
            )
        } else {
            // HudKind::PowerSaver -> green check + "Hemat daya aktif"
            (
                crate::shell::geometry::status_label(hud.kind, on, id),
                GlyphKind::Check,
                POSITIVE,
            )
        };
        b.glyph(
            HudIcon,
            rect(23., (h - 22.) / 2., 26., 22.),
            glyph,
            tint,
            Chrome,
        );
        b.text(
            HudValue,
            rect(59., 0., w - 78., h),
            label,
            14. * f,
            550,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        return;
    }
    if hud.kind == HudKind::LowBattery {
        let pct = hud.value_pct;
        let percentage = format!("{pct}%");
        let pct_width = crate::shell::geometry::measure_line(&percentage, 16.).unwrap_or(38.);
        b.glyph(HudIcon, rect(23., 13., 26., 18.), cell, NEGATIVE, Chrome);
        b.text(
            HudValue,
            rect(57., 11., w - 84. - pct_width, 22.),
            if id { "Baterai lemah" } else { "Low battery" },
            15. * f,
            625,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.track_last(-0.02);
        b.text(
            HudStatus,
            rect(w - 27. - pct_width, 11., pct_width + 4., 22.),
            percentage,
            16. * f,
            600,
            NEGATIVE,
            TextAlign::Right,
            false,
            Primary,
        );
        return;
    }
    if hud.kind == HudKind::PomodoroDone {
        // Gogo v2 HUD Fokus Selesai (256 x 84): Gogo mascot left (16,11,32x32),
        // title + right-aligned session label + subtitle + Lewati subtle #181C26 pill + prominent white pill.
        let mins = u.timer_minutes.max(1) as u32;
        let break_m = u.break_minutes.max(1);
        let sess = u.sessions_done.clamp(1, 4);
        let session_label = if id {
            format!("Sesi {sess}/4")
        } else {
            format!("Session {sess}/4")
        };
        let (title, detail, skip_label, primary_label): (String, String, String, String) =
            match (id, u.break_mode) {
                (true, false) => (
                    "Fokus selesai".into(),
                    format!("{mins} menit tercatat"),
                    "Lewati".into(),
                    format!("Istirahat {break_m}m"),
                ),
                (false, false) => (
                    "Focus complete".into(),
                    format!("{mins} min logged"),
                    "Skip".into(),
                    format!("Break {break_m}m"),
                ),
                (true, true) => (
                    "Istirahat selesai".into(),
                    "Siap lanjut fokus".into(),
                    "Nanti".into(),
                    "Mulai fokus".into(),
                ),
                (false, true) => (
                    "Break complete".into(),
                    "Ready to focus".into(),
                    "Later".into(),
                    "Start focus".into(),
                ),
            };
        b.glyph(
            ElementId::GogoMascot,
            rect(16., 11., 32., 32.),
            GlyphKind::GogoMascot,
            WHITE,
            Chrome,
        );
        b.text(
            HudValue,
            rect(58., 10., 122., 20.),
            title,
            14. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.text(
            HudStatus,
            rect(180., 12., 60., 16.),
            session_label,
            11. * f,
            400,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            Primary,
        );
        b.text(
            HudDetail,
            rect(58., 29., 182., 16.),
            detail,
            11. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        for (i, text) in [skip_label.as_str(), primary_label.as_str()]
            .into_iter()
            .enumerate()
        {
            let hit = u.layout.done_actions[i];
            let visual_h = 24. * f;
            let r = UiRect {
                x: hit.x,
                y: hit.y + (hit.h - visual_h) * 0.5,
                w: hit.w,
                h: visual_h,
            };
            let hovered = (i == 0 && u.hovered_zone == HitZone::PomodoroDismiss)
                || (i == 1 && u.hovered_zone == HitZone::PomodoroContinue);
            let pill_fill = if i == 0 {
                if light {
                    if hovered {
                        (203, 213, 225, 255)
                    } else {
                        (226, 232, 240, 255)
                    }
                } else if hovered {
                    (36, 42, 56, 255)
                } else {
                    SURFACE_CONTROL
                }
            } else if light {
                INK_DARK
            } else {
                WHITE
            };
            let text_col = if i == 0 {
                if light {
                    (51, 65, 85, 255)
                } else if hovered {
                    WHITE
                } else {
                    FG_MUTED
                }
            } else if light {
                WHITE
            } else {
                SHELL_BLACK
            };
            b.pill(DoneAction(i as u8), r, pill_fill, 12. * f, None, Controls);
            b.text(
                DoneLabel(i as u8),
                r,
                text,
                11. * f,
                if i == 1 { 600 } else { 500 },
                text_col,
                TextAlign::Center,
                false,
                Controls,
            );
        }
        return;
    }
    if matches!(hud.kind, HudKind::MicMute | HudKind::CapsLock) {
        let mic = hud.kind == HudKind::MicMute;
        let icon_col = if mic {
            if on {
                NEGATIVE
            } else {
                POSITIVE
            }
        } else if on {
            POSITIVE
        } else {
            FG_SECONDARY
        };
        b.glyph(
            HudIcon,
            rect(23., (h - 22.) / 2., 26., 22.),
            if mic {
                GlyphKind::Mic(on)
            } else {
                GlyphKind::Caps
            },
            icon_col,
            Chrome,
        );
        b.text(
            HudStatus,
            rect(59., 0., w - 78., h),
            crate::shell::geometry::status_label(hud.kind, on, id),
            14. * f,
            550,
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
            rect(23., (h - 22.) / 2., 26., 22.),
            GlyphKind::Device,
            BT_BLUE,
            Chrome,
        );
        b.text(
            HudValue,
            rect(59., 9., w - 78., 19.),
            &p.name,
            14. * f,
            550,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        let sub = match (id, p.battery) {
            (true, Some(v)) => format!("Terhubung · {v}%"),
            (false, Some(v)) => format!("Connected · {v}%"),
            (true, None) => "Terhubung".into(),
            (false, None) => "Connected".into(),
        };
        b.text(
            HudStatus,
            rect(59., 29., w - 78., 16.),
            sub,
            12. * f,
            550,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        return;
    }
    // Gogo v2 Volume / Mute / Brightness Compact HUD: speaker/sun icon + 104px linear slider + XX%
    let kind_glyph = match hud.kind {
        HudKind::Mute => GlyphKind::SpeakerMuted,
        HudKind::Brightness => GlyphKind::Sun,
        _ => GlyphKind::Speaker,
    };
    let icon_sz = 18.0 * f;
    let gap = 8.0 * f;
    let pct_w = 34.0 * f;
    let track_w =
        (104.0 * f).min((u.body_w - 28.0 * f - icon_sz - pct_w - gap * 2.0).max(52.0 * f));
    let total_w = icon_sz + gap + track_w + gap + pct_w;
    let start_x = (u.body_w - total_w) * 0.5;
    let cy = u.body_h * 0.5;
    b.glyph(
        ElementId::HudIcon,
        UiRect {
            x: start_x,
            y: cy - icon_sz * 0.5,
            w: icon_sz,
            h: icon_sz,
        },
        kind_glyph,
        if hud.kind == HudKind::Mute {
            FG_SECONDARY
        } else {
            WHITE
        },
        RevealGroup::Chrome,
    );
    let track_x = start_x + icon_sz + gap;
    let track_h = 4.0 * f;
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
            WHITE,
            track_h * 0.5,
            None,
            RevealGroup::Primary,
        );
    }
    b.text(
        ElementId::HudPct,
        UiRect {
            x: track_x + track_w + gap,
            y: 0.,
            w: pct_w,
            h: u.body_h,
        },
        format!("{}%", hud.value_pct.clamp(0, 100)),
        11. * f,
        600,
        FG_MUTED,
        TextAlign::Right,
        false,
        RevealGroup::Primary,
    );
}

fn widget_icon(kind: i32) -> GlyphKind {
    match kind {
        0 => GlyphKind::PickerMusic,
        1 => GlyphKind::PickerFocus,
        2 => GlyphKind::Calendar,
        n if n == crate::core::model::PanelMode::Notes as i32 => GlyphKind::PickerNotes,
        n if n == crate::core::model::PanelMode::ControlCenter as i32 => {
            GlyphKind::PickerControlCenter
        }
        _ => GlyphKind::Device,
    }
}

#[derive(Clone, Copy)]
struct WidgetPalette {
    primary: super::d2d::Rgba,
    secondary: super::d2d::Rgba,
    green: super::d2d::Rgba,
    compact_track_alpha: u8,
    picker_inactive: super::d2d::Rgba,
    picker_hover: super::d2d::Rgba,
    picker_active: super::d2d::Rgba,
    picker_active_border: Option<super::d2d::Rgba>,
    picker_focus_border: Option<super::d2d::Rgba>,
}

impl WidgetPalette {
    fn for_skin(light: bool) -> Self {
        if light {
            Self {
                primary: (25, 25, 31, 255),       // #19191F
                secondary: (94, 94, 102, 255),    // #5E5E66
                green: (18, 119, 75, 255),        // #12774B
                compact_track_alpha: 28,          // #19191F1C
                picker_inactive: (25, 25, 31, 8), // #19191F08
                picker_hover: (25, 25, 31, 14),
                picker_active: (255, 255, 255, 255),
                picker_active_border: Some((25, 25, 31, 24)), // #19191F18
                picker_focus_border: Some((25, 25, 31, 48)),
            }
        } else {
            Self {
                primary: (255, 255, 255, 255),   // #FFFFFF
                secondary: (154, 154, 162, 255), // #9A9AA2
                green: (48, 209, 88, 255),       // #30D158
                compact_track_alpha: 32,         // #FFFFFF20
                picker_inactive: (18, 18, 20, 255),
                picker_hover: (28, 28, 31, 255),
                picker_active: (41, 41, 45, 255),
                picker_active_border: Some((255, 255, 255, 36)), // #FFFFFF24
                picker_focus_border: Some((255, 255, 255, 64)),
            }
        }
    }
}
fn build_expanded_header(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let l = &u.layout;
    let f = l.ui_scale;
    let pin_hover = u.hovered_zone == HitZone::HeaderPin;
    let mode_hover = u.mode_grid_open && u.hovered_zone == HitZone::HeaderMode;
    let settings_hover = u.hovered_zone == HitZone::HeaderSettings;
    if pin_hover {
        b.pill(
            ElementId::HoverPill(0),
            l.header_pin,
            HOVER_SUBTLE,
            8. * f,
            None,
            RevealGroup::Shared,
        );
    }
    if u.mode_grid_open {
        b.pill_bw(
            ElementId::HeaderPinIcon,
            centered(l.header_pin, 4. * f),
            if u.pinned { LAGUNA_CYAN } else { (0, 0, 0, 0) },
            2. * f,
            Some(FG_SECONDARY),
            0.8,
            RevealGroup::Shared,
        );
    } else {
        b.push(
            ElementId::HeaderPinIcon,
            centered(l.header_pin, 14. * f),
            Ink::Glyph(
                GlyphKind::Lock(u.pinned),
                if u.pinned {
                    LAGUNA_CYAN
                } else if pin_hover {
                    WHITE
                } else {
                    FG_SECONDARY
                },
            ),
            if u.pinned || pin_hover { 1.0 } else { 0.80 },
            RevealGroup::Shared,
        );
    }
    if settings_hover {
        b.pill(
            ElementId::HoverPill(2),
            l.header_settings,
            HOVER_SUBTLE,
            8. * f,
            None,
            RevealGroup::Shared,
        );
    }
    b.push(
        ElementId::HeaderSettingsIcon,
        centered(
            l.header_settings,
            if u.mode_grid_open { 13. } else { 15. } * f,
        ),
        Ink::Glyph(
            if u.mode_grid_open {
                GlyphKind::Gear
            } else {
                GlyphKind::Settings
            },
            if settings_hover { WHITE } else { FG_SECONDARY },
        ),
        if settings_hover { 1.0 } else { 0.80 },
        RevealGroup::Shared,
    );
    if mode_hover && l.header_mode.w > 0. {
        b.pill(
            ElementId::HoverPill(1),
            l.header_mode,
            HOVER_SUBTLE,
            pill_radius(l.header_mode, f),
            None,
            RevealGroup::Shared,
        );
    }
    // Date & Time ONLY top-center ("Jum, 25 Des" #94A3B8 11 DIP + "19:56" #FFFFFF SemiBold 12 DIP)
    let mut clock = l.header_clock;
    let center_x = clock.x + clock.w * 0.5;
    let time = if let Some((date, time)) = u.clock_text.split_once("  ") {
        use crate::shell::geometry::measure_weighted;
        let date_width = measure_weighted(date, 11., 400).unwrap_or(60.).ceil() * f;
        let time_width = measure_weighted("00:00", 12., 600).unwrap_or(32.).ceil() * f;
        let bleed = 3. * f;
        let gap = 6. * f;
        let start = center_x - (date_width + gap + time_width) * 0.5;
        b.text(
            ElementId::HeaderDate,
            UiRect {
                x: start - bleed,
                y: clock.y,
                w: date_width + 2. * bleed,
                h: clock.h,
            },
            date,
            11. * f,
            400,
            if mode_hover || u.mode_grid_open {
                WHITE
            } else {
                FG_SECONDARY
            },
            TextAlign::Center,
            false,
            RevealGroup::Shared,
        );
        clock.w = time_width + 2. * bleed;
        clock.x = start + date_width + gap - bleed;
        time
    } else {
        &u.clock_text
    };
    b.text(
        ElementId::HeaderClock,
        clock,
        time,
        12. * f,
        600,
        WHITE,
        TextAlign::Center,
        false,
        RevealGroup::Shared,
    );
}

fn build_footer_switcher(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let l = &u.layout;
    let f = l.ui_scale;
    if u.mode_grid_open || l.footer_switcher[0].w <= 0.0 || l.footer_switcher[1].w <= 0.0 {
        return;
    }
    let visual_h = 20. * f;
    let visual_w = 26. * f;
    let visual_y = u.body_h - 26. * f; // 152 on 178-tall island
    let cx = u.body_w * 0.5;
    let visual_rects = [
        UiRect {
            x: cx - 27. * f,
            y: visual_y,
            w: visual_w,
            h: visual_h,
        },
        UiRect {
            x: cx + 1. * f,
            y: visual_y,
            w: visual_w,
            h: visual_h,
        },
    ];
    let active_idx = if u.active_tab == 1 { 1 } else { 0 };
    // Single shared gliding pill behind the active footer icon.
    b.pill(
        ElementId::FooterPill,
        visual_rects[active_idx],
        FOOTER_PILL_ACTIVE,
        10. * f,
        None,
        RevealGroup::Shared,
    );
    for (i, &r) in visual_rects.iter().enumerate() {
        let active = i == active_idx;
        let hovered = u.hovered_zone == HitZone::Footer(i);
        if !active && hovered {
            b.pill(
                ElementId::HoverPill(30 + i as u8),
                r,
                HOVER_SUBTLE,
                10. * f,
                None,
                RevealGroup::Shared,
            );
        }
        let icon_color = if active {
            WHITE
        } else if hovered {
            FG_MUTED
        } else {
            FG_SECONDARY
        };
        let glyph = if i == 0 {
            GlyphKind::MusicNote
        } else {
            GlyphKind::Clock
        };
        b.glyph(
            ElementId::FooterIcon(i as u8),
            centered(r, 12. * f),
            glyph,
            icon_color,
            RevealGroup::Chrome,
        );
    }
    // Background live dot: 3.2 DIP at top-right of the *inactive* icon when the other widget runs.
    let bg_live = if active_idx == 0 && u.timer_running {
        Some((
            1usize,
            if u.break_mode {
                EMERALD_BREAK
            } else {
                LAGUNA_CYAN
            },
        ))
    } else if active_idx == 1 && u.playing {
        Some((0usize, LAGUNA_CYAN))
    } else {
        None
    };
    if let Some((idx, dot_col)) = bg_live {
        let r = visual_rects[idx];
        let d = 3.2 * f;
        b.pill(
            ElementId::FooterLiveDot,
            UiRect {
                x: r.x + r.w - 6.8 * f,
                y: r.y + 3.0 * f,
                w: d,
                h: d,
            },
            dot_col,
            d * 0.5,
            None,
            RevealGroup::Chrome,
        );
    }
}
fn build_mode_grid(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let p = WidgetPalette::for_skin(u.skin.is_light());
    let fg = if u.skin.is_light() {
        p.primary
    } else {
        (250, 250, 250, 255)
    };
    for (i, item) in u.grid_items.iter().enumerate() {
        let idx = item.kind as u8;
        let r = item.rect;
        let hovered = u.hovered_zone.grid_cell_index() == i as i32;
        let (fill, border, bw) = if item.selected {
            (
                p.picker_active,
                if item.focused {
                    p.picker_focus_border
                } else {
                    p.picker_active_border
                },
                0.9,
            )
        } else if hovered {
            (
                p.picker_hover,
                if item.focused {
                    p.picker_focus_border
                } else {
                    None
                },
                1.0,
            )
        } else {
            (
                p.picker_inactive,
                if item.focused {
                    p.picker_focus_border
                } else {
                    None
                },
                1.0,
            )
        };
        b.pill_bw(
            ElementId::ModeGridTile(idx),
            r,
            fill,
            18. * f,
            border,
            bw,
            RevealGroup::Primary,
        );
        let icon_size = 22. * f;
        b.glyph(
            ElementId::ModeGridIcon(idx),
            UiRect {
                x: r.x + (r.w - icon_size) * 0.5,
                y: r.y + 17. * f,
                w: icon_size,
                h: icon_size,
            },
            widget_icon(item.kind),
            fg,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::ModeGridLabel(idx),
            UiRect {
                y: r.y + 51. * f,
                h: 20. * f,
                ..r
            },
            &item.name,
            13. * f,
            600,
            fg,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
    }
}
fn compact_app_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "App".into();
    }
    let no_ext = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    let short = no_ext
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .find(|part| !part.is_empty())
        .unwrap_or(no_ext);
    let mut chars = short.chars();
    let mut out = String::new();
    for _ in 0..8 {
        if let Some(c) = chars.next() {
            out.push(c);
        } else {
            break;
        }
    }
    out
}

fn build_expanded_music(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let f = u.layout.ui_scale;
    if !u.has_media {
        // Gogo v2 Empty Musik state (376 x 178): Gogo mascot left (38, 58, 46x46), title + subtitle right.
        let title = if u.indonesian {
            "Belum ada musik"
        } else {
            "No music yet"
        };
        let hint = if u.indonesian {
            "Putar lagu atau video di aplikasi apa pun di Windows."
        } else {
            "Play a song or video in any app on Windows."
        };
        b.glyph(
            ElementId::GogoMascot,
            UiRect {
                x: 38. * f,
                y: 58. * f,
                w: 46. * f,
                h: 46. * f,
            },
            GlyphKind::GogoMascot,
            WHITE,
            RevealGroup::Shared,
        );
        let text_x = 104. * f;
        let text_w = (u.body_w - 24. * f - text_x).max(120. * f);
        b.text(
            ElementId::NoMediaTitle,
            UiRect {
                x: text_x,
                y: 62. * f,
                w: text_w,
                h: 22. * f,
            },
            title,
            14. * f,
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
                y: 86. * f,
                w: text_w,
                h: 34. * f,
            },
            hint,
            11. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            true,
            RevealGroup::Primary,
        );
        return;
    }

    // Shared album cover (72x72, r=16)
    let cover_radius = if u.layout.cover_radius > 0.0 {
        u.layout.cover_radius
    } else {
        16.0 * f
    };
    b.cover(
        ElementId::Cover,
        u.layout.cover,
        u.cover.clone(),
        u.accent,
        u.cover_seed,
        cover_radius,
    );

    // Track title (16 DIP SemiBold #FFFFFF)
    let title_pad = 1.5 * f;
    b.text(
        ElementId::TrackTitle,
        UiRect {
            x: u.layout.title.x - title_pad,
            y: u.layout.title.y,
            w: u.layout.title.w + title_pad,
            h: u.layout.title.h,
        },
        &u.title,
        16. * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );

    // Multi-session pill ‹ {app} {idx}/{count} › right of Artist (truncate artist so zero overlap)
    let artist_y = 62. * f;
    let show_session_pill = u.multi_session && u.session_count > 1 && u.layout.session_prev.w > 0.;
    let artist_w = if show_session_pill {
        let pill_x = u.layout.session_prev.x;
        let pill_r = u.layout.session_next.x + u.layout.session_next.w;
        let pill_h = 18. * f;
        let pill_y = artist_y + (18. * f - pill_h) * 0.5;
        let pill_rect = UiRect {
            x: pill_x,
            y: pill_y,
            w: (pill_r - pill_x).max(60. * f),
            h: pill_h,
        };
        b.pill(
            ElementId::SessionPill,
            pill_rect,
            SURFACE_CONTROL,
            pill_h * 0.5,
            None,
            RevealGroup::Controls,
        );
        let prev_hover = u.hovered_zone == HitZone::SessionPrev;
        let next_hover = u.hovered_zone == HitZone::SessionNext;
        b.glyph(
            ElementId::SessionPrev,
            UiRect {
                x: pill_rect.x + 2. * f,
                y: pill_rect.y + (pill_rect.h - 10. * f) * 0.5,
                w: 10. * f,
                h: 10. * f,
            },
            GlyphKind::ChevronLeft,
            if prev_hover { WHITE } else { FG_MUTED },
            RevealGroup::Controls,
        );
        let app_label = compact_app_label(&u.source_app);
        let idx = u.session_index.max(1);
        let count = u.session_count.max(idx);
        b.text(
            ElementId::SessionLabel,
            UiRect {
                x: pill_rect.x + 12. * f,
                y: pill_rect.y,
                w: (pill_rect.w - 24. * f).max(24. * f),
                h: pill_rect.h,
            },
            format!("{app_label} {idx}/{count}"),
            11. * f,
            500,
            FG_MUTED,
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
        b.glyph(
            ElementId::SessionNext,
            UiRect {
                x: pill_rect.x + pill_rect.w - 12. * f,
                y: pill_rect.y + (pill_rect.h - 10. * f) * 0.5,
                w: 10. * f,
                h: 10. * f,
            },
            GlyphKind::ChevronRight,
            if next_hover { WHITE } else { FG_MUTED },
            RevealGroup::Controls,
        );
        (pill_x - 8. * f - u.layout.title.x).max(40. * f)
    } else {
        u.layout.title.w
    };

    // Artist (12 DIP Regular #94A3B8)
    b.text(
        ElementId::TrackArtist,
        UiRect {
            x: u.layout.title.x,
            y: artist_y,
            w: artist_w,
            h: 18.0 * f,
        },
        &u.artist,
        12. * f,
        400,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );

    // Right Lyrics column (554 x 178) — NO "Lirik di bilah" pill
    if u.is_music_lyrics_open() && u.layout.lyric_box.h > 10.0 {
        let lb = u.layout.lyric_box;
        if u.high_contrast {
            b.pill(
                ElementId::LyricsBoxBg,
                lb,
                CARD_BG_HC,
                10.0 * f,
                Some(BORDER_HC),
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
            let row = |line: &String| {
                if line.is_empty() {
                    " ".to_owned()
                } else {
                    line.clone()
                }
            };
            let prev_h = 20. * f;
            let active_h = (lb.h - prev_h * 2. - 8. * f).max(32. * f);
            let prev_y = lb.y;
            let active_y = prev_y + prev_h + 4. * f;
            let next_y = active_y + active_h + 4. * f;
            b.text(
                ElementId::LyricsPrev,
                UiRect {
                    x: lb.x,
                    y: prev_y,
                    w: lb.w,
                    h: prev_h,
                },
                row(&u.lyrics_prev_line),
                11. * f,
                400,
                FG_DIM,
                TextAlign::Left,
                false,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsActive,
                UiRect {
                    x: lb.x,
                    y: active_y,
                    w: lb.w,
                    h: active_h,
                },
                row(&u.lyrics_line),
                14. * f,
                600,
                WHITE,
                TextAlign::Left,
                true,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsNext,
                UiRect {
                    x: lb.x,
                    y: next_y,
                    w: lb.w,
                    h: prev_h,
                },
                row(&u.lyrics_next_line),
                11. * f,
                400,
                FG_DIM,
                TextAlign::Left,
                false,
                RevealGroup::Primary,
            );
        } else {
            let empty_title = if u.lyrics_status == lyric_status::LOADING {
                if u.indonesian {
                    "Mencari lirik..."
                } else {
                    "Finding lyrics..."
                }
            } else if u.indonesian {
                "Lirik tidak tersedia"
            } else {
                "Lyrics unavailable"
            };
            let empty_hint = match u.lyrics_status {
                lyric_status::LOADING => {
                    if u.indonesian {
                        "Memeriksa file .lrc lokal dan daring."
                    } else {
                        "Checking local .lrc files and online."
                    }
                }
                _ => {
                    if u.indonesian {
                        "Taruh file .lrc di folder Musik atau aktifkan lirik online di Settings."
                    } else {
                        "Place a .lrc file in Music or enable online lyrics in Settings."
                    }
                }
            };
            b.text(
                ElementId::LyricsEmptyTitle,
                UiRect {
                    x: lb.x,
                    y: lb.y + 18. * f,
                    w: lb.w,
                    h: 18. * f,
                },
                empty_title,
                12. * f,
                600,
                WHITE,
                TextAlign::Center,
                false,
                RevealGroup::Primary,
            );
            b.text(
                ElementId::LyricsEmptyHint,
                UiRect {
                    x: lb.x,
                    y: lb.y + 40. * f,
                    w: lb.w,
                    h: (lb.h - 42. * f).max(28. * f),
                },
                empty_hint,
                11. * f,
                400,
                FG_SECONDARY,
                TextAlign::Center,
                true,
                RevealGroup::Primary,
            );
        }
    }

    // Straight linear seek bar + elapsed/remaining tabular timestamps (ALWAYS visible even during inline volume)
    let st = u.layout.seek_track;
    let seek_hover = u.hovered_zone == HitZone::SeekBar;
    let track_h = if seek_hover { 4.5 } else { 3.0 } * f;
    let ty = st.y + (st.h - track_h) * 0.5;
    b.pill(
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
            SLIDER_TRACK
        },
        track_h * 0.5,
        None,
        RevealGroup::Controls,
    );
    let frac = if u.duration_sec > 0 {
        (u.position_sec as f32 / u.duration_sec as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fill_w = (st.w * frac).max(0.0);
    if fill_w > 0.5 || (u.playing && u.duration_sec > 0 && !u.is_scrubbing) {
        b.pill(
            ElementId::SeekFill,
            UiRect {
                x: st.x,
                y: ty,
                w: fill_w.max(track_h),
                h: track_h,
            },
            WHITE,
            track_h * 0.5,
            None,
            RevealGroup::Controls,
        );
    }
    if seek_hover && u.can_seek {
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
            RevealGroup::Controls,
        );
    }
    b.text(
        ElementId::TimeElapsed,
        UiRect {
            x: u.layout.time_elapsed_x,
            y: u.layout.time_y,
            w: u.layout.time_w,
            h: 15.0 * f,
        },
        format_media_time(u.position_sec),
        11. * f,
        400,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Controls,
    );
    let remain_text = format!(
        "−{}",
        format_media_time(u.duration_sec.saturating_sub(u.position_sec))
    );
    b.text(
        ElementId::TimeDuration,
        UiRect {
            x: u.layout.time_duration_x,
            y: u.layout.time_y,
            w: u.layout.time_w,
            h: 15.0 * f,
        },
        remain_text,
        11. * f,
        400,
        FG_SECONDARY,
        TextAlign::Right,
        false,
        RevealGroup::Controls,
    );

    // Inline Volume morph replaces the bottom controls row in-place (seek bar stays untouched!)
    if u.music_volume_open {
        let mute_r = u.layout.music_vol_mute;
        let mute_hover = u.hovered_zone == HitZone::DeviceMute;
        if mute_hover {
            b.pill(
                ElementId::HoverPill(16),
                mute_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.glyph(
            ElementId::MusicVolMuteIcon,
            centered(mute_r, 16. * f),
            if u.muted {
                GlyphKind::SpeakerMuted
            } else {
                GlyphKind::Speaker
            },
            if u.muted { FG_SECONDARY } else { WHITE },
            RevealGroup::Controls,
        );

        let vt = u.layout.music_vol_track;
        let vol_hover = u.hovered_zone == HitZone::MusicVolumeTrack;
        let v_h = if vol_hover { 5.0 } else { 3.5 } * f;
        let v_y = vt.y + (vt.h - v_h) * 0.5;
        b.pill(
            ElementId::MusicVolTrack,
            UiRect {
                x: vt.x,
                y: v_y,
                w: vt.w,
                h: v_h,
            },
            if u.high_contrast {
                TRACK_BG_HC
            } else {
                SLIDER_TRACK
            },
            v_h * 0.5,
            None,
            RevealGroup::Controls,
        );
        let vfrac = if u.muted {
            0.0
        } else {
            (u.volume_pct.clamp(0, 100) as f32) / 100.0
        };
        let vfill_w = (vt.w * vfrac).max(0.0);
        if vfill_w > 0.5 {
            b.pill(
                ElementId::MusicVolFill,
                UiRect {
                    x: vt.x,
                    y: v_y,
                    w: vfill_w.max(v_h),
                    h: v_h,
                },
                WHITE,
                v_h * 0.5,
                None,
                RevealGroup::Controls,
            );
        }
        if vol_hover {
            let thumb_sz = 9.0 * f;
            b.pill(
                ElementId::MusicVolThumb,
                UiRect {
                    x: vt.x + vfill_w - thumb_sz * 0.5,
                    y: v_y + v_h * 0.5 - thumb_sz * 0.5,
                    w: thumb_sz,
                    h: thumb_sz,
                },
                WHITE,
                thumb_sz * 0.5,
                None,
                RevealGroup::Controls,
            );
        }
        let close_r = u.layout.music_vol_close;
        let pct_x = vt.x + vt.w + 6. * f;
        let pct_w = (close_r.x - 4. * f - pct_x).max(28. * f);
        b.text(
            ElementId::MusicVolPct,
            UiRect {
                x: pct_x,
                y: close_r.y,
                w: pct_w,
                h: close_r.h,
            },
            format!("{}%", u.volume_pct.clamp(0, 100)),
            11. * f,
            500,
            FG_MUTED,
            TextAlign::Right,
            false,
            RevealGroup::Controls,
        );
        let close_hover = u.hovered_zone == HitZone::MusicVolumeClose;
        if close_hover {
            b.pill(
                ElementId::HoverPill(15),
                close_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.glyph(
            ElementId::MusicVolClose,
            centered(close_r, 12. * f),
            GlyphKind::Close,
            if close_hover { WHITE } else { FG_SECONDARY },
            RevealGroup::Controls,
        );
    } else {
        transport(b, u);
    }
}
fn transport(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let f = u.layout.ui_scale;
    let buttons = [
        (
            0,
            u.layout.lyric_btn,
            GlyphKind::Lyrics,
            1.,
            HitZone::MusicLyric,
        ),
        (
            1,
            u.layout.prev_btn,
            GlyphKind::Prev,
            if u.can_prev { 1. } else { 0.42 },
            HitZone::Prev,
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
            HitZone::PlayPause,
        ),
        (
            3,
            u.layout.next_btn,
            GlyphKind::Next,
            if u.can_next { 1. } else { 0.42 },
            HitZone::Next,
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
            HitZone::MusicVolume,
        ),
    ];
    for (idx, rect, glyph, op, zone) in buttons {
        let lyric_active = idx == 0 && u.lyrics_enabled;
        let vol_active = idx == 4 && u.music_volume_open;
        let hovered = u.hovered_zone == zone;
        if hovered {
            b.pill(
                ElementId::HoverPill(10 + idx),
                rect,
                HOVER_SUBTLE,
                pill_radius(rect, f),
                None,
                RevealGroup::Shared,
            );
        }
        let fg = if lyric_active {
            LAGUNA_CYAN
        } else if vol_active || hovered {
            WHITE
        } else if idx == 0 || idx == 4 {
            FG_SECONDARY
        } else {
            WHITE
        };
        b.push(
            ElementId::PlaybackBtnIcon(idx),
            centered(
                rect,
                if idx == 2 {
                    22. * f
                } else if idx == 0 || idx == 4 {
                    16. * f
                } else {
                    18. * f
                },
            ),
            Ink::Glyph(glyph, fg),
            op,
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

/// Mockup buttons use a 20 DIP pill radius clamped to half the button's smallest side.
fn pill_radius(rect: UiRect, ui_scale: f32) -> f32 {
    (20. * ui_scale).min(rect.w * 0.5).min(rect.h * 0.5)
}
fn format_daily_focus(minutes: u32, indonesian: bool) -> String {
    if indonesian {
        if minutes >= 60 {
            let h = minutes / 60;
            let m = minutes % 60;
            if m == 0 {
                format!("Hari ini {h} j")
            } else {
                format!("Hari ini {h} j {m} m")
            }
        } else {
            format!("Hari ini {minutes} mnt")
        }
    } else if minutes >= 60 {
        let h = minutes / 60;
        let m = minutes % 60;
        if m == 0 {
            format!("Today {h}h")
        } else {
            format!("Today {h}h {m}m")
        }
    } else {
        format!("Today {minutes} min")
    }
}
fn build_expanded_time(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let f = u.layout.ui_scale;
    let light = u.skin.is_light();
    let is_break = u.break_mode;
    let is_running = u.timer_running && !is_break;
    let configured_ms = (u.timer_minutes.max(1) as u64) * 60_000;
    let is_paused = !is_break
        && !is_running
        && ((u.timer_remaining_ms > 0 && u.timer_remaining_ms < configured_ms)
            || (u.layout.presets[0].w <= 0. && u.layout.timer_reset.w > 0.));

    let margin = 24. * f;
    let right = (u.body_w - margin).max(160. * f);
    let inner_w = (right - margin).max(60. * f);
    let active_idx = (u.sessions_done as usize) % 4;
    let completed_cycle = if u.sessions_done > 0 && u.sessions_done.is_multiple_of(4) {
        4
    } else {
        active_idx
    };
    let pip_upcoming = if light {
        PIP_UPCOMING_LIGHT
    } else {
        PIP_UPCOMING
    };
    let cyan_dot = if light { ICE_CYAN_LIGHT } else { LAGUNA_CYAN };
    let emit_pips = |b: &mut SceneBuilder, start_x: f32, y: f32, mode: u8| {
        // 4 micro-dot session pips (5x5, gap=4, total 32 DIP wide).
        // mode: 0 = running, 1 = paused, 2 = ready/break
        for i in 0..4usize {
            let color = match mode {
                0 => {
                    if i < active_idx {
                        LAGUNA_BLUE
                    } else if i == active_idx {
                        cyan_dot
                    } else {
                        pip_upcoming
                    }
                }
                1 => {
                    if i <= active_idx {
                        SLATE_PAUSED_BAR
                    } else {
                        pip_upcoming
                    }
                }
                _ => {
                    if i < completed_cycle {
                        LAGUNA_BLUE
                    } else {
                        pip_upcoming
                    }
                }
            };
            b.pill(
                ElementId::TimeSessionPip(i as u8),
                UiRect {
                    x: start_x + (i as f32) * 9. * f,
                    y,
                    w: 5. * f,
                    h: 5. * f,
                },
                color,
                2.5 * f,
                None,
                RevealGroup::Primary,
            );
        }
    };

    let disp_r = if u.layout.timer_display.w > 1.0 {
        u.layout.timer_display
    } else {
        UiRect {
            x: margin,
            y: 62. * f,
            w: 88. * f,
            h: 40. * f,
        }
    };
    let toggle_r = if u.layout.timer_toggle.w > 1.0 {
        u.layout.timer_toggle
    } else {
        UiRect {
            x: right - 40. * f,
            y: 62. * f,
            w: 40. * f,
            h: 40. * f,
        }
    };
    let track_r = if u.layout.timer_progress_track.w > 1.0 {
        u.layout.timer_progress_track
    } else {
        UiRect {
            x: margin,
            y: 118. * f,
            w: inner_w,
            h: 4. * f,
        }
    };
    let elapsed_frac = if configured_ms > 0 {
        (1.0 - (u.timer_remaining_ms.min(configured_ms) as f32 / configured_ms as f32))
            .clamp(0.0, 1.0)
    } else {
        0.0
    };
    let emit_progress = |b: &mut SceneBuilder, fill_color: super::d2d::Rgba| {
        b.pill(
            ElementId::TimeProgressTrack,
            track_r,
            DIVIDER_SUBTLE,
            track_r.h * 0.5,
            None,
            RevealGroup::Primary,
        );
        let fill_w = (track_r.w * elapsed_frac).max(if u.timer_running { 1.0 * f } else { 0.0 });
        if fill_w > 0.1 {
            b.pill(
                ElementId::TimeProgressFill,
                UiRect {
                    x: track_r.x,
                    y: track_r.y,
                    w: fill_w,
                    h: track_r.h,
                },
                fill_color,
                track_r.h * 0.5,
                None,
                RevealGroup::Primary,
            );
        }
    };
    let emit_toggle_icon = |b: &mut SceneBuilder, glyph: GlyphKind, color: super::d2d::Rgba| {
        let icon_s = match glyph {
            GlyphKind::Pause => 19. * f, // bars render at ~3.3 x 13 DIP
            _ => 16. * f,
        };
        let mut r = centered(toggle_r, icon_s);
        if matches!(glyph, GlyphKind::Play) {
            r.x += 1.0 * f; // optical center for play triangle
        }
        b.glyph(
            ElementId::TimeToggleIcon,
            r,
            glyph,
            color,
            RevealGroup::Controls,
        );
    };
    let emit_meta = |b: &mut SceneBuilder, left: String, right_txt: String| {
        let meta_y = 128. * f;
        let meta_h = 16. * f;
        b.text(
            ElementId::TimeMetaLeft,
            UiRect {
                x: margin,
                y: meta_y,
                w: (inner_w - 104. * f).max(60. * f),
                h: meta_h,
            },
            left,
            11. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        if !right_txt.is_empty() {
            b.text(
                ElementId::TimeMetaRight,
                UiRect {
                    x: right - 100. * f,
                    y: meta_y,
                    w: 100. * f,
                    h: meta_h,
                },
                right_txt,
                11. * f,
                400,
                FG_SECONDARY,
                TextAlign::Right,
                false,
                RevealGroup::Primary,
            );
        }
    };

    let pips_right_x = right - 32. * f;
    let pips_y = 50. * f;

    if is_break {
        // Break: emerald dot + clean 1-word "Istirahat"/"Break", top-right 4 session pips,
        // white timer, bare "Lewati"/"Skip", 40x40 emerald circle, linear bar + meta.
        b.pill(
            ElementId::TimeStatusDot,
            UiRect {
                x: margin,
                y: 49. * f,
                w: 6. * f,
                h: 6. * f,
            },
            if light {
                EMERALD_TEXT_LIGHT
            } else {
                EMERALD_BREAK
            },
            3. * f,
            None,
            RevealGroup::Primary,
        );
        let status = if u.indonesian { "Istirahat" } else { "Break" };
        b.text(
            ElementId::TimeStatusText,
            UiRect {
                x: margin + 12. * f,
                y: 44. * f,
                w: (inner_w - 52. * f).max(80. * f),
                h: 16. * f,
            },
            status,
            12. * f,
            400,
            EMERALD_TAG_DARK,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        emit_pips(b, pips_right_x, pips_y, 2);
        b.text(
            ElementId::TimeMainDisplay,
            disp_r,
            &u.timer_text,
            34. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        let skip_base = if u.layout.break_skip.w > 1.0 {
            u.layout.break_skip
        } else {
            UiRect {
                x: right - 108. * f,
                y: 68. * f,
                w: 56. * f,
                h: 28. * f,
            }
        };
        let skip_label = if u.indonesian { "Lewati" } else { "Skip" };
        let skip_label_w = crate::shell::geometry::measure_weighted(skip_label, 12.0, 500)
            .unwrap_or(if u.indonesian { 38.0 } else { 28.0 })
            .ceil();
        let skip_pill_w = ((skip_label_w + 16.0) * f).max(48.0 * f).min(skip_base.w);
        let skip_r = UiRect {
            x: skip_base.x + skip_base.w - skip_pill_w,
            y: skip_base.y,
            w: skip_pill_w,
            h: skip_base.h,
        };
        let skip_hover = u.hovered_zone == HitZone::BreakSkip;
        if skip_hover {
            b.pill(
                ElementId::HoverPill(24),
                skip_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.text(
            ElementId::BreakSkip,
            skip_r,
            skip_label,
            12. * f,
            500,
            if skip_hover { WHITE } else { FG_MUTED },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
        b.pill(
            ElementId::TimeToggleBg,
            toggle_r,
            EMERALD_BREAK,
            toggle_r.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        emit_toggle_icon(
            b,
            if u.timer_running {
                GlyphKind::Pause
            } else {
                GlyphKind::Play
            },
            SHELL_BLACK,
        );
        emit_progress(
            b,
            if light {
                EMERALD_TEXT_LIGHT
            } else {
                EMERALD_BREAK
            },
        );
        let break_min = if u.break_minutes > 0 {
            u.break_minutes
        } else {
            u.timer_minutes.max(1) as u32
        };
        let left_meta = if u.indonesian {
            format!("{break_min} menit")
        } else {
            format!("{break_min} min")
        };
        let right_meta = if u.focus_end_time.is_empty() {
            String::new()
        } else if u.indonesian {
            format!("Selesai {}", u.focus_end_time)
        } else {
            format!("Ends {}", u.focus_end_time)
        };
        emit_meta(b, left_meta, right_meta);
        return;
    }

    if is_running {
        // Running: cyan dot + clean 1-word "Fokus"/"Focus", top-right 4 session pips,
        // white timer, bare "+5m", bare reset, 40x40 Laguna Blue Pause, linear bar + meta.
        b.pill(
            ElementId::TimeStatusDot,
            UiRect {
                x: margin,
                y: 49. * f,
                w: 6. * f,
                h: 6. * f,
            },
            cyan_dot,
            3. * f,
            None,
            RevealGroup::Primary,
        );
        let status = if u.indonesian { "Fokus" } else { "Focus" };
        b.text(
            ElementId::TimeStatusText,
            UiRect {
                x: margin + 12. * f,
                y: 44. * f,
                w: (inner_w - 52. * f).max(80. * f),
                h: 16. * f,
            },
            status,
            12. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        emit_pips(b, pips_right_x, pips_y, 0);
        b.text(
            ElementId::TimeMainDisplay,
            disp_r,
            &u.timer_text,
            34. * f,
            600,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        let plus5_r = if u.layout.timer_plus5.w > 1.0 {
            u.layout.timer_plus5
        } else {
            UiRect {
                x: right - 128. * f,
                y: 68. * f,
                w: 40. * f,
                h: 28. * f,
            }
        };
        let plus5_hover = u.hovered_zone == HitZone::TimerExtend;
        if plus5_hover {
            b.pill(
                ElementId::HoverPill(21),
                plus5_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.text(
            ElementId::TimeExtend,
            plus5_r,
            "+5m",
            12. * f,
            500,
            if plus5_hover { WHITE } else { FG_SECONDARY },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
        let reset_r = if u.layout.timer_reset.w > 1.0 {
            u.layout.timer_reset
        } else {
            UiRect {
                x: right - 80. * f,
                y: 68. * f,
                w: 28. * f,
                h: 28. * f,
            }
        };
        let reset_hover = u.hovered_zone == HitZone::TimerReset;
        if reset_hover {
            b.pill(
                ElementId::HoverPill(20),
                reset_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.glyph(
            ElementId::ResetIcon,
            centered(reset_r, 15. * f),
            GlyphKind::Reset,
            if reset_hover { WHITE } else { FG_SECONDARY },
            RevealGroup::Controls,
        );
        b.pill(
            ElementId::TimeToggleBg,
            toggle_r,
            LAGUNA_BLUE,
            toggle_r.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        emit_toggle_icon(b, GlyphKind::Pause, WHITE);
        emit_progress(b, LAGUNA_BLUE);
        let left_meta = if u.indonesian {
            format!("{} menit", u.timer_minutes.max(1))
        } else {
            format!("{} min", u.timer_minutes.max(1))
        };
        let right_meta = if u.focus_end_time.is_empty() {
            String::new()
        } else if u.indonesian {
            format!("Selesai {}", u.focus_end_time)
        } else {
            format!("Ends {}", u.focus_end_time)
        };
        emit_meta(b, left_meta, right_meta);
        return;
    }

    if is_paused {
        // Paused: slate dot + clean 1-word "Dijeda"/"Paused", dimmed top-right 4 session pips,
        // #CBD5E1 timer, bare reset, 40x40 white (dark on light) Resume, slate bar + meta.
        let mins = u.timer_remaining_ms.div_ceil(60_000).max(1);
        b.pill(
            ElementId::TimeStatusDot,
            UiRect {
                x: margin,
                y: 49. * f,
                w: 6. * f,
                h: 6. * f,
            },
            FG_DIM,
            3. * f,
            None,
            RevealGroup::Primary,
        );
        let status = if u.indonesian { "Dijeda" } else { "Paused" };
        b.text(
            ElementId::TimeStatusText,
            UiRect {
                x: margin + 12. * f,
                y: 44. * f,
                w: (inner_w - 52. * f).max(80. * f),
                h: 16. * f,
            },
            status,
            12. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        emit_pips(b, pips_right_x, pips_y, 1);
        b.text(
            ElementId::TimeMainDisplay,
            disp_r,
            &u.timer_text,
            34. * f,
            600,
            FG_MUTED,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        let reset_r = if u.layout.timer_reset.w > 1.0 {
            u.layout.timer_reset
        } else {
            UiRect {
                x: right - 80. * f,
                y: 68. * f,
                w: 28. * f,
                h: 28. * f,
            }
        };
        let reset_hover = u.hovered_zone == HitZone::TimerReset;
        if reset_hover {
            b.pill(
                ElementId::HoverPill(20),
                reset_r,
                HOVER_SUBTLE,
                8. * f,
                None,
                RevealGroup::Shared,
            );
        }
        b.glyph(
            ElementId::ResetIcon,
            centered(reset_r, 15. * f),
            GlyphKind::Reset,
            if reset_hover { WHITE } else { FG_SECONDARY },
            RevealGroup::Controls,
        );
        b.pill(
            ElementId::TimeToggleBg,
            toggle_r,
            if light { INK_DARK } else { WHITE },
            toggle_r.h * 0.5,
            None,
            RevealGroup::Controls,
        );
        emit_toggle_icon(b, GlyphKind::Play, if light { WHITE } else { SHELL_BLACK });
        emit_progress(b, SLATE_PAUSED_BAR);
        let left_meta = if u.indonesian {
            "Dijeda".to_string()
        } else {
            "Paused".to_string()
        };
        let right_meta = if u.indonesian {
            format!("Sisa {mins} mnt")
        } else {
            format!("{mins} min left")
        };
        emit_meta(b, left_meta, right_meta);
        return;
    }

    // Ready: top-left 4 session pips + daily focus label (or "Fokus siap"), flush-right live ETA preview,
    // white timer + bare −/+, "Istirahat"/"Break" left of 40x40 Laguna Blue Start, hairline, centered presets.
    emit_pips(b, margin, pips_y, 2);
    let ready_status = if u.daily_focus_minutes > 0 {
        format_daily_focus(u.daily_focus_minutes, u.indonesian)
    } else if u.indonesian {
        "Fokus siap".to_string()
    } else {
        "Focus ready".to_string()
    };
    b.text(
        ElementId::TimeStatusText,
        UiRect {
            x: margin + 40. * f,
            y: 45. * f,
            w: (inner_w - 144. * f).max(80. * f),
            h: 16. * f,
        },
        ready_status,
        11. * f,
        400,
        FG_SECONDARY,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    if !u.focus_end_time.is_empty() {
        let eta = if u.indonesian {
            format!("Selesai {}", u.focus_end_time)
        } else {
            format!("Ends {}", u.focus_end_time)
        };
        b.text(
            ElementId::TimeMetaRight,
            UiRect {
                x: right - 100. * f,
                y: 45. * f,
                w: 100. * f,
                h: 16. * f,
            },
            eta,
            11. * f,
            400,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            RevealGroup::Primary,
        );
    }
    b.text(
        ElementId::TimeMainDisplay,
        disp_r,
        &u.timer_text,
        34. * f,
        600,
        WHITE,
        TextAlign::Left,
        false,
        RevealGroup::Primary,
    );
    let minus_r = if u.layout.timer_step_minus.w > 1.0 {
        u.layout.timer_step_minus
    } else {
        UiRect {
            x: 122. * f,
            y: 68. * f,
            w: 28. * f,
            h: 28. * f,
        }
    };
    let plus_r = if u.layout.timer_step_plus.w > 1.0 {
        u.layout.timer_step_plus
    } else {
        UiRect {
            x: 150. * f,
            y: 68. * f,
            w: 28. * f,
            h: 28. * f,
        }
    };
    let minus_hover = u.hovered_zone == HitZone::TimerStepMinus;
    if minus_hover {
        b.pill(
            ElementId::HoverPill(22),
            minus_r,
            HOVER_SUBTLE,
            8. * f,
            None,
            RevealGroup::Shared,
        );
    }
    b.glyph(
        ElementId::TimeStepMinus,
        centered(minus_r, 13. * f),
        GlyphKind::Minus,
        if minus_hover { WHITE } else { FG_MUTED },
        RevealGroup::Controls,
    );
    let plus_hover = u.hovered_zone == HitZone::TimerStepPlus;
    if plus_hover {
        b.pill(
            ElementId::HoverPill(23),
            plus_r,
            HOVER_SUBTLE,
            8. * f,
            None,
            RevealGroup::Shared,
        );
    }
    b.glyph(
        ElementId::TimeStepPlus,
        centered(plus_r, 13. * f),
        GlyphKind::Plus,
        if plus_hover { WHITE } else { FG_MUTED },
        RevealGroup::Controls,
    );

    let break_base = if u.layout.pomodoro_modes[1].w > 1.0 {
        u.layout.pomodoro_modes[1]
    } else {
        UiRect {
            x: right - 52. * f - 68. * f,
            y: 68. * f,
            w: 68. * f,
            h: 28. * f,
        }
    };
    let break_label = if u.indonesian { "Istirahat" } else { "Break" };
    let break_label_w = crate::shell::geometry::measure_weighted(break_label, 12.0, 500)
        .unwrap_or(if u.indonesian { 48.0 } else { 34.0 })
        .ceil();
    let break_pill_w = ((break_label_w + 16.0) * f).max(break_base.h);
    let break_r = UiRect {
        x: break_base.x + break_base.w - break_pill_w,
        y: break_base.y,
        w: break_pill_w,
        h: break_base.h,
    };
    let break_hover = u.hovered_zone == HitZone::BreakMode;
    if break_hover {
        b.pill(
            ElementId::HoverPill(25),
            break_r,
            HOVER_SUBTLE,
            8. * f,
            None,
            RevealGroup::Shared,
        );
    }
    b.text(
        ElementId::TimeBtnLabel(1),
        break_r,
        break_label,
        12. * f,
        500,
        if break_hover { WHITE } else { FG_SECONDARY },
        TextAlign::Center,
        false,
        RevealGroup::Controls,
    );

    b.pill(
        ElementId::TimeToggleBg,
        toggle_r,
        LAGUNA_BLUE,
        toggle_r.h * 0.5,
        None,
        RevealGroup::Controls,
    );
    emit_toggle_icon(b, GlyphKind::Play, WHITE);

    // 1px subtle hairline separator above centered preset row.
    b.solid(
        ElementId::TimeDivider,
        UiRect {
            x: margin,
            y: 112. * f,
            w: inner_w,
            h: 1. * f,
        },
        HOVER_SUBTLE,
        RevealGroup::Primary,
    );

    // Horizontally centered inline typographic preset tabs ("25 / 5", "50 / 10", "90 / 20") with 24x2 underline.
    let preset_start = (u.body_w - 168. * f) * 0.5;
    let presets = crate::core::model::FOCUS_PRESETS;
    for (i, minutes) in presets.into_iter().enumerate() {
        let hit = if u.layout.presets[i].w > 1.0 {
            u.layout.presets[i]
        } else {
            let (dx, w) = match i {
                0 => (0., 48.),
                1 => (56., 52.),
                _ => (116., 52.),
            };
            UiRect {
                x: preset_start + dx * f,
                y: 120. * f,
                w: w * f,
                h: 24. * f,
            }
        };
        let active = minutes as i32 == u.timer_minutes;
        let hovered = u.hovered_zone == HitZone::FocusPreset(i as u8);
        if hovered && !active {
            b.pill(
                ElementId::HoverPill(26 + i as u8),
                hit,
                HOVER_SUBTLE,
                6. * f,
                None,
                RevealGroup::Shared,
            );
        }
        let label = format!(
            "{minutes} / {}",
            crate::core::model::paired_break_minutes(minutes)
        );
        b.text(
            ElementId::TimePresetText(i as u8),
            hit,
            label,
            12. * f,
            if active { 600 } else { 400 },
            if active || hovered {
                WHITE
            } else {
                FG_SECONDARY
            },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
        if active {
            let uw = 24. * f;
            let uh = 2. * f;
            b.pill(
                ElementId::TimePresetUnderline,
                UiRect {
                    x: hit.x + (hit.w - uw) * 0.5,
                    y: hit.y + hit.h - uh,
                    w: uw,
                    h: uh,
                },
                LAGUNA_BLUE,
                1. * f,
                None,
                RevealGroup::Shared,
            );
        }
    }
}
fn build_focus_ring(b: &mut SceneBuilder, u: &UiState) {
    if u.focus.width > 1.0 && u.focus.height > 1.0 {
        let f = u.layout.ui_scale;
        let ring_color = if u.skin.is_light() {
            (0, 81, 160, 255)
        } else {
            FOCUS_BLUE
        };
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
                border: Some(ring_color),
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
    fn gogo_v2_stage3_mascot_only_in_quiet_and_done_states() {
        use crate::core::model::HudKind;
        let has_mascot = |u: &UiState| {
            build_full_scene(u)
                .iter()
                .any(|i| i.id == ElementId::GogoMascot)
        };

        // 1. Idle (Diam) -> mascot present
        let mut idle = base_ui(visual_state::IDLE);
        idle.body_w = 96.;
        idle.body_h = 36.;
        idle.show_mascot = true;
        assert!(has_mascot(&idle));

        // 2. Empty Musik -> mascot present (46x46 at 38,58)
        let mut empty = base_ui(visual_state::EXPANDED);
        empty.active_tab = 0;
        empty.body_w = 376.;
        empty.body_h = 178.;
        empty.has_media = false;
        let empty_scene = build_full_scene(&empty);
        let m = empty_scene
            .iter()
            .find(|i| i.id == ElementId::GogoMascot)
            .expect("empty music must show Gogo mascot");
        assert_eq!(
            (m.rect.x, m.rect.y, m.rect.w, m.rect.h),
            (38., 58., 46., 46.)
        );

        // 3. HUD Fokus selesai -> mascot present (32x32 at 16,11)
        let mut done = base_ui(visual_state::HUD);
        done.body_w = 256.;
        done.body_h = 84.;
        done.timer_minutes = 25;
        done.break_minutes = 5;
        done.hud = Some(HudView {
            kind: HudKind::PomodoroDone,
            flag: false,
            value_pct: 0,
        });
        let done_scene = build_full_scene(&done);
        let dm = done_scene
            .iter()
            .find(|i| i.id == ElementId::GogoMascot)
            .expect("HUD Fokus selesai must show Gogo mascot");
        assert_eq!(
            (dm.rect.x, dm.rect.y, dm.rect.w, dm.rect.h),
            (16., 11., 32., 32.)
        );

        // 4. Active live expanded Musik & Fokus -> NO mascot
        let mut music = base_ui(visual_state::EXPANDED);
        music.active_tab = 0;
        music.body_w = 376.;
        music.body_h = 178.;
        music.has_media = true;
        music.playing = true;
        music.title = "Song".into();
        music.artist = "Artist".into();
        assert!(!has_mascot(&music));

        let mut focus = base_ui(visual_state::EXPANDED);
        focus.active_tab = 1;
        focus.body_w = 376.;
        focus.body_h = 178.;
        focus.timer_running = true;
        focus.timer_minutes = 25;
        focus.timer_remaining_ms = 20 * 60_000;
        assert!(!has_mascot(&focus));
    }

    #[test]
    fn gogo_v2_stage3_footer_switcher_and_background_live_dot() {
        let mut u = base_ui(visual_state::EXPANDED);
        u.body_w = 376.;
        u.body_h = 178.;
        u.active_tab = 0;
        u.has_media = true;
        u.layout.footer_switcher = [
            UiRect {
                x: 160.,
                y: 148.,
                w: 28.,
                h: 28.,
            },
            UiRect {
                x: 188.,
                y: 148.,
                w: 28.,
                h: 28.,
            },
        ];
        // Neither running in background -> no dot
        let scene = build_full_scene(&u);
        assert!(!scene.iter().any(|i| i.id == ElementId::FooterLiveDot));
        let pill = scene
            .iter()
            .find(|i| i.id == ElementId::FooterPill)
            .expect("shared FooterPill on Musik");
        assert!(pill.rect.x < u.body_w * 0.5);

        // Timer running while viewing Musik -> Laguna Cyan dot on Fokus icon
        u.timer_running = true;
        u.break_mode = false;
        let scene = build_full_scene(&u);
        let dot = scene
            .iter()
            .find(|i| i.id == ElementId::FooterLiveDot)
            .expect("cyan dot when timer runs in background");
        assert!((dot.rect.w - 3.2).abs() < 0.01);
        assert!(matches!(
            dot.ink,
            Ink::Pill {
                fill: LAGUNA_CYAN,
                ..
            }
        ));

        // Break running while viewing Musik -> Emerald dot
        u.break_mode = true;
        let scene = build_full_scene(&u);
        let dot = scene
            .iter()
            .find(|i| i.id == ElementId::FooterLiveDot)
            .unwrap();
        assert!(matches!(
            dot.ink,
            Ink::Pill {
                fill: EMERALD_BREAK,
                ..
            }
        ));

        // Music playing while viewing Fokus -> Laguna Cyan dot on Musik icon
        u.active_tab = 1;
        u.body_w = 376.;
        u.body_h = 178.;
        u.playing = true;
        let scene = build_full_scene(&u);
        let pill = scene
            .iter()
            .find(|i| i.id == ElementId::FooterPill)
            .expect("shared FooterPill on Fokus");
        assert!(pill.rect.x >= u.body_w * 0.5);
        let dot = scene
            .iter()
            .find(|i| i.id == ElementId::FooterLiveDot)
            .unwrap();
        assert!(matches!(
            dot.ink,
            Ink::Pill {
                fill: LAGUNA_CYAN,
                ..
            }
        ));
        assert!(dot.rect.x < u.body_w * 0.5);
    }

    #[test]
    fn gogo_v2_stage3_music_inline_volume_preserves_seek_and_wide_lyrics() {
        use crate::core::{layout::compute_geometry_for_state, model::*};
        let mut s = AppState {
            visual_state: VisualState::Expanded,
            panel_open: true,
            active_tab: PanelTab::Music,
            media: Some(MediaTrack {
                title: "Laguna".into(),
                artist: "Artist With A Long Name".into(),
                source_app: "Spotify.exe".into(),
                session_id: "s1".into(),
                playing: true,
                duration_sec: 180,
                position_sec: 60,
                can_seek: true,
                can_play_pause: true,
                ..Default::default()
            }),
            sessions: vec![
                MediaSessionInfo {
                    id: "s1".into(),
                    app_name: "Spotify".into(),
                    title: "Laguna".into(),
                    artist: "Artist With A Long Name".into(),
                    playing: true,
                    controllable: true,
                },
                MediaSessionInfo {
                    id: "s2".into(),
                    app_name: "Chrome".into(),
                    title: "Video".into(),
                    artist: "Channel".into(),
                    playing: false,
                    controllable: true,
                },
            ],
            ..Default::default()
        };
        s.config.lyrics_enabled = true;
        s.lyrics.status = LyricsStatus::NotFound;

        let g = compute_geometry_for_state(&s, Default::default(), 1.0);
        let mut u = crate::app::widgets::snapshot(&s, &g, 0);
        let scene = build_full_scene(&u);
        assert!(scene.iter().any(|i| i.id == ElementId::SessionPill));
        assert!(scene.iter().any(|i| i.id == ElementId::LyricsEmptyTitle));
        assert!(scene.iter().any(|i| i.id == ElementId::SeekTrack));
        assert!(scene.iter().any(|i| i.id == ElementId::PlaybackBtnIcon(2)));
        assert!(!scene
            .iter()
            .any(|i| matches!(i.id, ElementId::VisualizerBar(_))));
        let artist = scene
            .iter()
            .find(|i| i.id == ElementId::TrackArtist)
            .unwrap();
        let pill = scene
            .iter()
            .find(|i| i.id == ElementId::SessionPill)
            .unwrap();
        assert!(artist.rect.x + artist.rect.w <= pill.rect.x);

        // Open inline volume -> bottom controls morph, seek bar remains untouched
        u.music_volume_open = true;
        u.volume_pct = 64;
        let vol_scene = build_full_scene(&u);
        assert!(vol_scene.iter().any(|i| i.id == ElementId::SeekTrack));
        assert!(vol_scene.iter().any(|i| i.id == ElementId::MusicVolTrack));
        assert!(vol_scene.iter().any(|i| i.id == ElementId::MusicVolClose));
        assert!(vol_scene.iter().any(|i| i.id == ElementId::MusicVolPct));
        assert!(!vol_scene
            .iter()
            .any(|i| i.id == ElementId::PlaybackBtnIcon(2)));
    }

    #[test]
    fn gogo_v2_stage3_focus_four_states_and_light_theme_preservation() {
        use crate::core::{layout::compute_geometry_for_state, model::*};
        let render = |s: &AppState| {
            let g = compute_geometry_for_state(s, Default::default(), 1.0);
            build_full_scene(&crate::app::widgets::snapshot(s, &g, 0))
        };

        // Ready
        let mut s = AppState {
            visual_state: VisualState::Expanded,
            panel_open: true,
            active_tab: PanelTab::Time,
            timer: TimerState {
                focus_minutes: 25,
                break_minutes: 5,
                configured_sec: 25 * 60,
                remaining_ms: 25 * 60_000,
                running: false,
                mode: PomodoroMode::Focus,
                ..Default::default()
            },
            ..Default::default()
        };
        let ready = render(&s);
        assert!(ready.iter().any(|i| i.id == ElementId::TimeStepMinus));
        assert!(ready.iter().any(|i| i.id == ElementId::TimeStepPlus));
        assert!(ready.iter().any(|i| i.id == ElementId::TimePresetUnderline));
        assert!(ready.iter().any(|i| i.id == ElementId::TimeDivider));
        assert!(ready.iter().any(|i| i.id == ElementId::TimeToggleIcon));
        assert!(ready.iter().any(|i| i.id == ElementId::TimeBtnLabel(1)));
        assert!(ready.iter().any(|i| i.id == ElementId::TimeMetaRight));
        assert_eq!(
            ready
                .iter()
                .filter(|i| matches!(i.id, ElementId::TimeSessionPip(_)))
                .count(),
            4
        );
        assert!(!ready.iter().any(|i| i.id == ElementId::TimeRing));
        let ready_pip0 = ready
            .iter()
            .find(|i| i.id == ElementId::TimeSessionPip(0))
            .unwrap();
        assert_eq!(ready_pip0.rect.x, 24.0);
        assert_eq!(ready_pip0.rect.y, 50.0);
        let ready_toggle = ready
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .unwrap()
            .rect;

        // Running
        s.timer.running = true;
        s.timer.remaining_ms = 20 * 60_000;
        let running = render(&s);
        assert!(running.iter().any(|i| i.id == ElementId::TimeExtend));
        assert!(running.iter().any(|i| i.id == ElementId::ResetIcon));
        assert!(running.iter().any(|i| i.id == ElementId::TimeStatusDot));
        assert!(running.iter().any(|i| i.id == ElementId::TimeProgressTrack));
        assert!(running.iter().any(|i| i.id == ElementId::TimeProgressFill));
        assert!(running.iter().any(|i| i.id == ElementId::TimeMetaLeft));
        assert!(running.iter().any(|i| i.id == ElementId::TimeToggleIcon));
        assert_eq!(
            running
                .iter()
                .find(|i| i.id == ElementId::TimeSessionPip(0))
                .unwrap()
                .rect
                .x,
            320.0
        );
        assert!(matches!(
            running
                .iter()
                .find(|i| i.id == ElementId::TimeStatusText)
                .unwrap()
                .ink,
            Ink::Text { ref text, .. } if text == "Fokus" || text == "Focus"
        ));
        let toggle = running
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .unwrap();
        assert_eq!(toggle.rect, ready_toggle);
        assert!(matches!(
            toggle.ink,
            Ink::Pill {
                fill: LAGUNA_BLUE,
                ..
            }
        ));

        // Paused (dark + light adaptation)
        s.timer.running = false;
        s.timer.remaining_ms = 12 * 60_000;
        let paused = render(&s);
        assert!(paused.iter().any(|i| i.id == ElementId::ResetIcon));
        assert!(!paused.iter().any(|i| i.id == ElementId::TimeExtend));
        assert!(paused.iter().any(|i| i.id == ElementId::TimeProgressFill));
        assert!(paused.iter().any(|i| i.id == ElementId::TimeToggleIcon));
        let p_toggle = paused
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .unwrap();
        assert_eq!(p_toggle.rect, ready_toggle);
        assert!(matches!(p_toggle.ink, Ink::Pill { fill: WHITE, .. }));
        let p_bar = paused
            .iter()
            .find(|i| i.id == ElementId::TimeProgressFill)
            .unwrap();
        assert!(matches!(
            p_bar.ink,
            Ink::Pill {
                fill: SLATE_PAUSED_BAR,
                ..
            }
        ));
        s.config.surface_skin = SurfaceSkin::FrostLight;
        let paused_light = render(&s);
        let pl_toggle = paused_light
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .unwrap();
        assert!(matches!(pl_toggle.ink, Ink::Pill { fill: INK_DARK, .. }));
        let pl_icon = paused_light
            .iter()
            .find(|i| i.id == ElementId::TimeToggleIcon)
            .unwrap();
        assert!(matches!(pl_icon.ink, Ink::Glyph(GlyphKind::Play, WHITE)));

        // Break + Light skin preservation
        s.timer.mode = PomodoroMode::Break;
        s.timer.configured_sec = 5 * 60;
        s.timer.remaining_ms = 4 * 60_000;
        s.timer.running = true;
        s.config.surface_skin = SurfaceSkin::WarmPaper;
        s.hovered_zone = crate::core::layout::HitZone::BreakSkip;
        let brk = render(&s);
        let toggle = brk
            .iter()
            .find(|i| i.id == ElementId::TimeToggleBg)
            .unwrap();
        assert_eq!(toggle.rect, ready_toggle);
        assert!(matches!(
            toggle.ink,
            Ink::Pill {
                fill: EMERALD_BREAK,
                ..
            }
        ));
        let icon = brk
            .iter()
            .find(|i| i.id == ElementId::TimeToggleIcon)
            .unwrap();
        assert!(matches!(icon.ink, Ink::Glyph(_, SHELL_BLACK)));
        let b_bar = brk
            .iter()
            .find(|i| i.id == ElementId::TimeProgressFill)
            .unwrap();
        assert!(matches!(
            b_bar.ink,
            Ink::Pill {
                fill: EMERALD_TEXT_LIGHT,
                ..
            }
        ));
        let hover_pill = brk
            .iter()
            .find(|i| i.id == ElementId::HoverPill(24))
            .unwrap();
        assert!(matches!(
            hover_pill.ink,
            Ink::Pill {
                fill: HOVER_SUBTLE_LIGHT,
                ..
            }
        ));
        let brk_status = brk
            .iter()
            .find(|i| i.id == ElementId::TimeStatusText)
            .unwrap();
        match &brk_status.ink {
            Ink::Text { text, color, .. } => {
                assert!(text == "Istirahat" || text == "Break");
                assert!(!text.contains("Regangkan mata"));
                assert!(!text.contains("Rest your eyes"));
                assert_eq!(*color, EMERALD_TEXT_LIGHT);
            }
            _ => panic!("expected Text ink for break status"),
        }
        assert_eq!(
            brk.iter()
                .filter(|i| matches!(i.id, ElementId::TimeSessionPip(_)))
                .count(),
            4
        );
        let brk_dot = brk
            .iter()
            .find(|i| i.id == ElementId::TimeStatusDot)
            .unwrap();
        assert!(matches!(
            brk_dot.ink,
            Ink::Pill {
                fill: EMERALD_TEXT_LIGHT,
                ..
            }
        ));
        // Dark Break clean 1-word label check
        s.config.surface_skin = SurfaceSkin::AppleOled;
        s.config.language = Language::En;
        let brk_en = render(&s);
        assert!(matches!(
            brk_en
                .iter()
                .find(|i| i.id == ElementId::TimeStatusText)
                .unwrap()
                .ink,
            Ink::Text { ref text, .. } if text == "Break"
        ));
        s.config.language = Language::Id;
        let brk_id = render(&s);
        assert!(matches!(
            brk_id
                .iter()
                .find(|i| i.id == ElementId::TimeStatusText)
                .unwrap()
                .ink,
            Ink::Text { ref text, .. } if text == "Istirahat"
        ));
    }

    #[test]
    fn focus_ready_break_hover_pill_is_tight_and_centered() {
        use crate::core::{layout::compute_geometry_for_state, model::*};
        for (lang, expected_label) in [(Language::En, "Break"), (Language::Id, "Istirahat")] {
            let mut s = AppState {
                visual_state: VisualState::Expanded,
                panel_open: true,
                active_tab: PanelTab::Time,
                hovered_zone: crate::core::layout::HitZone::BreakMode,
                timer: TimerState {
                    focus_minutes: 25,
                    break_minutes: 5,
                    configured_sec: 25 * 60,
                    remaining_ms: 25 * 60_000,
                    running: false,
                    mode: PomodoroMode::Focus,
                    ..Default::default()
                },
                ..Default::default()
            };
            s.config.language = lang;
            let g = compute_geometry_for_state(&s, Default::default(), 1.0);
            let ui = crate::app::widgets::snapshot(&s, &g, 0);
            let scene = build_full_scene(&ui);

            let pill = scene
                .iter()
                .find(|i| i.id == ElementId::HoverPill(25))
                .expect("expected HoverPill(25)");
            let label = scene
                .iter()
                .find(|i| i.id == ElementId::TimeBtnLabel(1))
                .expect("expected TimeBtnLabel(1)");
            assert_eq!(pill.rect, label.rect);
            assert!(
                pill.rect.h >= 28.0,
                "expected pill height >= 28 DIP, got {}",
                pill.rect.h
            );

            let hit = ui.layout.pomodoro_modes[1];
            assert!(
                pill.rect.x >= hit.x - 0.5 && pill.rect.x + pill.rect.w <= hit.x + hit.w + 0.5,
                "hover pill {:?} should stay within hit rect {:?}",
                pill.rect,
                hit
            );
            assert!(
                ((pill.rect.x + pill.rect.w) - (hit.x + hit.w)).abs() < 0.01,
                "hover pill right edge should align with hit rect right edge"
            );

            match &label.ink {
                Ink::Text { text, align, .. } => {
                    assert_eq!(text, expected_label);
                    assert_eq!(*align, TextAlign::Center);
                }
                _ => panic!("expected Text ink"),
            }
        }
    }

    #[test]
    fn gogo_v2_stage3_typography_and_compact_auto_hug_bars() {
        let allowed_sizes = [11.0f32, 12.0, 14.0, 16.0, 24.0, 34.0];
        let check_font = |scene: &[SceneItem]| {
            for item in scene {
                if let Ink::Text { size, weight, .. } = item.ink {
                    assert!(
                        allowed_sizes.iter().any(|s| (s - size).abs() < 0.01),
                        "unexpected font size {size} on {:?}",
                        item.id
                    );
                    assert!(weight <= 600, "weight {weight} > 600 on {:?}", item.id);
                }
            }
        };

        // Compact Music: 3-bar dynamic cover-accent EQ
        let mut music = base_ui(visual_state::COMPACT_MUSIC);
        music.body_w = 156.;
        music.body_h = 36.;
        music.has_media = true;
        music.playing = true;
        music.title = "Laguna".into();
        let m_scene = build_full_scene(&music);
        check_font(&m_scene);
        let bar_count = m_scene
            .iter()
            .filter(|i| matches!(i.id, ElementId::VisualizerBar(_)))
            .count();
        assert_eq!(bar_count, 3);
        let bar0 = m_scene
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(0))
            .unwrap();
        assert!(matches!(
            bar0.ink,
            Ink::Pill {
                fill: LAGUNA_CYAN,
                ..
            }
        ));

        // Zero/unset cover accent falls back to ICE_CYAN
        music.cover_accent = (0, 0, 0);
        let fallback_scene = build_full_scene(&music);
        let fallback_bar0 = fallback_scene
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(0))
            .unwrap();
        assert!(matches!(
            fallback_bar0.ink,
            Ink::Pill { fill: ICE_CYAN, .. }
        ));
        music.cover_accent = (255, 110, 64);
        let accent_scene = build_full_scene(&music);
        let accent_bar0 = accent_scene
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(0))
            .unwrap();
        assert!(matches!(
            accent_bar0.ink,
            Ink::Pill {
                fill: (255, 110, 64, 255),
                ..
            }
        ));
        music.playing = false;
        let paused_scene = build_full_scene(&music);
        let paused_bar0 = paused_scene
            .iter()
            .find(|i| i.id == ElementId::VisualizerBar(0))
            .unwrap();
        assert!(matches!(
            paused_bar0.ink,
            Ink::Pill {
                fill: (255, 110, 64, 150),
                ..
            }
        ));
        music.playing = true;

        // Monochrome cover accent renders silver-white on dark and darkens to >= 3.0 contrast on light.
        let mono = crate::core::color::MONOCHROME_ACCENT;
        music.cover_accent = (mono.r, mono.g, mono.b);
        let mono_dark = waveform_bar_color(&music, true);
        assert_eq!(mono_dark, (mono.r, mono.g, mono.b, 255));
        let prev_skin = music.skin;
        music.skin = crate::core::model::SurfaceSkin::FrostLight;
        let mono_light = waveform_bar_color(&music, true);
        music.skin = prev_skin;
        let light_surface = crate::core::model::Rgb {
            r: 245,
            g: 245,
            b: 247,
        };
        let mono_light_rgb = crate::core::model::Rgb {
            r: mono_light.0,
            g: mono_light.1,
            b: mono_light.2,
        };
        assert_eq!(mono_light.3, 255);
        assert!(
            crate::core::color::contrast_ratio(mono_light_rgb, light_surface) >= 3.0,
            "monochrome light bar color {mono_light:?} contrast too low"
        );

        // Dual Live: cover + timer + ring + 1x12 divider + 3-bar EQ
        music.timer_running = true;
        music.timer_text = "18:42".into();
        let d_scene = build_full_scene(&music);
        check_font(&d_scene);
        assert!(d_scene.iter().any(|i| i.id == ElementId::DualDivider));
        assert!(d_scene.iter().any(|i| i.id == ElementId::MiniRing));

        // Volume HUD: 104px slider + percentage
        let mut hud = base_ui(visual_state::HUD);
        hud.body_w = 204.;
        hud.body_h = 36.;
        hud.hud = Some(HudView {
            kind: crate::core::model::HudKind::Volume,
            flag: false,
            value_pct: 72,
        });
        let h_scene = build_full_scene(&hud);
        check_font(&h_scene);
        let track = h_scene
            .iter()
            .find(|i| i.id == ElementId::HudTrack)
            .unwrap();
        assert!((track.rect.w - 104.0).abs() < 0.01);
        assert!(h_scene.iter().any(|i| i.id == ElementId::HudPct));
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
        assert!(!has(&u, ElementId::VisualizerBar(3)));
        assert!(has(&u, ElementId::TrackTitle));
        assert!(!has(&u, ElementId::CompactLyric));
        u.lyrics_enabled = true;
        u.lyrics_status = lyric_status::SYNCED;
        u.lyrics_line = "Laguna".into();
        assert!(has(&u, ElementId::VisualizerBar(0)));
        assert!(!has(&u, ElementId::VisualizerBar(3)));
        assert_eq!(
            build_full_scene(&u)
                .iter()
                .filter(|i| i.id == ElementId::CompactLyric)
                .count(),
            1
        );
        u.timer_running = true;
        u.timer_text = "09:54".into();
        assert!(has(&u, ElementId::TimeMainDisplay));
        assert!(!has(&u, ElementId::HudIcon));
        assert!(!has(&u, ElementId::CompactLyric));
        let scene = build_full_scene(&u);
        let ring = scene.iter().find(|i| i.id == ElementId::MiniRing).unwrap();
        assert_eq!((ring.rect.w, ring.rect.h), (18., 18.));
        assert!(matches!(ring.ink, Ink::Glyph(GlyphKind::RingLaguna(_), _)));
        u.lyrics_enabled = false;
        assert!(has(&u, ElementId::MiniRing));
        assert!(has(&u, ElementId::VisualizerBar(0)));
        u.playing = false;
        u.show_battery = false;
        assert!(has(&u, ElementId::MiniRing));
        assert!(!has(&u, ElementId::VisualizerBar(0)));
        assert!(!has(&u, ElementId::HudStatus));
        u.show_battery = true;
        assert!(has(&u, ElementId::MiniRing));
        assert!(has(&u, ElementId::CompactTag));
        assert!(!has(&u, ElementId::VisualizerBar(0)));
        u.show_battery = false;
        u.timer_running = false;
        u.has_media = true;
        u.playing = false;
        let paused = build_full_scene(&u);
        assert!(paused.iter().any(|i| i.id == ElementId::VisualizerBar(0)));
        assert!(paused.iter().any(|i| i.id == ElementId::VisualizerBar(1)));
        assert!(paused.iter().any(|i| i.id == ElementId::VisualizerBar(2)));
        assert!(!paused.iter().any(|i| i.id == ElementId::VisualizerBar(3)));
        u.hovered_zone = crate::core::layout::HitZone::PlayPause;
        assert!(!has(&u, ElementId::HudIcon));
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
    fn icon_hover_surfaces_match_button_footprints_without_scaling_controls() {
        use crate::core::layout::HitZone;

        let item = |items: &[SceneItem], id| {
            items
                .iter()
                .find(|item| item.id == id)
                .map(|item| {
                    let radius = match item.ink {
                        Ink::Pill { radius, .. } => radius,
                        _ => panic!("expected pill"),
                    };
                    (item.rect.x, item.rect.y, item.rect.w, item.rect.h, radius)
                })
                .unwrap()
        };

        let mut header = base_ui(visual_state::EXPANDED);
        header.layout.header_pin = UiRect {
            x: 10.,
            y: 12.,
            w: 30.,
            h: 30.,
        };
        header.hovered_zone = HitZone::HeaderPin;
        let pill = item(&build_full_scene(&header), ElementId::HoverPill(0));
        assert_eq!(pill, (10., 12., 30., 30., 8.));

        let mut music = base_ui(visual_state::EXPANDED);
        music.has_media = true;
        music.layout.prev_btn = UiRect {
            x: 40.,
            y: 50.,
            w: 38.,
            h: 38.,
        };
        music.hovered_zone = HitZone::Prev;
        let pill = item(&build_full_scene(&music), ElementId::HoverPill(11));
        assert_eq!(pill, (40., 50., 38., 38., 19.));

        let mut play = base_ui(visual_state::EXPANDED);
        play.has_media = true;
        play.layout.play_btn = UiRect {
            x: 70.,
            y: 80.,
            w: 48.,
            h: 46.,
        };
        play.hovered_zone = HitZone::PlayPause;
        let pill = item(&build_full_scene(&play), ElementId::HoverPill(12));
        assert_eq!(pill, (70., 80., 48., 46., 20.));

        let mut timer = base_ui(visual_state::EXPANDED);
        timer.active_tab = 1;
        timer.layout.timer_reset = UiRect {
            x: 120.,
            y: 130.,
            w: 36.,
            h: 32.,
        };
        timer.layout.timer_toggle = UiRect {
            x: 20.,
            y: 30.,
            w: 39.,
            h: 39.,
        };
        timer.hovered_zone = HitZone::TimerReset;
        let pill = item(&build_full_scene(&timer), ElementId::HoverPill(20));
        assert_eq!(pill, (120., 130., 36., 32., 8.));

        timer.hovered_zone = HitZone::TimerToggle;
        let toggle = item(&build_full_scene(&timer), ElementId::TimeToggleBg);
        assert_eq!((toggle.2, toggle.3), (39., 39.));
    }

    #[test]
    fn date_time_hover_background_matches_full_header_button() {
        let mut u = base_ui(visual_state::EXPANDED);
        u.layout.header_mode = UiRect {
            x: 100.,
            y: 3.,
            w: 128.,
            h: 30.,
        };
        u.layout.header_clock = UiRect {
            x: 88.,
            y: 10.,
            w: 152.,
            h: 17.,
        };
        u.clock_text = "Rab, 19 Des  21:43".into();
        u.hovered_zone = crate::core::layout::HitZone::HeaderMode;
        // Normal expanded header has no HeaderMode hover pill in Gogo v2.
        assert!(!build_full_scene(&u)
            .iter()
            .any(|item| item.id == ElementId::HoverPill(1)));

        // Legacy mode_grid_open still centers date/time and shows the hover pill.
        u.mode_grid_open = true;
        let items = build_full_scene(&u);
        let hover_item = items
            .iter()
            .find(|item| item.id == ElementId::HoverPill(1))
            .unwrap();
        let hover = hover_item.rect;
        let radius = match hover_item.ink {
            Ink::Pill { radius, .. } => radius,
            _ => panic!("expected pill"),
        };
        assert_eq!((hover.x, hover.y, hover.w, hover.h), (100., 3., 128., 30.));
        assert!((radius - 15.).abs() < 0.001);
        let mut centers = vec![];
        for time in ["11:11", "07:51", "00:00", "22:58"] {
            u.clock_text = format!("Min, 20 Des  {time}");
            let scene = build_full_scene(&u);
            let rect = |id| scene.iter().find(|item| item.id == id).unwrap().rect;
            let clock = rect(ElementId::HeaderClock);
            let date = rect(ElementId::HeaderDate);
            assert!(clock.w >= 34., "tabular time needs space at 125% DPI");
            assert_eq!((date.x + clock.x + clock.w) * 0.5, 164.);
            centers.push(clock.x + clock.w / 2.);
        }
        assert!(centers.windows(2).all(|v| v[0] == v[1]));
    }

    #[test]
    fn header_hover_brightens_only_the_hovered_icon() {
        use crate::core::layout::HitZone;

        let opacity =
            |items: &[SceneItem], id| items.iter().find(|item| item.id == id).unwrap().opacity;
        let mut u = base_ui(visual_state::EXPANDED);
        u.layout.header_pin = UiRect {
            x: 10.,
            y: 3.,
            w: 30.,
            h: 30.,
        };
        u.layout.header_settings = UiRect {
            x: 340.,
            y: 3.,
            w: 30.,
            h: 30.,
        };

        u.hovered_zone = HitZone::HeaderPin;
        let items = build_full_scene(&u);
        assert!((opacity(&items, ElementId::HeaderPinIcon) - 1.0).abs() < 0.001);
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 0.80).abs() < 0.001);

        u.hovered_zone = HitZone::HeaderSettings;
        let items = build_full_scene(&u);
        assert!((opacity(&items, ElementId::HeaderPinIcon) - 0.80).abs() < 0.001);
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 1.0).abs() < 0.001);

        u.hovered_zone = HitZone::HeaderMode;
        let items = build_full_scene(&u);
        assert!((opacity(&items, ElementId::HeaderPinIcon) - 0.80).abs() < 0.001);
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 0.80).abs() < 0.001);
    }

    #[test]
    fn laguna_page_indicators_ignore_clock_hover_and_focus() {
        let mut u = base_ui(visual_state::EXPANDED);
        u.grid_items = vec![
            GridModeView {
                kind: 0,
                name: "Music".into(),
                accent: (255, 170, 66),
                selected: true,
                focused: false,
                rect: UiRect::default(),
            },
            GridModeView {
                kind: 1,
                name: "Pomodoro".into(),
                accent: (53, 204, 128),
                selected: false,
                focused: false,
                rect: UiRect::default(),
            },
        ];
        let indicators = |ui: &UiState| {
            build_full_scene(ui)
                .into_iter()
                .filter(|item| matches!(item.id, ElementId::HeaderModeDot(_)))
                .collect::<Vec<_>>()
        };
        assert!(indicators(&u).iter().all(|item| item.opacity == 0.));
        u.hovered_zone = crate::core::layout::HitZone::HeaderMode;
        assert!(indicators(&u).iter().all(|item| item.opacity == 0.));
        u.hovered_zone = crate::core::layout::HitZone::Outside;
        u.layout.header_mode = UiRect {
            x: 100.,
            y: 10.,
            w: 128.,
            h: 30.,
        };
        u.focus = crate::core::layout::RectDip {
            x: 100.,
            y: 10.,
            width: 128.,
            height: 30.,
        };
        assert!(indicators(&u).iter().all(|item| item.opacity == 0.));
        u.hovered_zone = crate::core::layout::HitZone::Footer(0);
        assert!(indicators(&u).iter().all(|item| item.opacity == 0.));
        u.pages_visible = true;
        assert!(indicators(&u)
            .iter()
            .all(|item| (item.opacity - 0.8).abs() < 0.01));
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
        assert_eq!(
            (g.metrics.width, g.metrics.height),
            (EXPANDED_WIDTH_DIP, MUSIC_EMPTY_HEIGHT_DIP)
        );
        assert!(items
            .iter()
            .any(|i| matches!(&i.ink, Ink::Text { text, .. } if text == "Belum ada musik")));
        assert!(!items
            .iter()
            .any(|i| matches!(i.id, ElementId::PlaybackBtnIcon(_))));
        assert_eq!(
            hit_test_local_dip(
                &g,
                g.cover_x + g.cover_size * 0.5,
                g.cover_y + g.cover_size * 0.5,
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
        assert_eq!(
            (g.metrics.width, g.metrics.height, g.cover_size),
            (
                WIDE_LYRICS_WIDTH_DIP,
                MUSIC_LYRICS_HEIGHT_DIP,
                COVER_EXPANDED_DIP
            )
        );
        assert!(
            g.lyric_hit.x < g.prev_hit.x
                && g.music_vol_hit.x > g.next_hit.x
                && g.lyric_rect.x >= g.local_body.x + EXPANDED_WIDTH_DIP - 1.0
        );
        assert!(items.iter().any(|i| i.id == ElementId::LyricsEmptyTitle));
        assert!(!items.iter().any(|i| i.id == ElementId::SeekThumb));
        let mut hovered_ui = crate::app::widgets::snapshot(&state, &g, 0);
        hovered_ui.hover = true;
        hovered_ui.hovered_zone = HitZone::SeekBar;
        let hovered_items = build_full_scene(&hovered_ui);
        assert!(hovered_items
            .iter()
            .any(|i| i.id == ElementId::SeekThumb && i.rect.w >= 8.0));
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
        assert!(!expanded_playing
            .iter()
            .any(|i| matches!(i.id, ElementId::VisualizerBar(_))));
        // Gogo v2 Compact Music renders 3-bar EQ tinted by the track cover accent.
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
                fill: (255, 92, 138, 255),
                ..
            }
        ));
    }
    #[test]
    fn hud_text_fits_at_monitor_scales() {
        use crate::core::{layout::WorkAreaDip, model::*};
        use windows::Win32::Graphics::DirectWrite::*;
        use HudKind::*;
        let write: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        let mut failures = Vec::new();
        for kind in [
            Volume,
            Mute,
            Brightness,
            MicMute,
            CapsLock,
            Charging,
            BatteryWarning,
            LowBattery,
            PowerSaver,
            BluetoothConnected,
            IncomingCall,
            ConnectedCall,
            CallEnded,
            PomodoroDone,
        ] {
            for language in [Language::En, Language::Id] {
                for flag in [false, true] {
                    for scale in PanelScale::ALL {
                        let mut s = AppState {
                            visual_state: VisualState::Hud,
                            hud: Some(HudState {
                                kind,
                                flag,
                                value_pct: match kind {
                                    LowBattery => 12,
                                    BatteryWarning => 20,
                                    _ => 100,
                                },
                                expires_ms: u64::MAX,
                            }),
                            incoming: Some("Ayu".into()),
                            caller: Some("Ayu".into()),
                            call_source: Some("Discord".into()),
                            connected: Some(Peripheral {
                                name: "AirPods Pro".into(),
                                battery: Some(84),
                                ..Default::default()
                            }),
                            ..Default::default()
                        };
                        s.config.language = language;
                        s.config.scale = scale;
                        if flag {
                            s.timer.mode = PomodoroMode::Break;
                            s.timer.configured_sec = 300;
                        }
                        for dpi in [1., 1.1, 1.25, 1.35, 1.5, 1.75, 2.] {
                            let g = crate::shell::geometry::compute_geometry_for_state(
                                &s,
                                WorkAreaDip::default(),
                                dpi,
                            );
                            let items = build_full_scene(&crate::app::widgets::snapshot(&s, &g, 0));
                            for item in items {
                                if item.rect.x < -0.01
                                    || item.rect.y < -0.01
                                    || item.rect.x + item.rect.w > g.metrics.width + 0.01
                                    || item.rect.y + item.rect.h > g.metrics.height + 0.01
                                {
                                    failures.push(format!("{kind:?} {scale:?} {language:?} @{dpi}: {:?} outside body {}x{}", item.id, g.metrics.width, g.metrics.height));
                                }
                                let Ink::Text {
                                    text,
                                    size,
                                    weight,
                                    tracking,
                                    ..
                                } = item.ink
                                else {
                                    continue;
                                };
                                let width = (item.rect.w * dpi).ceil();
                                unsafe {
                                    let fmt = write
                                        .CreateTextFormat(
                                            windows::core::w!("Segoe UI Variable"),
                                            None,
                                            DWRITE_FONT_WEIGHT(weight as i32),
                                            DWRITE_FONT_STYLE_NORMAL,
                                            DWRITE_FONT_STRETCH_NORMAL,
                                            (size * dpi * 10.).round() / 10.,
                                            windows::core::w!("en-us"),
                                        )
                                        .unwrap();
                                    let wide = text.encode_utf16().collect::<Vec<_>>();
                                    let layout =
                                        write.CreateTextLayout(&wide, &fmt, 4096., 128.).unwrap();
                                    crate::shell::geometry::apply_text_features(
                                        &write,
                                        &layout,
                                        &text,
                                        tracking,
                                        (size * dpi * 10.).round() / 10.,
                                    )
                                    .unwrap();
                                    let mut m = DWRITE_TEXT_METRICS::default();
                                    layout.GetMetrics(&mut m).unwrap();
                                    if m.width > width {
                                        failures.push(format!("{kind:?} {scale:?} {text} @{dpi}: {} > {width} (rect {} DIP)",m.width,item.rect.w));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
    #[test]
    fn laguna_hud_reference_sizes_and_anchors() {
        use crate::core::{layout::*, model::*};
        use HudKind::*;
        let mut widths = vec![];
        let mut anchors = vec![];
        for (kind, pct, height) in [
            (MicMute, 0, 40.),
            (CapsLock, 0, 38.),
            (Volume, 61, 36.),
            (Charging, 76, 44.),
            (BluetoothConnected, 84, 54.),
            (BatteryWarning, 20, 44.),
            (LowBattery, 12, 44.),
            (PowerSaver, 0, 44.),
            (PomodoroDone, 0, 84.),
            (IncomingCall, 0, 66.),
            (ConnectedCall, 0, 46.),
            (CallEnded, 0, 42.),
        ] {
            let s = AppState {
                config: AppConfig {
                    scale: PanelScale::Standard,
                    ..Default::default()
                },
                visual_state: VisualState::Hud,
                hud: Some(HudState {
                    kind,
                    flag: kind != MicMute,
                    value_pct: pct,
                    expires_ms: 0,
                }),
                incoming: Some("Ayu".into()),
                caller: Some("Ayu".into()),
                call_source: Some("Discord".into()),
                connected: Some(Peripheral {
                    name: "AirPods Pro".into(),
                    battery: Some(84),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let g =
                crate::shell::geometry::compute_geometry_for_state(&s, WorkAreaDip::default(), 1.);
            assert_eq!(g.metrics.height, height);
            widths.push(g.metrics.width as i32);
            let scene = build_full_scene(&crate::app::widgets::snapshot(&s, &g, 0));
            if matches!(kind, IncomingCall | ConnectedCall) {
                assert!(
                    !scene.iter().any(|i| i.id == ElementId::HudIcon),
                    "a previously retained HUD icon sits behind the avatar"
                );
            }
            if matches!(kind, BatteryWarning | BluetoothConnected) {
                let status = scene.iter().find(|i| i.id == ElementId::HudStatus).unwrap();
                assert!(
                    status.rect.w >= if kind == BatteryWarning { 39. } else { 94. },
                    "allow for tabular digits and fractional DPI"
                );
            }
            let icon = scene
                .iter()
                .find(|i| {
                    matches!(
                        i.id,
                        ElementId::HudIcon | ElementId::HudAvatarContent | ElementId::GogoMascot
                    )
                })
                .unwrap()
                .rect;
            anchors.push((icon.x.round() as i32, icon.w.round() as i32));
        }
        assert_eq!(widths[0], 173);
        assert_eq!(widths[1], 178);
        assert!(
            (180..=220).contains(&widths[2]),
            "Volume HUD width={}",
            widths[2]
        );
        assert_eq!(widths[3], 214);
        assert_eq!(widths[4], 174);
        assert_eq!(widths[5], 217);
        assert_eq!(widths[6], 209);
        assert_eq!(widths[7], 191);
        assert_eq!(widths[8], 256);
        assert_eq!(widths[9], 280);
        assert_eq!(widths[10], 188);
        assert_eq!(widths[11], 191);
        assert_eq!(anchors[0], (23, 26));
        assert_eq!(anchors[1], (23, 26));
        assert_eq!(anchors[2].1, 18);
        assert_eq!(anchors[3], (23, 26));
        assert_eq!(anchors[4], (23, 26));
        assert_eq!(anchors[5], (23, 26));
        assert_eq!(anchors[6], (23, 26));
        assert_eq!(anchors[7], (23, 26));
        assert_eq!(anchors[8], (16, 32));
        assert_eq!(anchors[9], (42, 38));
        assert_eq!(anchors[10], (28, 17));
        assert_eq!(anchors[11], (23, 26));
    }
    #[test]
    fn laguna_hud_state_variants_match_mockup_sizes() {
        use crate::core::{layout::*, model::*};
        use HudKind::*;
        let cases = [
            (MicMute, true, PomodoroMode::Focus, 198, 40),
            (MicMute, false, PomodoroMode::Focus, 173, 40),
            (CapsLock, true, PomodoroMode::Focus, 178, 38),
            (CapsLock, false, PomodoroMode::Focus, 203, 38),
            (PomodoroDone, false, PomodoroMode::Focus, 256, 84),
            (PomodoroDone, false, PomodoroMode::Break, 256, 84),
        ];
        for (kind, flag, mode, expected_w, expected_h) in cases {
            let mut timer = TimerState {
                sessions_done: 1,
                ..Default::default()
            };
            if mode == PomodoroMode::Break {
                timer.mode = PomodoroMode::Break;
                timer.configured_sec = 300;
            }
            let s = AppState {
                config: AppConfig {
                    scale: PanelScale::Standard,
                    ..Default::default()
                },
                visual_state: VisualState::Hud,
                hud: Some(HudState {
                    kind,
                    flag,
                    value_pct: 0,
                    expires_ms: 0,
                }),
                timer,
                ..Default::default()
            };
            let g =
                crate::shell::geometry::compute_geometry_for_state(&s, WorkAreaDip::default(), 1.);
            assert_eq!(
                (
                    g.metrics.width.round() as i32,
                    g.metrics.height.round() as i32
                ),
                (expected_w, expected_h),
                "{kind:?} flag={flag} mode={mode:?}"
            );
        }
    }
    #[test]
    fn contextual_huds_have_distinct_solid_symbols_and_status() {
        use crate::core::{layout::*, model::*};
        for (kind, icon) in [
            (HudKind::Charging, GlyphKind::Cell(12, true)),
            (HudKind::BluetoothConnected, GlyphKind::Device),
            (HudKind::LowBattery, GlyphKind::Cell(12, false)),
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
            assert!(scene.iter().any(|i| i.id == ElementId::HudStatus));
            assert!(!scene
                .iter()
                .any(|i| matches!(i.id, ElementId::DoneAction(_) | ElementId::DoneLabel(_))));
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
            0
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

    #[test]
    fn focus_presets_show_paired_labels_fit_pills_and_daily_tag_toggles() {
        use crate::core::layout::{RectDip, WorkAreaDip};
        use crate::core::model::{AppState, PanelTab, VisualState};
        use crate::shell::geometry::{compute_geometry_for_state, measure_weighted};

        let state = AppState {
            visual_state: VisualState::Expanded,
            active_tab: PanelTab::Time,
            ..Default::default()
        };
        let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
        let mut u = base_ui(visual_state::EXPANDED);
        u.active_tab = 1;
        u.break_mode = false;
        u.timer_minutes = 50;
        u.break_minutes = 10;
        u.layout.presets = g.presets.map(|r: RectDip| UiRect {
            x: r.x - g.local_body.x,
            y: r.y - g.local_body.y,
            w: r.width,
            h: r.height,
        });
        u.daily_focus_minutes = 0;
        let scene = build_full_scene(&u);
        let labels: Vec<String> = (0..3u8)
            .map(|i| {
                scene
                    .iter()
                    .find(|it| it.id == ElementId::TimePresetText(i))
                    .and_then(|it| match &it.ink {
                        Ink::Text { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap()
            })
            .collect();
        assert_eq!(labels, vec!["25 / 5", "50 / 10", "90 / 20"]);
        for (i, label) in labels.iter().enumerate() {
            let measured = measure_weighted(label, 12.0, 600).unwrap();
            assert!(
                measured + 4.0 <= u.layout.presets[i].w,
                "preset '{label}' width {measured} overflows pill {}",
                u.layout.presets[i].w
            );
        }
        assert!(!scene.iter().any(|it| it.id == ElementId::TimeDailyTag));

        // Gogo v2 Break mode replaces preset pills with Emerald play/pause + Skip action.
        u.break_mode = true;
        u.daily_focus_minutes = 90;
        u.indonesian = false;
        let break_scene = build_full_scene(&u);
        assert!(break_scene.iter().any(|it| it.id == ElementId::BreakSkip));
        assert!(!break_scene
            .iter()
            .any(|it| matches!(it.id, ElementId::TimePresetText(_))));
        let toggle = break_scene
            .iter()
            .find(|it| it.id == ElementId::TimeToggleBg)
            .unwrap();
        assert!(matches!(
            toggle.ink,
            Ink::Pill {
                fill: EMERALD_BREAK,
                ..
            }
        ));
        assert_eq!(format_daily_focus(50, true), "Hari ini 50 mnt");
        assert_eq!(format_daily_focus(60, true), "Hari ini 1 j");
        assert_eq!(format_daily_focus(90, true), "Hari ini 1 j 30 m");
        assert_eq!(format_daily_focus(50, false), "Today 50 min");
        assert_eq!(format_daily_focus(60, false), "Today 1h");
        assert_eq!(format_daily_focus(90, false), "Today 1h 30m");

        // Ensure compact PomodoroDone subtitle & session labels fit at 1x.
        for (subtitle, available_w) in [
            ("50 menit tercatat", 182.0),
            ("50 min logged", 182.0),
            ("Siap lanjut fokus", 182.0),
            ("Ready to focus", 182.0),
            ("Sesi 4/4", 60.0),
            ("Session 4/4", 60.0),
        ] {
            let label_w = measure_weighted(subtitle, 11.0, 400).unwrap();
            assert!(
                label_w <= available_w,
                "label '{subtitle}' ({label_w} DIP) overflows PomodoroDone width {available_w} DIP"
            );
        }
    }

    #[test]
    fn adaptive_empty_panels_fit_localized_copy_without_playback_controls() {
        use crate::app::widgets::snapshot_with_target;
        use crate::core::model::{
            AppState, Language, PanelMode, PanelScale, PanelTab, VisualState,
        };
        use crate::shell::geometry::{compute_geometry_for_state, measure_weighted};

        for language in [Language::En, Language::Id] {
            let mut state = AppState {
                visual_state: VisualState::Expanded,
                panel_open: true,
                ..Default::default()
            };
            state.config.language = language;
            state.config.scale = PanelScale::Standard;
            for (mode, tab, id, expected_height) in [
                (
                    PanelMode::Music,
                    PanelTab::Music,
                    ElementId::NoMediaHint,
                    178.,
                ),
                (
                    PanelMode::Today,
                    PanelTab::Tasks,
                    ElementId::TodayLabel(6),
                    192.,
                ),
                (
                    PanelMode::Notes,
                    PanelTab::Notes,
                    ElementId::NotesPlaceholder,
                    156.,
                ),
            ] {
                state.active_mode = mode;
                state.active_tab = tab;
                state.notes.tab = crate::core::notes::NotesTab::Clipboard;
                state.notes.history.enabled = true;
                let g = compute_geometry_for_state(&state, Default::default(), 1.75);
                let u = snapshot_with_target(&state, &g, &g, 0);
                assert_eq!(u.body_h, expected_height);
                let scene = build_full_scene(&u);
                let label = scene.iter().find(|item| item.id == id).unwrap();
                let Ink::Text {
                    text,
                    size,
                    weight,
                    wrap,
                    ..
                } = &label.ink
                else {
                    panic!("Expected text for {id:?}");
                };
                let max_line_w = if *wrap {
                    label.rect.w * 2.0
                } else {
                    label.rect.w
                };
                assert!(measure_weighted(text, *size, i32::from(*weight)).unwrap() <= max_line_w);
                assert!(label.rect.y + label.rect.h <= g.local_body.height);
                assert!(!scene.iter().any(|item| matches!(
                    item.id,
                    ElementId::PlaybackBtnIcon(_) | ElementId::SeekTrack
                )));
            }
        }
    }

    #[test]
    fn compact_power_battery_margins_are_symmetric() {
        let mut u = base_ui(visual_state::IDLE);
        u.visible = true;
        u.show_battery = true;
        u.battery_pct = 82;
        u.charging = false;
        u.timer_running = false;
        u.has_media = false;
        u.playing = false;
        let scene = build_full_scene(&u);
        let hud_icon = scene.iter().find(|it| it.id == ElementId::HudIcon).unwrap();
        let hud_status = scene
            .iter()
            .find(|it| it.id == ElementId::HudStatus)
            .unwrap();
        assert_eq!(
            hud_icon.rect.x,
            u.body_w - (hud_status.rect.x + hud_status.rect.w)
        );
        assert_eq!(hud_icon.rect.x, 14.0);
    }

    #[test]
    fn today_compact_tasks_can_share_the_island_with_music() {
        use crate::core::today::CompactToday;
        let mut u = base_ui(visual_state::COMPACT_MUSIC);
        u.indonesian = false;
        u.body_w = CompactToday::TasksMusic.width();
        u.body_h = 36.;
        u.tasks.add_task("Task A");
        u.tasks.add_task("Task B");
        u.tasks.toggle_task(1);
        u.has_media = true;
        u.playing = true;
        u.compact_today = Some(CompactToday::TasksMusic);
        let scene = build_full_scene(&u);
        assert!(scene
            .iter()
            .any(|item| matches!(&item.ink, Ink::Text { text, .. } if text == "1/2 tasks")));
        assert!(scene.iter().any(|item| matches!(
            &item.ink,
            Ink::Glyph(GlyphKind::TaskRing { pct: 50, .. }, _)
        )));
        u.compact_today = Some(CompactToday::Done);
        u.tasks.toggle_task(2);
        let scene = build_full_scene(&u);
        assert!(scene
            .iter()
            .any(|item| matches!(&item.ink, Ink::Glyph(GlyphKind::CheckCircle, _))));
    }

    #[test]
    fn today_compact_matches_music_lyrics_timer_and_battery_geometry() {
        use crate::core::model::SurfaceSkin;
        use crate::core::today::{CompactToday, Occurrence};
        use crate::shell::geometry::measure_weighted;
        let near = |a: f32, b: f32, msg: &str| {
            assert!((a - b).abs() < 0.01, "{msg}: left={a}, right={b}");
        };
        let event = Occurrence {
            uid: "evt-1".into(),
            title: "Standup".into(),
            location: String::new(),
            link: Some("https://meet.google.com/abc-defg-hij".into()),
            start: 1_700_000_000,
            end: 1_700_001_800,
            all_day: false,
            editable: false,
        };

        // Reference Compact Music + Lyrics scene at 1x scale (v2: 3-bar EQ, 12px/500).
        let mut music_ui = base_ui(visual_state::COMPACT_MUSIC);
        music_ui.body_w = CompactToday::AgendaMusic.width();
        music_ui.body_h = 36.;
        music_ui.has_media = true;
        music_ui.playing = true;
        music_ui.lyrics_enabled = true;
        music_ui.lyrics_status = lyric_status::SYNCED;
        music_ui.lyrics_line = "Sample lyric".into();
        let music_scene = build_full_scene(&music_ui);
        let music_bars: Vec<_> = (0..3u8)
            .map(|i| {
                music_scene
                    .iter()
                    .find(|it| it.id == ElementId::VisualizerBar(i))
                    .unwrap()
                    .rect
            })
            .collect();
        let music_lyric = music_scene
            .iter()
            .find(|it| it.id == ElementId::CompactLyric)
            .unwrap();
        let (lyric_size, lyric_weight) = match &music_lyric.ink {
            Ink::Text { size, weight, .. } => (*size, *weight),
            _ => panic!("expected lyric text"),
        };
        assert_eq!(lyric_size, 12.0);
        assert_eq!(lyric_weight, 500);

        // Reference Compact Timer scene (Focus wins over battery in Gogo v2).
        let mut timer_ui = base_ui(visual_state::COMPACT_MUSIC);
        timer_ui.body_w = CompactToday::TimerAgenda.width();
        timer_ui.body_h = 36.;
        timer_ui.timer_running = true;
        timer_ui.timer_text = "24:08".into();
        let timer_scene = build_full_scene(&timer_ui);
        assert!(timer_scene.iter().any(|it| it.id == ElementId::MiniRing));
        let timer_disp = timer_scene
            .iter()
            .find(|it| it.id == ElementId::TimeMainDisplay)
            .unwrap();
        assert!(matches!(timer_disp.ink, Ink::Text { weight: 600, .. }));

        // Check every CompactToday activity against the Today compact slot geometry.
        for activity in [
            CompactToday::TimerAgenda,
            CompactToday::Join,
            CompactToday::Agenda,
            CompactToday::AgendaMusic,
            CompactToday::AgendaBattery,
            CompactToday::Due,
            CompactToday::Tasks,
            CompactToday::TasksMusic,
            CompactToday::Done,
        ] {
            let mut u = base_ui(visual_state::COMPACT_MUSIC);
            u.body_w = activity.width();
            u.body_h = 36.;
            u.agenda_now = event.start - 600;
            u.agenda = vec![event.clone()];
            u.tasks.save_task(None, "Lab DB", Some(event.start - 100));
            u.has_media = true;
            u.playing = matches!(
                activity,
                CompactToday::AgendaMusic | CompactToday::TasksMusic
            );
            u.timer_running = activity == CompactToday::TimerAgenda;
            u.timer_text = "24:08".into();
            u.battery_pct = 82;
            u.show_battery = activity == CompactToday::AgendaBattery;
            u.compact_today = Some(activity);
            if activity == CompactToday::Done {
                u.tasks.toggle_task(1);
            }
            let scene = build_full_scene(&u);
            if activity == CompactToday::TimerAgenda {
                // Gogo v2 Compact Focus preempts Today compact when a timer is running.
                assert!(scene.iter().any(|it| it.id == ElementId::MiniRing));
                assert!(scene.iter().any(|it| it.id == ElementId::TimeMainDisplay));
                assert!(scene.iter().any(|it| it.id == ElementId::CompactTag));
                continue;
            }
            let icon = scene
                .iter()
                .find(|it| it.id == ElementId::TodayIcon(1))
                .unwrap()
                .rect;
            near(icon.w, 17.0, "left icon size matches Today compact slot");
            near(
                icon.x + icon.w * 0.5,
                26.0,
                "left icon centered at 26.0 DIP",
            );

            let label = scene
                .iter()
                .find(|it| it.id == ElementId::TodayLabel(20))
                .unwrap();
            let (sz, wt) = match &label.ink {
                Ink::Text { size, weight, .. } => (*size, *weight),
                _ => panic!("expected primary compact label"),
            };
            near(sz, 13.0, "CompactToday font size matches Today spec");
            assert_eq!(wt, 550, "CompactToday weight matches Today spec");

            if matches!(
                activity,
                CompactToday::AgendaMusic | CompactToday::TasksMusic
            ) {
                let offset = u.body_w - music_ui.body_w;
                for (i, ref_bar) in music_bars.iter().enumerate() {
                    let bar = scene
                        .iter()
                        .find(|it| it.id == ElementId::VisualizerBar(i as u8))
                        .unwrap()
                        .rect;
                    near(bar.w, ref_bar.w, "waveform bar width matches Music");
                    near(bar.h, ref_bar.h, "waveform bar height matches Music");
                    near(bar.y, ref_bar.y, "waveform bar y matches Music");
                    // Today centers its 3-bar EQ at body_w - 26; v2 Music uses pad 14 (body_w - 20).
                    near(
                        bar.x - offset,
                        ref_bar.x - 6.0,
                        "waveform bar x anchored at body_w - 26",
                    );
                }
                near(label.rect.x, 36.0, "music-paired text left inset");
                near(
                    u.body_w - (label.rect.x + label.rect.w),
                    36.0,
                    "music-paired text right inset",
                );
            }

            if activity == CompactToday::AgendaBattery {
                let bat = scene
                    .iter()
                    .find(|it| it.id == ElementId::TodayLabel(21))
                    .unwrap();
                near(
                    bat.rect.x,
                    u.body_w - 52.0,
                    "AgendaBattery readout anchored at right inset",
                );
                near(bat.rect.w, 36.0, "AgendaBattery readout width");
                assert!(!scene.iter().any(|it| it.id == ElementId::TodayIcon(2)));

                // Verify light skin matches too.
                u.skin = SurfaceSkin::WarmPaper;
                let light_scene = build_full_scene(&u);
                let light_bat = light_scene
                    .iter()
                    .find(|it| it.id == ElementId::TodayLabel(21))
                    .unwrap();
                assert!(matches!(
                    light_bat.ink,
                    Ink::Text {
                        size: 12.0,
                        weight: 700,
                        color: (18, 105, 61, 255),
                        ..
                    }
                ));
            }
        }

        // Verify trailing and paired labels fit comfortably in both languages.
        for (text, size, weight, max_w) in [
            ("Terlambat", 12.0, 550, 62.0),
            ("Overdue", 12.0, 550, 62.0),
            ("Seharian", 12.0, 550, 52.0),
            ("All day", 12.0, 550, 52.0),
            ("18 mnt", 12.0, 550, 52.0),
            ("12/20", 12.0, 550, 36.0),
            ("100%", 12.0, 700, 36.0),
            ("12/20 tugas", 13.0, 550, 102.0),
            ("09:30 · 18 mnt", 13.0, 550, 136.0),
            ("14:00 · Seharian", 13.0, 550, 112.0),
            ("24:08", 16.0, 600, 86.0),
        ] {
            let w = measure_weighted(text, size, weight).unwrap();
            assert!(
                w <= max_w,
                "label {text:?} ({w:.2} DIP) overflows slot {max_w:.2} DIP"
            );
        }
    }

    #[test]
    fn expanded_today_matches_notes_segment_and_hig_tokens() {
        use crate::app::widgets::snapshot_with_target;
        use crate::core::{
            layout::{compute_geometry_for_state, WorkAreaDip},
            model::{
                AppConfig, AppState, PanelMode, PanelScale, PanelTab, SurfaceSkin, VisualState,
            },
            today::TodayTab,
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} != {b}");

        let notes_state = AppState {
            config: AppConfig {
                scale: PanelScale::Standard,
                ..Default::default()
            },
            active_mode: PanelMode::Notes,
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        let ng = compute_geometry_for_state(&notes_state, WorkAreaDip::default(), 1.0);
        let n_scene = build_full_scene(&snapshot_with_target(&notes_state, &ng, &ng, 0));
        let n_tab0 = n_scene
            .iter()
            .find(|i| i.id == ElementId::NotesTabLabel(0))
            .unwrap()
            .rect;
        let n_ind = n_scene
            .iter()
            .find(|i| i.id == ElementId::NotesTabSelected)
            .unwrap()
            .rect;

        let mut today_state = AppState {
            config: AppConfig {
                scale: PanelScale::Standard,
                ..Default::default()
            },
            active_mode: PanelMode::Today,
            active_tab: PanelTab::Tasks,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        let tg = compute_geometry_for_state(&today_state, WorkAreaDip::default(), 1.0);
        let t_scene = build_full_scene(&snapshot_with_target(&today_state, &tg, &tg, 0));
        let t_tab0 = t_scene
            .iter()
            .find(|i| i.id == ElementId::TodayLabel(0))
            .unwrap()
            .rect;
        let t_ind = t_scene
            .iter()
            .find(|i| i.id == ElementId::TodayTabSelected)
            .unwrap()
            .rect;
        assert!(!t_scene.iter().any(|i| i.id == ElementId::TodayPlate(0)));
        assert!(!t_scene.iter().any(|i| i.id == ElementId::TodayPlate(1)));
        near(t_tab0.x, n_tab0.x);
        near(t_tab0.y, n_tab0.y);
        near(t_tab0.h, n_tab0.h);
        near(t_ind.y, n_ind.y);
        near(t_ind.w, 18.0);
        near(t_ind.h, 2.5);
        near(n_ind.w, 18.0);
        near(n_ind.h, 2.5);
        near(t_ind.x, t_tab0.x + (t_tab0.w - 18.0) * 0.5);
        assert!(matches!(
            t_scene
                .iter()
                .find(|i| i.id == ElementId::TodayTabSelected)
                .unwrap()
                .ink,
            Ink::Pill {
                fill: (255, 255, 255, 255),
                radius,
                border: None,
                ..
            } if (radius - 1.25).abs() < 0.01
        ));
        assert!(matches!(
            t_scene
                .iter()
                .find(|i| i.id == ElementId::TodayLabel(1))
                .unwrap()
                .ink,
            Ink::Text {
                size: 14.0,
                weight: 400,
                color: (110, 110, 115, 255),
                ..
            }
        ));

        // Empty Agenda primary CTA is high-contrast white/black on OLED.
        let cta = t_scene
            .iter()
            .find(|i| i.id == ElementId::TodayPlate(2))
            .unwrap();
        assert!(matches!(
            cta.ink,
            Ink::Pill {
                fill: (255, 255, 255, 255),
                ..
            }
        ));
        let empty_title = t_scene
            .iter()
            .find(|i| i.id == ElementId::TodayLabel(5))
            .unwrap();
        assert!(matches!(
            empty_title.ink,
            Ink::Text {
                size: 16.0,
                weight: 600,
                ..
            }
        ));

        // Warm Paper empty CTA uses dark fill + white label, and unchecked task ring is circular.
        today_state.config.surface_skin = SurfaceSkin::WarmPaper;
        today_state.today_tab = TodayTab::Tasks;
        today_state.tasks.add_task("Buy milk");
        let tg = compute_geometry_for_state(&today_state, WorkAreaDip::default(), 1.0);
        let t_scene = build_full_scene(&snapshot_with_target(&today_state, &tg, &tg, 0));
        let check = t_scene
            .iter()
            .find(|i| i.id == ElementId::TaskRowCheck(0))
            .unwrap();
        assert!(matches!(
            check.ink,
            Ink::Pill { radius, .. } if (radius - 8.0).abs() < 0.01
        ));
        today_state.tasks.items.clear();
        let tg = compute_geometry_for_state(&today_state, WorkAreaDip::default(), 1.0);
        let t_scene = build_full_scene(&snapshot_with_target(&today_state, &tg, &tg, 0));
        let cta = t_scene
            .iter()
            .find(|i| i.id == ElementId::TodayPlate(2))
            .unwrap();
        assert!(matches!(
            cta.ink,
            Ink::Pill {
                fill: (25, 25, 31, 255),
                ..
            }
        ));
        // Warm Paper active/inactive typographic tab colors.
        assert!(matches!(
            t_scene
                .iter()
                .find(|i| i.id == ElementId::TodayLabel(1))
                .unwrap()
                .ink,
            Ink::Text {
                size: 14.0,
                weight: 600,
                color: (24, 24, 31, 255),
                ..
            }
        ));
        assert!(matches!(
            t_scene
                .iter()
                .find(|i| i.id == ElementId::TodayLabel(0))
                .unwrap()
                .ink,
            Ink::Text {
                size: 14.0,
                weight: 400,
                color: (142, 142, 147, 255),
                ..
            }
        ));
    }

    #[test]
    fn pomodoro_done_hud_uses_gogo_mascot_and_actions() {
        use crate::core::model::{HudKind, SurfaceSkin};
        use crate::ui::view_model::HudView;
        for skin in [SurfaceSkin::AppleOled, SurfaceSkin::WarmPaper] {
            let mut u = base_ui(visual_state::HUD);
            u.visible = true;
            u.skin = skin;
            u.body_w = 256.;
            u.body_h = 84.;
            u.timer_minutes = 25;
            u.break_minutes = 5;
            u.sessions_done = 2;
            u.layout.done_actions = [
                UiRect {
                    x: 16.,
                    y: 48.,
                    w: 84.,
                    h: 28.,
                },
                UiRect {
                    x: 108.,
                    y: 48.,
                    w: 132.,
                    h: 28.,
                },
            ];
            u.hud = Some(HudView {
                kind: HudKind::PomodoroDone,
                value_pct: 0,
                flag: false,
            });
            let scene = build_full_scene(&u);
            let mascot = scene
                .iter()
                .find(|i| i.id == ElementId::GogoMascot)
                .expect("PomodoroDone Gogo mascot");
            assert!((mascot.rect.x - 16.).abs() < 0.01);
            assert!((mascot.rect.y - 11.).abs() < 0.01);
            assert!((mascot.rect.w - 32.).abs() < 0.01);
            assert!((mascot.rect.h - 32.).abs() < 0.01);
            let sess = scene
                .iter()
                .find(|i| i.id == ElementId::HudStatus)
                .expect("PomodoroDone session label");
            assert!((sess.rect.x + sess.rect.w - 240.).abs() < 0.01);
            assert!(scene.iter().any(|i| i.id == ElementId::DoneAction(0)));
            assert!(scene.iter().any(|i| i.id == ElementId::DoneAction(1)));
        }
    }

    #[test]
    fn today_tasks_orders_due_rows_and_keeps_completed_tasks_visible() {
        use crate::core::today::TodayTab;
        let mut u = base_ui(visual_state::EXPANDED);
        u.active_tab = 3;
        u.today_tab = TodayTab::Tasks;
        u.body_w = 412.;
        u.body_h = 292.;
        let empty = build_full_scene(&u);
        assert!(empty.iter().any(|i| i.id == ElementId::TodayLabel(5)));
        u.tasks.save_task(None, "Dated", Some(2000));
        u.tasks.save_task(None, "Undated", None);
        u.tasks.save_task(None, "Earlier", Some(1000));
        u.tasks.save_task(None, "Complete", None);
        u.tasks.toggle_task(4);
        let scene = build_full_scene(&u);
        let ink = |id| &scene.iter().find(|item| item.id == id).unwrap().ink;
        assert!(
            matches!(ink(ElementId::TodayLabel(10)), Ink::Text { text, .. } if text == "Earlier")
        );
        assert!(
            matches!(ink(ElementId::TodayLabel(12)), Ink::Text { text, .. } if text == "Undated")
        );
        assert!(matches!(
            ink(ElementId::TaskRowCheck(3)),
            Ink::Glyph(GlyphKind::CheckCircle, _)
        ));
    }

    #[test]
    fn today_inline_composer_renders_task_and_event_in_both_skins_and_languages() {
        use crate::core::model::SurfaceSkin;
        use crate::core::today::TodayComposer;
        for (skin, indonesian) in [
            (SurfaceSkin::AppleOled, false),
            (SurfaceSkin::WarmPaper, true),
        ] {
            let mut u = base_ui(visual_state::EXPANDED);
            u.active_tab = 3;
            u.skin = skin;
            u.indonesian = indonesian;
            u.body_w = 412.;
            u.body_h = 242.;
            u.today_composer = TodayComposer::Task {
                id: Some(1),
                title: "Ship inline composer".into(),
                due: "2026-12-21 15:00".into(),
                active_field: 0,
                caret: 20,
                all_selected: false,
                error: Some(crate::core::today::TodayComposerError::InvalidInput),
                picker: None,
            };
            let scene = build_full_scene(&u);
            assert!(scene
                .iter()
                .any(|i| i.id == ElementId::TodayComposerValue(0)));
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(52))); // date chip
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(53))); // time chip
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(46))); // inline error
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(47))); // delete
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(48))); // cancel
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(49))); // save

            u.body_h = 370.;
            u.today_composer = TodayComposer::Event {
                uid: "manual:1".into(),
                editing: false,
                title: "Design review".into(),
                start: "2026-12-21 10:00".into(),
                end: "2026-12-21 10:30".into(),
                location: "Room A".into(),
                link: String::new(),
                active_field: 0,
                caret: 13,
                all_selected: false,
                error: None,
                picker: None,
            };
            let scene = build_full_scene(&u);
            for i in [0u8, 3, 4] {
                assert!(scene
                    .iter()
                    .any(|item| item.id == ElementId::TodayComposerValue(i)));
            }
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(51))); // start date chip
            assert!(scene.iter().any(|i| i.id == ElementId::TodayLabel(54))); // end date chip
            assert!(!scene.iter().any(|i| i.id == ElementId::TodayLabel(46))); // no error
            assert!(!scene.iter().any(|i| i.id == ElementId::TodayLabel(47))); // no delete for new

            // Picker z-order: selected-day circle (TodayPlate 30) and chip plates (20..=23)
            // must ALWAYS precede their text labels so pooled compositor sprites never cover text.
            u.body_h = 432.;
            u.today_composer = TodayComposer::Task {
                id: None,
                title: "Z-order test".into(),
                due: "2026-12-10 14:45".into(),
                active_field: 0,
                caret: 12,
                all_selected: false,
                error: None,
                picker: Some(crate::core::today::TodayPickerState {
                    target: crate::core::today::TodayPickerTarget::TaskDue,
                    view_year: 2026,
                    view_month: 12,
                }),
            };
            let scene = build_full_scene(&u);
            let pos = |id| scene.iter().position(|item| item.id == id);
            let sel_circle = pos(ElementId::TodayPlate(30)).expect("selected day plate");
            let first_day_lbl = pos(ElementId::TodayLabel(80)).expect("first calendar day label");
            assert!(sel_circle < first_day_lbl);
            assert!(
                pos(ElementId::TodayPlate(22)).unwrap() < pos(ElementId::TodayLabel(52)).unwrap()
            );
            assert!(
                pos(ElementId::TodayPlate(23)).unwrap() < pos(ElementId::TodayLabel(53)).unwrap()
            );
        }
    }

    #[test]
    fn today_composer_chips_are_borderless_and_error_rows_have_clearance() {
        use crate::core::layout::{
            compute_geometry_for_state, WorkAreaDip, TODAY_EVENT_COMPOSER_HEIGHT_DIP,
            TODAY_EVENT_PICKER_HEIGHT_DIP, TODAY_TASK_COMPOSER_HEIGHT_DIP,
            TODAY_TASK_PICKER_HEIGHT_DIP,
        };
        use crate::core::model::{AppState, PanelTab, SurfaceSkin, VisualState};
        use crate::core::today::{
            TodayComposer, TodayComposerError, TodayPickerState, TodayPickerTarget,
        };

        let assert_borderless_chips = |scene: &[SceneItem], label: &str, plates: &[u8]| {
            for &plate in plates {
                let item = scene
                    .iter()
                    .find(|i| i.id == ElementId::TodayPlate(plate))
                    .unwrap_or_else(|| panic!("{label}: missing TodayPlate({plate})"));
                match item.ink {
                    Ink::Pill { border, .. } => {
                        assert_eq!(
                            border, None,
                            "{label}: TodayPlate({plate}) must not have a border stroke"
                        );
                    }
                    _ => panic!("{label}: TodayPlate({plate}) must be a pill"),
                }
            }
        };

        let cases = [
            (
                "task_closed",
                TODAY_TASK_COMPOSER_HEIGHT_DIP,
                ElementId::TodayPlate(22),
                TodayComposer::Task {
                    id: Some(1),
                    title: "Ship fix".into(),
                    due: "2026-12-21 15:00".into(),
                    active_field: 0,
                    caret: 8,
                    all_selected: false,
                    error: Some(TodayComposerError::InvalidInput),
                    picker: None,
                },
            ),
            (
                "task_picker_open",
                TODAY_TASK_PICKER_HEIGHT_DIP,
                ElementId::TodayPlate(27),
                TodayComposer::Task {
                    id: Some(1),
                    title: "Ship fix".into(),
                    due: "2026-12-21 15:00".into(),
                    active_field: 0,
                    caret: 8,
                    all_selected: false,
                    error: Some(TodayComposerError::InvalidInput),
                    picker: Some(TodayPickerState {
                        target: TodayPickerTarget::TaskDue,
                        view_year: 2026,
                        view_month: 12,
                    }),
                },
            ),
            (
                "event_closed",
                TODAY_EVENT_COMPOSER_HEIGHT_DIP,
                ElementId::TodayPlate(14),
                TodayComposer::Event {
                    uid: "manual:1".into(),
                    editing: true,
                    title: "Review".into(),
                    start: "2026-12-21 10:00".into(),
                    end: "2026-12-21 10:30".into(),
                    location: String::new(),
                    link: String::new(),
                    active_field: 0,
                    caret: 6,
                    all_selected: false,
                    error: Some(TodayComposerError::InvalidInput),
                    picker: None,
                },
            ),
            (
                "event_picker_open_start",
                TODAY_EVENT_PICKER_HEIGHT_DIP,
                ElementId::TodayPlate(27),
                TodayComposer::Event {
                    uid: "manual:1".into(),
                    editing: true,
                    title: "Review".into(),
                    start: "2026-12-21 10:00".into(),
                    end: "2026-12-21 10:30".into(),
                    location: String::new(),
                    link: String::new(),
                    active_field: 0,
                    caret: 6,
                    all_selected: false,
                    error: Some(TodayComposerError::InvalidInput),
                    picker: Some(TodayPickerState {
                        target: TodayPickerTarget::EventStart,
                        view_year: 2026,
                        view_month: 12,
                    }),
                },
            ),
            (
                "event_picker_open_end",
                TODAY_EVENT_PICKER_HEIGHT_DIP,
                ElementId::TodayPlate(27),
                TodayComposer::Event {
                    uid: "manual:1".into(),
                    editing: true,
                    title: "Review".into(),
                    start: "2026-12-21 10:00".into(),
                    end: "2026-12-21 10:30".into(),
                    location: String::new(),
                    link: String::new(),
                    active_field: 0,
                    caret: 6,
                    all_selected: false,
                    error: Some(TodayComposerError::InvalidInput),
                    picker: Some(TodayPickerState {
                        target: TodayPickerTarget::EventEnd,
                        view_year: 2026,
                        view_month: 12,
                    }),
                },
            ),
        ];

        for skin in [SurfaceSkin::AppleOled, SurfaceSkin::WarmPaper] {
            for (name, panel_h, above_id, composer) in &cases {
                let mut u = base_ui(visual_state::EXPANDED);
                u.active_tab = 3;
                u.skin = skin;
                u.layout.ui_scale = 1.0;
                u.body_w = 412.;
                u.body_h = *panel_h;
                u.today_composer = composer.clone();
                let scene = build_full_scene(&u);
                let plates: &[u8] = if *name == "task_picker_open" {
                    &[22, 23]
                } else {
                    &[21, 22, 23]
                };
                assert_borderless_chips(&scene, name, plates);
                if *name == "task_closed" {
                    let date_chip = scene
                        .iter()
                        .find(|i| i.id == ElementId::TodayPlate(22))
                        .unwrap();
                    if let Ink::Pill { fill, .. } = date_chip.ink {
                        let expected_alpha = if skin.is_light() { 26 } else { 38 };
                        assert_eq!(
                            fill.3, expected_alpha,
                            "{name} ({skin:?}): unexpected active chip alpha"
                        );
                    }
                }

                let above = scene
                    .iter()
                    .find(|i| i.id == *above_id)
                    .unwrap_or_else(|| panic!("{name}: missing above control"));
                let error = scene
                    .iter()
                    .find(|i| i.id == ElementId::TodayLabel(46))
                    .unwrap_or_else(|| panic!("{name}: missing error label"));
                let save = scene
                    .iter()
                    .find(|i| i.id == ElementId::TodayPlate(16))
                    .unwrap_or_else(|| panic!("{name}: missing save button"));

                let above_bottom = above.rect.y + above.rect.h;
                let error_y = error.rect.y;
                let action_y = save.rect.y;
                assert!(
                    error_y >= above_bottom + 8.0,
                    "{name}: error_y ({error_y}) must be >= above_bottom + 8 ({})",
                    above_bottom + 8.0
                );
                assert!(
                    action_y >= error_y + 20.0,
                    "{name}: action_y ({action_y}) must be >= error_y + 20 ({})",
                    error_y + 20.0
                );
                assert!(
                    *panel_h >= action_y + 30.0 + 14.0,
                    "{name}: panel_h ({panel_h}) must be >= action_y + 44 ({})",
                    action_y + 44.0
                );

                // Cross-check layout hit rects match rendered action row y & panel height.
                let state = AppState {
                    panel_open: true,
                    visual_state: VisualState::Expanded,
                    active_tab: PanelTab::Tasks,
                    today_composer: composer.clone(),
                    ..Default::default()
                };
                let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.0);
                let f = g.ui_scale;
                assert!((g.local_body.height - *panel_h * f).abs() < 0.01);
                let hit_action_y = (g.today.composer_save.y - g.local_body.y) / f;
                assert!(
                    (hit_action_y - action_y).abs() < 0.01,
                    "{name}: layout composer_save.y ({hit_action_y}) != rendered action_y ({action_y})"
                );
                assert!(
                    (g.today.composer_cancel.y - g.today.composer_save.y).abs() < 0.01,
                    "{name}: cancel y != save y"
                );
                assert!(
                    (g.today.composer_delete.y - g.today.composer_save.y).abs() < 0.01,
                    "{name}: delete y != save y"
                );
            }
        }
    }

    #[test]
    fn picker_centers_icons_and_names_even_during_playback() {
        use crate::core::model::SurfaceSkin;

        let make_picker = |skin: SurfaceSkin| {
            let mut u = base_ui(visual_state::EXPANDED);
            u.mode_grid_open = true;
            u.indonesian = false;
            u.skin = skin;
            u.grid_items = [
                (0, "Music", false),
                (1, "Focus", false),
                (2, "Today", true),
                (8, "Notes", false),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (kind, name, selected))| GridModeView {
                kind,
                name: name.into(),
                accent: (255, 255, 255),
                selected,
                focused: false,
                rect: UiRect {
                    x: 22.0 + i as f32 * 94.0,
                    y: 48.0,
                    w: 86.0,
                    h: 84.0,
                },
            })
            .collect();
            u
        };

        let mut u = make_picker(SurfaceSkin::AppleOled);
        u.has_media = true;
        u.playing = true;
        let scene = build_full_scene(&u);
        assert!(scene.iter().any(|i| matches!(
            i,
            SceneItem {
                id: ElementId::ModeGridIcon(2),
                ink: Ink::Glyph(GlyphKind::Calendar, (250, 250, 250, 255)),
                ..
            }
        )));
        let active_tile = scene
            .iter()
            .find(|i| i.id == ElementId::ModeGridTile(2))
            .unwrap();
        assert!(matches!(
            active_tile.ink,
            Ink::Pill {
                fill: (41, 41, 45, 255),
                border: Some((255, 255, 255, 36)),
                border_width,
                ..
            } if (border_width - 0.9).abs() < 0.01
        ));
        for i in [0, 1, 2, 8] {
            let rect = |id| scene.iter().find(|item| item.id == id).unwrap().rect;
            let tile = rect(ElementId::ModeGridTile(i));
            let icon = rect(ElementId::ModeGridIcon(i));
            let label = rect(ElementId::ModeGridLabel(i));
            assert_eq!((icon.w, icon.h), (22., 22.));
            assert_eq!(icon.x, tile.x + 32.);
            assert_eq!(icon.y, tile.y + 17.);
            assert_eq!(label.y, tile.y + 51.);
        }
        assert!(!scene.iter().any(|item| item.id == ElementId::Cover));
        u.skin = SurfaceSkin::WarmPaper;
        let paper_done = build_full_scene(&u);
        let paper_active = paper_done
            .iter()
            .find(|i| i.id == ElementId::ModeGridTile(2))
            .unwrap();
        assert!(matches!(
            paper_active.ink,
            Ink::Pill {
                fill: (255, 255, 255, 255),
                border: Some((25, 25, 31, 24)),
                border_width,
                ..
            } if (border_width - 0.9).abs() < 0.01
        ));
    }
}
