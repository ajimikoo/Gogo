use super::components::{ElementId, GlyphKind, Ink, RevealGroup, SceneBuilder};
use super::d2d::{Rgba, TextAlign};
use crate::{
    core::{
        i18n::notes_strings,
        layout::HitZone,
        model::Language,
        notes::{NoteSave, NotesTab},
    },
    ui::{note_layout::NoteText, UiRect, UiState},
};

pub(super) fn build(b: &mut SceneBuilder, u: &UiState) {
    let Some(view) = &u.notes else { return };
    let state = &view.state;
    let layout = view.rects;
    let f = u.layout.ui_scale;
    let labels = notes_strings(if u.indonesian {
        Language::Id
    } else {
        Language::En
    });
    let p = Palette::new(u.skin.is_light());
    let rel = |r| UiRect::from_body_rel(r, view.body);
    let line = |y, height| UiRect {
        x: 22. * f,
        y: y * f,
        w: (view.body.width - 44. * f).max(1.),
        h: height * f,
    };
    // Keep the full 32 DIP hit targets around the slimmer visual control.
    let tabs = layout.tabs.map(|tab| {
        let r = rel(tab);
        UiRect {
            y: r.y + f,
            h: r.h - 2. * f,
            ..r
        }
    });
    let pill = RevealGroup::Primary;
    let label = RevealGroup::Controls;
    let selected = usize::from(state.tab == NotesTab::Clipboard);

    let corner = 9. * f;
    b.pill(
        ElementId::NotesTabs,
        UiRect {
            w: tabs[0].w + tabs[1].w,
            ..tabs[0]
        },
        p.surface,
        corner,
        None,
        pill,
    );
    // Split the padded track once so the highlight and labels share centers.
    let inset = 3. * f;
    let segments = std::array::from_fn::<_, 2, _>(|i| UiRect {
        x: tabs[i].x + if i == 0 { inset } else { 0. },
        y: tabs[i].y + inset,
        w: tabs[i].w - inset,
        h: tabs[i].h - 2. * inset,
    });
    let r = segments[selected];
    b.pill(
        ElementId::NotesTabSelected,
        r,
        p.selected,
        corner - inset,
        None,
        pill,
    );
    for (i, text) in [labels.note_tab, labels.clipboard_tab]
        .into_iter()
        .enumerate()
    {
        b.text(
            ElementId::NotesTabLabel(i as u8),
            segments[i],
            text,
            12. * f,
            500,
            if selected == i {
                p.primary
            } else {
                p.secondary
            },
            TextAlign::Center,
            false,
            label,
        );
    }

    if state.tab == NotesTab::Note {
        b.pill(
            ElementId::NotesCard,
            rel(layout.card),
            p.note,
            14. * f,
            None,
            pill,
        );
        let text_rect = rel(layout.text);
        if state.text.is_empty() && !state.editing {
            b.text(
                ElementId::NotesPlaceholder,
                UiRect {
                    h: 22. * f,
                    ..text_rect
                },
                labels.placeholder,
                14. * f,
                400,
                p.secondary,
                TextAlign::Left,
                false,
                label,
            );
        } else {
            b.push(
                ElementId::NotesText,
                text_rect,
                Ink::NoteText(
                    NoteText {
                        text: state.text.clone(),
                        scroll: state.scroll,
                        caret: state.editing.then_some(state.caret),
                        selection: if state.editing {
                            state.selection()
                        } else {
                            0..0
                        },
                        width: text_rect.w / f,
                        scale: f,
                    },
                    p.primary,
                ),
                1.,
                pill,
            );
        }
        if layout.has_action {
            let action = if state.editing {
                labels.done
            } else {
                labels.copy_all
            };
            let r = rel(layout.action);
            b.text(
                ElementId::NotesAction,
                inset_end(r, 2. * f),
                action,
                12. * f,
                500,
                p.primary,
                TextAlign::Right,
                false,
                label,
            );
        }
        let status = if state.clipboard_error {
            labels.copy_failed
        } else {
            match state.save {
                NoteSave::Saved => labels.saved,
                NoteSave::Pending => labels.saving,
                NoteSave::Failed => labels.save_failed,
            }
        };
        footer(
            b,
            rel(layout.status),
            rel(layout.footer),
            status,
            if layout.has_note_text {
                labels.clear
            } else {
                ""
            },
            p,
            f,
        );
        return;
    }

    if !state.history.enabled {
        b.text(
            ElementId::NotesConsentTitle,
            line(98., 26.),
            labels.consent_title,
            16. * f,
            600,
            p.primary,
            TextAlign::Center,
            false,
            pill,
        );
        b.text(
            ElementId::NotesConsentDetail,
            line(126., 46.),
            labels.consent_detail,
            13. * f,
            400,
            p.secondary,
            TextAlign::Center,
            true,
            label,
        );
        let r = rel(layout.enable);
        b.pill(ElementId::NotesEnable, r, p.button, 17. * f, None, label);
        b.text(
            ElementId::NotesEnableLabel,
            r,
            labels.enable,
            13. * f,
            600,
            p.button_text,
            TextAlign::Center,
            false,
            label,
        );
        if state.clipboard_error {
            b.text(
                ElementId::NotesStatus,
                line(222., 16.),
                labels.listen_failed,
                11. * f,
                400,
                p.secondary,
                TextAlign::Center,
                false,
                label,
            );
        }
        return;
    }

    if !layout.has_action {
        b.text(
            ElementId::NotesPlaceholder,
            line(130., 28.),
            labels.history_empty,
            13. * f,
            400,
            p.secondary,
            TextAlign::Center,
            false,
            pill,
        );
    } else {
        b.text(
            ElementId::NotesAction,
            inset_end(rel(layout.action), 2. * f),
            labels.clear_all,
            12. * f,
            400,
            p.secondary,
            TextAlign::Right,
            false,
            label,
        );
    }

    for (i, (entry, r)) in state
        .history
        .visible()
        .zip(layout.rows.map(rel))
        .enumerate()
    {
        let i = i as u8;
        let hovered = [u.hovered_zone, view.keyboard_focus].iter().any(|z|
            matches!(*z, HitZone::ClipboardRow(row) | HitZone::ClipboardDelete(row) if i == row));
        if hovered {
            b.pill(
                ElementId::ClipboardRowBg(i),
                r,
                p.surface,
                11. * f,
                None,
                pill,
            );
        } else if i > 0 {
            b.solid(
                ElementId::ClipboardDivider(i),
                UiRect {
                    x: r.x + 12. * f,
                    y: r.y - f,
                    w: r.w - 24. * f,
                    h: f,
                },
                p.divider,
                pill,
            );
        }
        let caption: String = entry
            .text
            .trim_start()
            .chars()
            .take(200)
            .map(|ch| if ch.is_whitespace() { ' ' } else { ch })
            .collect();
        b.text(
            ElementId::ClipboardPreview(i),
            UiRect {
                x: r.x + 12. * f,
                w: (r.w - 166. * f).max(1.),
                ..r
            },
            caption,
            13. * f,
            400,
            p.primary,
            TextAlign::Left,
            false,
            pill,
        );
        let age = (view.now_ms.saturating_sub(entry.captured_ms)) / 60_000;
        let age = if age == 0 {
            labels.just_now.to_owned()
        } else if age < 60 {
            format!("{age} {}", labels.minute_suffix)
        } else {
            format!("{} {}", age / 60, labels.hour_suffix)
        };
        b.text(
            ElementId::ClipboardAge(i),
            UiRect {
                x: r.x + r.w - 142. * f,
                w: 70. * f,
                ..r
            },
            age,
            10.5 * f,
            400,
            p.secondary,
            TextAlign::Right,
            false,
            label,
        );
        let icon = |x| UiRect {
            x,
            y: r.y + 12. * f,
            w: 16. * f,
            h: 16. * f,
        };
        if hovered {
            let x = rel(layout.deletes[i as usize]);
            b.glyph(
                ElementId::ClipboardDelete(i),
                icon(x.x + (x.w - 16. * f) * 0.5),
                GlyphKind::Close,
                p.secondary,
                label,
            );
        }
        b.glyph(
            ElementId::ClipboardCopy(i),
            icon(r.x + r.w - 34. * f),
            GlyphKind::Copy,
            p.primary,
            label,
        );
    }
    let max_scroll = state.history.max_scroll();
    if max_scroll > 0 {
        let r = rel(layout.card);
        b.pill(
            ElementId::NotesScroll,
            UiRect {
                x: r.x + r.w - 3. * f,
                y: r.y + (r.h - 27. * f) * state.history.scroll as f32 / max_scroll as f32,
                w: 2. * f,
                h: 23. * f,
            },
            p.secondary,
            f,
            None,
            label,
        );
    }
    footer(
        b,
        rel(layout.status),
        rel(layout.footer),
        if state.clipboard_error {
            labels.copy_failed
        } else {
            labels.history_active
        },
        labels.disable,
        p,
        f,
    );
}

fn inset_end(rect: UiRect, inset: f32) -> UiRect {
    UiRect {
        w: (rect.w - inset).max(1.),
        ..rect
    }
}

fn footer(
    b: &mut SceneBuilder,
    status: UiRect,
    action: UiRect,
    message: &str,
    button: &str,
    p: Palette,
    f: f32,
) {
    b.text(
        ElementId::NotesStatus,
        status,
        message,
        11. * f,
        400,
        p.secondary,
        TextAlign::Left,
        false,
        RevealGroup::Controls,
    );
    b.text(
        ElementId::NotesFooter,
        inset_end(action, 2. * f),
        button,
        12. * f,
        400,
        p.secondary,
        TextAlign::Right,
        false,
        RevealGroup::Controls,
    );
}

#[derive(Clone, Copy)]
struct Palette {
    primary: Rgba,
    secondary: Rgba,
    surface: Rgba,
    selected: Rgba,
    note: Rgba,
    divider: Rgba,
    button: Rgba,
    button_text: Rgba,
}

impl Palette {
    fn new(light: bool) -> Self {
        if light {
            Self {
                primary: (24, 24, 31, 255),
                secondary: (83, 83, 94, 255),
                surface: (132, 129, 121, 36),
                selected: (255, 255, 255, 255),
                note: (255, 255, 255, 245),
                divider: (110, 108, 105, 35),
                button: (25, 25, 32, 255),
                button_text: (255, 255, 255, 255),
            }
        } else {
            Self {
                primary: (255, 255, 255, 255),
                secondary: (170, 170, 181, 255),
                surface: (30, 30, 34, 235),
                selected: (70, 70, 75, 255),
                note: (22, 22, 24, 248),
                divider: (170, 170, 181, 38),
                button: (245, 245, 248, 255),
                button_text: (25, 25, 32, 255),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::widgets::snapshot_with_target,
        core::{
            layout::{compute_geometry_for_state, WorkAreaDip},
            model::{AppState, PanelMode, PanelTab, VisualState},
        },
    };

    #[test]
    fn note_segments_mirror_each_other_at_every_scale() {
        let mut state = AppState {
            active_mode: PanelMode::Notes,
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        for scale in crate::core::model::PanelScale::ALL {
            state.config.scale = scale;
            for tab in [NotesTab::Note, NotesTab::Clipboard] {
                state.notes.tab = tab;
                let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
                let ui = snapshot_with_target(&state, &g, &g, 2);
                let scene = super::super::widgets::build_full_scene(&ui);
                let rect = |id| scene.iter().find(|item| item.id == id).unwrap().rect;
                let track = rect(ElementId::NotesTabs);
                let left = rect(ElementId::NotesTabLabel(0));
                let right = rect(ElementId::NotesTabLabel(1));
                let active = rect(ElementId::NotesTabSelected);
                let near = |a: f32, b: f32| assert!((a - b).abs() < 0.001);
                let pad = 3. * scale.factor();
                let radius = |id| match &scene.iter().find(|item| item.id == id).unwrap().ink {
                    Ink::Pill { radius, .. } => *radius,
                    _ => panic!("expected a rounded segment"),
                };
                near(track.h, 30. * scale.factor());
                near(radius(ElementId::NotesTabs), 9. * scale.factor());
                near(radius(ElementId::NotesTabSelected), 6. * scale.factor());
                near(left.x - track.x, pad);
                near(track.x + track.w - right.x - right.w, pad);
                near(left.x + left.w, right.x);
                near(left.w, right.w);
                near(active.y - track.y, pad);
                near(track.y + track.h - active.y - active.h, pad);
                let label = if tab == NotesTab::Note { left } else { right };
                near(active.x, label.x);
                near(active.w, label.w);
                near(active.y, label.y);
                near(active.h, label.h);
            }
        }
    }

    #[test]
    fn private_text_only_enters_the_scene_for_its_expanded_subtab() {
        let mut state = AppState {
            active_mode: PanelMode::Notes,
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        state.notes.replace_selection("private draft");
        state.notes.history.enabled = true;
        state.notes.history.record("private clipboard".into(), 1);

        let scene = |state: &AppState| {
            let g = compute_geometry_for_state(state, WorkAreaDip::default(), 1.);
            let ui = snapshot_with_target(state, &g, &g, 2);
            super::super::widgets::build_full_scene(&ui)
                .into_iter()
                .filter(|item| item.id.contains_note_content())
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(scene(&state), [ElementId::NotesText]);
        state.notes.tab = NotesTab::Clipboard;
        assert_eq!(scene(&state), [ElementId::ClipboardPreview(0)]);
        state.notes.history.disable();
        assert!(scene(&state).is_empty());
        state.notes.history.enabled = true;
        state
            .notes
            .history
            .record("new private clipboard".into(), 3);
        state.mode_grid_open = true;
        assert!(scene(&state).is_empty());
        state.mode_grid_open = false;

        for tab in [NotesTab::Note, NotesTab::Clipboard] {
            state.notes.tab = tab;
            for visual in [
                VisualState::Idle,
                VisualState::CompactMusic,
                VisualState::Hud,
                VisualState::Hidden,
                VisualState::SmartPeek,
            ] {
                state.visual_state = visual;
                assert!(scene(&state).is_empty());
            }
        }
    }
}
