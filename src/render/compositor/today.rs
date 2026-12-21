//! Today scenes share their controls with the shell's hit and keyboard geometry.

use super::components::*;
use super::d2d::{Rgba, TextAlign};
use crate::core::today::{
    calendar_cells, chip_date_label, chip_time_label, local_label, month_year_label,
    weekday_headers, TodayComposer, TodayComposerError, TodayPickerTarget, TodayTab,
    PICKER_TIME_PRESETS,
};
use crate::ui::{UiRect, UiState};

pub(super) fn build(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = u.skin.is_light();
    let fg = if light {
        (24, 24, 31, 255)
    } else {
        (255, 255, 255, 255)
    };
    let muted = if light {
        (83, 83, 94, 255)
    } else {
        (170, 170, 181, 255)
    };
    let plate = if light {
        (25, 25, 31, 12)
    } else {
        (28, 28, 32, 255)
    };
    let cta_bg = if light {
        (25, 25, 31, 255)
    } else {
        (255, 255, 255, 255)
    };
    let cta_fg = if light {
        (255, 255, 255, 255)
    } else {
        (12, 12, 14, 255)
    };
    let blue = if light {
        (0, 81, 160, 255)
    } else {
        (104, 173, 255, 255)
    };
    if u.today_composer.is_open() {
        build_composer(b, u, f, light, fg, muted);
        return;
    }
    let fx = u.body_w / crate::core::layout::TASKS_WIDTH_DIP;
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * fx,
        y: y * f,
        w: w * fx,
        h: h * f,
    };
    let body = if u.today.body.width > 0. {
        u.today.body
    } else {
        crate::core::layout::RectDip {
            x: 0.,
            y: 0.,
            width: u.body_w,
            height: u.body_h,
        }
    };
    let local = |rect| UiRect::from_body_rel(rect, body);
    let tr = |en, id| if u.indonesian { id } else { en };
    let tab_active = fg;
    let tab_inactive = if light {
        (142, 142, 147, 255)
    } else {
        (110, 110, 115, 255)
    };
    let tasks = u.today_tab == TodayTab::Tasks;
    let active_idx = usize::from(tasks);
    let tab_titles = ["Agenda", tr("Tasks", "Tugas")];
    let spans = crate::shell::geometry::typographic_tab_spans(tab_titles);
    let tab_rects: [UiRect; 2] = std::array::from_fn(|i| {
        let (x, w) = spans[i];
        UiRect {
            x: x * f,
            y: 44. * f,
            w: w * f,
            h: 20. * f,
        }
    });
    for (i, title) in tab_titles.into_iter().enumerate() {
        let active = active_idx == i;
        label_w(
            b,
            i as u8,
            tab_rects[i],
            title,
            14. * f,
            if active { 600 } else { 400 },
            if active { tab_active } else { tab_inactive },
            TextAlign::Center,
        );
    }
    let active_tab = tab_rects[active_idx];
    b.pill(
        ElementId::TodayTabSelected,
        UiRect {
            x: active_tab.x + (active_tab.w - 18. * f) * 0.5,
            y: 68. * f,
            w: 18. * f,
            h: 2.5 * f,
        },
        tab_active,
        1.25 * f,
        None,
        RevealGroup::Controls,
    );
    label(
        b,
        2,
        local(u.today.add),
        "+",
        21. * f,
        fg,
        TextAlign::Center,
    );
    if u.today.empty_add.width > 0. {
        let add = local(u.today.empty_add);
        b.pill(
            ElementId::TodayPlate(2),
            add,
            cta_bg,
            17. * f,
            None,
            RevealGroup::Controls,
        );
        label_w(
            b,
            19,
            add,
            if tasks {
                tr("+ Add task", "+ Tambah tugas")
            } else {
                tr("+ Quick event", "+ Acara cepat")
            },
            13. * f,
            600,
            cta_fg,
            TextAlign::Center,
        );
    }

    if tasks {
        if u.tasks.items.is_empty() {
            label_w(
                b,
                5,
                rect(22., 88., 368., 24.),
                tr("No tasks yet", "Belum ada tugas"),
                16. * f,
                600,
                fg,
                TextAlign::Center,
            );
            return;
        }
        for (i, task) in u.tasks.visible_ordered().enumerate() {
            let y = 84. + i as f32 * crate::core::layout::TASKS_ROW_HEIGHT_DIP;
            let r = UiRect {
                w: 16. * f,
                ..rect(27., y + 10., 16., 16.)
            };
            let row = i as u8;
            if task.done {
                let done_green = if light {
                    (18, 119, 75, 255)
                } else {
                    (48, 209, 88, 255)
                };
                b.glyph(
                    ElementId::TaskRowCheck(row),
                    r,
                    GlyphKind::CheckCircle,
                    done_green,
                    RevealGroup::Controls,
                );
            } else {
                b.pill_bw(
                    ElementId::TaskRowCheck(row),
                    r,
                    (0, 0, 0, 0),
                    8. * f,
                    Some(muted),
                    1.25,
                    RevealGroup::Controls,
                );
            }
            let due = task.due.filter(|_| !task.done);
            label(
                b,
                10 + row,
                rect(54., y, if due.is_some() { 195. } else { 332. }, 37.),
                &task.title,
                13. * f,
                if task.done { muted } else { fg },
                TextAlign::Left,
            );
            if let Some(due) = due {
                let due_label = local_label(due, "%d/%m %H:%M");
                let danger = if light {
                    (192, 47, 43, 255)
                } else {
                    (232, 91, 87, 255)
                };
                label(
                    b,
                    14 + row,
                    rect(253., y, 133., 37.),
                    due_label,
                    12. * f,
                    if due <= u.agenda_now { danger } else { muted },
                    TextAlign::Right,
                );
            }
        }
        let completed = u.tasks.completed_count();
        let total = u.tasks.total_count();
        let visible = crate::core::tasks::VISIBLE_TASK_ROWS;
        scrollbar(
            b,
            local(u.today.list),
            f,
            light,
            visible,
            u.tasks.scroll_offset,
            total.saturating_sub(visible),
        );
        label_w(
            b,
            5,
            local(u.today.status),
            if u.indonesian {
                format!("{completed} dari {total} selesai")
            } else {
                format!("{completed} of {total} done")
            },
            11. * f,
            400,
            muted,
            TextAlign::Left,
        );
        if completed > 0 {
            label_w(
                b,
                6,
                u.layout.task_clear_done,
                tr("Clear completed", "Hapus yang selesai"),
                12. * f,
                400,
                blue,
                TextAlign::Right,
            );
        }
        return;
    }

    if u.calendar_syncing && !u.agenda.is_empty() {
        label(
            b,
            3,
            rect(316., 44., 34., 30.),
            "…",
            17. * f,
            muted,
            TextAlign::Center,
        );
    } else if u.today.refresh.width > 0. {
        label(
            b,
            3,
            local(u.today.refresh),
            "↻",
            17. * f,
            fg,
            TextAlign::Center,
        );
    }
    if let Some(next) = u.agenda.first() {
        b.pill(
            ElementId::TodayPlate(3),
            rect(22., 88., 368., 84.),
            plate,
            14. * f,
            None,
            RevealGroup::Primary,
        );
        let now = u.agenda_now;
        let when = if next.all_day {
            tr("All day", "Seharian").to_owned()
        } else {
            countdown(next.start - now, u.indonesian)
        };
        label(
            b,
            30,
            rect(34., 95., 344., 18.),
            when,
            12. * f,
            blue,
            TextAlign::Left,
        );
        label_w(
            b,
            31,
            rect(
                34.,
                113.,
                if u.today.join.width > 0. { 250. } else { 344. },
                26.,
            ),
            &next.title,
            16. * f,
            600,
            fg,
            TextAlign::Left,
        );
        let time = local_label(
            next.start,
            if next.all_day { "%d/%m" } else { "%d/%m %H:%M" },
        );
        let detail = if next.location.is_empty() {
            time
        } else {
            format!("{time} · {}", next.location)
        };
        label(
            b,
            32,
            rect(
                34.,
                140.,
                if u.today.join.width > 0. { 250. } else { 344. },
                21.,
            ),
            detail,
            12. * f,
            muted,
            TextAlign::Left,
        );
        if u.today.join.width > 0. {
            let r = local(u.today.join);
            b.pill(
                ElementId::TodayPlate(4),
                r,
                blue,
                10. * f,
                None,
                RevealGroup::Controls,
            );
            label_w(
                b,
                8,
                r,
                tr("Join ↗", "Gabung ↗"),
                13. * f,
                600,
                if light {
                    (255, 255, 255, 255)
                } else {
                    (0, 0, 0, 255)
                },
                TextAlign::Center,
            );
        }
        for (idx, event) in u.agenda.iter().skip(1).enumerate() {
            let i = idx as u8;
            let y = 172. + idx as f32 * crate::core::layout::TASKS_ROW_HEIGHT_DIP;
            label(
                b,
                10 + 2 * i,
                rect(26., y, 57., 37.),
                local_label(event.start, if event.all_day { "%d/%m" } else { "%H:%M" }),
                12. * f,
                muted,
                TextAlign::Left,
            );
            label(
                b,
                11 + 2 * i,
                rect(84., y, 304., 37.),
                &event.title,
                13. * f,
                fg,
                TextAlign::Left,
            );
        }
        scrollbar(
            b,
            local(u.today.list),
            f,
            light,
            u.agenda.len(),
            u.agenda_scroll,
            u.agenda_max_scroll,
        );
    } else {
        label_w(
            b,
            5,
            rect(22., 88., 368., 24.),
            tr("No upcoming events", "Tidak ada acara mendatang"),
            16. * f,
            600,
            fg,
            TextAlign::Center,
        );
        label_w(
            b,
            6,
            rect(22., 112., 368., 22.),
            if u.calendar_syncing {
                tr("Refreshing calendar…", "Menyegarkan kalender…")
            } else if u.calendar_status == Some(false) {
                tr("Calendar refresh failed", "Gagal menyegarkan kalender")
            } else {
                tr(
                    "Connect a calendar or add an event.",
                    "Hubungkan kalender atau tambahkan acara.",
                )
            },
            13. * f,
            400,
            muted,
            TextAlign::Center,
        );
        let r = local(u.today.calendar);
        b.pill(
            ElementId::TodayPlate(5),
            r,
            plate,
            17. * f,
            None,
            RevealGroup::Controls,
        );
        label(
            b,
            7,
            r,
            tr("Open Settings", "Buka Pengaturan"),
            13. * f,
            fg,
            TextAlign::Center,
        );
        return;
    }
    let status = if u.calendar_status == Some(false) {
        Some(tr("Calendar refresh failed", "Gagal menyegarkan kalender").into())
    } else {
        u.calendar_synced_at.map(|at| {
            format!(
                "{} {}",
                tr("Synced", "Disinkronkan"),
                local_label(at, "%d/%m %H:%M")
            )
        })
    };
    if let Some(status) = status {
        label_w(
            b,
            18,
            local(u.today.status),
            status,
            11. * f,
            400,
            muted,
            TextAlign::Left,
        );
    }
}

fn scrollbar(
    b: &mut SceneBuilder,
    list: UiRect,
    scale: f32,
    light: bool,
    visible: usize,
    offset: usize,
    max_scroll: usize,
) {
    if max_scroll == 0 {
        return;
    }
    let height = (list.h * visible as f32 / (visible + max_scroll) as f32).max(20. * scale);
    b.pill(
        ElementId::TodayPlate(9),
        UiRect {
            x: list.x + list.w - 4. * scale,
            y: list.y + (list.h - height) * offset.min(max_scroll) as f32 / max_scroll as f32,
            w: 3. * scale,
            h: height,
        },
        if light {
            (25, 25, 31, 68)
        } else {
            (255, 255, 255, 72)
        },
        1.5 * scale,
        None,
        RevealGroup::Controls,
    );
}

pub(super) fn countdown(seconds: i64, indonesian: bool) -> String {
    if seconds <= 0 {
        return if indonesian {
            "Sedang berlangsung"
        } else {
            "Live now"
        }
        .into();
    }
    let minutes = (seconds + 59) / 60;
    if minutes < 60 {
        if indonesian {
            format!("{minutes} mnt lagi")
        } else {
            format!("In {minutes} min")
        }
    } else if minutes < 1440 {
        if indonesian {
            format!("{} j lagi", (minutes + 59) / 60)
        } else {
            format!("In {} hr", (minutes + 59) / 60)
        }
    } else if indonesian {
        format!("{} hari lagi", (minutes + 1439) / 1440)
    } else {
        format!("In {} days", (minutes + 1439) / 1440)
    }
}

fn build_composer(b: &mut SceneBuilder, u: &UiState, f: f32, light: bool, fg: Rgba, muted: Rgba) {
    let tr = |en, id| if u.indonesian { id } else { en };
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * f,
        y: y * f,
        w: w * f,
        h: h * f,
    };
    let field_fill = if light {
        (0, 0, 0, 12)
    } else {
        (255, 255, 255, 18)
    };
    let accent = if light {
        (0, 81, 160, 255)
    } else {
        (104, 173, 255, 255)
    };
    let active_border = accent;
    let idle_border = if light {
        (0, 0, 0, 14)
    } else {
        (255, 255, 255, 16)
    };
    let placeholder_color = if light {
        (92, 92, 100, 255)
    } else {
        (158, 158, 168, 255)
    };
    let danger = if light {
        (192, 47, 43, 255)
    } else {
        (232, 91, 87, 255)
    };
    let save_bg = if light {
        (25, 25, 31, 255)
    } else {
        (250, 250, 250, 255)
    };
    let save_fg = if light {
        (250, 250, 250, 255)
    } else {
        (12, 12, 14, 255)
    };
    let cancel_bg = if light {
        (0, 0, 0, 12)
    } else {
        (255, 255, 255, 18)
    };

    let active_field = u.today_composer.active_field().unwrap_or(0);
    let editing = u.today_composer.is_editing();
    let error = u.today_composer.error();
    let active_caret = u.today_composer.caret();
    let active_selected = u.today_composer.all_selected();
    let picker = u.today_composer.picker();
    let chip_fill = if light {
        (0, 0, 0, 14)
    } else {
        (255, 255, 255, 20)
    };
    let chip_active_fill = if light {
        (0, 81, 160, 26)
    } else {
        (104, 173, 255, 38)
    };
    let card_fill = if light {
        (255, 255, 255, 245)
    } else {
        (22, 22, 26, 255)
    };
    let card_border = if light {
        (0, 0, 0, 18)
    } else {
        (255, 255, 255, 20)
    };
    let day_muted = if light {
        (140, 140, 150, 255)
    } else {
        (92, 92, 102, 255)
    };
    let wd_col = if light {
        (110, 110, 120, 255)
    } else {
        (124, 124, 134, 255)
    };
    let sel_fg = if light {
        (255, 255, 255, 255)
    } else {
        (12, 12, 14, 255)
    };
    let preset_active_bg = if light {
        (25, 25, 31, 255)
    } else {
        (70, 70, 75, 255)
    };
    let preset_active_fg = (255, 255, 255, 255);

    let draw_field = |b: &mut SceneBuilder,
                      idx: u8,
                      cap: &str,
                      cap_r: UiRect,
                      box_r: UiRect,
                      placeholder: &str| {
        if cap_r.h > 0. {
            label(b, 41 + idx, cap_r, cap, 11. * f, muted, TextAlign::Left);
        }
        let active = active_field == idx && picker.is_none();
        b.pill_bw(
            ElementId::TodayPlate(10 + idx),
            box_r,
            field_fill,
            8. * f,
            Some(if active { active_border } else { idle_border }),
            if active { 1.25 } else { 1.0 },
            RevealGroup::Primary,
        );
        let value = u.today_composer.field(idx).unwrap_or_default().to_owned();
        let caret = if active { active_caret } else { 0 };
        let pad_x = 10. * f;
        b.push(
            ElementId::TodayComposerValue(idx),
            UiRect {
                x: box_r.x + pad_x,
                y: box_r.y,
                w: (box_r.w - pad_x * 2.).max(1.),
                h: box_r.h,
            },
            Ink::ComposerField(
                ComposerField {
                    text: value,
                    placeholder: placeholder.to_owned(),
                    active,
                    caret,
                    selected: active && active_selected,
                    size: 12.5 * f,
                    scale: f,
                    placeholder_color,
                    accent,
                },
                fg,
            ),
            1.0,
            RevealGroup::Controls,
        );
    };

    let draw_inline_picker = |b: &mut SceneBuilder, cal_y: f32, time_y: f32| {
        let Some(p) = picker else { return };
        let selected_dt = u.today_composer.target_naive(p.target);
        // Mini Calendar Card (368 x 168)
        b.pill_bw(
            ElementId::TodayPlate(26),
            rect(22., cal_y, 368., 168.),
            card_fill,
            12. * f,
            Some(card_border),
            1.0,
            RevealGroup::Primary,
        );
        label_w(
            b,
            60,
            rect(32., cal_y + 4., 26., 24.),
            "‹",
            14. * f,
            500,
            muted,
            TextAlign::Center,
        );
        label_w(
            b,
            61,
            rect(96., cal_y + 6., 220., 20.),
            month_year_label(p.view_year, p.view_month, u.indonesian),
            12.5 * f,
            600,
            fg,
            TextAlign::Center,
        );
        label_w(
            b,
            62,
            rect(354., cal_y + 4., 26., 24.),
            "›",
            14. * f,
            500,
            muted,
            TextAlign::Center,
        );
        for (col, wd) in weekday_headers(u.indonesian).into_iter().enumerate() {
            label_w(
                b,
                63 + col as u8,
                rect(38. + col as f32 * 48., cal_y + 28., 44., 16.),
                wd,
                10.5 * f,
                600,
                wd_col,
                TextAlign::Center,
            );
        }
        let cells = calendar_cells(p.view_year, p.view_month);
        // Emit the selected-day circle BEFORE any day labels so pooled z-order
        // never places TodayPlate(30) above earlier TodayLabel(80..=121) sprites.
        if let Some((sel_idx, _)) = cells.iter().enumerate().find(|(_, &(y, m, d, _))| {
            selected_dt.is_some_and(|dt| {
                use chrono::Datelike;
                dt.year() == y && dt.month() == m && dt.day() == d
            })
        }) {
            let row = sel_idx / 7;
            let col = sel_idx % 7;
            let cx = 38. + col as f32 * 48.;
            let cy = cal_y + 46. + row as f32 * 20.;
            b.pill(
                ElementId::TodayPlate(30),
                rect(cx + 11., cy - 1., 22., 22.),
                accent,
                11. * f,
                None,
                RevealGroup::Controls,
            );
        }
        for (idx, (y, m, d, in_month)) in cells.into_iter().enumerate() {
            let row = idx / 7;
            let col = idx % 7;
            let cell_r = rect(
                38. + col as f32 * 48.,
                cal_y + 46. + row as f32 * 20.,
                44.,
                20.,
            );
            let is_sel = selected_dt.is_some_and(|dt| {
                use chrono::Datelike;
                dt.year() == y && dt.month() == m && dt.day() == d
            });
            label_w(
                b,
                80 + idx as u8,
                cell_r,
                d.to_string(),
                11.5 * f,
                if is_sel { 600 } else { 400 },
                if is_sel {
                    sel_fg
                } else if in_month {
                    fg
                } else {
                    day_muted
                },
                TextAlign::Center,
            );
        }

        // Time Bar (368 x 38)
        b.pill_bw(
            ElementId::TodayPlate(27),
            rect(22., time_y, 368., 38.),
            card_fill,
            10. * f,
            Some(card_border),
            1.0,
            RevealGroup::Primary,
        );
        let minus_r = rect(30., time_y + 7., 24., 24.);
        b.pill(
            ElementId::TodayPlate(31),
            minus_r,
            chip_fill,
            6. * f,
            None,
            RevealGroup::Controls,
        );
        label_w(b, 70, minus_r, "−", 13. * f, 600, fg, TextAlign::Center);
        let cur_time = selected_dt
            .map(|dt| {
                use chrono::Timelike;
                format!("{:02}:{:02}", dt.hour(), dt.minute())
            })
            .unwrap_or_else(|| "14:00".into());
        label_w(
            b,
            71,
            rect(56., time_y + 7., 52., 24.),
            &cur_time,
            13. * f,
            600,
            fg,
            TextAlign::Center,
        );
        let plus_r = rect(110., time_y + 7., 24., 24.);
        b.pill(
            ElementId::TodayPlate(32),
            plus_r,
            chip_fill,
            6. * f,
            None,
            RevealGroup::Controls,
        );
        label_w(b, 72, plus_r, "+", 13. * f, 600, fg, TextAlign::Center);

        for (i, (_, _, text)) in PICKER_TIME_PRESETS.into_iter().enumerate() {
            let pr = rect(170. + i as f32 * 54., time_y + 7., 48., 24.);
            let active = cur_time == text;
            b.pill(
                ElementId::TodayPlate(33 + i as u8),
                pr,
                if active { preset_active_bg } else { chip_fill },
                6. * f,
                None,
                RevealGroup::Controls,
            );
            label_w(
                b,
                73 + i as u8,
                pr,
                text,
                11. * f,
                if active { 600 } else { 400 },
                if active { preset_active_fg } else { muted },
                TextAlign::Center,
            );
        }
    };

    let (title, invalid_msg, action_y, error_y) = match &u.today_composer {
        TodayComposer::None => return,
        TodayComposer::Task { due, .. } => {
            let has_due = !due.trim().is_empty();
            if picker.is_some() {
                draw_field(
                    b,
                    0,
                    "",
                    UiRect::default(),
                    rect(22., 66., 368., 30.),
                    tr("What needs to get done?", "Apa yang perlu dikerjakan?"),
                );
                // Active Date & Time trigger pills + No date (emit plates before labels)
                let date_r = rect(22., 106., 136., 28.);
                let time_r = rect(164., 106., 68., 28.);
                b.pill(
                    ElementId::TodayPlate(22),
                    date_r,
                    accent,
                    8. * f,
                    None,
                    RevealGroup::Controls,
                );
                b.pill(
                    ElementId::TodayPlate(23),
                    time_r,
                    chip_fill,
                    8. * f,
                    None,
                    RevealGroup::Controls,
                );
                label_w(
                    b,
                    52,
                    date_r,
                    chip_date_label(due, true, u.indonesian),
                    12. * f,
                    600,
                    sel_fg,
                    TextAlign::Center,
                );
                label_w(
                    b,
                    53,
                    time_r,
                    chip_time_label(due),
                    12. * f,
                    600,
                    fg,
                    TextAlign::Center,
                );
                label(
                    b,
                    54,
                    rect(310., 106., 80., 28.),
                    tr("No date", "Tanpa tgl"),
                    11.5 * f,
                    muted,
                    TextAlign::Right,
                );
                draw_inline_picker(b, 144., 320.);
                (
                    if editing {
                        tr("Edit task", "Edit tugas")
                    } else {
                        tr("New task", "Tugas baru")
                    },
                    tr(
                        "Enter a task title first.",
                        "Isi judul tugas terlebih dahulu.",
                    ),
                    388.,
                    366.,
                )
            } else {
                draw_field(
                    b,
                    0,
                    tr("Task", "Tugas"),
                    rect(24., 66., 364., 14.),
                    rect(22., 82., 368., 32.),
                    tr("What needs to get done?", "Apa yang perlu dikerjakan?"),
                );
                label(
                    b,
                    42,
                    rect(24., 122., 364., 14.),
                    tr("Due (optional)", "Tenggat (opsional)"),
                    11. * f,
                    muted,
                    TextAlign::Left,
                );
                let today_r = rect(22., 138., 58., 30.);
                let tmrw_r = rect(86., 138., 76., 30.);
                let date_r = rect(168., 138., 116., 30.);
                let time_r = rect(290., 138., 74., 30.);
                b.pill(
                    ElementId::TodayPlate(20),
                    today_r,
                    chip_fill,
                    8. * f,
                    None,
                    RevealGroup::Controls,
                );
                b.pill(
                    ElementId::TodayPlate(21),
                    tmrw_r,
                    chip_fill,
                    8. * f,
                    None,
                    RevealGroup::Controls,
                );
                b.pill_bw(
                    ElementId::TodayPlate(22),
                    date_r,
                    if has_due { chip_active_fill } else { chip_fill },
                    8. * f,
                    None,
                    1.0,
                    RevealGroup::Controls,
                );
                b.pill(
                    ElementId::TodayPlate(23),
                    time_r,
                    chip_fill,
                    8. * f,
                    None,
                    RevealGroup::Controls,
                );
                label(
                    b,
                    50,
                    today_r,
                    tr("Today", "Hari ini"),
                    11.5 * f,
                    fg,
                    TextAlign::Center,
                );
                label(
                    b,
                    51,
                    tmrw_r,
                    tr("Tomorrow", "Besok"),
                    11.5 * f,
                    fg,
                    TextAlign::Center,
                );
                let date_txt = if has_due {
                    format!("{} ▾", chip_date_label(due, false, u.indonesian))
                } else {
                    chip_date_label(due, false, u.indonesian)
                };
                label_w(
                    b,
                    52,
                    date_r,
                    date_txt,
                    11.5 * f,
                    if has_due { 600 } else { 400 },
                    if has_due { accent } else { muted },
                    TextAlign::Center,
                );
                let time_txt = if has_due {
                    format!("{} ▾", chip_time_label(due))
                } else {
                    tr("Time ▾", "Jam ▾").into()
                };
                label_w(
                    b,
                    53,
                    time_r,
                    time_txt,
                    11.5 * f,
                    if has_due { 600 } else { 400 },
                    if has_due { fg } else { muted },
                    TextAlign::Center,
                );
                if has_due {
                    label(
                        b,
                        54,
                        rect(366., 138., 26., 30.),
                        "×",
                        15. * f,
                        muted,
                        TextAlign::Center,
                    );
                }
                (
                    if editing {
                        tr("Edit task", "Edit tugas")
                    } else {
                        tr("New task", "Tugas baru")
                    },
                    tr(
                        "Enter a task title first.",
                        "Isi judul tugas terlebih dahulu.",
                    ),
                    196.,
                    176.,
                )
            }
        }
        TodayComposer::Event { start, end, .. } => {
            // Emit ALL Starts/Ends plates before ANY Starts/Ends labels so pooled
            // compositor z-order never places a plate above a shared label ID.
            let draw_event_rows = |b: &mut SceneBuilder,
                                   start_y: f32,
                                   end_y: f32,
                                   h: f32,
                                   start_active: bool,
                                   end_active: bool| {
                let s_date = rect(168., start_y, 130., h);
                let s_time = rect(304., start_y, 86., h);
                let e_date = rect(168., end_y, 130., h);
                let e_time = rect(304., end_y, 86., h);
                b.pill_bw(
                    ElementId::TodayPlate(20),
                    s_date,
                    if start_active { accent } else { chip_fill },
                    8. * f,
                    None,
                    1.0,
                    RevealGroup::Controls,
                );
                b.pill_bw(
                    ElementId::TodayPlate(21),
                    s_time,
                    if start_active {
                        chip_active_fill
                    } else {
                        chip_fill
                    },
                    8. * f,
                    None,
                    1.0,
                    RevealGroup::Controls,
                );
                b.pill_bw(
                    ElementId::TodayPlate(22),
                    e_date,
                    if end_active { accent } else { chip_fill },
                    8. * f,
                    None,
                    1.0,
                    RevealGroup::Controls,
                );
                b.pill_bw(
                    ElementId::TodayPlate(23),
                    e_time,
                    if end_active {
                        chip_active_fill
                    } else {
                        chip_fill
                    },
                    8. * f,
                    None,
                    1.0,
                    RevealGroup::Controls,
                );
                label(
                    b,
                    50,
                    rect(24., start_y, 136., h),
                    tr("Starts", "Mulai"),
                    12. * f,
                    muted,
                    TextAlign::Left,
                );
                label_w(
                    b,
                    51,
                    s_date,
                    format!("{} ▾", chip_date_label(start, true, u.indonesian)),
                    12. * f,
                    600,
                    if start_active { sel_fg } else { fg },
                    TextAlign::Center,
                );
                label_w(
                    b,
                    52,
                    s_time,
                    format!("{} ▾", chip_time_label(start)),
                    12. * f,
                    600,
                    if start_active { accent } else { fg },
                    TextAlign::Center,
                );
                label(
                    b,
                    53,
                    rect(24., end_y, 136., h),
                    tr("Ends", "Selesai"),
                    12. * f,
                    muted,
                    TextAlign::Left,
                );
                label_w(
                    b,
                    54,
                    e_date,
                    format!("{} ▾", chip_date_label(end, true, u.indonesian)),
                    12. * f,
                    600,
                    if end_active { sel_fg } else { fg },
                    TextAlign::Center,
                );
                label_w(
                    b,
                    55,
                    e_time,
                    format!("{} ▾", chip_time_label(end)),
                    12. * f,
                    600,
                    if end_active { accent } else { fg },
                    TextAlign::Center,
                );
            };
            if let Some(p) = picker {
                draw_field(
                    b,
                    0,
                    "",
                    UiRect::default(),
                    rect(22., 66., 368., 30.),
                    tr("Event title", "Judul acara"),
                );
                draw_event_rows(
                    b,
                    104.,
                    138.,
                    28.,
                    p.target == TodayPickerTarget::EventStart,
                    p.target == TodayPickerTarget::EventEnd,
                );
                draw_inline_picker(b, 174., 350.);
                (
                    if editing {
                        tr("Edit event", "Edit acara")
                    } else {
                        tr("Quick event", "Acara cepat")
                    },
                    tr(
                        "Check title, times and Meet, Zoom or Teams link.",
                        "Periksa judul, waktu, dan tautan Meet, Zoom, atau Teams.",
                    ),
                    418.,
                    396.,
                )
            } else {
                draw_field(
                    b,
                    0,
                    tr("Event", "Acara"),
                    rect(24., 66., 364., 13.),
                    rect(22., 82., 368., 30.),
                    tr("Event title", "Judul acara"),
                );
                draw_event_rows(b, 122., 160., 30., false, false);
                draw_field(
                    b,
                    3,
                    tr("Location (optional)", "Lokasi (opsional)"),
                    rect(24., 200., 364., 13.),
                    rect(22., 215., 368., 30.),
                    tr("Room or place", "Ruang atau lokasi"),
                );
                draw_field(
                    b,
                    4,
                    tr("Meeting link (optional)", "Tautan rapat (opsional)"),
                    rect(24., 252., 364., 13.),
                    rect(22., 267., 368., 30.),
                    tr("Meet, Zoom or Teams URL", "Tautan Meet, Zoom, atau Teams"),
                );
                (
                    if editing {
                        tr("Edit event", "Edit acara")
                    } else {
                        tr("Quick event", "Acara cepat")
                    },
                    tr(
                        "Check title, times and Meet, Zoom or Teams link.",
                        "Periksa judul, waktu, dan tautan Meet, Zoom, atau Teams.",
                    ),
                    326.,
                    305.,
                )
            }
        }
    };

    b.text(
        ElementId::TodayLabel(40),
        rect(22., 40., 368., 22.),
        title,
        15. * f,
        600,
        fg,
        TextAlign::Left,
        false,
        RevealGroup::Chrome,
    );

    if let Some(err) = error {
        let error_msg = match err {
            TodayComposerError::InvalidInput => invalid_msg,
            TodayComposerError::TaskLimitReached => tr(
                "Task limit reached (20). Clear completed tasks first.",
                "Batas tugas tercapai (20). Hapus tugas yang selesai dulu.",
            ),
            TodayComposerError::SaveFailed => tr(
                "Could not save changes. Check disk space or permissions.",
                "Gagal menyimpan perubahan. Periksa ruang atau izin disk.",
            ),
        };
        label(
            b,
            46,
            rect(24., error_y, 364., 16.),
            error_msg,
            11. * f,
            danger,
            TextAlign::Left,
        );
    }

    if editing {
        label(
            b,
            47,
            rect(22., action_y, 72., 30.),
            tr("Delete", "Hapus"),
            12.5 * f,
            danger,
            TextAlign::Left,
        );
    }

    let cancel_r = rect(236., action_y, 70., 30.);
    b.pill(
        ElementId::TodayPlate(15),
        cancel_r,
        cancel_bg,
        9. * f,
        None,
        RevealGroup::Controls,
    );
    label(
        b,
        48,
        cancel_r,
        tr("Cancel", "Batal"),
        12.5 * f,
        fg,
        TextAlign::Center,
    );

    let save_r = rect(314., action_y, 76., 30.);
    b.pill(
        ElementId::TodayPlate(16),
        save_r,
        save_bg,
        9. * f,
        None,
        RevealGroup::Controls,
    );
    b.text(
        ElementId::TodayLabel(49),
        save_r,
        tr("Save", "Simpan"),
        12.5 * f,
        600,
        save_fg,
        TextAlign::Center,
        false,
        RevealGroup::Controls,
    );
}

#[allow(clippy::too_many_arguments)]
fn label(
    b: &mut SceneBuilder,
    id: u8,
    rect: UiRect,
    value: impl AsRef<str>,
    size: f32,
    color: Rgba,
    align: TextAlign,
) {
    label_w(b, id, rect, value, size, 500, color, align);
}

#[allow(clippy::too_many_arguments)]
fn label_w(
    b: &mut SceneBuilder,
    id: u8,
    rect: UiRect,
    value: impl AsRef<str>,
    size: f32,
    weight: u16,
    color: Rgba,
    align: TextAlign,
) {
    if rect.w > 0. {
        b.text(
            ElementId::TodayLabel(id),
            rect,
            value.as_ref(),
            size,
            weight,
            color,
            align,
            false,
            RevealGroup::Controls,
        );
    }
}
