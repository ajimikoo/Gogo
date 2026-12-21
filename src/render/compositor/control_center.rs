use super::{
    components::{ElementId, GlyphKind, RevealGroup, SceneBuilder},
    d2d::{Rgba, TextAlign},
};
use crate::ui::{
    control_center::{slider_track, Action, Icon, Page, Style, View},
    UiRect, UiState,
};

fn glyph(icon: Icon) -> GlyphKind {
    match icon {
        Icon::Back => GlyphKind::ChevronBack,
        Icon::Close => GlyphKind::Close,
        Icon::Picker => GlyphKind::Grid,
        Icon::Wifi => GlyphKind::Wifi,
        Icon::Bluetooth => GlyphKind::Bluetooth,
        Icon::Audio => GlyphKind::Device,
        Icon::Volume => GlyphKind::Speaker,
        Icon::Muted => GlyphKind::SpeakerMuted,
        Icon::Brightness => GlyphKind::Sun,
        Icon::Battery => GlyphKind::Battery,
        Icon::Lock => GlyphKind::Lock(false),
        Icon::Power => GlyphKind::PowerBolt,
        Icon::Headphones => GlyphKind::Headphones,
        Icon::Check => GlyphKind::Check,
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> UiRect {
    UiRect { x, y, w, h }
}

pub(super) fn build(builder: &mut SceneBuilder, ui: &UiState, view: &View) {
    use RevealGroup::{Chrome, Primary};
    let f = ui.layout.ui_scale;
    let scaled = |r: UiRect| rect(r.x * f, r.y * f, r.w * f, r.h * f);
    let light = ui.skin.is_light();
    let fg: Rgba = if light {
        (25, 25, 30, 255)
    } else {
        (248, 248, 252, 255)
    };
    let dim: Rgba = if light {
        (78, 78, 87, 255)
    } else {
        (178, 178, 187, 255)
    };
    let green: Rgba = if light {
        (18, 110, 66, 255)
    } else {
        (110, 222, 153, 255)
    };
    let muted: Rgba = if light {
        (90, 90, 99, 212)
    } else {
        (162, 162, 172, 212)
    };
    let track: Rgba = if light {
        (30, 30, 38, 65)
    } else {
        (255, 255, 255, 65)
    };
    let tile: Rgba = if light {
        (30, 30, 38, 24)
    } else {
        (255, 255, 255, 26)
    };
    let hover: Rgba = if light {
        (30, 30, 38, 36)
    } else {
        (255, 255, 255, 38)
    };
    let home = view.page == Page::Home;
    let header = if home {
        rect(167., 5., 100., 36.)
    } else {
        rect(48., 5., 330., 36.)
    };
    builder.text(
        ElementId::ControlCenter(250, 0),
        scaled(header),
        &view.title,
        if home { 14. } else { 16. } * f,
        600,
        fg,
        if home {
            TextAlign::Center
        } else {
            TextAlign::Left
        },
        false,
        Chrome,
    );
    if !view.summary.is_empty() {
        builder.text(
            ElementId::ControlCenter(250, 1),
            scaled(rect(22., 42., 390., 28.)),
            &view.summary,
            12. * f,
            400,
            dim,
            TextAlign::Left,
            false,
            Primary,
        );
        builder.solid(
            ElementId::ControlCenter(250, 2),
            scaled(rect(22., 73., 390., 1.)),
            tile,
            Primary,
        );
    }
    if home {
        builder.solid(
            ElementId::ControlCenter(250, 2),
            scaled(rect(22., 232., 390., 1.)),
            tile,
            Primary,
        );
    }
    if !view.status.is_empty() {
        let y = view.status_y;
        builder.text(
            ElementId::ControlCenter(250, 3),
            scaled(rect(22., y, 390., 19.)),
            &view.status,
            11. * f,
            450,
            if view.error {
                if light {
                    (154, 34, 42, 255)
                } else {
                    (255, 137, 143, 255)
                }
            } else {
                dim
            },
            TextAlign::Left,
            false,
            Primary,
        );
    }
    for (i, item) in view.items.iter().enumerate() {
        let id = |part| ElementId::ControlCenter(i as u8, part);
        let r = item.rect;
        let header = r.y < 40.;
        let reveal = if header { Chrome } else { Primary };
        let focused = item.action.is_some() && view.focused == item.action && !item.disabled;
        let hovered = item.action.is_some() && view.hovered == item.action && !item.disabled;
        let fill = match item.style {
            Style::Tile | Style::Field if hovered => Some(hover),
            Style::Tile | Style::Field => Some(tile),
            Style::Primary if !item.disabled => Some(fg),
            Style::Primary => Some(tile),
            Style::Plain | Style::Active if hovered => Some(tile),
            _ => None,
        };
        let pill_radius = match item.style {
            Style::Tile => 15.,
            Style::Primary => 19.,
            _ => 8.,
        };
        if let Some(fill) = fill {
            builder.pill(id(0), scaled(r), fill, pill_radius * f, None, reveal);
        }
        if let Style::Slider(percent) = item.style {
            let bar = slider_track(r);
            builder.pill(id(1), scaled(bar), track, 4. * f, None, reveal);
            if percent > 0 {
                builder.pill(
                    id(2),
                    scaled(rect(bar.x, bar.y, bar.w * percent as f32 / 100., bar.h)),
                    fg,
                    4. * f,
                    None,
                    reveal,
                );
            }
        }
        if focused {
            builder.pill_bw(
                id(3),
                scaled(r),
                (0, 0, 0, 0),
                pill_radius * f,
                Some(fg),
                1. * f,
                reveal,
            );
        }
        let base = if item.disabled
            && item.action.is_some()
            && item.style != Style::Active
            && (!matches!(item.style, Style::Plain) || item.end.is_empty() || item.rect.y >= 256.)
        {
            muted
        } else {
            fg
        };
        let secondary_text = (item.style == Style::Field && !item.title.starts_with('•'))
            || (view.page == Page::Pair
                && item.action.is_none()
                && item.icon.is_none()
                && item.detail.is_empty()
                && r.y >= 70.);
        let color = if item.style == Style::Primary && !item.disabled {
            if light {
                (255, 255, 255, 255)
            } else {
                (15, 15, 18, 255)
            }
        } else if secondary_text {
            dim
        } else {
            base
        };
        if let Some(icon) = item.icon {
            let size = if item.style == Style::Tile { 20. } else { 17. };
            let x = r.x
                + match icon {
                    Icon::Close => 8.,
                    Icon::Back | Icon::Picker => 1.,
                    _ if item.style == Style::Tile => 13.,
                    _ => 2.,
                };
            let color = if (icon == Icon::Battery && home && ui.device.has_battery)
                || (icon == Icon::Check && view.page == Page::Connected)
            {
                green
            } else {
                base
            };
            builder.glyph(
                id(4),
                scaled(rect(x, r.y + (r.h - size) / 2., size, size)),
                glyph(icon),
                color,
                reveal,
            );
        }
        let inset = match item.style {
            Style::Tile => 45.,
            Style::Field => 36.,
            _ if item.icon == Some(Icon::Picker) => 24.,
            _ if item.icon.is_some() => 35.,
            _ => 6.,
        };
        let end_width = if item.end.is_empty() {
            0.
        } else if item.style == Style::Tile {
            25.
        } else if r.y == 237. && home {
            150.
        } else {
            116.
        };
        let main_width = r.w - inset - end_width - 8.;
        let title_f =
            if item.style == Style::Tile || matches!(view.page, Page::Pair | Page::Connected) {
                14.
            } else {
                13.
            };
        if !item.title.is_empty() {
            let (y, height) = if item.detail.is_empty() {
                (r.y, r.h)
            } else {
                (r.y + 3., r.h * 0.47)
            };
            builder.text(
                id(5),
                scaled(rect(r.x + inset, y, main_width, height)),
                &item.title,
                title_f * f,
                if header || secondary_text { 400 } else { 550 },
                color,
                if item.style == Style::Primary {
                    TextAlign::Center
                } else {
                    TextAlign::Left
                },
                false,
                reveal,
            );
        }
        if !item.detail.is_empty() {
            builder.text(
                id(6),
                scaled(rect(r.x + inset, r.y + r.h * 0.48, main_width, r.h * 0.44)),
                &item.detail,
                11.5 * f,
                400,
                dim,
                TextAlign::Left,
                false,
                reveal,
            );
        }
        if !item.end.is_empty() {
            builder.text(
                id(7),
                scaled(rect(r.x + r.w - end_width - 5., r.y, end_width, r.h)),
                &item.end,
                if item.end == "›" { 18. } else { 12. } * f,
                400,
                if item.style == Style::Active {
                    green
                } else {
                    dim
                },
                TextAlign::Right,
                false,
                reveal,
            );
        }
        if focused && item.action == Some(Action::Password) && item.title.starts_with('•') {
            // The view only carries mask glyphs. A short underline indicates
            // that typing appends to the masked field.
            builder.solid(
                id(8),
                scaled(rect(
                    r.x + 36.,
                    r.y + r.h - 8.,
                    (item.title.chars().count() as f32 * 4.).min(r.w - 52.),
                    1.,
                )),
                dim,
                reveal,
            );
        }
    }
}
