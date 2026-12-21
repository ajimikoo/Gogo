//! Today scenes share their controls with the shell's hit and keyboard geometry.

use super::components::*;
use super::d2d::{Rgba, TextAlign};
use crate::core::today::{local_label, TodayTab};
use crate::ui::{UiRect, UiState};

pub(super) fn build(b: &mut SceneBuilder, u: &UiState) {
    let f = u.layout.ui_scale;
    let light = u.skin.is_light();
    let fg = if light {
        (25, 25, 31, 255)
    } else {
        (250, 250, 250, 255)
    };
    let muted = if light {
        (94, 94, 102, 255)
    } else {
        (169, 169, 179, 255)
    };
    let plate = if light {
        (25, 25, 31, 12)
    } else {
        (18, 18, 20, 255)
    };
    let blue = if light {
        (0, 81, 160, 255)
    } else {
        (104, 173, 255, 255)
    };
    let rect = |x: f32, y: f32, w: f32, h: f32| UiRect {
        x: x * f,
        y: y * f,
        w: w * f,
        h: h * f,
    };
    let local = |rect| {
        UiRect::from_body_rel(
            rect,
            crate::core::layout::RectDip {
                x: u.today.tabs[0].x - 22. * f,
                y: u.today.tabs[0].y - 44. * f,
                width: u.body_w,
                height: u.body_h,
            },
        )
    };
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
    let seg_fg = if light {
        (24, 24, 31, 255)
    } else {
        (255, 255, 255, 255)
    };
    let seg_muted = if light {
        (83, 83, 94, 255)
    } else {
        (170, 170, 181, 255)
    };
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
            plate,
            10. * f,
            None,
            RevealGroup::Controls,
        );
        label(
            b,
            19,
            add,
            if tasks {
                tr("+ Add task", "+ Tambah tugas")
            } else {
                tr("+ Quick event", "+ Acara cepat")
            },
            13. * f,
            fg,
            TextAlign::Center,
        );
    }

    if tasks {
        if u.tasks.items.is_empty() {
            label(
                b,
                5,
                rect(22., 124., 368., 24.),
                tr("No tasks yet", "Belum ada tugas"),
                16. * f,
                fg,
                TextAlign::Center,
            );
            label(
                b,
                6,
                rect(22., 153., 368., 22.),
                tr(
                    "Capture a task now. Set a date later.",
                    "Catat tugas sekarang. Atur tenggat nanti.",
                ),
                13. * f,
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
                b.glyph(
                    ElementId::TaskRowCheck(row),
                    r,
                    GlyphKind::CheckCircle,
                    muted,
                    RevealGroup::Controls,
                );
            } else {
                b.pill_bw(
                    ElementId::TaskRowCheck(row),
                    r,
                    (0, 0, 0, 0),
                    4. * f,
                    Some(muted),
                    1.,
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
                label(
                    b,
                    14 + row,
                    rect(253., y, 133., 37.),
                    due_label,
                    12. * f,
                    if due <= u.agenda_now {
                        (232, 91, 87, 255)
                    } else {
                        muted
                    },
                    TextAlign::Right,
                );
            }
        }
        let completed = u.tasks.completed_count();
        let total = u.tasks.total_count();
        label(
            b,
            5,
            rect(25., 241., 195., 35.),
            if u.indonesian {
                format!("{completed} dari {total} selesai")
            } else {
                format!("{completed} of {total} done")
            },
            13. * f,
            muted,
            TextAlign::Left,
        );
        if completed > 0 {
            label(
                b,
                6,
                u.layout.task_clear_done,
                tr("Clear completed", "Hapus yang selesai"),
                13. * f,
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
        label(
            b,
            31,
            rect(34., 113., 344., 26.),
            &next.title,
            16. * f,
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
            label(
                b,
                8,
                r,
                tr("Join ↗", "Gabung ↗"),
                13. * f,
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
        label(
            b,
            5,
            rect(22., 134., 368., 24.),
            tr("No upcoming events", "Tidak ada acara mendatang"),
            16. * f,
            fg,
            TextAlign::Center,
        );
        label(
            b,
            6,
            rect(22., 164., 368., 22.),
            tr(
                "Connect a calendar or add an event.",
                "Hubungkan kalender atau tambahkan acara.",
            ),
            13. * f,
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
        label(
            b,
            18,
            rect(25., 253., 362., 22.),
            status,
            12. * f,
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
    if rect.w > 0. {
        b.text(
            ElementId::TodayLabel(id),
            rect,
            value.as_ref(),
            size,
            500,
            color,
            align,
            false,
            RevealGroup::Controls,
        );
    }
}
