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
    let pill = RevealGroup::Primary;
    let label = RevealGroup::Controls;
    let selected = usize::from(state.tab == NotesTab::Clipboard);
    let tab_titles = [labels.note_tab, labels.clipboard_tab];
    let spans = crate::shell::geometry::typographic_tab_spans(tab_titles);
    let tabs: [UiRect; 2] = std::array::from_fn(|i| {
        let (x, w) = spans[i];
        UiRect {
            x: x * f,
            y: 44. * f,
            w: w * f,
            h: 20. * f,
        }
    });
    for (i, text) in tab_titles.into_iter().enumerate() {
        let active = selected == i;
        b.text(
            ElementId::NotesTabLabel(i as u8),
            tabs[i],
            text,
            14. * f,
            if active { 600 } else { 400 },
            if active { p.tab_active } else { p.tab_inactive },
            TextAlign::Center,
            false,
            label,
        );
    }
    let active_tab = tabs[selected];
    b.pill(
        ElementId::NotesTabSelected,
        UiRect {
            x: active_tab.x + (active_tab.w - 18. * f) * 0.5,
            y: 68. * f,
            w: 18. * f,
            h: 2.5 * f,
        },
        p.tab_active,
        1.25 * f,
        None,
        RevealGroup::Shared,
    );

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
            line(85., 24.),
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
            line(110., 40.),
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
                line(184., 17.),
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
            line(84., 27.),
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
        // Always emit row chrome before text/icons so retained compositor layers keep
        // ClipboardRowBg and ClipboardDivider behind ClipboardPreview, ClipboardAge,
        // ClipboardDelete, and ClipboardCopy. (SceneBuilder::push drops opacity <= 0.005,
        // so use transparent fill/color with opacity 1.0 when inactive.)
        b.pill(
            ElementId::ClipboardRowBg(i),
            r,
            if hovered { p.surface } else { (0, 0, 0, 0) },
            11. * f,
            None,
            pill,
        );
        if i > 0 {
            b.solid(
                ElementId::ClipboardDivider(i),
                UiRect {
                    x: r.x + 12. * f,
                    y: r.y - f,
                    w: r.w - 24. * f,
                    h: f,
                },
                if hovered { (0, 0, 0, 0) } else { p.divider },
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
    tab_active: Rgba,
    tab_inactive: Rgba,
    surface: Rgba,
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
                tab_active: (24, 24, 31, 255),
                tab_inactive: (142, 142, 147, 255),
                surface: (132, 129, 121, 36),
                note: (255, 255, 255, 245),
                divider: (110, 108, 105, 35),
                button: (25, 25, 32, 255),
                button_text: (255, 255, 255, 255),
            }
        } else {
            Self {
                primary: (255, 255, 255, 255),
                secondary: (170, 170, 181, 255),
                tab_active: (255, 255, 255, 255),
                tab_inactive: (110, 110, 115, 255),
                surface: (30, 30, 34, 235),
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
    fn note_typographic_tabs_and_indicator_match_spec() {
        use crate::core::model::SurfaceSkin;
        let mut state = AppState {
            active_mode: PanelMode::Notes,
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} != {b}");
        for scale in crate::core::model::PanelScale::ALL {
            let f = scale.factor();
            state.config.scale = scale;
            for (lang, skin, active_col, inactive_col) in [
                (
                    Language::En,
                    SurfaceSkin::AppleOled,
                    (255, 255, 255, 255),
                    (110, 110, 115, 255),
                ),
                (
                    Language::Id,
                    SurfaceSkin::WarmPaper,
                    (24, 24, 31, 255),
                    (142, 142, 147, 255),
                ),
            ] {
                state.config.language = lang;
                state.config.surface_skin = skin;
                for tab in [NotesTab::Note, NotesTab::Clipboard] {
                    state.notes.tab = tab;
                    let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
                    let ui = snapshot_with_target(&state, &g, &g, 2);
                    let scene = super::super::widgets::build_full_scene(&ui);
                    let item = |id| scene.iter().find(|item| item.id == id).unwrap();
                    let left = item(ElementId::NotesTabLabel(0));
                    let right = item(ElementId::NotesTabLabel(1));
                    let ind = item(ElementId::NotesTabSelected);
                    let selected = usize::from(tab == NotesTab::Clipboard);
                    near(left.rect.x, 24. * f);
                    near(left.rect.y, 44. * f);
                    near(left.rect.h, 20. * f);
                    near(right.rect.y, 44. * f);
                    near(right.rect.h, 20. * f);
                    near(right.rect.x - (left.rect.x + left.rect.w), 12. * f);
                    let active_rect = if selected == 0 { left.rect } else { right.rect };
                    near(ind.rect.w, 18. * f);
                    near(ind.rect.h, 2.5 * f);
                    near(ind.rect.y, 68. * f);
                    near(ind.rect.x, active_rect.x + (active_rect.w - 18. * f) * 0.5);
                    assert!(matches!(
                        &ind.ink,
                        Ink::Pill { fill, radius, border: None, .. }
                            if *fill == active_col && (*radius - 1.25 * f).abs() < 0.01
                    ));
                    for (idx, tab_item) in [left, right].into_iter().enumerate() {
                        let expected_w = if idx == selected { 600 } else { 400 };
                        let expected_c = if idx == selected {
                            active_col
                        } else {
                            inactive_col
                        };
                        assert!(matches!(
                            &tab_item.ink,
                            Ink::Text { size, weight, color, .. }
                                if (*size - 14. * f).abs() < 0.01
                                    && *weight == expected_w
                                    && *color == expected_c
                        ));
                    }
                    // Hit target remains generous (32 DIP) and covers the labels.
                    assert!((g.notes.tabs[0].height - 32. * f).abs() < 0.01);
                    assert!((g.notes.tabs[1].height - 32. * f).abs() < 0.01);
                    assert!((g.notes.tabs[0].right() - g.notes.tabs[1].x).abs() < 0.01);
                    let action = UiRect::from_body_rel(g.notes.action, g.local_body);
                    assert!(right.rect.x + right.rect.w < action.x);
                }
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

    #[test]
    fn clipboard_row_bg_and_divider_stay_behind_row_content_across_hover() {
        let mut state = AppState {
            active_mode: PanelMode::Notes,
            active_tab: PanelTab::Notes,
            visual_state: VisualState::Expanded,
            panel_open: true,
            ..Default::default()
        };
        state.notes.tab = NotesTab::Clipboard;
        state.notes.history.enabled = true;
        state.notes.history.record("first entry".into(), 1);
        state.notes.history.record("second entry".into(), 2);

        for hovered_zone in [
            HitZone::Outside,
            HitZone::ClipboardRow(0),
            HitZone::ClipboardRow(1),
            HitZone::ClipboardDelete(1),
        ] {
            let g = compute_geometry_for_state(&state, WorkAreaDip::default(), 1.);
            let mut ui = snapshot_with_target(&state, &g, &g, 2);
            ui.hovered_zone = hovered_zone;
            let scene = super::super::widgets::build_full_scene(&ui);
            let pos = |id| scene.iter().position(|item| item.id == id);
            let ink = |id| &scene.iter().find(|item| item.id == id).unwrap().ink;
            let p = Palette::new(false);

            for row in 0..2u8 {
                let is_hovered = matches!(
                    hovered_zone,
                    HitZone::ClipboardRow(r) | HitZone::ClipboardDelete(r) if r == row
                );
                let bg = pos(ElementId::ClipboardRowBg(row)).expect("row bg always emitted");
                let preview = pos(ElementId::ClipboardPreview(row)).expect("preview");
                let age = pos(ElementId::ClipboardAge(row)).expect("age");
                let copy = pos(ElementId::ClipboardCopy(row)).expect("copy");
                assert!(bg < preview && bg < age && bg < copy);
                let expected_bg = if is_hovered { p.surface } else { (0, 0, 0, 0) };
                assert!(matches!(
                    ink(ElementId::ClipboardRowBg(row)),
                    Ink::Pill { fill, .. } if *fill == expected_bg
                ));
                if row > 0 {
                    let div =
                        pos(ElementId::ClipboardDivider(row)).expect("divider always emitted");
                    assert!(div < preview && div < age && div < copy);
                    let expected_div = if is_hovered { (0, 0, 0, 0) } else { p.divider };
                    assert!(matches!(
                        ink(ElementId::ClipboardDivider(row)),
                        Ink::Solid(color) if *color == expected_div
                    ));
                }
                if is_hovered {
                    let delete = pos(ElementId::ClipboardDelete(row)).expect("delete on hover");
                    assert!(bg < delete);
                }
            }
        }
    }
}
