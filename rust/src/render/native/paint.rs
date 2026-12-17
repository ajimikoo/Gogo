use super::*;
use crate::ui::{format_media_time, format_remaining_time, CoverImage, UiRect as Rect};
use windows::{
    core::w,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::{Direct2D::Common::*, Dxgi::Common::*},
};
type Color = (u8, u8, u8);
const WHITE: Color = (250, 250, 252);
const MUTED: Color = (172, 172, 181);
const DARK: Color = (36, 36, 39);
#[derive(Clone, PartialEq)]
enum Ink {
    Text(String, f32, Color, bool),
    Round(Color, f32),
    Image(CoverImage),
    Sunset(bool, Color),
    Icon(Icon, Color),
    Eye,
}
struct Item(Rect, Ink);
pub(super) struct Layer {
    sprite: SpriteVisual,
    offset: Option<Vector3>,
    reveal: Option<(f32, f32)>,
    ink: Ink,
    size: (i32, i32),
    dpi: f32,
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
#[derive(Default)]
struct Scene(Vec<Item>);
impl Scene {
    fn text(&mut self, r: Rect, s: &str, size: f32, c: Color, center: bool) {
        if !s.is_empty() {
            self.0.push(Item(r, Ink::Text(s.into(), size, c, center)))
        }
    }
    fn round(&mut self, r: Rect, c: Color, radius: f32) {
        self.0.push(Item(r, Ink::Round(c, radius)))
    }
    fn bar(&mut self, r: Rect, p: f32, c: Color) {
        self.round(r, (63, 63, 69), r.h / 2.);
        self.round(
            Rect {
                w: r.w * p.clamp(0., 1.),
                ..r
            },
            c,
            r.h / 2.,
        )
    }
    fn icon(&mut self, r: Rect, icon: Icon, c: Color) {
        self.0.push(Item(r, Ink::Icon(icon, c)))
    }
    fn eyes(&mut self, x: f32, y: f32, f: f32) {
        for dx in [-6., 2.] {
            self.0.push(Item(
                rect(x + dx * f, y - 4.5 * f, 4. * f, 9. * f),
                Ink::Eye,
            ));
        }
    }
    fn cover(&mut self, r: Rect, u: &UiState) {
        if let Some(image) = u.cover.as_ref().filter(|c| c.is_valid()) {
            self.0.push(Item(r, Ink::Image(image.clone())));
        } else {
            self.0
                .push(Item(r, Ink::Sunset(u.cover_seed % 2 == 1, u.accent)));
        }
    }
    fn build(u: &UiState) -> Self {
        let mut a = Self::default();
        let l = &u.layout;
        let f = l.ui_scale;
        let w = l.target_body_w;
        let h = l.target_body_h;
        let label = &u.labels;
        let accent = u.active_mode_accent;
        let volume = Icon::Volume(u.muted);
        match u.visual_state {
            1 => {
                if u.show_mascot {
                    a.eyes(w / 2., h / 2., f)
                } else {
                    a.text(rect(0., 0., w, h), &u.clock_text, 12. * f, WHITE, true)
                }
                if u.show_battery && u.has_battery {
                    a.bar(
                        rect(w - 29. * f, h / 2. - 4. * f, 18. * f, 8. * f),
                        u.battery_pct as f32 / 100.,
                        WHITE,
                    );
                }
            }
            2 => {
                a.cover(rect(9. * f, h / 2. - 11. * f, 22. * f, 22. * f), u);
                a.text(
                    rect(39. * f, 0., w - 74. * f, h),
                    if u.lyrics_enabled && !u.lyrics_line.is_empty() {
                        &u.lyrics_line
                    } else {
                        &u.title
                    },
                    12. * f,
                    WHITE,
                    false,
                );
                for (i, n) in [6., 12., 17., 10., 6.].into_iter().enumerate() {
                    let height = if u.playing { n * f } else { 3. * f };
                    a.round(
                        rect(
                            w - (28. - i as f32 * 4.) * f,
                            (h - height) / 2.,
                            2.5 * f,
                            height,
                        ),
                        u.accent,
                        1.2 * f,
                    );
                }
            }
            3 => {
                a.text(
                    l.header_mode,
                    if u.mode_grid_open {
                        &label.all_modes_title
                    } else {
                        &u.active_mode_name
                    },
                    12. * f,
                    WHITE,
                    true,
                );
                a.icon(
                    Rect {
                        w: 22. * f,
                        ..l.header_mode
                    },
                    Icon::Grid,
                    accent,
                );
                a.text(l.header_clock, &u.clock_text, 11. * f, MUTED, true);
                a.icon(
                    l.header_pin,
                    Icon::Pin,
                    if u.pinned { accent } else { MUTED },
                );
                a.icon(l.header_settings, Icon::Settings, MUTED);
                a.eyes(
                    l.header_eyes.x + l.header_eyes.w / 2.,
                    l.header_eyes.y + l.header_eyes.h / 2.,
                    f,
                );
                if u.mode_grid_open {
                    for tile in &u.grid_items {
                        a.round(
                            tile.rect,
                            if tile.selected || tile.focused {
                                (42, 49, 60)
                            } else {
                                DARK
                            },
                            12. * f,
                        );
                        let r = tile.rect;
                        let icon = rect(r.x + r.w / 2. - 16. * f, r.y + 10. * f, 32. * f, 32. * f);
                        a.round(icon, tile.accent, 9. * f);
                        a.icon(
                            icon,
                            match tile.kind {
                                0 => Icon::Note,
                                1 => Icon::Clock,
                                _ => Icon::Volume(false),
                            },
                            WHITE,
                        );
                        a.text(
                            rect(r.x, r.y + 45. * f, r.w, 20. * f),
                            &tile.name,
                            12. * f,
                            WHITE,
                            true,
                        );
                    }
                } else if u.active_tab == 0 {
                    if u.has_media {
                        a.cover(l.cover, u);
                        a.text(l.title, &u.title, 16. * f, WHITE, false);
                        a.text(
                            Rect {
                                y: l.subtitle_y,
                                ..l.title
                            },
                            &u.artist,
                            13. * f,
                            MUTED,
                            false,
                        );
                        a.round(
                            l.badge,
                            if u.source_badge_kind == 1 {
                                (18, 194, 89)
                            } else {
                                DARK
                            },
                            l.badge.w / 2.,
                        );
                        a.icon(
                            l.badge,
                            if u.source_badge_kind == 2 {
                                Icon::Play(false)
                            } else {
                                Icon::Note
                            },
                            WHITE,
                        );
                        if u.multi_session {
                            a.text(l.session_prev, "‹", 20. * f, WHITE, true);
                            a.text(l.session_next, "›", 20. * f, WHITE, true);
                        }
                        if u.lyrics_panel_open {
                            let b = l.lyric_box;

                            let line = rect(b.x + 8. * f, b.y, b.w - 16. * f, b.h / 3.);
                            a.text(line, &u.lyrics_prev_line, 11. * f, MUTED, true);
                            let line = Rect {
                                y: line.y + line.h,
                                ..line
                            };
                            a.text(
                                line,
                                if u.lyrics_line.is_empty() {
                                    match u.lyrics_status {
                                        1 => &label.lyrics_loading,
                                        3 => &label.lyrics_unsynced,
                                        6 => &label.lyrics_local_only,
                                        7 => &label.lyrics_offline,
                                        _ => &label.lyrics_not_found,
                                    }
                                } else {
                                    &u.lyrics_line
                                },
                                13. * f,
                                WHITE,
                                true,
                            );
                            a.text(
                                Rect {
                                    y: line.y + line.h,
                                    ..line
                                },
                                &u.lyrics_next_line,
                                11. * f,
                                MUTED,
                                true,
                            );
                        }
                        if u.music_volume_open {
                            a.icon(l.music_vol_mute, volume, WHITE);
                            a.bar(l.music_vol_track, u.volume_pct as f32 / 100., u.accent);
                        } else {
                            a.bar(
                                l.seek_track,
                                u.position_sec as f32 / u.duration_sec.max(1) as f32,
                                u.accent,
                            );
                            let track = l.seek_track;
                            a.round(
                                rect(
                                    track.x
                                        + track.w * u.position_sec as f32
                                            / u.duration_sec.max(1) as f32
                                        - 3.5 * f,
                                    track.y + track.h / 2. - 3.5 * f,
                                    7. * f,
                                    7. * f,
                                ),
                                WHITE,
                                3.5 * f,
                            );
                            for (x, s) in [
                                (l.time_elapsed_x, format_media_time(u.position_sec)),
                                (
                                    l.time_duration_x,
                                    format_remaining_time(u.position_sec, u.duration_sec),
                                ),
                            ] {
                                a.text(
                                    rect(x, l.time_y, l.time_w, 16. * f),
                                    &s,
                                    10. * f,
                                    MUTED,
                                    true,
                                );
                            }
                        }
                        for (r, s, selected) in [
                            (l.lyric_btn, Icon::Lyrics, u.lyrics_enabled),
                            (l.prev_btn, Icon::Skip(false), false),
                            (l.play_btn, Icon::Play(u.playing), false),
                            (l.next_btn, Icon::Skip(true), false),
                            (l.music_vol_btn, volume, u.music_volume_open),
                        ] {
                            a.icon(r, s, if selected { u.accent } else { WHITE });
                        }
                    } else {
                        a.text(
                            rect(18. * f, 40. * f, w - 36. * f, h - 48. * f),
                            &label.no_media_prompt,
                            14. * f,
                            MUTED,
                            true,
                        );
                    }
                } else if u.active_tab == 1 {
                    let sw = u.time_show_stopwatch;
                    for (r, s, on) in [
                        (l.time_subtab_timer, &label.time_subtab_timer, !sw),
                        (l.time_subtab_stopwatch, &label.time_subtab_stopwatch, sw),
                    ] {
                        a.round(r, if on { DARK } else { (12, 12, 12) }, 10. * f);
                        a.text(r, s, 12. * f, if on { accent } else { MUTED }, true);
                    }
                    a.text(
                        rect(28. * f, l.timer_toggle.y, 108. * f, l.timer_toggle.h),
                        if sw { &u.stopwatch_text } else { &u.timer_text },
                        20. * f,
                        WHITE,
                        false,
                    );
                    let (toggle, reset, running) = if sw {
                        (l.stopwatch_toggle, l.stopwatch_reset, u.stopwatch_running)
                    } else {
                        a.text(l.timer_minus, "−", 20. * f, WHITE, true);
                        a.text(l.timer_plus, "+", 20. * f, WHITE, true);
                        (l.timer_toggle, l.timer_reset, u.timer_running)
                    };
                    a.round(toggle, accent, toggle.h / 2.);
                    a.icon(toggle, Icon::Play(running), DARK);
                    a.icon(reset, Icon::Reset, MUTED);
                } else {
                    a.text(
                        rect(24. * f, 47. * f, 155. * f, 24. * f),
                        if !u.audio_available {
                            &label.device_unavailable
                        } else {
                            &u.output_name
                        },
                        13. * f,
                        WHITE,
                        false,
                    );
                    a.icon(l.device_mute, volume, WHITE);
                    a.bar(l.device_vol_track, u.volume_pct as f32 / 100., accent);
                    a.text(
                        rect(w - 64. * f, l.device_vol_track.y - 8. * f, 50. * f, 20. * f),
                        &format!("{}%", u.volume_pct),
                        12. * f,
                        WHITE,
                        true,
                    );
                    let mut info = vec![];
                    if u.has_battery {
                        info.push(format!(
                            "{} {}%{}",
                            label.device_battery,
                            u.battery_pct,
                            if u.charging { " ↑" } else { "" }
                        ));
                    }
                    if u.brightness_supported {
                        info.push(format!("{} {}%", label.device_brightness, u.brightness_pct));
                    }
                    a.text(
                        rect(183. * f, 47. * f, w - 201. * f, 24. * f),
                        &info.join(" · "),
                        10. * f,
                        MUTED,
                        false,
                    );
                }
                if u.focus.width > 0. {
                    a.round(
                        rect(
                            u.focus.x,
                            u.focus.y + u.focus.height - 2.,
                            u.focus.width,
                            2.,
                        ),
                        WHITE,
                        1.,
                    );
                }
            }
            4 => {
                if let Some(hud) = &u.hud {
                    a.icon(rect(12. * f, 0., 28. * f, h), volume, WHITE);
                    a.bar(
                        rect(46. * f, h / 2. - 2. * f, w - 98. * f, 4. * f),
                        hud.value_pct as f32 / 100.,
                        (5, 206, 236),
                    );
                    a.text(
                        rect(w - 50. * f, 0., 45. * f, h),
                        &format!("{}%", hud.value_pct),
                        11. * f,
                        WHITE,
                        true,
                    );
                }
            }
            _ => {}
        }
        a
    }
}
impl Host {
    pub(super) fn sync_layers(&mut self, u: UiState) -> Result<bool> {
        let mut changed = false;
        let scene = Scene::build(&u);
        let origin = (u.canvas_w - u.layout.target_body_w) * 0.5;
        let mut n = 0;
        for Item(r, ink) in scene.0 {
            if r.w <= 0. || r.h <= 0. {
                continue;
            }
            let size = (
                (r.w * self.dpi).ceil() as i32,
                (r.h * self.dpi).ceil() as i32,
            );
            if n == self.layers.len() {
                let sprite = self.c.CreateSpriteVisual()?;
                self.content.Children()?.InsertAtTop(&sprite)?;
                self.layers.push(Layer {
                    sprite,
                    reveal: None,
                    offset: None,
                    ink: ink.clone(),
                    size: (0, 0),
                    dpi: 0.,
                });
            }
            let layer = &mut self.layers[n];
            n += 1;
            if layer.ink != ink || layer.size != size || layer.dpi != self.dpi {
                changed = true;
                let image_key = match &ink {
                    Ink::Image(img) if img.hash != 0 => Some(img.hash),
                    _ => None,
                };
                let cached =
                    image_key.and_then(|key| self.covers.iter().find(|(id, _)| *id == key));
                if let Some((_, brush)) = cached {
                    crate::runtime::metrics::record_artwork_cache_hit();
                    layer.sprite.SetBrush(brush)?;
                } else {
                    let size = if image_key.is_some() {
                        (128, 128)
                    } else {
                        size
                    };
                    let surface = self.device.graphics.CreateDrawingSurface(
                        windows::Foundation::Size {
                            Width: size.0 as _,
                            Height: size.1 as _,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
                    let mut p = POINT::default();
                    // SAFETY: one outstanding draw per device, always ended even on paint errors.
                    let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut p)? };
                    let result = paint(&dc, &self.device.write, p, size, self.dpi, &ink);
                    drop(dc);
                    // SAFETY: pairs the successful BeginDraw above.
                    unsafe {
                        interop.EndDraw()?;
                    }
                    result?;
                    let brush = self.c.CreateSurfaceBrushWithSurface(&surface)?;
                    layer.sprite.SetBrush(&brush)?;
                    if let Some(key) = image_key {
                        if self.covers.len() >= 4 {
                            self.covers.remove(0);
                        }
                        self.covers.push((key, brush));
                    }
                }
                let mut sz = layer.sprite.Size()?;
                sz.x = size.0 as _;
                sz.y = size.1 as _;
                layer.sprite.SetSize(sz)?;
                layer.ink = ink;
                layer.size = size;
                layer.dpi = self.dpi;
            }
            let pos = Vector3 {
                x: ((origin + r.x) * self.dpi).round(),
                y: (r.y * self.dpi).round(),
                z: 0.,
            };
            let edge = (r.x + r.w / 2. - u.layout.target_body_w / 2.).abs() + r.w / 2.;
            let reveal = (
                (edge + if u.visual_state == 3 { 10. } else { 0. }) * self.dpi,
                (r.y + r.h) * self.dpi,
            );
            if layer.reveal != Some(reveal) {
                animation::bind_reveal(&self.c, &self.bounds, &layer.sprite, reveal)?;
                changed = true;
                layer.reveal = Some(reveal);
            }
            if layer.offset != Some(pos) {
                layer.sprite.SetOffset(pos)?;
                layer.offset = Some(pos);
                changed = true;
            }
        }
        for layer in self.layers.drain(n..) {
            changed = true;
            self.content.Children()?.Remove(&layer.sprite)?;
        }
        Ok(changed)
    }
}
fn paint(
    dc: &ID2D1DeviceContext,
    write: &IDWriteFactory,
    p: POINT,
    (w, h): (i32, i32),
    dpi: f32,
    ink: &Ink,
) -> Result<()> {
    let bounds = D2D_RECT_F {
        left: p.x as _,
        top: p.y as _,
        right: (p.x + w) as _,
        bottom: (p.y + h) as _,
    };
    // SAFETY: the context is inside BeginDraw. Buffers and COM references live through each synchronous call.
    unsafe {
        dc.SetDpi(96., 96.);
        dc.Clear(None);
        let brush = |(r, g, b): Color| {
            dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: r as f32 / 255.,
                    g: g as f32 / 255.,
                    b: b as f32 / 255.,
                    a: 1.,
                },
                None,
            )
        };
        match ink {
            Ink::Round(c, r) => dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: bounds,
                    radiusX: r * dpi,
                    radiusY: r * dpi,
                },
                &brush(*c)?,
            ),
            Ink::Text(s, size, c, center) => {
                let format = write.CreateTextFormat(
                    w!("Segoe UI"),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size * dpi,
                    w!("en-us"),
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if *center {
                    format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                }
                let sign = write.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &sign,
                )?;
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                dc.DrawText(
                    &s.encode_utf16().collect::<Vec<_>>(),
                    &format,
                    &bounds,
                    &brush(*c)?,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            Ink::Icon(icon, c) => draw_icon(dc, bounds, *icon, &brush(*c)?, dpi),
            Ink::Eye | Ink::Sunset(..) => gradient(dc, bounds, ink)?,
            Ink::Image(img) => {
                crate::runtime::metrics::record_artwork_conversion();
                let mut pixels = img.rgba8.to_vec();
                for px in pixels.as_chunks_mut::<4>().0 {
                    let alpha = px[3] as u16;
                    px.swap(0, 2);
                    for v in &mut px[..3] {
                        *v = (*v as u16 * alpha / 255) as u8;
                    }
                }
                let bitmap = dc.CreateBitmap(
                    D2D_SIZE_U {
                        width: img.w,
                        height: img.h,
                    },
                    Some(pixels.as_ptr().cast()),
                    img.w * 4,
                    &D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.,
                        dpiY: 96.,
                        ..Default::default()
                    },
                )?;
                let side = img.w.min(img.h) as f32;
                let left = (img.w as f32 - side) * 0.5;
                let top = (img.h as f32 - side) * 0.5;
                let crop = D2D_RECT_F {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                };
                dc.DrawBitmap(
                    &bitmap,
                    Some(&bounds),
                    1.,
                    D2D1_INTERPOLATION_MODE_LINEAR,
                    Some(&crop),
                    None,
                );
            }
        }
    }
    Ok(())
}
use windows_numerics::Vector2;
#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Volume(bool),
    Pin,
    Grid,
    Settings,
    Play(bool),
    Skip(bool),
    Note,
    Clock,
    Lyrics,
    Reset,
}
fn draw_icon(
    dc: &ID2D1DeviceContext,
    b: D2D_RECT_F,
    icon: Icon,
    brush: &ID2D1SolidColorBrush,
    dpi: f32,
) {
    let k = ((b.right - b.left).min(b.bottom - b.top) / 24.).min(dpi);
    let point = |x: f32, y: f32| Vector2 {
        x: (b.left + b.right) / 2. + x * k,
        y: (b.top + b.bottom) / 2. + y * k,
    };
    // SAFETY: references are valid throughout the active surface transaction.
    unsafe {
        let line =
            |x, y, a, z, width: f32| dc.DrawLine(point(x, y), point(a, z), brush, width * k, None);
        let circle = |x, y, r: f32| {
            dc.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: point(x, y),
                    radiusX: r * k,
                    radiusY: r * k,
                },
                brush,
                1.6 * k,
                None,
            )
        };
        let triangle = |x: f32, d: f32, h: f32| {
            for i in 0..16 {
                let t = i as f32 / 16.;
                let a = x + d * h * t;
                let v = h * (1. - t) * 0.68;
                line(a, -v, a, v, 1.2);
            }
        };
        match icon {
            Icon::Play(true) => {
                for x in [-4., 4.] {
                    line(x, -8., x, 8., 4.);
                }
            }
            Icon::Play(false) => triangle(-5., 1., 12.),
            Icon::Skip(next) => {
                let d = if next { 1. } else { -1. };
                triangle(-7. * d, d, 8.);
                triangle(0., d, 8.);
            }
            Icon::Volume(muted) => {
                line(-6., -2.5, -6., 2.5, 4.);
                triangle(0., -1., 8.);
                if muted {
                    line(3., -3., 8., 3., 1.5);
                    line(8., -3., 3., 3., 1.5);
                } else {
                    for i in [3., 6.] {
                        line(i, -i, i + 1.5, 0., 1.4);
                        line(i + 1.5, 0., i, i, 1.4);
                    }
                }
            }
            Icon::Grid => {
                for x in [-4., 4.] {
                    for y in [-4., 4.] {
                        circle(x, y, 2.8);
                    }
                }
            }
            Icon::Pin => {
                line(-4., -6., 4., -6., 1.6);
                line(-5., 2., 5., 2., 1.6);
                for x in [-1., 1.] {
                    line(x * 2., -6., x * 4., 2., 1.6);
                }
                line(0., 2., 0., 7., 1.6);
            }
            Icon::Settings => {
                circle(0., 0., 5.);
                circle(0., 0., 1.3);
                for i in 0..8 {
                    let (x, y) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                    line(x * 5., y * 5., x * 7., y * 7., 1.8);
                }
            }
            Icon::Clock => {
                circle(0., 0., 7.);
                line(0., 0., 0., -5., 1.8);
                line(0., 0., 4., 2., 1.8);
            }
            Icon::Note => {
                line(3., -6., 3., 4., 2.);
                line(3., -6., 7., -4., 2.);
                circle(0., 4., 2.5);
            }
            Icon::Lyrics => {
                for y in [-5., 0., 5.] {
                    line(-7., y, 7., y, 1.8);
                }
                line(-5., 5., -5., 8., 1.8);
            }
            Icon::Reset => {
                circle(0., 0., 5.5);
                line(-7., -6., -7., 0., 1.8);
                line(-7., 0., -2., 0., 1.8);
            }
        }
    }
}
fn gradient(dc: &ID2D1DeviceContext, b: D2D_RECT_F, ink: &Ink) -> Result<()> {
    let colors = match ink {
        Ink::Sunset(true, c) => [(46, 20, 61), (173, 66, 71), *c],
        Ink::Sunset(false, c) => [(13, 36, 77), (28, 107, 158), *c],
        _ => [(5, 206, 236), (15, 142, 247), (33, 77, 255)],
    };
    let color = |(r, g, b): Color| D2D1_COLOR_F {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a: 1.,
    };
    let stops = [0, 1, 2].map(|i| D2D1_GRADIENT_STOP {
        position: i as f32 / 2.,
        color: color(colors[i]),
    });
    let width = b.right - b.left;
    let radius = width * if matches!(ink, Ink::Eye) { 0.5 } else { 0.22 };
    // SAFETY: all temporary points and stops are copied by D2D in the active draw.
    unsafe {
        let target: &ID2D1RenderTarget = dc;
        let collection =
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let fill = dc.CreateLinearGradientBrush(
            &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 {
                    x: b.left,
                    y: b.top,
                },
                endPoint: Vector2 {
                    x: b.left,
                    y: b.bottom,
                },
            },
            None,
            &collection,
        )?;
        dc.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: b,
                radiusX: radius,
                radiusY: radius,
            },
            &fill,
        );
        if matches!(ink, Ink::Sunset(..)) {
            let moon = dc.CreateSolidColorBrush(&color((245, 225, 193)), None)?;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        x: b.left + width * 0.6,
                        y: b.top + width * 0.48,
                    },
                    radiusX: width * 0.24,
                    radiusY: width * 0.24,
                },
                &moon,
            );
            let water = dc.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    a: 0.68,
                    ..color((20, 15, 36))
                },
                None,
            )?;
            dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        top: b.top + width * 0.57,
                        ..b
                    },
                    radiusX: radius,
                    radiusY: radius,
                },
                &water,
            );
        }
    }
    Ok(())
}
