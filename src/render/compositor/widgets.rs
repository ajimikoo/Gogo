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
                } else if u.active_tab == 3 {
                    super::today::build(&mut b, u);
                } else if u.active_tab == crate::core::model::PanelTab::Notes as i32 {
                    super::notes::build(&mut b, u);
                } else {
                    build_expanded_music(&mut b, u);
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
                ElementId::TimeBtnLabel(2)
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
            if *color == RIM_DARK {
                *color = (fg.0, fg.1, fg.2, 26);
            } else if *color == POMO_AMBER || *color == FOCUS_AMBER {
                *color = (170, 80, 0, color.3);
            } else if *color == POMO_GREEN || *color == BATTERY_GREEN {
                *color = (18, 119, 75, color.3);
            } else if *color == FG_SECONDARY || *color == FG_DIM {
                *color = (87, 87, 95, color.3);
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

fn build_compact_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    );
    use crate::core::model::Signal;
    let signal = Signal::resolve(
        u.timer_running,
        u.show_battery,
        u.has_media || u.playing,
        u.playing,
    );
    if let Some(activity) = u.compact_today {
        build_compact_today(b, u, activity);
        return;
    }
    let lyric = u.caller.is_none()
        && signal.lyrics(u.playing)
        && u.lyrics_enabled
        && matches!(
            u.lyrics_status,
            lyric_status::SYNCED | lyric_status::SIMULATED
        )
        && !u.lyrics_line.trim().is_empty();

    // Center slot: clock, countdown, or single-line lyric
    if !lyric && !u.timer_running {
        let (hh, mm) = u.clock_text.split_once(':').unwrap_or(("00", "00"));
        for (id, dx, w, text) in [
            (ElementId::ClockDigits(true), -24.5, 22., hh),
            (ElementId::CompactColon, -2.5, 5., ":"),
            (ElementId::ClockDigits(false), 2.5, 22., mm),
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
                16.0 * f,
                600,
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
        let inset = 36. * f;
        b.text(
            if lyric {
                ElementId::CompactLyric
            } else {
                ElementId::TimeMainDisplay
            },
            UiRect {
                x: inset,
                y: 0.,
                w: u.body_w - 2. * inset,
                h: u.body_h,
            },
            text,
            if u.timer_running { 16.0 } else { 13.0 } * f,
            if u.timer_running { 600 } else { 550 },
            WHITE,
            TextAlign::Center,
            false,
            RevealGroup::Shared,
        );
    }

    // Activity-First left & right slots (no mascot eyes)
    if u.caller.is_some() {
        b.glyph(
            ElementId::CallIcon,
            UiRect {
                x: 16. * f,
                y: (u.body_h - 20. * f) * 0.5,
                w: 20. * f,
                h: 20. * f,
            },
            GlyphKind::Handset,
            (255, 86, 86, 255),
            RevealGroup::Shared,
        );
        return;
    }

    match signal {
        Signal::Idle => {}
        Signal::Timer => {
            let accent = if u.break_mode { POMO_GREEN } else { POMO_AMBER };
            let ring_sz = 17. * f;
            b.glyph(
                ElementId::MiniRing,
                UiRect {
                    x: 26. * f - ring_sz * 0.5,
                    y: (u.body_h - ring_sz) * 0.5,
                    w: ring_sz,
                    h: ring_sz,
                },
                GlyphKind::Ring(u.timer_progress),
                accent,
                RevealGroup::Chrome,
            );
            if u.playing {
                waveform(b, u, u.body_w - 26. * f, u.body_h * 0.5, f, 1.0, true);
            } else if u.show_battery {
                let pct_col = if light {
                    (18, 105, 61, 255)
                } else {
                    (68, 217, 143, 255)
                };
                b.text(
                    ElementId::HudStatus,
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
                    RevealGroup::Chrome,
                );
            }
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
                    x: 26. * f - bat_sz * 0.5,
                    y: (u.body_h - bat_sz) * 0.5,
                    w: bat_sz,
                    h: bat_sz,
                },
                GlyphKind::Battery,
                bat_col,
                RevealGroup::Chrome,
            );
            let pct_col = if light {
                (18, 105, 61, 255)
            } else {
                (68, 217, 143, 255)
            };
            b.text(
                ElementId::HudStatus,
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
                RevealGroup::Chrome,
            );
        }
        Signal::Wave | Signal::Pause => {
            let cover_rect = if u.layout.cover.w > 1.0 {
                u.layout.cover
            } else {
                UiRect {
                    x: 16. * f,
                    y: (u.body_h - 20. * f) * 0.5,
                    w: 20. * f,
                    h: 20. * f,
                }
            };
            let radius = if u.layout.cover_radius > 0.0 {
                u.layout.cover_radius
            } else {
                4.5 * f
            };
            b.cover(
                ElementId::Cover,
                cover_rect,
                u.cover.clone(),
                u.accent,
                u.cover_seed,
                radius,
            );
            waveform(
                b,
                u,
                u.body_w - 26. * f,
                u.body_h * 0.5,
                f,
                1.0,
                signal == Signal::Wave,
            );
        }
    }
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
    let bar_gap = 1.8 * s;
    let heights = if playing {
        [13., 17., 15., 10.]
    } else {
        [5., 9., 7., 4.]
    };
    let bar_col = if playing {
        (r, g, bl, 238)
    } else {
        FG_SECONDARY
    };
    let total_w = 4.0 * bar_w + 3.0 * bar_gap;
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
        let (secondary, primary, title, detail) = crate::shell::geometry::pomodoro_done_copy(
            id,
            u.break_mode,
            u.timer_minutes.max(0) as u32,
            u.break_minutes,
            u.sessions_done,
            u.daily_focus_sessions,
        );
        let lit = u.daily_focus_sessions.min(4) as u8;
        let ring_green = if light {
            (29, 122, 67, 255)
        } else {
            (48, 209, 88, 255)
        };
        b.glyph(
            HudIcon,
            rect(22., 10., 38., 38.),
            GlyphKind::ClosingRing(lit),
            ring_green,
            Chrome,
        );
        b.text(
            HudValue,
            rect(70., 10.5, w - 93., 20.),
            title,
            15. * f,
            625,
            WHITE,
            TextAlign::Left,
            false,
            Primary,
        );
        b.track_last(-0.02);
        b.text(
            HudDetail,
            rect(70., 31.5, w - 93., 16.),
            detail,
            12. * f,
            550,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            Primary,
        );
        for (i, text) in [secondary.as_str(), primary.as_str()]
            .into_iter()
            .enumerate()
        {
            let r = u.layout.done_actions[i];
            let hovered = (i == 0 && u.hovered_zone == HitZone::PomodoroDismiss)
                || (i == 1 && u.hovered_zone == HitZone::PomodoroContinue);
            // Mockup: #skip transparent (hover #8883), .yes = var(--ink) bg + var(--inverse) text
            let pill_fill = if i == 0 {
                if hovered {
                    (136, 136, 136, 51)
                } else {
                    (0, 0, 0, 0)
                }
            } else if light {
                (23, 23, 28, 255)
            } else {
                WHITE
            };
            let text_col = if i == 0 {
                if hovered {
                    WHITE
                } else {
                    FG_SECONDARY
                }
            } else if light {
                WHITE
            } else {
                (20, 20, 25, 255)
            };
            b.pill(DoneAction(i as u8), r, pill_fill, 14. * f, None, Controls);
            b.text(
                DoneLabel(i as u8),
                r,
                text,
                13. * f,
                550,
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
    // Volume / Mute / Brightness: centered [icon(22) + gap(10) + meter(122x5)] matching mockup #hud + #meter
    let kind_glyph = match hud.kind {
        HudKind::Mute => GlyphKind::SpeakerMuted,
        HudKind::Brightness => GlyphKind::Sun,
        _ => GlyphKind::Speaker,
    };
    let icon_sz = 22.0 * f;
    let gap = 10.0 * f;
    let track_w = (122.0 * f).min((u.body_w - 68.0 * f).max(64.0 * f));
    let icon_w = 26. * f;
    let total_w = icon_w + gap + track_w;
    let start_x = (u.body_w - total_w) * 0.5;
    let cy = u.body_h * 0.5;
    b.glyph(
        ElementId::HudIcon,
        UiRect {
            x: start_x,
            y: cy - icon_sz * 0.5,
            w: icon_w,
            h: icon_sz,
        },
        kind_glyph,
        WHITE,
        RevealGroup::Chrome,
    );
    let track_x = start_x + icon_w + gap;
    let track_h = 5.0 * f;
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
    let mode_hover = u.hovered_zone == HitZone::HeaderMode;
    let settings_hover = u.hovered_zone == HitZone::HeaderSettings;
    if pin_hover {
        b.pill(
            ElementId::HoverPill(0),
            l.header_pin,
            (153, 153, 153, 34),
            pill_radius(l.header_pin, f),
            None,
            RevealGroup::Shared,
        );
    }
    if u.mode_grid_open {
        b.pill_bw(
            ElementId::HeaderPinIcon,
            centered(l.header_pin, 4. * f),
            if u.pinned { WHITE } else { (0, 0, 0, 0) },
            2. * f,
            Some((169, 169, 179, 255)),
            0.8,
            RevealGroup::Shared,
        );
    } else {
        b.push(
            ElementId::HeaderPinIcon,
            centered(l.header_pin, 15. * f),
            Ink::Glyph(
                GlyphKind::Lock(u.pinned),
                if u.pinned || pin_hover {
                    WHITE
                } else {
                    FG_SECONDARY
                },
            ),
            if u.pinned || pin_hover { 1.0 } else { 0.76 },
            RevealGroup::Shared,
        );
    }
    if settings_hover {
        b.pill(
            ElementId::HoverPill(2),
            l.header_settings,
            (153, 153, 153, 34),
            pill_radius(l.header_settings, f),
            None,
            RevealGroup::Shared,
        );
    }
    b.push(
        ElementId::HeaderSettingsIcon,
        centered(
            l.header_settings,
            if u.mode_grid_open { 13. } else { 17. } * f,
        ),
        Ink::Glyph(
            if u.mode_grid_open {
                GlyphKind::Gear
            } else {
                GlyphKind::Settings
            },
            if settings_hover { WHITE } else { FG_SECONDARY },
        ),
        if settings_hover { 1.0 } else { 0.76 },
        RevealGroup::Shared,
    );
    if mode_hover {
        b.pill(
            ElementId::HoverPill(1),
            l.header_mode,
            (153, 153, 153, 34),
            pill_radius(l.header_mode, f),
            None,
            RevealGroup::Shared,
        );
    }
    let mut clock = l.header_clock;
    // Nudge up 1 DIP to optically center Segoe UI Variable cap-height inside HeaderMode.
    clock.y = l.header_mode.y + (l.header_mode.h - clock.h) * 0.5 - 1.0 * f;
    let time = if let Some((date, time)) = u.clock_text.split_once("  ") {
        use crate::shell::geometry::measure_weighted;
        // Measure the real date (changes once per day) and keep tabular "00:00" for time
        // so minute ticks never shift the clock anchor.
        let date_width = measure_weighted(date, 12., 500).unwrap_or(64.).ceil() * f;
        let time_width = measure_weighted("00:00", 13.12, 600).unwrap_or(35.).ceil() * f;
        let bleed = 3. * f;
        let gap = 7. * f;
        let center = l.header_mode.x + l.header_mode.w * 0.5;
        let start = center - (date_width + gap + time_width) * 0.5;
        b.text(
            ElementId::HeaderDate,
            UiRect {
                x: start - bleed,
                w: date_width + 2. * bleed,
                ..clock
            },
            date,
            12. * f,
            if u.mode_grid_open { 600 } else { 500 },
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
        if u.mode_grid_open { 12. } else { 13.12 } * f,
        600,
        WHITE,
        TextAlign::Center,
        false,
        RevealGroup::Shared,
    );
    if !u.mode_grid_open && !u.grid_items.is_empty() {
        let gap = 5. * f;
        let dot_h = 4. * f;
        let empty_music =
            u.active_tab == crate::core::model::PanelTab::Music as i32 && !u.has_media;
        let dots_y = u.body_h - if empty_music { 12. } else { 10. } * f;
        let total_w: f32 = u
            .grid_items
            .iter()
            .map(|it| if it.selected { 15. } else { 4. } * f)
            .sum::<f32>()
            + gap * (u.grid_items.len().saturating_sub(1) as f32);
        let mut x = (u.body_w - total_w) * 0.5;
        let dots_op = if u.pages_visible { 0.8 } else { 0.0 };
        for (i, item) in u.grid_items.iter().enumerate() {
            let w = if item.selected { 15. } else { 4. } * f;
            b.push(
                ElementId::HeaderModeDot(i as u8),
                UiRect {
                    x,
                    y: dots_y,
                    w,
                    h: dot_h,
                },
                Ink::Pill {
                    fill: if item.selected {
                        WHITE
                    } else {
                        (150, 150, 153, 136)
                    },
                    radius: dot_h * 0.5,
                    border: None,
                    border_width: 0.0,
                },
                dots_op,
                RevealGroup::Chrome,
            );
            x += w + gap;
        }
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
fn build_expanded_music(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    if !u.has_media {
        let title = if u.indonesian {
            "Tidak ada musik"
        } else {
            "No music"
        };
        let hint = if u.indonesian {
            "Pilih lagu untuk memulai"
        } else {
            "Choose a song to start"
        };
        b.pill(
            ElementId::LyricsBoxBg,
            u.layout.cover,
            (133, 133, 139, 36),
            18. * f,
            None,
            RevealGroup::Primary,
        );
        b.glyph(
            ElementId::NoMediaNote,
            centered(u.layout.cover, 30. * f),
            GlyphKind::MusicNote,
            FG_SECONDARY,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaTitle,
            u.layout.title,
            title,
            18. * f,
            625,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::NoMediaHint,
            UiRect {
                x: u.layout.title.x,
                y: u.layout.subtitle_y,
                w: u.layout.title.w,
                h: 19. * f,
            },
            hint,
            14. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        return;
    }
    // Shared album cover (80x80, r=18)
    {
        let cover_radius = if u.layout.cover_radius > 0.0 {
            u.layout.cover_radius
        } else {
            18.0 * f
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
            18. * f,
            625,
            WHITE,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
        b.text(
            ElementId::TrackArtist,
            UiRect {
                x: u.layout.title.x,
                y: u.layout.subtitle_y,
                w: u.layout.title.w,
                h: 19.0 * f,
            },
            &u.artist,
            14. * f,
            400,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Primary,
        );
    }
    // Expanded Lyrics panel (no vertical divider)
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
        let wide = lb.y < 100. * f;
        let has_lyrics = matches!(
            u.lyrics_status,
            lyric_status::SYNCED | lyric_status::SIMULATED | lyric_status::UNSYNCED
        );
        if has_lyrics
            && (!u.lyrics_line.is_empty()
                || !u.lyrics_prev_line.is_empty()
                || !u.lyrics_next_line.is_empty())
        {
            let align = TextAlign::Left;
            let pad_l = 4.0 * f;
            let pad_r = 4.0 * f;
            let lw = (lb.w - pad_l - pad_r).max(20.0);
            let (prev_y, prev_h, active_y, active_h, next_y, next_h) = if wide {
                (
                    lb.y + 3.0 * f,
                    34.0 * f,
                    lb.y + 45.0 * f,
                    48.0 * f,
                    lb.y + 101.0 * f,
                    34.0 * f,
                )
            } else {
                let side_h = 20.0 * f;
                let act_h = (lb.h - 2. * side_h - 10. * f).max(28. * f);
                (
                    lb.y,
                    side_h,
                    lb.y + side_h + 5. * f,
                    act_h,
                    lb.y + side_h + act_h + 10. * f,
                    side_h,
                )
            };
            // Keep empty edge rows in the scene so the first and last
            // lines can travel between rows without a separate reveal.
            let row = |line: &String| {
                if line.is_empty() {
                    " ".to_owned()
                } else {
                    line.clone()
                }
            };
            b.text(
                ElementId::LyricsPrev,
                UiRect {
                    x: lb.x + pad_l,
                    y: prev_y,
                    w: lw,
                    h: prev_h,
                },
                row(&u.lyrics_prev_line),
                13. * f,
                550,
                FG_SECONDARY,
                align,
                wide,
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
                row(&u.lyrics_line),
                16. * f,
                550,
                WHITE,
                align,
                true,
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
                row(&u.lyrics_next_line),
                13. * f,
                550,
                FG_SECONDARY,
                align,
                wide,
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
                13. * f,
                500,
                FG_SECONDARY,
                TextAlign::Center,
                true,
                RevealGroup::Primary,
            );
        }
    }

    // Inline Music Volume slider replaces Seek bar in-place inside #details
    if u.music_volume_open {
        let vt = u.layout.music_vol_track;
        let vol_hover = u.hovered_zone == crate::core::layout::HitZone::MusicVolumeTrack;
        let track_h = if vol_hover { 6.0 } else { 3.0 } * f;
        let ty = vt.y + (vt.h - track_h) * 0.5;
        b.pill(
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
                SLIDER_TRACK
            },
            track_h * 0.5,
            None,
            RevealGroup::Controls,
        );
        let frac = if u.muted {
            0.0
        } else {
            (u.volume_pct.clamp(0, 100) as f32) / 100.0
        };
        let fill_w = (vt.w * frac).max(0.0);
        if fill_w > 0.5 {
            b.pill(
                ElementId::MusicVolFill,
                UiRect {
                    x: vt.x,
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
        if vol_hover {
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
        }
        b.text(
            ElementId::TimeElapsed,
            UiRect {
                x: u.layout.time_elapsed_x,
                y: u.layout.time_y,
                w: 56.0 * f,
                h: 15.0 * f,
            },
            "Volume",
            11. * f,
            500,
            FG_SECONDARY,
            TextAlign::Left,
            false,
            RevealGroup::Controls,
        );
        b.text(
            ElementId::MusicVolPct,
            UiRect {
                x: u.layout.time_duration_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 15.0 * f,
            },
            format!("{}%", u.volume_pct.clamp(0, 100)),
            11. * f,
            500,
            FG_SECONDARY,
            TextAlign::Right,
            false,
            RevealGroup::Controls,
        );
    } else {
        // Seek bar + elapsed/remaining times inside #details
        let st = u.layout.seek_track;
        let seek_hover = u.hovered_zone == crate::core::layout::HitZone::SeekBar;
        let track_h = if seek_hover { 6.0 } else { 3.0 } * f;
        let ty = st.y + (st.h - track_h) * 0.5;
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
            1.,
            RevealGroup::Controls,
        );
        let frac = if u.duration_sec > 0 {
            (u.position_sec as f32 / u.duration_sec as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = (st.w * frac).max(0.0);
        if fill_w > 0.5 {
            b.push(
                ElementId::SeekFill,
                UiRect {
                    x: st.x,
                    y: ty,
                    w: fill_w.max(track_h),
                    h: track_h,
                },
                Ink::Pill {
                    fill: WHITE,
                    radius: track_h * 0.5,
                    border: None,
                    border_width: 0.0,
                },
                1.,
                RevealGroup::Controls,
            );
        }
        if seek_hover && u.can_seek {
            let thumb_sz = 10.0 * f;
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
                h: 15.0 * f,
            },
            Ink::Text {
                text: format_media_time(u.position_sec),
                size: 11. * f,
                weight: 500,
                tracking: 0.,
                color: FG_SECONDARY,
                align: TextAlign::Left,
                wrap: false,
            },
            1.,
            RevealGroup::Controls,
        );
        let remain_text = format!(
            "−{}",
            format_media_time(u.duration_sec.saturating_sub(u.position_sec))
        );
        b.push(
            ElementId::TimeDuration,
            UiRect {
                x: u.layout.time_duration_x,
                y: u.layout.time_y,
                w: u.layout.time_w,
                h: 15.0 * f,
            },
            Ink::Text {
                text: remain_text,
                size: 11. * f,
                weight: 500,
                tracking: 0.,
                color: FG_SECONDARY,
                align: TextAlign::Right,
                wrap: false,
            },
            1.,
            RevealGroup::Controls,
        );
    }

    transport(b, u);
}
fn transport(b: &mut SceneBuilder, u: &UiState) {
    use crate::core::layout::HitZone;
    let f = u.layout.ui_scale;
    let (ar, ag, ab) = u.cover_accent;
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
                (136, 136, 136, 51),
                pill_radius(rect, f),
                None,
                RevealGroup::Shared,
            );
        }
        let fg = if lyric_active {
            (ar, ag, ab, 255)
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
                    28. * f
                } else if idx == 0 || idx == 4 {
                    18. * f
                } else {
                    22. * f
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
    let suffix = if indonesian { "hari ini" } else { "today" };
    let h_unit = if indonesian { "j" } else { "h" };
    if minutes >= 60 {
        let h = minutes / 60;
        let m = minutes % 60;
        if m == 0 {
            format!("{h}{h_unit} {suffix}")
        } else {
            format!("{h}{h_unit} {m}m {suffix}")
        }
    } else {
        format!("{minutes}m {suffix}")
    }
}
fn build_expanded_time(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = matches!(
        u.skin,
        crate::core::model::SurfaceSkin::WarmPaper | crate::core::model::SurfaceSkin::FrostLight
    );
    let color = if u.break_mode { POMO_GREEN } else { POMO_AMBER };
    let ring_sz = if u.body_w < 360. * f { 80. } else { 96. } * f;
    let ring = UiRect {
        x: u.body_w * 0.21 - ring_sz * 0.5,
        y: 103. * f - ring_sz * 0.5,
        w: ring_sz,
        h: ring_sz,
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
            x: ring.x + (ring.w - 26. * f) * 0.5,
            y: ring.y + ring.h * 0.5 - 22. * f,
            w: 26. * f,
            h: 26. * f,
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
    b.text(
        ElementId::TimeSessionTag,
        UiRect {
            x: ring.x + 8. * f,
            y: ring.y + ring.h * 0.5 + 8. * f,
            w: ring.w - 16. * f,
            h: 16. * f,
        },
        format!("{session_num} / 4"),
        12. * f,
        600,
        color,
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
    if u.daily_focus_minutes > 0 {
        let daily_w = (ring.w + 36. * f).min(u.body_w * 0.42);
        let daily_text = format_daily_focus(u.daily_focus_minutes, u.indonesian);
        b.text(
            ElementId::TimeDailyTag,
            UiRect {
                x: (ring.x + (ring.w - daily_w) * 0.5).max(8. * f),
                y: ring.y + ring.h + 7. * f,
                w: daily_w,
                h: 16. * f,
            },
            daily_text,
            11. * f,
            500,
            FG_SECONDARY,
            TextAlign::Center,
            false,
            RevealGroup::Primary,
        );
    }
    b.text(
        ElementId::TimeMainDisplay,
        u.layout.timer_display,
        &u.timer_text,
        if u.layout.timer_display.w < 112. * f {
            34.
        } else if u.body_w < 412. * f {
            38.
        } else {
            44.
        } * f,
        600,
        WHITE,
        TextAlign::Center,
        false,
        RevealGroup::Primary,
    );
    use crate::core::layout::HitZone;
    if u.layout.timer_reset.w > 0. {
        let reset_hover = u.hovered_zone == HitZone::TimerReset;
        if reset_hover {
            b.pill(
                ElementId::HoverPill(20),
                u.layout.timer_reset,
                (136, 136, 136, 51),
                pill_radius(u.layout.timer_reset, f),
                None,
                RevealGroup::Shared,
            );
        }
        b.glyph(
            ElementId::ResetIcon,
            centered(u.layout.timer_reset, 16. * f),
            GlyphKind::Reset,
            if reset_hover { WHITE } else { FG_SECONDARY },
            RevealGroup::Controls,
        );
    }
    if u.layout.presets[0].w > 0. {
        let presets = if u.break_mode {
            crate::core::model::BREAK_PRESETS
        } else {
            crate::core::model::FOCUS_PRESETS
        };
        for (i, minutes) in presets.into_iter().enumerate() {
            let hit = u.layout.presets[i];
            let pill_h = 26. * f;
            let rect = UiRect {
                x: hit.x,
                y: hit.y + (hit.h - pill_h) * 0.5,
                w: hit.w,
                h: pill_h,
            };
            let active = minutes as i32 == u.timer_minutes;
            let hovered = u.hovered_zone == HitZone::FocusPreset(i as u8);
            b.pill(
                ElementId::TimePreset(i as u8),
                rect,
                if active || hovered {
                    (136, 136, 136, 51)
                } else {
                    (0, 0, 0, 0)
                },
                pill_h * 0.5,
                None,
                RevealGroup::Controls,
            );
            let label = if u.break_mode {
                format!("{minutes}m")
            } else {
                format!(
                    "{minutes}/{}",
                    crate::core::model::paired_break_minutes(minutes)
                )
            };
            b.text(
                ElementId::TimePresetText(i as u8),
                rect,
                label,
                12. * f,
                if active { 600 } else { 500 },
                if active {
                    color
                } else if hovered {
                    WHITE
                } else {
                    FG_SECONDARY
                },
                TextAlign::Center,
                false,
                RevealGroup::Controls,
            );
        }
    } else {
        let status_text = match (u.indonesian, u.break_mode) {
            (true, true) => "Istirahat",
            (true, false) => "Fokus",
            (false, true) => "Break",
            (false, false) => "Focus",
        };
        b.text(
            ElementId::TimeStatusText,
            UiRect {
                x: u.layout.timer_display.x,
                y: 100. * f,
                w: u.layout.timer_display.w,
                h: 24. * f,
            },
            status_text,
            13. * f,
            500,
            color,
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
        if hit.w <= 0. {
            continue;
        }
        let pill_h = 32. * f;
        let rect = UiRect {
            x: hit.x,
            y: hit.y + (hit.h - pill_h) * 0.5,
            w: hit.w,
            h: pill_h,
        };
        let active = (i == 1) == u.break_mode;
        let hovered = (i == 0 && u.hovered_zone == HitZone::FocusMode)
            || (i == 1 && u.hovered_zone == HitZone::BreakMode);
        let pill_bg = if active || hovered {
            (136, 136, 136, 51)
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
            if active {
                color
            } else if hovered {
                WHITE
            } else {
                FG_SECONDARY
            },
            TextAlign::Center,
            false,
            RevealGroup::Controls,
        );
    }
    let toggle_bg = centered(u.layout.timer_toggle, 39. * f);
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
        centered(toggle_bg, 18. * f),
        if u.timer_running {
            GlyphKind::Pause
        } else {
            GlyphKind::Play
        },
        if light { WHITE } else { (23, 16, 6, 255) },
        RevealGroup::Controls,
    );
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
        assert!(has(&u, ElementId::CompactColon));
        assert!(!has(&u, ElementId::CompactLyric));
        u.lyrics_enabled = true;
        u.lyrics_status = lyric_status::SYNCED;
        u.lyrics_line = "Laguna".into();
        assert!(has(&u, ElementId::VisualizerBar(0)));
        assert!(!has(&u, ElementId::VisualizerBar(4)));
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
        assert_eq!((ring.rect.w, ring.rect.h), (17., 17.));
        assert!(matches!(ring.ink, Ink::Glyph(GlyphKind::Ring(_), _)));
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
        assert!(has(&u, ElementId::HudStatus));
        assert!(!has(&u, ElementId::VisualizerBar(0)));
        u.show_battery = false;
        u.timer_running = false;
        u.has_media = true;
        u.playing = false;
        let paused = build_full_scene(&u);
        assert!(paused
            .iter()
            .any(|i| i.id == ElementId::VisualizerBar(0) || i.id == ElementId::VisualizerBar(3)));
        assert!(paused.iter().any(|i| {
            matches!(
                i.id,
                ElementId::VisualizerBar(1) | ElementId::VisualizerBar(2)
            )
        }));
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
        assert_eq!(pill, (10., 12., 30., 30., 15.));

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
        assert_eq!(pill, (120., 130., 36., 32., 16.));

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
            assert!(clock.w >= 39., "tabular time needs space at 125% DPI");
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
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 0.76).abs() < 0.001);

        u.hovered_zone = HitZone::HeaderSettings;
        let items = build_full_scene(&u);
        assert!((opacity(&items, ElementId::HeaderPinIcon) - 0.76).abs() < 0.001);
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 1.0).abs() < 0.001);

        u.hovered_zone = HitZone::HeaderMode;
        let items = build_full_scene(&u);
        assert!((opacity(&items, ElementId::HeaderPinIcon) - 0.76).abs() < 0.001);
        assert!((opacity(&items, ElementId::HeaderSettingsIcon) - 0.76).abs() < 0.001);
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
            (412., MUSIC_EMPTY_HEIGHT_DIP)
        );
        assert!(items
            .iter()
            .any(|i| matches!(&i.ink,Ink::Text{text,..}if text=="Tidak ada musik")));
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
        assert_eq!((g.metrics.height, g.cover_size), (214., 80.));
        assert!(
            g.lyric_hit.x < g.prev_hit.x
                && g.music_vol_hit.x > g.next_hit.x
                && g.lyric_rect.x >= g.music_vol_hit.right()
        );
        assert!(items.iter().any(
            |i| matches!(&i.ink,Ink::Text{text,..}if text=="Lirik tidak tersedia untuk lagu ini")
        ));
        assert!(!items.iter().any(|i| i.id == ElementId::SeekThumb));
        let mut hovered_ui = crate::app::widgets::snapshot(&state, &g, 0);
        hovered_ui.hover = true;
        hovered_ui.hovered_zone = HitZone::SeekBar;
        let hovered_items = build_full_scene(&hovered_ui);
        assert!(hovered_items
            .iter()
            .any(|i| i.id == ElementId::SeekThumb && i.rect.w == 10.0));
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
            (Volume, 61, 38.),
            (Charging, 76, 44.),
            (BluetoothConnected, 84, 54.),
            (BatteryWarning, 20, 44.),
            (LowBattery, 12, 44.),
            (PowerSaver, 0, 44.),
            (PomodoroDone, 0, 94.),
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
                .find(|i| matches!(i.id, ElementId::HudIcon | ElementId::HudAvatarContent))
                .unwrap()
                .rect;
            anchors.push((icon.x.round() as i32, icon.w.round() as i32));
        }
        assert_eq!(
            widths,
            [173, 178, 246, 214, 174, 217, 209, 191, 214, 280, 188, 191]
        );
        assert_eq!(
            anchors,
            [
                (23, 26),
                (23, 26),
                (44, 26),
                (23, 26),
                (23, 26),
                (23, 26),
                (23, 26),
                (23, 26),
                (22, 38),
                (42, 38),
                (28, 17),
                (23, 26)
            ]
        );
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
            (PomodoroDone, false, PomodoroMode::Focus, 214, 94),
            (PomodoroDone, false, PomodoroMode::Break, 212, 94),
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
        use crate::core::model::{
            AppConfig, AppState, HudKind, HudState, Language, PanelScale, PanelTab, PomodoroMode,
            TimerState, VisualState,
        };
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
        assert_eq!(labels, vec!["25/5", "50/10", "90/20"]);
        for (i, label) in labels.iter().enumerate() {
            let measured = measure_weighted(label, 12.0, 600).unwrap();
            assert!(
                measured + 4.0 <= u.layout.presets[i].w,
                "preset '{label}' width {measured} overflows pill {}",
                u.layout.presets[i].w
            );
        }
        assert!(!scene.iter().any(|it| it.id == ElementId::TimeDailyTag));

        // Break mode shows single-duration labels.
        u.break_mode = true;
        u.daily_focus_minutes = 90;
        u.indonesian = false;
        let break_scene = build_full_scene(&u);
        let break_labels: Vec<String> = (0..3u8)
            .map(|i| {
                break_scene
                    .iter()
                    .find(|it| it.id == ElementId::TimePresetText(i))
                    .and_then(|it| match &it.ink {
                        Ink::Text { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .unwrap()
            })
            .collect();
        assert_eq!(break_labels, vec!["5m", "10m", "20m"]);
        let daily_text = break_scene
            .iter()
            .find(|it| it.id == ElementId::TimeDailyTag)
            .and_then(|it| match &it.ink {
                Ink::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(daily_text, "1h 30m today");
        assert_eq!(format_daily_focus(50, true), "50m hari ini");
        assert_eq!(format_daily_focus(60, true), "1j hari ini");
        assert_eq!(format_daily_focus(50, false), "50m today");
        assert_eq!(format_daily_focus(60, false), "1h today");

        // Ensure all wellness cues in both languages fit inside the PomodoroDone HUD at 1x.
        for lang in [Language::Id, Language::En] {
            for sessions in 0..3u32 {
                let hud_state = AppState {
                    visual_state: VisualState::Hud,
                    config: AppConfig {
                        language: lang,
                        scale: PanelScale::Standard,
                        daily_focus_sessions: sessions,
                        ..Default::default()
                    },
                    timer: TimerState {
                        mode: PomodoroMode::Focus,
                        focus_minutes: 50,
                        break_minutes: 10,
                        configured_sec: 50 * 60,
                        sessions_done: 1,
                        ..Default::default()
                    },
                    hud: Some(HudState {
                        kind: HudKind::PomodoroDone,
                        value_pct: 0,
                        flag: false,
                        expires_ms: u64::MAX,
                    }),
                    ..Default::default()
                };
                let hg = compute_geometry_for_state(&hud_state, WorkAreaDip::default(), 1.0);
                let cue = crate::core::i18n::wellness_cue(lang, sessions);
                let cue_w = measure_weighted(cue, 12.0, 550).unwrap();
                let available_w = hg.metrics.width - 93.0;
                assert!(
                    cue_w <= available_w,
                    "cue '{cue}' ({cue_w} DIP) overflows HUD detail width {available_w} DIP"
                );
            }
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
                    128.,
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
                    text, size, weight, ..
                } = &label.ink
                else {
                    panic!("Expected text for {id:?}");
                };
                assert!(measure_weighted(text, *size, i32::from(*weight)).unwrap() <= label.rect.w);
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
        assert_eq!(hud_icon.rect.x, 16.0);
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

        // Reference Compact Music + Lyrics scene at 1x scale.
        let mut music_ui = base_ui(visual_state::COMPACT_MUSIC);
        music_ui.body_w = CompactToday::AgendaMusic.width();
        music_ui.body_h = 36.;
        music_ui.has_media = true;
        music_ui.playing = true;
        music_ui.lyrics_enabled = true;
        music_ui.lyrics_status = lyric_status::SYNCED;
        music_ui.lyrics_line = "Sample lyric".into();
        let music_scene = build_full_scene(&music_ui);
        let music_bars: Vec<_> = (0..4u8)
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
        assert_eq!(lyric_size, 13.0);
        assert_eq!(lyric_weight, 550);

        // Reference Compact Timer scene.
        let mut timer_ui = base_ui(visual_state::COMPACT_MUSIC);
        timer_ui.body_w = CompactToday::TimerAgenda.width();
        timer_ui.body_h = 36.;
        timer_ui.timer_running = true;
        timer_ui.timer_text = "24:08".into();
        timer_ui.show_battery = true;
        timer_ui.battery_pct = 82;
        let timer_scene = build_full_scene(&timer_ui);
        let timer_ring = timer_scene
            .iter()
            .find(|it| it.id == ElementId::MiniRing)
            .unwrap()
            .rect;
        let timer_bat = timer_scene
            .iter()
            .find(|it| it.id == ElementId::HudStatus)
            .unwrap();
        let timer_disp = timer_scene
            .iter()
            .find(|it| it.id == ElementId::TimeMainDisplay)
            .unwrap();
        let (timer_size, timer_weight) = match &timer_disp.ink {
            Ink::Text { size, weight, .. } => (*size, *weight),
            _ => panic!("expected timer display text"),
        };

        // Check every CompactToday activity against the reference slots.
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
            let icon = scene
                .iter()
                .find(|it| it.id == ElementId::TodayIcon(1))
                .unwrap()
                .rect;
            near(icon.w, timer_ring.w, "left icon size matches MiniRing");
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
            if activity == CompactToday::TimerAgenda {
                near(sz, timer_size, "TimerAgenda font size matches Timer");
                assert_eq!(wt, timer_weight, "TimerAgenda weight matches Timer");
            } else {
                near(sz, lyric_size, "CompactToday font size matches Lyrics");
                assert_eq!(wt, lyric_weight, "CompactToday weight matches Lyrics");
            }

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
                    near(
                        bar.x - offset,
                        ref_bar.x,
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
                    bat.rect.x - (u.body_w - timer_ui.body_w),
                    timer_bat.rect.x,
                    "AgendaBattery readout x matches HudStatus",
                );
                near(bat.rect.w, timer_bat.rect.w, "AgendaBattery readout width");
                assert!(bat.ink == timer_bat.ink, "AgendaBattery ink matches Music");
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
    fn pomodoro_done_hud_uses_closing_ring_and_clamps_sessions() {
        use crate::core::model::{HudKind, SurfaceSkin};
        use crate::ui::view_model::HudView;
        for (skin, expected_green) in [
            (SurfaceSkin::AppleOled, (48, 209, 88, 255)),
            (SurfaceSkin::WarmPaper, (29, 122, 67, 255)),
        ] {
            for (sessions, expected_lit) in [(0u32, 0u8), (1, 1), (3, 3), (4, 4), (7, 4)] {
                let mut u = base_ui(visual_state::HUD);
                u.visible = true;
                u.skin = skin;
                u.body_w = 284.;
                u.body_h = 94.;
                u.daily_focus_sessions = sessions;
                u.hud = Some(HudView {
                    kind: HudKind::PomodoroDone,
                    value_pct: 0,
                    flag: false,
                });
                let scene = build_full_scene(&u);
                let icon = scene
                    .iter()
                    .find(|i| i.id == ElementId::HudIcon)
                    .expect("PomodoroDone closing ring icon");
                assert!((icon.rect.x - 22.).abs() < 0.01);
                assert!((icon.rect.y - 10.).abs() < 0.01);
                assert!((icon.rect.w - 38.).abs() < 0.01);
                assert!((icon.rect.h - 38.).abs() < 0.01);
                assert!(matches!(
                    icon.ink,
                    Ink::Glyph(GlyphKind::ClosingRing(lit), col)
                        if lit == expected_lit && col == expected_green
                ));
            }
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
