//! A single DC render target is rebound to the parent and each native button.
//! Device-dependent resources are discarded together if EndDraw fails.
//! Out-of-proc COM (wallpaper lookup, compositor wave) never runs while the
//! render target is borrowed or inside BeginDraw.
use super::*;
use anim::{lerp_rgb, Channel};
use std::collections::HashMap;
use theme::{blend_rgb, rgb_to_colorref, SettingsPalette};
use windows::core::{Interface, Result};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC},
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_numerics::{Matrix3x2, Vector2};

const LOGO_DARK_SVG: &[u8] = include_bytes!("../../../assets/gogo-horizontal-dark.svg");
const LOGO_DARK_VIEWPORT: D2D_SIZE_F = D2D_SIZE_F {
    width: 416.,
    height: 124.8,
};
const LOGO_LIGHT_SVG: &[u8] = include_bytes!("../../../assets/gogo-horizontal-light.svg");
const LOGO_LIGHT_VIEWPORT: D2D_SIZE_F = D2D_SIZE_F {
    width: 640.,
    height: 192.,
};
const SIDEBAR_LOGO_WIDTH: f32 = 104.;
const ABOUT_LOGO_WIDTH: f32 = 136.;

pub(super) fn color(c: u32) -> D2D1_COLOR_F {
    color_a(c, 1.)
}

pub(super) fn color_a(c: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c >> 16 & 255) as f32 / 255.,
        g: (c >> 8 & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a: a.clamp(0., 1.),
    }
}

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub(super) struct Renderer {
    pub(super) factory: ID2D1Factory,
    pub(super) dc: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    write: IDWriteFactory,
    fonts: RefCell<HashMap<(u32, u32, bool), IDWriteTextFormat>>,
    wallpaper: RefCell<Option<(String, u64, Option<ID2D1Bitmap>)>>,
    logo_dark: Option<(ID2D1DeviceContext5, ID2D1SvgDocument)>,
    logo_light: Option<(ID2D1DeviceContext5, ID2D1SvgDocument)>,
}

impl Renderer {
    pub(super) unsafe fn new() -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dc = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            ..Default::default()
        })?;
        let brush = dc.CreateSolidColorBrush(&color(SettingsPalette::DARK.text_primary), None)?;
        let load_logo = |svg: &[u8], viewport: D2D_SIZE_F| {
            dc.cast::<ID2D1DeviceContext5>().ok().and_then(|context| {
                let stream = SHCreateMemStream(Some(svg))?;
                let document = context.CreateSvgDocument(&stream, viewport).ok()?;
                Some((context, document))
            })
        };
        let logo_dark = load_logo(LOGO_DARK_SVG, LOGO_DARK_VIEWPORT);
        let logo_light = load_logo(LOGO_LIGHT_SVG, LOGO_LIGHT_VIEWPORT);
        Ok(Self {
            dc,
            factory,
            brush,
            write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            fonts: RefCell::default(),
            wallpaper: RefCell::default(),
            logo_dark,
            logo_light,
        })
    }

    pub(super) fn ink(&self, c: u32) -> &ID2D1SolidColorBrush {
        self.ink_a(c, 1.)
    }

    pub(super) fn ink_a(&self, c: u32, a: f32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color_a(c, a));
        }
        &self.brush
    }

    pub(super) fn fill(&self, r: D2D_RECT_F, radius: f32, c: u32) {
        self.fill_a(r, radius, c, 1.);
    }

    pub(super) fn fill_a(&self, r: D2D_RECT_F, radius: f32, c: u32, a: f32) {
        unsafe {
            self.dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink_a(c, a),
            );
        }
    }

    pub(super) fn outline(&self, r: D2D_RECT_F, radius: f32, c: u32) {
        self.outline_w(r, radius, c, 1., 1.);
    }

    pub(super) fn outline_w(&self, r: D2D_RECT_F, radius: f32, c: u32, a: f32, stroke: f32) {
        unsafe {
            self.dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink_a(c, a),
                stroke,
                None,
            );
        }
    }

    fn text_format(&self, size: f32, weight: u32, icon: bool) -> Option<IDWriteTextFormat> {
        unsafe {
            let mut fonts = self.fonts.borrow_mut();
            let key = (size.to_bits(), weight, icon);
            let font = match fonts.entry(key) {
                std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    let f = self
                        .write
                        .CreateTextFormat(
                            if icon {
                                w!("Segoe MDL2 Assets")
                            } else {
                                w!("Segoe UI")
                            },
                            None,
                            DWRITE_FONT_WEIGHT(weight as i32),
                            DWRITE_FONT_STYLE_NORMAL,
                            DWRITE_FONT_STRETCH_NORMAL,
                            size,
                            w!("en-US"),
                        )
                        .ok()?;
                    v.insert(f)
                }
            };
            Some(font.clone())
        }
    }

    fn measure_text_width(&self, t: &str, size: f32, bold: bool) -> f32 {
        let weight = if bold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD.0 as u32
        } else {
            DWRITE_FONT_WEIGHT_NORMAL.0 as u32
        };
        unsafe {
            let Some(font) = self.text_format(size, weight, false) else {
                return t.chars().count() as f32 * size * 0.55;
            };
            let _ = font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let utf16: Vec<u16> = t.encode_utf16().collect();
            let Ok(layout) = self.write.CreateTextLayout(&utf16, &font, 1000., 64.) else {
                return t.chars().count() as f32 * size * 0.55;
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.width
            } else {
                t.chars().count() as f32 * size * 0.55
            }
        }
    }

    pub(super) fn text(&self, r: D2D_RECT_F, t: &str, size: f32, bold: bool, c: u32, center: bool) {
        self.text_w(
            r,
            t,
            size,
            if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD.0 as u32
            } else {
                DWRITE_FONT_WEIGHT_NORMAL.0 as u32
            },
            c,
            if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            },
        );
    }

    fn text_w(
        &self,
        r: D2D_RECT_F,
        t: &str,
        size: f32,
        weight: u32,
        c: u32,
        align: DWRITE_TEXT_ALIGNMENT,
    ) {
        self.type_text_w(
            r,
            t,
            size,
            weight,
            c,
            align,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn type_text(
        &self,
        r: D2D_RECT_F,
        t: &str,
        size: f32,
        bold: bool,
        c: u32,
        align: DWRITE_TEXT_ALIGNMENT,
        valign: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
    ) {
        self.type_text_w(
            r,
            t,
            size,
            if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD.0 as u32
            } else {
                DWRITE_FONT_WEIGHT_NORMAL.0 as u32
            },
            c,
            align,
            valign,
            wrap,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn type_text_w(
        &self,
        r: D2D_RECT_F,
        t: &str,
        size: f32,
        weight: u32,
        c: u32,
        align: DWRITE_TEXT_ALIGNMENT,
        valign: DWRITE_PARAGRAPH_ALIGNMENT,
        wrap: bool,
    ) {
        unsafe {
            let icon = t.starts_with(|v: char| ('\u{e000}'..='\u{f8ff}').contains(&v));
            let Some(font) = self.text_format(size, weight, icon) else {
                return;
            };
            let _ = font.SetParagraphAlignment(valign);
            let _ = font.SetTextAlignment(align);
            let _ = font.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            self.dc.DrawText(
                &t.encode_utf16().collect::<Vec<_>>(),
                &font,
                &r,
                self.ink(c),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn right(&self, r: D2D_RECT_F, t: &str, c: u32) {
        self.type_text(
            r,
            t,
            12.,
            false,
            c,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )
    }

    pub(super) fn body_top(&self, r: D2D_RECT_F, t: &str, c: u32) {
        self.type_text(
            r,
            t,
            12.,
            false,
            c,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        )
    }

    fn footnote(&self, y: f32, t: &str, p: &SettingsPalette) {
        self.text(
            rect(CONTENT_X + 6., y, CONTENT_W - 12., 16.),
            t,
            11.,
            false,
            p.text_secondary,
            false,
        );
    }

    fn head(&self, y: f32, t: &str, p: &SettingsPalette) {
        self.text(
            rect(CONTENT_X, y, CONTENT_W, 17.),
            t,
            12.5,
            true,
            p.text_section,
            false,
        )
    }

    fn card(&self, top: f32, height: f32, p: &SettingsPalette) {
        self.fill(rect(CONTENT_X, top, CONTENT_W, height), 10., p.card);
    }

    fn divider(&self, y: f32, p: &SettingsPalette) {
        self.fill_a(
            rect(INNER_X, y, INNER_W, 1.),
            0.,
            p.divider_rgb,
            p.divider_alpha,
        );
    }

    fn group(&self, top: f32, step: f32, rows: &[&str], p: &SettingsPalette) {
        self.card(top, rows.len() as f32 * step, p);
        for (i, t) in rows.iter().enumerate() {
            let y = top + i as f32 * step;
            if i != 0 {
                self.divider(y, p);
            }
            if !t.is_empty() {
                self.text(
                    rect(INNER_X, y, INNER_W - 56., step),
                    t,
                    13.,
                    false,
                    p.text_primary,
                    false,
                );
            }
        }
    }

    fn logo(&self, x: f32, y: f32, width: f32, p: &SettingsPalette) {
        let (slot, viewport) = if p.is_light {
            (&self.logo_light, LOGO_LIGHT_VIEWPORT)
        } else {
            (&self.logo_dark, LOGO_DARK_VIEWPORT)
        };
        let scale = width / viewport.width;
        let Some((context, document)) = slot else {
            self.text_w(
                rect(x, y, width, viewport.height * scale),
                "Gogo",
                20.,
                DWRITE_FONT_WEIGHT_BOLD.0 as u32,
                p.text_strong,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
            return;
        };
        unsafe {
            let mut transform = Matrix3x2::identity();
            self.dc.GetTransform(&mut transform);
            self.dc.SetTransform(
                &(Matrix3x2::scale(scale, scale) * Matrix3x2::translation(x, y) * transform),
            );
            context.DrawSvgDocument(document);
            self.dc.SetTransform(&transform);
        }
    }

    unsafe fn draw_sidebar_icon(&self, id: i32, ox: f32, oy: f32, h: f32, col: u32) {
        let cy = oy + h * 0.5;
        let cx = ox + 17.5; // Centered at x = 29.5 in window coordinates (button starts at x = 12).
        match id {
            ID_TAB_APPEARANCE => {
                // Pill outline (15x8, r=4).
                self.outline_w(rect(cx - 7.5, cy - 4., 15., 8.), 4., col, 1., 1.3);
            }
            ID_TAB_WIDGET => {
                // 2x2 hollow rounded squares (5.5x5.5, r=1.4, gap=2).
                for dx in [-6.5, 1.0] {
                    for dy in [-6.5, 1.0] {
                        self.outline_w(rect(cx + dx, cy + dy, 5.5, 5.5), 1.4, col, 1., 1.25);
                    }
                }
            }
            ID_TAB_TODAY => {
                // Calendar outline (13x12, r=2.2) + horizontal header rule.
                self.outline_w(rect(cx - 6.5, cy - 6., 13., 12.), 2.2, col, 1., 1.25);
                self.fill(rect(cx - 6., cy - 2.2, 12., 1.3), 0., col);
            }
            ID_TAB_BEHAVIOR => {
                // Two horizontal sliders with circular knobs.
                self.fill(rect(cx - 6.5, cy - 3.65, 13., 1.3), 0.65, col);
                self.fill(rect(cx - 6.5, cy + 2.35, 13., 1.3), 0.65, col);
                self.fill(rect(cx - 4.5, cy - 5.1, 4.2, 4.2), 2.1, col);
                self.fill(rect(cx + 0.3, cy + 0.9, 4.2, 4.2), 2.1, col);
            }
            ID_TAB_ABOUT => {
                // Circle outline (14x14) + centered "i".
                self.outline_w(rect(cx - 7., cy - 7., 14., 14.), 7., col, 1., 1.25);
                self.text_w(
                    rect(cx - 7., cy - 7.5, 14., 14.),
                    "i",
                    9.5,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD.0 as u32,
                    col,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                );
            }
            _ => {}
        }
    }

    unsafe fn draw_material_crop(&self, sample: D2D_RECT_F, skin_idx: i32) {
        let is_paper = skin_idx == 2;
        let rr = D2D1_ROUNDED_RECT {
            rect: sample,
            radiusX: 10.,
            radiusY: 10.,
        };
        let stops_def = if is_paper {
            [(0., 0xC8D3E0), (0.55, 0xDDD8CE), (1., 0xA8B4C6)]
        } else {
            [(0., 0x1F2438), (0.55, 0x3B324D), (1., 0x1A1D2C)]
        };
        let stops = self.dc.CreateGradientStopCollection(
            &stops_def.map(|(position, c)| D2D1_GRADIENT_STOP {
                position,
                color: color(c),
            }),
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        );
        let clip_geom = self.factory.CreateRoundedRectangleGeometry(&rr);
        let layer = self.dc.CreateLayer(None);
        if let (Ok(stops), Ok(clip_geom), Ok(layer)) = (stops, clip_geom, layer) {
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: sample,
                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.cast().unwrap())),
                maskTransform: Matrix3x2::identity(),
                opacity: 1.,
                ..Default::default()
            };
            self.dc.PushLayer(&params, &layer);
            drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));

            if let Ok(grad) = self.dc.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 {
                        x: sample.left,
                        y: sample.top,
                    },
                    endPoint: Vector2 {
                        x: sample.right,
                        y: sample.bottom,
                    },
                },
                None,
                &stops,
            ) {
                self.dc.FillRoundedRectangle(&rr, &grad);
            } else {
                self.dc.FillRoundedRectangle(&rr, self.ink(stops_def[0].1));
            }

            // Muted horizon + moon/sun matching Gogo.figcraft desktop-crop swatches.
            if is_paper {
                self.fill_a(
                    rect(sample.left - 18., sample.top + 48., 330., 30.),
                    18.,
                    0x94A3B8,
                    0.40,
                );
                self.fill_a(
                    rect(sample.left + 212., sample.top + 34., 20., 20.),
                    10.,
                    0xFFFFFF,
                    0.60,
                );
            } else {
                self.fill(
                    rect(sample.left - 18., sample.top + 48., 330., 30.),
                    18.,
                    0x131524,
                );
                self.fill_a(
                    rect(sample.left + 212., sample.top + 34., 20., 20.),
                    10.,
                    0x8A7EA6,
                    0.267,
                );
            }

            // Docked mini notch (116x24, bottom radius 12) flush at the top edge.
            let nw = 116.;
            let nh = 24.;
            let nx = sample.left + (sample.right - sample.left - nw) * 0.5;
            let ny = sample.top;
            let notch_rr = D2D1_ROUNDED_RECT {
                rect: rect(nx, ny - 12., nw, nh + 12.),
                radiusX: 12.,
                radiusY: 12.,
            };
            let notch_fill = if is_paper { 0xF5F3EE } else { 0x000000 };
            self.dc
                .FillRoundedRectangle(&notch_rr, self.ink(notch_fill));

            // Mini coral artwork square + 09:53 + 3-bar warm waveform.
            self.fill(
                rect(nx + 10., ny + 7., 10., 10.),
                3.,
                if is_paper { 0xE05A3E } else { 0xFF6B4A },
            );
            self.text(
                rect(nx + 28., ny + 1., 50., 22.),
                "09:53",
                9.5,
                true,
                if is_paper { 0x1D1D1F } else { 0xFFFFFF },
                true,
            );
            let wave_col = if is_paper { 0xC84B31 } else { 0xFF8A65 };
            for (i, bh) in [6., 10., 7.].into_iter().enumerate() {
                self.fill(
                    rect(nx + 93. + i as f32 * 4., ny + 12. - bh * 0.5, 1.8, bh),
                    0.9,
                    wave_col,
                );
            }

            self.dc.PopLayer();
        } else {
            self.fill(sample, 10., stops_def[0].1);
        }
    }

    unsafe fn page(&self, h: &WindowHost, s: &SettingsState) -> Option<preview::WaveKey> {
        let p = h.palette();
        let tab = h.active_tab.get();
        let l = &s.labels;
        let en = s.language == 1;
        let height = h.height.get();
        self.dc.Clear(Some(&color(p.canvas)));
        self.fill(rect(0., 0., SIDEBAR_WIDTH, height), 0., p.sidebar);
        self.fill_a(
            rect(SIDEBAR_WIDTH - 1., 0., 1., height),
            0.,
            p.hairline_rgb,
            p.hairline_alpha,
        );
        self.logo(20., 20., SIDEBAR_LOGO_WIDTH, p);
        self.text(
            rect(22., 58., 120., 15.),
            &format!("v{APP_VERSION}"),
            11.,
            false,
            p.text_ver,
            false,
        );
        // Bottom hairline above Reset defaults.
        self.fill_a(
            rect(12., height - 58., 174., 1.),
            0.,
            p.hairline_rgb,
            p.hairline_alpha,
        );

        let scroll = h.scroll_y.get();
        self.dc.SetTransform(&Matrix3x2::translation(0., -scroll));
        self.text_w(
            rect(CONTENT_X, 24., CONTENT_W, 32.),
            &caption(h, s, NAV[tab as usize]),
            24.,
            DWRITE_FONT_WEIGHT_BOLD.0 as u32,
            p.text_strong,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );

        let mut desired_wave = None;
        match tab {
            SettingsTab::Appearance => {
                let mut cache = self.wallpaper.borrow_mut();
                let wp_gen = h.wallpaper_gen.get();
                if cache
                    .as_ref()
                    .is_none_or(|(device, g, _)| device != &s.monitor_device || *g != wp_gen)
                {
                    let bitmap = h
                        .wallpaper_pixels
                        .borrow()
                        .as_ref()
                        .filter(|(device, _)| device == &s.monitor_device)
                        .and_then(|(_, px)| px.as_ref())
                        .and_then(|px| preview::create_bitmap_from_pixels(self, px).ok());
                    *cache = Some((s.monitor_device.clone(), wp_gen, bitmap));
                }
                desired_wave =
                    preview::scene(self, h, s, cache.as_ref().and_then(|v| v.2.as_ref()));

                let shape_lbl = if s.shape == 1 {
                    &l.shape_capsule
                } else {
                    &l.shape_notch
                };
                let scale_pct = (crate::core::model::PanelScale::ALL
                    .get(s.scale as usize)
                    .copied()
                    .unwrap_or_default()
                    .factor()
                    * 100.)
                    .round() as i32;
                let mat_lbl = if normalized_skin_index(s.skin) == 2 {
                    "Warm Paper"
                } else {
                    "OLED"
                };
                let preview_cap = if en {
                    format!("Live preview  ·  {shape_lbl} · {scale_pct}% · {mat_lbl}")
                } else {
                    format!("Pratinjau langsung  ·  {shape_lbl} · {scale_pct}% · {mat_lbl}")
                };
                self.type_text(
                    rect(CONTENT_X + 200., 210., CONTENT_W - 200., 15.),
                    &preview_cap,
                    11.,
                    false,
                    p.text_secondary,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );

                self.head(
                    226.,
                    if en {
                        "Island material"
                    } else {
                        "Material island"
                    },
                    p,
                );
                self.head(
                    362.,
                    if en {
                        "Shape and size"
                    } else {
                        "Bentuk dan ukuran"
                    },
                    p,
                );
                self.group(
                    384.,
                    44.,
                    &[if en { "Shape" } else { "Bentuk" }, &l.row_scale],
                    p,
                );
                self.head(
                    496.,
                    if en {
                        "Display and language"
                    } else {
                        "Layar dan bahasa"
                    },
                    p,
                );
                self.group(
                    518.,
                    44.,
                    &[&l.sec_monitor, &l.row_language, &l.row_reduced_motion],
                    p,
                );
                self.footnote(
                    658.,
                    if en {
                        "Respects Windows animation settings when Reduce motion is on."
                    } else {
                        "Mengikuti pengaturan animasi Windows saat Kurangi gerakan aktif."
                    },
                    p,
                );
            }
            SettingsTab::Widget => self.widgets(s, p),
            SettingsTab::Today => self.today(h, s, p),
            SettingsTab::Behavior => {
                self.head(76., &l.sec_interaction, p);
                self.card(98., 92., p);
                self.text(
                    rect(INNER_X, 98., 280., 44.),
                    &l.row_open_mode,
                    13.,
                    false,
                    p.text_primary,
                    false,
                );
                self.divider(142., p);
                self.text(
                    rect(INNER_X, 152., 340., 17.),
                    if en {
                        "Global shortcut"
                    } else {
                        "Pintasan global"
                    },
                    13.,
                    false,
                    p.text_primary,
                    false,
                );
                self.text(
                    rect(INNER_X, 170., 440., 15.),
                    if en {
                        "Toggle the island from any app with Alt + Shift + I"
                    } else {
                        "Tampilkan atau sembunyikan island dari aplikasi mana pun dengan Alt + Shift + I"
                    },
                    11.,
                    false,
                    p.text_secondary,
                    false,
                );

                self.head(216., if en { "Visibility" } else { "Visibilitas" }, p);
                self.group(
                    238.,
                    44.,
                    &[
                        &l.row_hide_idle,
                        &l.row_auto_hide_max,
                        &l.row_auto_hide_fs,
                        "",
                    ],
                    p,
                );
                let style_active = s.auto_hide_fullscreen || s.auto_hide_maximized;
                self.text(
                    rect(INNER_X, 370., 300., 44.),
                    &l.row_fs_style,
                    13.,
                    false,
                    if style_active {
                        p.text_primary
                    } else {
                        p.text_disabled
                    },
                    false,
                );
                self.footnote(
                    422.,
                    if en {
                        "Smart Peek leaves a subtle handle at the top edge so you can hover to reveal the island."
                    } else {
                        "Smart Peek menyisakan pegangan tipis di tepi atas agar Anda dapat mengarahkan kursor untuk memunculkan island."
                    },
                    p,
                );

                self.head(
                    462.,
                    if en {
                        "Focus and startup"
                    } else {
                        "Fokus dan mulai otomatis"
                    },
                    p,
                );
                self.group(484., 44., &[&l.row_quiet_focus, &l.row_startup], p);
            }
            SettingsTab::About => self.about(h, s, p),
        }

        // Paint continuous segmented control outer tracks behind child buttons.
        for id in PAGES[tab as usize] {
            if let Some((0, n, y, w)) = segment(*id) {
                let track = segment_track_rect(n, y, w);
                self.fill(
                    rect(track.x, track.y, track.w, track.h),
                    7.,
                    p.seg_track_solid(),
                );
            }
        }

        self.dc.SetTransform(&Matrix3x2::identity());
        if let Some((top, len, _)) = h.scrollbar() {
            self.fill_a(
                rect(LOGICAL_WIDTH - 8., top, 4., len),
                2.,
                p.scrollbar_rgb,
                p.scrollbar_alpha,
            );
        }
        desired_wave
    }

    fn widgets(&self, s: &SettingsState, p: &SettingsPalette) {
        let en = s.language == 1;
        let l = &s.labels;
        self.head(
            76.,
            if en {
                "Enabled widgets and order"
            } else {
                "Widget aktif dan urutan"
            },
            p,
        );
        self.card(98., 54. * s.picker_order.len() as f32, p);
        for (i, &mode) in s.picker_order.iter().enumerate() {
            let y = 98. + i as f32 * 54.;
            if i != 0 {
                self.divider(y, p);
            }
            let enabled = !s.disabled_widgets.contains(&mode);
            let (title, sub) = match mode {
                PanelMode::Music => (
                    if en { "Music" } else { "Musik" },
                    if en {
                        "Now playing, queue, and synced lyrics"
                    } else {
                        "Sedang diputar, antrean, dan lirik sinkron"
                    },
                ),
                PanelMode::Focus => (
                    if en { "Focus" } else { "Fokus" },
                    if en {
                        "Pomodoro timer and completion rings"
                    } else {
                        "Timer Pomodoro dan cincin penyelesaian"
                    },
                ),
                PanelMode::Today => (
                    if en { "Today" } else { "Hari Ini" },
                    if en {
                        "Calendar agenda and dated tasks"
                    } else {
                        "Agenda kalender dan tugas bertanggal"
                    },
                ),
                PanelMode::ControlCenter => (
                    if en {
                        "Control Center"
                    } else {
                        "Pusat Kontrol"
                    },
                    if en {
                        "Connectivity, audio, display, and power"
                    } else {
                        "Konektivitas, audio, layar, dan daya"
                    },
                ),
                _ => (
                    if en { "Notes" } else { "Catatan" },
                    if en {
                        "Quick scratchpad and clipboard history"
                    } else {
                        "Catatan cepat dan riwayat papan klip"
                    },
                ),
            };
            self.text(
                rect(INNER_X, y + 10., 320., 17.),
                title,
                13.,
                false,
                if enabled {
                    p.text_primary
                } else {
                    p.text_secondary
                },
                false,
            );
            self.text(
                rect(INNER_X, y + 28., 494., 15.),
                sub,
                11.,
                false,
                if enabled {
                    p.text_secondary
                } else {
                    p.text_disabled
                },
                false,
            );
        }

        self.footnote(
            376.,
            if en {
                "Turn off widgets you don’t use. At least one widget stays enabled. Disabled widgets are hidden from the picker."
            } else {
                "Nonaktifkan widget yang tidak dipakai. Minimal satu widget tetap aktif dan yang nonaktif disembunyikan dari pemilih."
            },
            p,
        );

        let music_enabled = !s.disabled_widgets.contains(&PanelMode::Music);
        self.head(416., if en { "Music lyrics" } else { "Lirik musik" }, p);
        self.card(438., 98., p);
        let title_col = if music_enabled {
            p.text_primary
        } else {
            p.text_disabled
        };
        let sub_col = if music_enabled {
            p.text_secondary
        } else {
            p.text_disabled
        };
        self.text(
            rect(INNER_X, 438., 360., 46.),
            if en {
                "Show synced lyrics"
            } else {
                "Tampilkan lirik sinkron"
            },
            13.,
            false,
            title_col,
            false,
        );
        self.divider(484., p);
        self.text(
            rect(INNER_X, 494., 360., 17.),
            &l.row_lyrics_online,
            13.,
            false,
            title_col,
            false,
        );
        self.text(
            rect(INNER_X, 512., 490., 15.),
            if en {
                "Fetches timed lyrics from LRCLIB when no local .lrc file is found"
            } else {
                "Mengambil lirik tersinkronisasi dari LRCLIB saat berkas .lrc lokal tidak ditemukan"
            },
            11.,
            false,
            sub_col,
            false,
        );
    }

    fn today(&self, h: &WindowHost, s: &SettingsState, p: &SettingsPalette) {
        let en = s.language == 1;
        let cal = &s.calendar;

        // Card 1: Calendar subscription
        self.head(
            76.,
            if en {
                "Calendar subscription"
            } else {
                "Langganan kalender"
            },
            p,
        );
        let conn_label = if cal.configured {
            if en {
                "Connected"
            } else {
                "Terhubung"
            }
        } else if en {
            "Not connected"
        } else {
            "Belum terhubung"
        };
        let label_w = self.measure_text_width(conn_label, 11.5, false);
        let right_edge = CONTENT_X + CONTENT_W;
        self.fill(
            rect(right_edge - label_w - 11., 81.5, 6., 6.),
            3.,
            if cal.configured {
                p.green
            } else {
                p.text_secondary
            },
        );
        self.type_text(
            rect(right_edge - label_w - 2., 76., label_w + 2., 16.),
            conn_label,
            11.5,
            false,
            if cal.configured {
                p.text_muted
            } else {
                p.text_secondary
            },
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        );

        self.card(98., 142., p);
        self.text(
            rect(INNER_X, 111., 320., 15.),
            if en {
                "Private calendar link (.ics URL)"
            } else {
                "Tautan kalender privat (URL .ics)"
            },
            11.5,
            false,
            p.text_secondary,
            false,
        );
        let field = rect(INNER_X, 132., 476., 30.);
        self.fill(field, 7., p.input);
        if h.edit_focused.get() {
            self.outline_w(field, 7., p.accent, 1., 1.5);
        }
        self.divider(196., p);
        self.text(
            rect(INNER_X, 209., 260., 17.),
            if en {
                "Auto-refresh"
            } else {
                "Segarkan otomatis"
            },
            13.,
            false,
            if cal.configured {
                p.text_primary
            } else {
                p.text_disabled
            },
            false,
        );

        let now = crate::core::today::wall_now();
        let (status, status_color) = calendar_status_line(cal, now, en, p);
        let show_status = cal.syncing || cal.importing || cal.feedback != CalendarFeedback::None;
        if show_status {
            self.text(
                rect(CONTENT_X + 6., 248., CONTENT_W - 12., 15.),
                &status,
                11.,
                false,
                status_color,
                false,
            );
        } else {
            self.footnote(
                248.,
                if en {
                    "Read-only subscription. Links are encrypted on this device with Windows DPAPI."
                } else {
                    "Langganan hanya-baca. Tautan dienkripsi di perangkat ini dengan Windows DPAPI."
                },
                p,
            );
        }

        // Card 2: Local calendar file
        self.head(
            292.,
            if en {
                "Local calendar file"
            } else {
                "Berkas kalender lokal"
            },
            p,
        );
        self.card(314., 58., p);
        self.text(
            rect(INNER_X, 326., 320., 17.),
            if en {
                "Imported .ics events"
            } else {
                "Acara .ics impor"
            },
            13.,
            false,
            p.text_primary,
            false,
        );
        let mut loc_sub = if en {
            if cal.imported_count == 0 {
                "No imported events".to_string()
            } else {
                format!("{} imported", cal.imported_count)
            }
        } else if cal.imported_count == 0 {
            "Belum ada acara impor".to_string()
        } else {
            format!("{} acara impor", cal.imported_count)
        };
        if let Some(at) = cal.synced_at {
            loc_sub.push_str("  ·  ");
            loc_sub.push_str(&format_last_sync(at, now, en));
        }
        self.text(
            rect(INNER_X, 346., 390., 15.),
            &loc_sub,
            11.,
            false,
            p.text_secondary,
            false,
        );
    }

    fn about(&self, h: &WindowHost, s: &SettingsState, p: &SettingsPalette) {
        let l = &s.labels;
        let en = s.language == 1;

        // Open cardless hero header.
        self.logo(CONTENT_X, 72., ABOUT_LOGO_WIDTH, p);
        self.text(
            rect(CONTENT_X, 122., 460., 16.),
            &if en {
                format!("Version {APP_VERSION}  ·  Dynamic Island for Windows")
            } else {
                format!("Versi {APP_VERSION}  ·  Dynamic Island untuk Windows")
            },
            12.,
            false,
            p.text_secondary,
            false,
        );

        // Updates card
        self.head(166., &l.sec_updates, p);
        self.card(188., 88., p);
        let dot_col = match s.update_status_tone {
            UpdateStatusTone::Neutral => p.text_secondary,
            UpdateStatusTone::Success => p.green,
            UpdateStatusTone::Warning => p.amber,
            UpdateStatusTone::Error => p.danger,
        };
        self.fill(rect(INNER_X, 207., 6., 6.), 3., dot_col);
        let msg_w = if s.sidebar_update_enabled { 286. } else { 418. };
        self.text(
            rect(INNER_X + 14., 188., msg_w, 44.),
            update_message(s),
            13.,
            false,
            p.text_primary,
            false,
        );
        self.divider(232., p);
        self.text(
            rect(INNER_X, 232., 440., 44.),
            if en {
                "Check automatically every 24 hours"
            } else {
                "Periksa otomatis setiap 24 jam"
            },
            13.,
            false,
            p.text_primary,
            false,
        );

        // What's New card
        let a = h.about_layout();
        self.head(a.whats_new_sec_y, &l.sec_whats_new, p);
        self.card(a.card_top, a.card_bottom - a.card_top, p);
        if let (Some(top), Some(bot), Some(t)) =
            (a.preview_top, a.preview_bottom, h.about_preview_text(s))
        {
            if let Some(ver) = s.available_update_version.as_deref() {
                let ver = ver.trim_start_matches('v');
                let title = if en {
                    format!("v{ver} available")
                } else {
                    format!("v{ver} tersedia")
                };
                self.text(
                    rect(INNER_X, top + 14., INNER_W, 20.),
                    &title,
                    13.,
                    true,
                    p.accent,
                    false,
                );
            }
            self.body_top(
                rect(INNER_X, top + 40., INNER_W, (bot - top - 52.).max(18.)),
                t,
                p.text_secondary,
            );
            self.divider(bot - 1., p);
        }
        let release_count = a.releases.len();
        for (idx, (rel, row)) in h.changelog_releases.iter().zip(a.releases).enumerate() {
            if row.expanded && row.body_bottom > row.body_top {
                for (entry, pos) in rel.entries.iter().zip(row.entries) {
                    let (bullet_rc, text_rc) = pos.editorial_rects();
                    self.type_text(
                        bullet_rc,
                        "•",
                        12.,
                        false,
                        p.text_secondary,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                        false,
                    );
                    self.body_top(text_rc, &entry.text, p.text_muted);
                }
            }
            if idx + 1 < release_count {
                self.divider(row.body_bottom - 1., p);
            }
        }
        self.divider(a.link_row_y, p);

        // Project and license card
        self.head(a.project_sec_y, &l.sec_project_license, p);
        self.card(
            a.project_card_top,
            a.project_card_bottom - a.project_card_top,
            p,
        );
        self.text(
            rect(INNER_X, a.project_card_top, 260., 44.),
            if en { "Source code" } else { "Kode sumber" },
            13.,
            false,
            p.text_primary,
            false,
        );
        self.divider(a.project_card_top + 44., p);
        self.text(
            rect(INNER_X, a.project_card_top + 44., 260., 44.),
            if en { "License" } else { "Lisensi" },
            13.,
            false,
            p.text_primary,
            false,
        );
        self.right(
            rect(RIGHT - 180., a.project_card_top + 44., 180., 44.),
            "GPL-3.0-only",
            p.text_secondary,
        );
    }
}

fn update_message(s: &SettingsState) -> &str {
    if !s.sidebar_update_enabled {
        return &s.update_status_text;
    }
    match (s.available_update_version.is_some(), s.language == 1) {
        (true, true) => "Update available",
        (true, false) => "Pembaruan tersedia",
        (false, true) => "Update available (read-only)",
        (false, false) => "Pembaruan tersedia (hanya-baca)",
    }
}

fn toggle(s: &SettingsState, id: i32) -> Option<bool> {
    if let Some(i) = WROW_TOG_IDS.iter().position(|v| *v == id) {
        let mode = s.picker_order.get(i).copied()?;
        return Some(!s.disabled_widgets.contains(&mode));
    }
    Some(match id {
        ID_CHK_REDUCED => s.reduced_motion,
        ID_CHK_LYRICS => s.lyrics_enabled,
        ID_CHK_LYRICS_ONLINE => s.lyrics_online_enabled,
        ID_CHK_HOTKEY => s.hotkey_enabled,
        ID_CHK_HIDE_IDLE => s.hide_when_idle,
        ID_CHK_AUTO_HIDE_MAX => s.auto_hide_maximized,
        ID_CHK_AUTO_HIDE_FS => s.auto_hide_fullscreen,
        ID_CHK_QUIET_FOCUS => s.quiet_focus_mode,
        ID_CHK_STARTUP => s.startup_enabled,
        ID_CHK_AUTO_UPDATE => s.auto_check_updates,
        _ => return None,
    })
}

pub(super) fn caption(h: &WindowHost, s: &SettingsState, id: i32) -> String {
    let l = &s.labels;
    let en = s.language == 1;
    if let Some(i) = SCALE_IDS.iter().position(|v| *v == id) {
        return format!(
            "{}%",
            (crate::core::model::PanelScale::ALL[i].factor() * 100.).round() as i32
        );
    }
    if let Some(i) = WROW_UP_IDS.iter().position(|v| *v == id) {
        let name = widget_display_name(s.picker_order[i], en);
        return if en {
            format!("Move {name} up")
        } else {
            format!("Naikkan {name}")
        };
    }
    if let Some(i) = WROW_DN_IDS.iter().position(|v| *v == id) {
        let name = widget_display_name(s.picker_order[i], en);
        return if en {
            format!("Move {name} down")
        } else {
            format!("Turunkan {name}")
        };
    }
    if let Some(i) = WROW_TOG_IDS.iter().position(|v| *v == id) {
        return widget_display_name(s.picker_order[i], en).to_owned();
    }
    let t: &str = match id {
        ID_TAB_APPEARANCE => &l.tab_appearance,
        ID_TAB_WIDGET => &l.tab_widget,
        ID_TAB_TODAY => &l.tab_today,
        ID_TAB_BEHAVIOR => &l.tab_behavior,
        ID_TAB_ABOUT => &l.tab_about,
        ID_CAL_SYNC_NOW => {
            if s.calendar.syncing {
                if en {
                    "Syncing…"
                } else {
                    "Menyinkronkan…"
                }
            } else if en {
                "Sync now"
            } else {
                "Sinkron"
            }
        }
        ID_CAL_SAVE_URL => {
            if en {
                "Save link"
            } else {
                "Simpan tautan"
            }
        }
        ID_CAL_REMOVE_URL => {
            if en {
                "Remove link"
            } else {
                "Hapus tautan"
            }
        }
        ID_CAL_AUTO_REFRESH => {
            if s.calendar.auto_sync {
                if en {
                    "Every 30 min"
                } else {
                    "Setiap 30 menit"
                }
            } else if en {
                "Manual only"
            } else {
                "Manual saja"
            }
        }
        ID_CAL_IMPORT => {
            if s.calendar.importing {
                if en {
                    "Importing…"
                } else {
                    "Mengimpor…"
                }
            } else if en {
                "Import .ics…"
            } else {
                "Impor .ics…"
            }
        }
        ID_CAL_CLEAR_IMPORTED => {
            if en {
                "Clear"
            } else {
                "Hapus"
            }
        }
        ID_BTN_RESET => {
            if en {
                "Reset defaults"
            } else {
                "Atur ulang"
            }
        }
        ID_SKIN_OLED => {
            if en {
                "OLED  ·  Pure black"
            } else {
                "OLED  ·  Hitam pekat"
            }
        }
        ID_SKIN_PAPER => {
            if en {
                "Warm Paper  ·  Soft light"
            } else {
                "Warm Paper  ·  Terang lembut"
            }
        }
        ID_CARD_NOTCH => &l.shape_notch,
        ID_CARD_CAPSULE => &l.shape_capsule,
        ID_LANG_EN => &l.lang_en,
        ID_LANG_ID => &l.lang_id,
        ID_BTN_MONITOR => return current_monitor_label(s),
        ID_OPEN_HOVER => &l.open_mode_hover,
        ID_OPEN_CLICK => &l.open_mode_click,
        ID_FS_SMART_PEEK => &l.fs_smart_peek,
        ID_FS_TOTAL_HIDE => &l.fs_total_hide,
        ID_CHK_REDUCED => &l.row_reduced_motion,
        ID_CHK_LYRICS => &l.row_lyrics_default,
        ID_CHK_LYRICS_ONLINE => &l.row_lyrics_online,
        ID_CHK_HOTKEY => &l.row_hotkey,
        ID_CHK_HIDE_IDLE => &l.row_hide_idle,
        ID_CHK_AUTO_HIDE_MAX => &l.row_auto_hide_max,
        ID_CHK_AUTO_HIDE_FS => &l.row_auto_hide_fs,
        ID_CHK_QUIET_FOCUS => &l.row_quiet_focus,
        ID_CHK_STARTUP => &l.row_startup,
        ID_CHK_AUTO_UPDATE => &l.about_auto_check_update,
        ID_BTN_RELEASE => &s.sidebar_update_text,
        ID_BTN_CHECK_UPDATE => &s.update_button_text,
        ID_CHANGELOG_HDR_0..=ID_CHANGELOG_HDR_2 => {
            return h
                .changelog_releases
                .get((id - ID_CHANGELOG_HDR_0) as usize)
                .map(|v| format!("v{}", v.version))
                .unwrap_or_default()
        }
        ID_BTN_CHANGELOG => &l.whats_new_view_full,
        ID_BTN_REPO => "GitHub  ↗",
        _ => "",
    };
    t.to_owned()
}

fn widget_display_name(mode: PanelMode, en: bool) -> &'static str {
    match mode {
        PanelMode::Music => {
            if en {
                "Music"
            } else {
                "Musik"
            }
        }
        PanelMode::Focus => {
            if en {
                "Focus"
            } else {
                "Fokus"
            }
        }
        PanelMode::Today => {
            if en {
                "Today"
            } else {
                "Hari Ini"
            }
        }
        PanelMode::ControlCenter => {
            if en {
                "Control Center"
            } else {
                "Pusat Kontrol"
            }
        }
        _ => {
            if en {
                "Notes"
            } else {
                "Catatan"
            }
        }
    }
}

pub(super) fn format_last_sync(synced_at: i64, now: i64, en: bool) -> String {
    let elapsed = now.saturating_sub(synced_at).max(0);
    if elapsed < 60 {
        return if en {
            "Last synced just now".into()
        } else {
            "Terakhir disinkronkan baru saja".into()
        };
    }
    if elapsed < 3600 {
        let mins = elapsed / 60;
        return if en {
            format!("Last synced {mins} min ago")
        } else {
            format!("Terakhir disinkronkan {mins} mnt lalu")
        };
    }
    if elapsed < 86_400 {
        let hrs = elapsed / 3600;
        return if en {
            format!("Last synced {hrs} hr ago")
        } else {
            format!("Terakhir disinkronkan {hrs} j lalu")
        };
    }
    let stamp = crate::core::today::local_label(synced_at, "%d/%m %H:%M");
    if en {
        format!("Last synced {stamp}")
    } else {
        format!("Terakhir disinkronkan {stamp}")
    }
}

pub(super) fn calendar_status_line(
    cal: &CalendarSettingsState,
    now: i64,
    en: bool,
    p: &SettingsPalette,
) -> (String, u32) {
    if cal.syncing {
        return (
            if en {
                "Syncing calendar…".into()
            } else {
                "Menyinkronkan kalender…".into()
            },
            p.accent,
        );
    }
    if cal.importing {
        return (
            if en {
                "Importing .ics file…".into()
            } else {
                "Mengimpor berkas .ics…".into()
            },
            p.accent,
        );
    }
    let ok = p.text_muted;
    let err = p.danger;
    match cal.feedback {
        CalendarFeedback::SavedLink => (
            if en {
                "Calendar link saved.".into()
            } else {
                "Tautan kalender disimpan.".into()
            },
            ok,
        ),
        CalendarFeedback::RemovedLink => (
            if en {
                "Calendar link removed.".into()
            } else {
                "Tautan kalender dihapus.".into()
            },
            ok,
        ),
        CalendarFeedback::Synced => {
            if let Some(at) = cal.synced_at.filter(|&at| now.saturating_sub(at) >= 60) {
                (format_last_sync(at, now, en), ok)
            } else {
                (
                    if en {
                        "Calendar synced just now.".into()
                    } else {
                        "Kalender baru saja disinkronkan.".into()
                    },
                    ok,
                )
            }
        }
        CalendarFeedback::Imported(n) => (
            if en {
                format!("Imported {n} event{}.", if n == 1 { "" } else { "s" })
            } else {
                format!("{n} acara diimpor.")
            },
            ok,
        ),
        CalendarFeedback::ClearedImported => (
            if en {
                "Imported events cleared.".into()
            } else {
                "Acara impor telah dihapus.".into()
            },
            ok,
        ),
        CalendarFeedback::InvalidUrl => (
            if en {
                "Enter a valid HTTPS or webcal link without credentials.".into()
            } else {
                "Masukkan tautan HTTPS atau webcal yang valid tanpa kredensial.".into()
            },
            err,
        ),
        CalendarFeedback::SyncFailed => (
            if en {
                "Refresh failed. Check the link and your connection.".into()
            } else {
                "Gagal menyegarkan. Periksa tautan dan koneksi Anda.".into()
            },
            err,
        ),
        CalendarFeedback::ImportFailed => (
            if en {
                "Import failed. Check that the .ics file is valid and not too large.".into()
            } else {
                "Impor gagal. Periksa apakah berkas .ics valid dan tidak terlalu besar.".into()
            },
            err,
        ),
        CalendarFeedback::SaveFailed => (
            if en {
                "Could not save calendar settings.".into()
            } else {
                "Gagal menyimpan pengaturan kalender.".into()
            },
            err,
        ),
        CalendarFeedback::NeedLinkForAutoSync => (
            if en {
                "Save a calendar link before enabling auto-refresh.".into()
            } else {
                "Simpan tautan kalender sebelum mengaktifkan segarkan otomatis.".into()
            },
            err,
        ),
        CalendarFeedback::None => {
            let mut text = if let Some(at) = cal.synced_at {
                format_last_sync(at, now, en)
            } else if cal.configured {
                if en {
                    "Link saved · Not synced yet".into()
                } else {
                    "Tautan tersimpan · Belum disinkronkan".into()
                }
            } else if en {
                "No calendar connected".into()
            } else {
                "Belum ada kalender terhubung".into()
            };
            if cal.imported_count > 0 {
                if en {
                    text.push_str(&format!(" · {} imported", cal.imported_count));
                } else {
                    text.push_str(&format!(" · {} acara impor", cal.imported_count));
                }
            }
            (text, p.text_secondary)
        }
    }
}

pub(super) fn button_bg(id: i32, p: &SettingsPalette) -> u32 {
    if fixed(id) {
        p.sidebar
    } else if SKIN_SLOTS.iter().any(|v| v.0 == id) {
        p.canvas
    } else if segment(id).is_some() {
        p.seg_track_solid()
    } else {
        p.card
    }
}

unsafe fn fill_solid_gdi(dc: HDC, rc: RECT, rgb: u32) {
    let colorref = COLORREF(rgb_to_colorref(rgb));
    let brush = CreateSolidBrush(colorref);
    if !brush.0.is_null() {
        let _ = FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
    }
}

impl Renderer {
    unsafe fn button(&self, h: &WindowHost, s: &SettingsState, d: &DRAWITEMSTRUCT) {
        let p = h.palette();
        let id = d.CtlID as i32;
        let w = d.rcItem.right as f32 / h.dpi_scale.get();
        let ht = d.rcItem.bottom as f32 / h.dpi_scale.get();
        let full = rect(0., 0., w, ht);
        let disabled = d.itemState.0 & ODS_DISABLED.0 != 0;
        let hover = !disabled && h.hovered_id.get() == id;
        let down = d.itemState.0 & ODS_SELECTED.0 != 0;
        let t = caption(h, s, id);
        let skin = SKIN_SLOTS.iter().find(|v| v.0 == id);
        let seg = segment(id);
        let anim = h.anim.borrow();
        let hover_t = if disabled {
            0.
        } else {
            anim.value(id, Channel::Hover, if hover { 1. } else { 0. })
        };
        let bg_base = button_bg(id, p);
        self.dc.Clear(Some(&color(bg_base)));

        if id == ID_BTN_RESET {
            let fg = lerp_rgb(p.text_secondary, p.text_primary, hover_t);
            if hover_t > 0.01 {
                self.fill(full, 7., lerp_rgb(p.sidebar, p.nav_hover_solid(), hover_t));
            }
            self.text(full, &t, 12., false, fg, true);
        } else if fixed(id) {
            let on = NAV[h.active_tab.get() as usize] == id;
            let select_t = anim.value(id, Channel::Select, if on { 1. } else { 0. });
            let bg = lerp_rgb(
                lerp_rgb(p.sidebar, p.nav_hover_solid(), hover_t),
                p.nav_active_solid(),
                select_t,
            );
            if select_t > 0.01 || hover_t > 0.01 {
                self.fill(full, 7., bg);
            }
            let icon_col = lerp_rgb(
                lerp_rgb(p.text_secondary, p.text_primary, hover_t),
                p.text_strong,
                select_t,
            );
            let fg_col = lerp_rgb(
                lerp_rgb(p.text_section, p.text_primary, hover_t),
                p.text_strong,
                select_t,
            );
            self.draw_sidebar_icon(id, 0., 0., ht, icon_col);
            self.text(rect(38., 0., w - 58., ht), &t, 13., on, fg_col, false);
            if id == ID_TAB_ABOUT
                && (s.available_update_version.is_some() || s.sidebar_update_enabled)
            {
                self.fill(rect(w - 18., (ht - 6.) * 0.5, 6., 6.), 3., p.accent);
            }
        } else if let Some((_, index)) = skin {
            let on = *index == normalized_skin_index(s.skin);
            let select_t = anim.value(id, Channel::Select, if on { 1. } else { 0. });
            // Outer button includes 4px padding around the 292x72 desktop crop.
            let sample = rect(4., 4., 292., 72.);
            self.draw_material_crop(sample, *index);
            if select_t > 0.01 {
                let ring = rect(1., 1., 298., 78.);
                self.outline_w(ring, 13., p.accent, select_t, 2.);
            } else if hover_t > 0.01 {
                let ring = rect(2., 2., 296., 76.);
                self.outline_w(
                    ring,
                    12.,
                    if p.is_light { 0x000000 } else { 0xFFFFFF },
                    0.20 * hover_t,
                    1.2,
                );
            }
            self.text(
                rect(4., 84., 292., 16.),
                &t,
                12.,
                on,
                lerp_rgb(
                    lerp_rgb(p.text_secondary, p.text_primary, hover_t),
                    p.text_strong,
                    select_t,
                ),
                true,
            );
        } else if let Some((i, _, _, _)) = seg {
            let on = match id {
                ID_CARD_NOTCH | ID_CARD_CAPSULE => s.shape == i as i32,
                ID_LANG_ID | ID_LANG_EN => s.language == i as i32,
                ID_OPEN_HOVER | ID_OPEN_CLICK => (s.open_mode == IslandOpenMode::Click) == (i == 1),
                ID_FS_SMART_PEEK | ID_FS_TOTAL_HIDE => {
                    (s.fullscreen_style == FullscreenStyle::TotalHide) == (i == 1)
                }
                _ => s.scale == i as i32,
            };
            let select_t = anim.value(id, Channel::Select, if on { 1. } else { 0. });
            if select_t > 0.01 {
                let thumb = lerp_rgb(p.seg_track_solid(), p.seg_thumb_solid(), select_t);
                self.fill(full, 5., thumb);
            } else if hover_t > 0.01 && !disabled {
                let hov = blend_rgb(
                    p.seg_track_solid(),
                    if p.is_light { 0x000000 } else { 0xFFFFFF },
                    0.05 * hover_t,
                );
                self.fill(full, 5., hov);
            }
            let fg = if disabled {
                p.text_disabled
            } else {
                lerp_rgb(
                    lerp_rgb(p.text_muted, p.text_primary, hover_t),
                    p.text_strong,
                    select_t,
                )
            };
            let size = if SCALE_IDS.contains(&id) { 11.5 } else { 12. };
            self.text(full, &t, size, on, fg, true);
        } else if let Some(on) = toggle(s, id) {
            let pos = anim.value(id, Channel::Toggle, if on { 1. } else { 0. });
            let off_col = if disabled {
                blend_rgb(p.card, p.toggle_off, 0.55)
            } else {
                lerp_rgb(
                    p.toggle_off,
                    blend_rgb(p.toggle_off, p.text_strong, 0.12),
                    hover_t,
                )
            };
            let on_col = if disabled {
                blend_rgb(p.card, p.accent, 0.45)
            } else {
                lerp_rgb(p.accent, p.accent_hover, hover_t)
            };
            let track_col = lerp_rgb(off_col, on_col, pos);
            // 40x22 capsule track with 18px white knob.
            self.fill(rect(0., (ht - 22.) * 0.5, 40., 22.), 11., track_col);
            let knob_col = if disabled {
                blend_rgb(track_col, 0xFFFFFF, 0.72)
            } else {
                0xFFFFFF
            };
            self.fill(
                rect(2. + 18. * pos, (ht - 18.) * 0.5, 18., 18.),
                9.,
                knob_col,
            );
        } else if WROW_UP_IDS.contains(&id) || WROW_DN_IDS.contains(&id) {
            if hover_t > 0.01 && !disabled {
                self.fill(full, 5., lerp_rgb(p.card, p.btn_neutral_solid(), hover_t));
            }
            let fg = if disabled {
                p.text_disabled
            } else {
                lerp_rgb(p.text_secondary, p.text_strong, hover_t)
            };
            self.text(
                full,
                if WROW_UP_IDS.contains(&id) {
                    "↑"
                } else {
                    "↓"
                },
                12.5,
                false,
                fg,
                true,
            );
        } else if (ID_CHANGELOG_HDR_0..=ID_CHANGELOG_HDR_2).contains(&id) {
            let i = (id - ID_CHANGELOG_HDR_0) as usize;
            let expanded = h.changelog_expanded.borrow()[i];
            if hover_t > 0.01 || down {
                let bg = if down {
                    p.btn_neutral_down_solid()
                } else {
                    lerp_rgb(p.card, p.btn_neutral_solid(), hover_t)
                };
                self.fill(rect(0., 2., w, ht - 4.), 7., bg);
            }
            self.text(
                rect(8., 0., 16., ht),
                if expanded { "▾" } else { "▸" },
                11.,
                false,
                lerp_rgb(p.text_secondary, p.text_strong, hover_t),
                true,
            );
            self.text(
                rect(28., 0., 160., ht),
                &t,
                13.,
                expanded,
                if expanded {
                    p.text_strong
                } else {
                    p.text_section
                },
                false,
            );
            if let Some(rel) = h.changelog_releases.get(i) {
                if rel.version == APP_VERSION {
                    self.right(
                        rect(w - 110., 0., 100., ht),
                        &s.labels.whats_new_installed,
                        p.text_secondary,
                    );
                } else if let Some(date) = rel.date.as_deref().filter(|d| !d.trim().is_empty()) {
                    self.right(rect(w - 130., 0., 120., ht), date, p.text_secondary);
                }
            }
        } else if id == ID_BTN_CHANGELOG {
            if hover_t > 0.01 || down {
                let bg = if down {
                    p.btn_neutral_down_solid()
                } else {
                    lerp_rgb(p.card, p.btn_neutral_solid(), hover_t)
                };
                self.fill(full, 7., bg);
            }
            let label = t.trim_end_matches(['↗', '→']).trim_end();
            let fg = lerp_rgb(p.accent, p.accent_hover, hover_t);
            self.text(
                rect(10., 0., w - 20., ht),
                &format!("{label}  ↗"),
                12.5,
                false,
                fg,
                false,
            );
        } else if id == ID_BTN_REPO {
            self.type_text(
                full,
                &t,
                12.5,
                false,
                lerp_rgb(p.accent, p.accent_hover, hover_t),
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );
        } else if matches!(
            id,
            ID_CAL_SAVE_URL | ID_CAL_REMOVE_URL | ID_CAL_CLEAR_IMPORTED
        ) {
            // Plain calm text actions (Remove link turns red only on hover).
            let fg = if disabled {
                p.text_disabled
            } else if id == ID_CAL_REMOVE_URL {
                lerp_rgb(p.text_secondary, p.danger, hover_t)
            } else if id == ID_CAL_CLEAR_IMPORTED {
                lerp_rgb(p.text_muted, p.text_strong, hover_t)
            } else {
                lerp_rgb(p.text_primary, p.text_strong, hover_t)
            };
            self.type_text(
                full,
                &t,
                12.,
                false,
                fg,
                if id == ID_CAL_CLEAR_IMPORTED {
                    DWRITE_TEXT_ALIGNMENT_TRAILING
                } else {
                    DWRITE_TEXT_ALIGNMENT_LEADING
                },
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );
        } else if matches!(id, ID_BTN_MONITOR | ID_CAL_AUTO_REFRESH) {
            let bg = if disabled {
                blend_rgb(p.card, p.btn_neutral_solid(), 0.55)
            } else if down {
                p.btn_neutral_down_solid()
            } else {
                lerp_rgb(p.btn_neutral_solid(), p.btn_neutral_hover_solid(), hover_t)
            };
            self.fill(full, 6., bg);
            let fg = if disabled {
                p.text_disabled
            } else {
                p.text_primary
            };
            self.text(rect(11., 0., w - 30., ht), &t, 12., false, fg, false);
            self.text(
                rect(w - 22., 0., 16., ht),
                "⌄",
                11.,
                false,
                p.text_muted,
                true,
            );
        } else {
            // Single prominent accent CTA in Today is Sync now; Release install is accent on About.
            let is_accent = id == ID_CAL_SYNC_NOW || id == ID_BTN_RELEASE;
            let fill_col = if disabled {
                blend_rgb(p.card, p.btn_neutral_solid(), 0.6)
            } else if is_accent {
                if down {
                    p.accent_down
                } else {
                    lerp_rgb(p.accent, p.accent_hover, hover_t)
                }
            } else if down {
                p.btn_neutral_down_solid()
            } else {
                lerp_rgb(p.btn_neutral_solid(), p.btn_neutral_hover_solid(), hover_t)
            };
            self.fill(full, 7., fill_col);
            let fg = if disabled {
                p.text_disabled
            } else if is_accent {
                0xFFFFFF
            } else {
                p.text_strong
            };
            self.text(full, &t, 12., true, fg, true);
        }

        if h.keyboard_focus.get() && d.itemState.0 & ODS_FOCUS.0 != 0 {
            self.outline_w(rect(1., 1., w - 2., ht - 2.), 7., p.accent, 1., 1.5);
        }
    }
}

pub(super) unsafe fn draw(h: &WindowHost, dc: HDC, rc: RECT, item: Option<&DRAWITEMSTRUCT>) {
    if rc.right <= rc.left || rc.bottom <= rc.top {
        return;
    }
    let p = h.palette();
    let fallback_bg = item
        .map(|d| button_bg(d.CtlID as i32, p))
        .unwrap_or(p.canvas);
    let Ok(mut slot) = h.renderer.try_borrow_mut() else {
        // Re-entrant WM_DRAWITEM while an outer paint holds the DC render target:
        // paint an opaque background immediately so EndPaint never validates stale
        // pixels from another window, and schedule a real repaint right after.
        fill_solid_gdi(dc, rc, fallback_bg);
        if let Some(d) = item {
            let mut q = h.deferred_repaints.borrow_mut();
            if !q.contains(&d.hwndItem) {
                q.push(d.hwndItem);
            }
        }
        return;
    };
    if slot.is_none() {
        *slot = Renderer::new().ok();
    }
    let Some(r) = slot.as_ref() else {
        fill_solid_gdi(dc, rc, fallback_bg);
        return;
    };
    if r.dc.BindDC(dc, &rc).is_err() {
        slot.take();
        fill_solid_gdi(dc, rc, fallback_bg);
        if let Some(d) = item {
            let mut q = h.deferred_repaints.borrow_mut();
            if !q.contains(&d.hwndItem) {
                q.push(d.hwndItem);
            }
        }
        return;
    }
    let dpi = h.dpi_scale.get() * 96.;
    r.dc.SetDpi(dpi, dpi);
    r.dc.BeginDraw();
    let desired_wave = if let Some(d) = item {
        let snapshot = h.state.borrow().clone();
        r.button(h, &snapshot, d);
        None
    } else {
        let snapshot = h.state.borrow().clone();
        r.page(h, &snapshot)
    };
    let end_ok = r.dc.EndDraw(None, None).is_ok();
    if !end_ok {
        slot.take();
        fill_solid_gdi(dc, rc, fallback_bg);
    }
    drop(slot);
    if !end_ok {
        let _ = RedrawWindow(
            Some(h.hwnd.get()),
            None,
            None,
            RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_NOERASE,
        );
        return;
    }
    if item.is_none() && preview::sync_wave(h, desired_wave) {
        let top = h.s(72. - h.scroll_y.get());
        let bot = h.s(204. - h.scroll_y.get());
        let wave_rc = RECT {
            left: h.s(CONTENT_X),
            top,
            right: h.s(CONTENT_X + CONTENT_W),
            bottom: bot,
        };
        let _ = InvalidateRect(Some(h.hwnd.get()), Some(&wave_rc), false);
    }
    let deferred: Vec<HWND> = h.deferred_repaints.borrow_mut().drain(..).collect();
    for target in deferred {
        if !target.0.is_null() {
            let _ = InvalidateRect(Some(target), None, false);
        }
    }
}

impl AboutEntryLayout {
    fn editorial_rects(&self) -> (D2D_RECT_F, D2D_RECT_F) {
        let bullet_x = INNER_X + 12.;
        let text_x = INNER_X + 24.;
        (
            rect(bullet_x, self.y, 10., 16.5),
            rect(text_x, self.y, INNER_W - (text_x - INNER_X), self.h),
        )
    }
}

#[test]
fn editorial_bullet_aligns_with_first_line_of_descriptions() {
    for h in [18., 34.5, 51.] {
        let row = AboutEntryLayout { y: 37., h };
        let (bullet, text) = row.editorial_rects();
        assert_eq!(bullet.top, row.y);
        assert_eq!(text.top, row.y);
        assert!(bullet.right <= text.left);
        assert_eq!(text.right, INNER_X + INNER_W);
        assert_eq!(text.bottom - text.top, h);
    }
}
