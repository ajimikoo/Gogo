//! Today scenes share their controls with the shell's hit and keyboard geometry.

use super::components::*;
use super::d2d::{Rgba, TextAlign};
use crate::core::today::{local_label, TodayComposer, TodayComposerError, TodayTab};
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
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * f,
        y: y * f,
        w: w * f,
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
    let seg_track = if light {
        (132, 129, 121, 36)
    } else {
        (30, 30, 34, 235)
    };
    let seg_selected = if light {
        (255, 255, 255, 255)
    } else {
        (70, 70, 75, 255)
    };
    let seg_fg = fg;
    let seg_muted = muted;
    let tabs = [local(u.today.tabs[0]), local(u.today.tabs[1])];
    let seg_corner = 9. * f;
    let seg_inset = 3. * f;
    b.pill(
        ElementId::TodayPlate(0),
        UiRect {
            w: tabs[0].w + tabs[1].w,
            ..tabs[0]
        },
        seg_track,
        seg_corner,
        None,
        RevealGroup::Controls,
    );
    let tasks = u.today_tab == TodayTab::Tasks;
    let segments = std::array::from_fn::<_, 2, _>(|i| UiRect {
        x: tabs[i].x + if i == 0 { seg_inset } else { 0. },
        y: tabs[i].y + seg_inset,
        w: tabs[i].w - seg_inset,
        h: tabs[i].h - 2. * seg_inset,
    });
    let active_idx = usize::from(tasks);
    b.pill(
        ElementId::TodayPlate(1),
        segments[active_idx],
        seg_selected,
        seg_corner - seg_inset,
        None,
        RevealGroup::Controls,
    );
    for (i, title) in ["Agenda", tr("Tasks", "Tugas")].into_iter().enumerate() {
        label(
            b,
            i as u8,
            segments[i],
            title,
            12. * f,
            if active_idx == i { seg_fg } else { seg_muted },
            TextAlign::Center,
        );
    }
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
            10. * f,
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
                rect(22., 124., 368., 24.),
                tr("No tasks yet", "Belum ada tugas"),
                16. * f,
                600,
                fg,
                TextAlign::Center,
            );
            label_w(
                b,
                6,
                rect(22., 153., 368., 22.),
                tr(
                    "Capture a task now. Set a date later.",
                    "Catat tugas sekarang. Atur tenggat nanti.",
                ),
                13. * f,
                400,
                muted,
                TextAlign::Center,
            );
            return;
        }
        for (i, task) in u.tasks.visible_ordered().enumerate() {
            let y = 85. + i as f32 * 37.;
            let r = rect(27., y + 10., 16., 16.);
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
        if total > crate::core::tasks::VISIBLE_TASK_ROWS {
            let track_h = crate::core::tasks::VISIBLE_TASK_ROWS as f32 * 37.;
            let thumb_h =
                ((crate::core::tasks::VISIBLE_TASK_ROWS as f32 / total as f32) * track_h).max(20.);
            let max_scroll = total - crate::core::tasks::VISIBLE_TASK_ROWS;
            let offset = u.tasks.scroll_offset.min(max_scroll) as f32;
            let thumb_y = 85. + (track_h - thumb_h) * (offset / max_scroll as f32);
            let thumb_color = if light {
                (25, 25, 31, 68)
            } else {
                (255, 255, 255, 72)
            };
            b.pill(
                ElementId::TodayPlate(9),
                rect(396., thumb_y, 3., thumb_h),
                thumb_color,
                1.5 * f,
                None,
                RevealGroup::Controls,
            );
        }
        label_w(
            b,
            5,
            rect(25., 250., 195., 26.),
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
            let clear_r = if u.layout.task_clear_done.w > 0. {
                u.layout.task_clear_done
            } else {
                rect(225., 248., 165., 30.)
            };
            label_w(
                b,
                6,
                clear_r,
                tr("Clear completed", "Hapus yang selesai"),
                12. * f,
                400,
                blue,
                TextAlign::Right,
            );
        }
        return;
    }

    if u.calendar_syncing {
        label(
            b,
            3,
            rect(316., 44., 34., 30.),
            "…",
            17. * f,
            muted,
            TextAlign::Center,
        );
    } else {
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
            rect(34., 113., 344., 26.),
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
            let y = 174. + idx as f32 * 37.;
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
    } else {
        b.glyph(
            ElementId::TodayIcon(0),
            rect(195., 101., 22., 22.),
            GlyphKind::Calendar,
            muted,
            RevealGroup::Primary,
        );
        label_w(
            b,
            5,
            rect(22., 134., 368., 24.),
            tr("No upcoming events", "Tidak ada acara mendatang"),
            16. * f,
            600,
            fg,
            TextAlign::Center,
        );
        label_w(
            b,
            6,
            rect(22., 164., 368., 22.),
            tr(
                "Connect a calendar or add an event.",
                "Hubungkan kalender atau tambahkan acara.",
            ),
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
            10. * f,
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
            rect(25., 250., 362., 26.),
            status,
            11. * f,
            400,
            muted,
            TextAlign::Left,
        );
    }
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

    let mut draw_field = |idx: u8, cap: &str, cap_r: UiRect, box_r: UiRect, placeholder: &str| {
        label(b, 41 + idx, cap_r, cap, 11. * f, muted, TextAlign::Left);
        let active = active_field == idx;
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

    let (title, invalid_msg, action_y, error_y) = match &u.today_composer {
        TodayComposer::None => return,
        TodayComposer::Task { .. } => {
            draw_field(
                0,
                tr("Task", "Tugas"),
                rect(24., 69., 364., 14.),
                rect(22., 85., 368., 32.),
                tr("What needs to get done?", "Apa yang perlu dikerjakan?"),
            );
            draw_field(
                1,
                tr("Due (optional)", "Tenggat (opsional)"),
                rect(24., 123., 364., 14.),
                rect(22., 139., 368., 32.),
                "YYYY-MM-DD HH:MM",
            );
            (
                if editing {
                    tr("Edit task", "Edit tugas")
                } else {
                    tr("New task", "Tugas baru")
                },
                tr(
                    "Enter a task and valid date or leave blank.",
                    "Isi judul dan tanggal valid atau kosongkan.",
                ),
                196.,
                175.,
            )
        }
        TodayComposer::Event { .. } => {
            draw_field(
                0,
                tr("Event", "Acara"),
                rect(24., 68., 364., 13.),
                rect(22., 83., 368., 30.),
                tr("Event title", "Judul acara"),
            );
            draw_field(
                1,
                tr("Start", "Mulai"),
                rect(24., 119., 174., 13.),
                rect(22., 134., 178., 30.),
                "YYYY-MM-DD HH:MM",
            );
            draw_field(
                2,
                tr("End", "Selesai"),
                rect(214., 119., 174., 13.),
                rect(212., 134., 178., 30.),
                "YYYY-MM-DD HH:MM",
            );
            draw_field(
                3,
                tr("Location (optional)", "Lokasi (opsional)"),
                rect(24., 170., 364., 13.),
                rect(22., 185., 368., 30.),
                tr("Room or place", "Ruang atau lokasi"),
            );
            draw_field(
                4,
                tr("Meeting link (optional)", "Tautan rapat (opsional)"),
                rect(24., 221., 364., 13.),
                rect(22., 236., 368., 30.),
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
                290.,
                270.,
            )
        }
    };

    b.text(
        ElementId::TodayLabel(40),
        rect(22., 42., 368., 22.),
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
