//! A single DC render target is rebound to the parent and each native button.
//! Device-dependent resources are discarded together if EndDraw fails.
//! Out-of-proc COM (wallpaper lookup, compositor wave) never runs while the
//! render target is borrowed or inside BeginDraw.
use super::*;
use anim::{lerp_rgb, Channel};
use std::collections::HashMap;
use windows::core::{Interface, Result};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC},
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_numerics::{Matrix3x2, Vector2};
const BG: u32 = 0x151518;
const SIDE: u32 = 0x1c1c20;
const CARD: u32 = 0x222226;
const DIVIDER: u32 = 0x303034;
const TEXT: u32 = 0xf3f3f6;
const MUTED: u32 = 0xa9a9b3;
const BLUE: u32 = 0xabd2ff;
const ACTION: u32 = 0x3b3b41;
const LOGO_SVG: &[u8] = include_bytes!("../../../assets/gogo-horizontal-dark.svg");
const LOGO_VIEWPORT: D2D_SIZE_F = D2D_SIZE_F {
    width: 416.,
    height: 124.8,
};
const SIDEBAR_LOGO_WIDTH: f32 = 104.;
const ABOUT_LOGO_WIDTH: f32 = 112.;
pub(super) fn color(c: u32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c >> 16 & 255) as f32 / 255.,
        g: (c >> 8 & 255) as f32 / 255.,
        b: (c & 255) as f32 / 255.,
        a: 1.,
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
    fonts: RefCell<HashMap<(u32, bool, bool), IDWriteTextFormat>>,
    wallpaper: RefCell<Option<(String, u64, Option<ID2D1Bitmap>)>>,
    logo: Option<(ID2D1DeviceContext5, ID2D1SvgDocument)>,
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
        let brush = dc.CreateSolidColorBrush(&color(TEXT), None)?;
        let logo = dc.cast::<ID2D1DeviceContext5>().ok().and_then(|context| {
            let stream = SHCreateMemStream(Some(LOGO_SVG))?;
            let document = context.CreateSvgDocument(&stream, LOGO_VIEWPORT).ok()?;
            Some((context, document))
        });
        Ok(Self {
            dc,
            factory,
            brush,
            write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            fonts: RefCell::default(),
            wallpaper: RefCell::default(),
            logo,
        })
    }
    pub(super) fn ink(&self, c: u32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.brush.SetColor(&color(c));
        }
        &self.brush
    }
    pub(super) fn fill(&self, r: D2D_RECT_F, radius: f32, c: u32) {
        unsafe {
            self.dc.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink(c),
            );
        }
    }
    pub(super) fn outline(&self, r: D2D_RECT_F, radius: f32, c: u32) {
        unsafe {
            self.dc.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: radius,
                    radiusY: radius,
                },
                self.ink(c),
                1.,
                None,
            );
        }
    }
    fn text_format(&self, size: f32, bold: bool, icon: bool) -> Option<IDWriteTextFormat> {
        unsafe {
            let mut fonts = self.fonts.borrow_mut();
            let key = (size.to_bits(), bold, icon);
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
                            if bold {
                                DWRITE_FONT_WEIGHT_SEMI_BOLD
                            } else {
                                DWRITE_FONT_WEIGHT_NORMAL
                            },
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
        unsafe {
            let Some(font) = self.text_format(size, bold, false) else {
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
        self.type_text(
            r,
            t,
            size,
            bold,
            c,
            if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            },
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
        unsafe {
            let icon = t.starts_with(|v: char| ('\u{e000}'..='\u{f8ff}').contains(&v));
            let Some(font) = self.text_format(size, bold, icon) else {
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
    fn right(&self, r: D2D_RECT_F, t: &str) {
        self.type_text(
            r,
            t,
            12.,
            false,
            MUTED,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        )
    }
    fn body(&self, r: D2D_RECT_F, t: &str, c: u32) {
        self.type_text(
            r,
            t,
            12.,
            false,
            c,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            true,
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
    fn head(&self, y: f32, t: &str) {
        self.text(
            rect(CONTENT_X, y, CONTENT_W, 20.),
            t,
            13.,
            true,
            0xd8d8df,
            false,
        )
    }
    fn group(&self, top: f32, step: f32, rows: &[&str]) {
        self.fill(
            rect(CONTENT_X, top, CONTENT_W, rows.len() as f32 * step),
            13.,
            CARD,
        );
        for (i, t) in rows.iter().enumerate() {
            let y = top + i as f32 * step;
            if i != 0 {
                self.fill(rect(INNER_X, y, INNER_W, 1.), 0., 0x303034)
            }
            self.text(
                rect(INNER_X, y, INNER_W - 50., step),
                t,
                13.,
                false,
                TEXT,
                false,
            );
        }
    }
    fn logo(&self, x: f32, y: f32, width: f32) {
        let scale = width / LOGO_VIEWPORT.width;
        let Some((context, document)) = &self.logo else {
            self.text(
                rect(x, y, width, LOGO_VIEWPORT.height * scale),
                "Gogo",
                19.,
                true,
                TEXT,
                false,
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
    unsafe fn page(&self, h: &WindowHost, s: &SettingsState) -> Option<preview::WaveKey> {
        let tab = h.active_tab.get();
        let l = &s.labels;
        let en = s.language == 1;
        let height = h.height.get();
        self.dc.Clear(Some(&color(BG)));
        self.fill(rect(0., 0., SIDEBAR_WIDTH, height), 0., SIDE);
        self.fill(rect(SIDEBAR_WIDTH - 1., 0., 1., height), 0., 0x26262b);
        self.logo(20., 20., SIDEBAR_LOGO_WIDTH);
        self.text(
            rect(20., 57., 140., 18.),
            &format!("v{APP_VERSION}"),
            12.,
            false,
            MUTED,
            false,
        );
        let scroll = h.scroll_y.get();
        self.dc.SetTransform(&Matrix3x2::translation(0., -scroll));
        self.text(
            rect(CONTENT_X, 24., CONTENT_W, 34.),
            &caption(h, s, NAV[tab as usize]),
            24.,
            true,
            TEXT,
            false,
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
                self.head(
                    250.,
                    if en {
                        "Island material"
                    } else {
                        "Material island"
                    },
                );
                self.head(
                    354.,
                    if en {
                        "Shape and size"
                    } else {
                        "Bentuk dan ukuran"
                    },
                );
                self.group(
                    374.,
                    53.,
                    &[if en { "Shape" } else { "Bentuk" }, &l.row_scale],
                );
                self.head(
                    495.,
                    if en {
                        "Display and language"
                    } else {
                        "Layar dan bahasa"
                    },
                );
                self.group(
                    527.,
                    53.,
                    &[&l.sec_monitor, &l.row_language, &l.row_reduced_motion],
                );
            }
            SettingsTab::Widget => {
                self.head(74., if en { "Widget order" } else { "Urutan widget" });
                self.group(105., 54., &["", ""]);
                for (i, tab) in s.widget_order.iter().take(2).enumerate() {
                    let y = 105. + 54. * i as f32;
                    self.text(
                        rect(INNER_X, y, 26., 54.),
                        &(i + 1).to_string(),
                        13.,
                        false,
                        MUTED,
                        false,
                    );
                    self.text(
                        rect(INNER_X + 30., y, 370., 54.),
                        match tab {
                            PanelTab::Music => {
                                if en {
                                    "Music"
                                } else {
                                    "Musik"
                                }
                            }
                            PanelTab::Time => {
                                if en {
                                    "Focus"
                                } else {
                                    "Fokus"
                                }
                            }
                            PanelTab::Device => {
                                if en {
                                    "Device"
                                } else {
                                    "Perangkat"
                                }
                            }
                            PanelTab::Notes => {
                                if en {
                                    "Notes"
                                } else {
                                    "Catatan"
                                }
                            }
                            PanelTab::Tasks => {
                                if en {
                                    "Today"
                                } else {
                                    "Hari Ini"
                                }
                            }
                        },
                        13.,
                        false,
                        TEXT,
                        false,
                    );
                }
                self.head(231., if en { "Music" } else { "Musik" });
                self.group(
                    260.,
                    56.,
                    &[if en { "Show lyrics" } else { "Tampilkan lirik" }, ""],
                );
                self.text(
                    rect(INNER_X, 323., 420., 22.),
                    if en {
                        "Look up lyrics online"
                    } else {
                        "Cari lirik daring"
                    },
                    13.,
                    false,
                    TEXT,
                    false,
                );
                self.text(
                    rect(INNER_X, 345., 420., 19.),
                    "LRCLIB",
                    12.,
                    false,
                    MUTED,
                    false,
                );
            }
            SettingsTab::Today => self.today(h, s),
            SettingsTab::Behavior => {
                self.head(74., &l.sec_interaction);
                let click = s.open_mode == IslandOpenMode::Click;
                self.group(105., 56., &["", ""]);
                self.text(
                    rect(INNER_X, if click { 111. } else { 122. }, 320., 22.),
                    &l.row_open_mode,
                    13.,
                    false,
                    TEXT,
                    false,
                );
                if click {
                    self.text(
                        rect(INNER_X, 133., 360., 20.),
                        if en {
                            "Click outside or press Esc to close."
                        } else {
                            "Klik di luar atau tekan Esc untuk menutup."
                        },
                        12.,
                        false,
                        MUTED,
                        false,
                    )
                }
                self.text(
                    rect(INNER_X, 167., 420., 22.),
                    if en {
                        "Global shortcut"
                    } else {
                        "Pintasan global"
                    },
                    13.,
                    false,
                    TEXT,
                    false,
                );
                self.text(
                    rect(INNER_X, 189., 420., 19.),
                    "Alt + Shift + I",
                    12.,
                    false,
                    MUTED,
                    false,
                );
                self.head(239., &l.sec_focus_fullscreen);
                self.group(
                    270.,
                    54.,
                    &[
                        &l.row_hide_idle,
                        &l.row_auto_hide_max,
                        &l.row_auto_hide_fs,
                        "",
                    ],
                );
                self.text(
                    rect(INNER_X, 432., 300., 54.),
                    &l.row_fs_style,
                    13.,
                    false,
                    if s.auto_hide_fullscreen || s.auto_hide_maximized {
                        TEXT
                    } else {
                        MUTED
                    },
                    false,
                );
                self.head(
                    503.,
                    if en {
                        "Focus and system"
                    } else {
                        "Fokus dan sistem"
                    },
                );
                self.group(535., 54., &[&l.row_quiet_focus, &l.row_startup]);
            }
            SettingsTab::About => self.about(h, s),
        }
        for id in PAGES[tab as usize] {
            if let Some((0, n, y, w)) = segment(*id) {
                let width = n as f32 * (w + 3.) + 3.;
                self.fill(rect(RIGHT - width, y - 17., width, 34.), 9., BG);
            }
        }
        self.dc.SetTransform(&Matrix3x2::identity());
        if let Some((top, len, _)) = h.scrollbar() {
            self.fill(rect(LOGICAL_WIDTH - 8., top, 4., len), 2., 0x505057);
        }
        desired_wave
    }
    fn today(&self, h: &WindowHost, s: &SettingsState) {
        let en = s.language == 1;
        let cal = &s.calendar;
        self.fill(rect(CONTENT_X, 74., CONTENT_W, 340.), 13., CARD);
        self.text(
            rect(INNER_X, 90., INNER_W, 24.),
            if en { "Calendars" } else { "Kalender" },
            16.,
            true,
            TEXT,
            false,
        );
        self.text(
            rect(INNER_X, 122., INNER_W, 18.),
            if en {
                "Private calendar link"
            } else {
                "Tautan kalender privat"
            },
            12.,
            false,
            MUTED,
            false,
        );
        let field = rect(INNER_X, 146., INNER_W - 136., 36.);
        self.fill(field, 9., BG);
        self.outline(field, 9., if h.edit_focused.get() { BLUE } else { DIVIDER });
        if cal.configured {
            let label = if en { "Connected" } else { "Terhubung" };
            let label_w = self.measure_text_width(label, 12., false);
            let dot_x = RIGHT - label_w - 14.;
            self.fill(rect(dot_x, 200., 8., 8.), 4., 0x65d98a);
            let right_w = (label_w + 16.).max(110.);
            self.right(rect(RIGHT - right_w, 190., right_w, 28.), label);
        }
        self.fill(rect(INNER_X, 230., INNER_W, 1.), 0., DIVIDER);
        self.text(
            rect(INNER_X, 240., 320., 38.),
            if en {
                "Auto-refresh"
            } else {
                "Segarkan otomatis"
            },
            13.,
            false,
            if cal.configured { TEXT } else { MUTED },
            false,
        );
        self.fill(rect(INNER_X, 288., INNER_W, 1.), 0., DIVIDER);

        let (status, status_color) = calendar_status_line(cal, crate::core::today::wall_now(), en);
        self.text(
            rect(INNER_X, 344., INNER_W, 20.),
            &status,
            12.,
            false,
            status_color,
            false,
        );
        self.body_top(
            rect(INNER_X, 368., INNER_W, 36.),
            if en {
                "Subscriptions are read-only. Calendar links are encrypted on this device with Windows DPAPI."
            } else {
                "Langganan hanya dapat dibaca. Tautan kalender dienkripsi di perangkat ini dengan Windows DPAPI."
            },
            MUTED,
        );
    }
    fn about(&self, h: &WindowHost, s: &SettingsState) {
        let l = &s.labels;
        let en = s.language == 1;
        self.group(78., 58., &[""]);
        let about_logo_h = LOGO_VIEWPORT.height * (ABOUT_LOGO_WIDTH / LOGO_VIEWPORT.width);
        self.logo(INNER_X, 78. + (58. - about_logo_h) * 0.5, ABOUT_LOGO_WIDTH);
        self.right(
            rect(RIGHT - 140., 78., 140., 58.),
            &format!("v{APP_VERSION}"),
        );
        self.head(147., &l.sec_updates);
        self.fill(rect(CONTENT_X, 173., CONTENT_W, 142.), 13., CARD);
        let tone = match s.update_status_tone {
            UpdateStatusTone::Neutral => MUTED,
            UpdateStatusTone::Success => 0x65d98a,
            UpdateStatusTone::Warning => 0xffbc70,
            UpdateStatusTone::Error => 0xff8989,
        };
        self.body(
            rect(
                INNER_X,
                176.,
                INNER_W - if s.sidebar_update_enabled { 195. } else { 0. },
                42.,
            ),
            update_message(s),
            tone,
        );
        self.fill(rect(INNER_X, 220., INNER_W, 1.), 0., 0x303034);
        self.text(
            rect(INNER_X, 220., 350., 48.),
            if en {
                "Installed version"
            } else {
                "Versi terpasang"
            },
            13.,
            false,
            TEXT,
            false,
        );
        self.fill(rect(INNER_X, 268., INNER_W, 1.), 0., 0x303034);
        self.text(
            rect(INNER_X, 268., 420., 46.),
            &l.about_auto_check_update,
            13.,
            false,
            TEXT,
            false,
        );
        let a = h.about_layout();
        self.head(a.whats_new_sec_y, &l.sec_whats_new);
        self.fill(
            rect(CONTENT_X, a.card_top, CONTENT_W, a.card_bottom - a.card_top),
            13.,
            CARD,
        );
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
                    rect(INNER_X, top + 14., INNER_W, 22.),
                    &title,
                    13.,
                    true,
                    BLUE,
                    false,
                );
            }
            self.body_top(
                rect(INNER_X, top + 42., INNER_W, (bot - top - 56.).max(18.)),
                t,
                MUTED,
            );
            self.fill(rect(INNER_X, bot - 1., INNER_W, 1.), 0., DIVIDER);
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
                        MUTED,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
                        false,
                    );
                    self.body_top(text_rc, &entry.text, 0xd4d4dc);
                }
            }
            if idx + 1 < release_count {
                self.fill(
                    rect(INNER_X, row.body_bottom - 1., INNER_W, 1.),
                    0.,
                    DIVIDER,
                );
            }
        }
        self.fill(rect(INNER_X, a.link_row_y, INNER_W, 1.), 0., DIVIDER);
        self.head(a.project_sec_y, &l.sec_project_license);
        self.fill(
            rect(
                CONTENT_X,
                a.project_card_top,
                CONTENT_W,
                a.project_card_bottom - a.project_card_top,
            ),
            13.,
            CARD,
        );
        self.right(
            rect(RIGHT - 200., a.project_card_top, 200., 52.),
            "GPL-3.0-only",
        );
    }
}

fn update_message(s: &SettingsState) -> &str {
    if !s.sidebar_update_enabled {
        return &s.update_status_text;
    }
    match (s.available_update_version.is_some(), s.language == 1) {
        (true, true) => "Update available. Installing verifies the download and restarts Gogo.",
        (true, false) => {
            "Pembaruan tersedia. Pemasangan akan memverifikasi unduhan dan memulai ulang Gogo."
        }
        (false, true) => {
            "Update available. This folder is read-only. Open the release page to download."
        }
        (false, false) => "Pembaruan tersedia. Folder ini hanya-baca. Unduh melalui halaman rilis.",
    }
}
fn toggle(s: &SettingsState, id: i32) -> Option<bool> {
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
                "Sinkron sekarang"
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
                "Clear imported events"
            } else {
                "Hapus acara impor"
            }
        }
        ID_BTN_RESET => {
            if en {
                "Reset defaults"
            } else {
                "Atur ulang"
            }
        }
        ID_SKIN_OLED => &l.skin_oled,
        ID_SKIN_PAPER => &l.skin_paper,
        ID_CARD_NOTCH => &l.shape_notch,
        ID_CARD_CAPSULE => &l.shape_capsule,
        ID_LANG_EN => &l.lang_en,
        ID_LANG_ID => &l.lang_id,
        ID_BTN_MONITOR => return current_monitor_label(s),
        ID_OPEN_HOVER => &l.open_mode_hover,
        ID_OPEN_CLICK => &l.open_mode_click,
        ID_FS_SMART_PEEK => &l.fs_smart_peek,
        ID_FS_TOTAL_HIDE => &l.fs_total_hide,
        ID_WROW_0_DN => {
            if en {
                "Move down"
            } else {
                "Pindah ke bawah"
            }
        }
        ID_WROW_1_UP => {
            if en {
                "Move up"
            } else {
                "Pindah ke atas"
            }
        }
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
        ID_BTN_REPO => "GitHub ↗",
        _ => "",
    };
    t.to_owned()
}
fn rgb_hex((r, g, b): (u8, u8, u8)) -> u32 {
    (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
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
) -> (String, u32) {
    if cal.syncing {
        return (
            if en {
                "Syncing calendar…".into()
            } else {
                "Menyinkronkan kalender…".into()
            },
            BLUE,
        );
    }
    if cal.importing {
        return (
            if en {
                "Importing .ics file…".into()
            } else {
                "Mengimpor berkas .ics…".into()
            },
            BLUE,
        );
    }
    let ok = 0x65d98a;
    let err = 0xff8989;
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
            (text, MUTED)
        }
    }
}
pub(super) fn button_bg(id: i32) -> u32 {
    if fixed(id) {
        SIDE
    } else if SKIN_SLOTS.iter().any(|v| v.0 == id) || segment(id).is_some() {
        BG
    } else {
        CARD
    }
}
unsafe fn fill_solid_gdi(dc: HDC, rc: RECT, rgb: u32) {
    let colorref = COLORREF(((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >> 16) & 0xff));
    let brush = CreateSolidBrush(colorref);
    if !brush.0.is_null() {
        let _ = FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
    }
}
impl Renderer {
    unsafe fn draw_swatch(&self, sample: D2D_RECT_F, index: i32) {
        let mat = crate::core::model::SurfaceSkin::from_index(index).material();
        let start = rgb_hex(mat.swatch_start);
        let end = rgb_hex(mat.swatch_end);
        let rr = D2D1_ROUNDED_RECT {
            rect: sample,
            radiusX: 10.,
            radiusY: 10.,
        };
        if start == end {
            self.dc.FillRoundedRectangle(&rr, self.ink(start));
        } else if let Ok(stops) = self.dc.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(start),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(end),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        ) {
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
                self.dc.FillRoundedRectangle(&rr, self.ink(start));
            }
        } else {
            self.dc.FillRoundedRectangle(&rr, self.ink(start));
        }
        self.outline(sample, 10., 0x67676c);
    }
    unsafe fn button(&self, h: &WindowHost, s: &SettingsState, d: &DRAWITEMSTRUCT) {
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
        let action_base = lerp_rgb(ACTION, 0x494950, hover_t);
        let action = if down { 0x52525b } else { action_base };
        self.dc.Clear(Some(&color(button_bg(id))));
        if fixed(id) {
            let on = NAV[h.active_tab.get() as usize] == id;
            let select_t = anim.value(id, Channel::Select, if on { 1. } else { 0. });
            let bg = lerp_rgb(lerp_rgb(SIDE, 0x29292f, hover_t), 0x343439, select_t);
            if select_t > 0.01 || hover_t > 0.01 {
                self.fill(full, 9., bg);
            }
            let glyph = match id {
                ID_TAB_APPEARANCE => "\u{e790}",
                ID_TAB_WIDGET => "\u{e80a}",
                ID_TAB_TODAY => "\u{e787}",
                ID_TAB_BEHAVIOR => "\u{e9e9}",
                ID_TAB_ABOUT => "\u{e946}",
                _ => "\u{e777}",
            };
            let glyph_col = lerp_rgb(lerp_rgb(0xc3c4cc, TEXT, hover_t), 0x94c8ff, select_t);
            let fg_col = lerp_rgb(lerp_rgb(0xc3c4cc, TEXT, hover_t), TEXT, select_t);
            self.text(rect(10., 0., 22., ht), glyph, 16., false, glyph_col, true);
            self.text(
                rect(41., 0., w - 53., ht),
                &t,
                if id == ID_BTN_RESET { 12. } else { 13. },
                on,
                fg_col,
                false,
            );
            if id == ID_TAB_ABOUT
                && (s.available_update_version.is_some() || s.sidebar_update_enabled)
            {
                self.fill(rect(w - 20., 16., 8., 8.), 4., 0x73baff);
            }
        } else if let Some((_, index)) = skin {
            let on = *index == normalized_skin_index(s.skin);
            let select_t = anim.value(id, Channel::Select, if on { 1. } else { 0. });
            let card = rect(0.5, 0.5, w - 1., ht - 1.);
            let card_bg = lerp_rgb(lerp_rgb(0x242428, ACTION, hover_t), 0x303035, select_t);
            self.fill(card, 11., card_bg);
            if select_t > 0.01 {
                let border = lerp_rgb(card_bg, 0xd8d8df, select_t);
                self.outline(card, 11., border);
                let check_col = lerp_rgb(card_bg, TEXT, select_t);
                self.text(rect(w - 23., 4., 18., 18.), "✓", 13., true, check_col, true);
            } else if hover_t > 0.01 {
                self.outline(card, 11., lerp_rgb(card_bg, 0x5c5c66, hover_t));
            }
            let sample = rect((w - 64.) / 2., 12., 64., 22.);
            self.draw_swatch(sample, *index);
            self.text(
                rect(0., 39., w, 20.),
                &t,
                12.,
                false,
                lerp_rgb(0xd9d9df, TEXT, select_t.max(hover_t)),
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
            if select_t > 0.01 || hover_t > 0.01 {
                let bg = if disabled {
                    lerp_rgb(BG, 0x29292d, select_t)
                } else {
                    let hover_bg = lerp_rgb(BG, 0x2a2a30, hover_t);
                    let active_bg = if down { 0x52525b } else { action };
                    lerp_rgb(hover_bg, active_bg, select_t)
                };
                self.fill(full, 7., bg);
            }
            let fg = if disabled {
                0x84848b
            } else {
                lerp_rgb(lerp_rgb(0xc2c2ca, TEXT, hover_t), TEXT, select_t)
            };
            let shape = matches!(id, ID_CARD_NOTCH | ID_CARD_CAPSULE);
            if shape {
                self.outline(rect(13., 8., 16., 12.), 2., fg);
                self.fill(rect(17., if i == 0 { 8. } else { 11. }, 8., 3.), 1.5, fg);
            }
            self.text(
                if shape {
                    rect(22., 0., w - 22., ht)
                } else {
                    full
                },
                &t,
                12.,
                on,
                fg,
                true,
            );
        } else if let Some(on) = toggle(s, id) {
            let pos = anim.value(id, Channel::Toggle, if on { 1. } else { 0. });
            let off_col = lerp_rgb(0x56565c, 0x71717a, hover_t);
            let on_col = lerp_rgb(0x368bee, 0x599ff6, hover_t);
            let track_col = lerp_rgb(off_col, on_col, pos);
            self.fill(rect(3., (ht - 21.) / 2., 36., 21.), 11., track_col);
            self.fill(
                rect(6. + 15. * pos, (ht - 15.) / 2., 15., 15.),
                8.,
                0xffffff,
            );
        } else if (ID_CHANGELOG_HDR_0..=ID_CHANGELOG_HDR_2).contains(&id) {
            let i = (id - ID_CHANGELOG_HDR_0) as usize;
            let expanded = h.changelog_expanded.borrow()[i];
            if hover_t > 0.01 || down {
                let bg = if down {
                    0x32323a
                } else {
                    lerp_rgb(CARD, 0x2c2c33, hover_t)
                };
                self.fill(rect(0., 3., w, ht - 6.), 8., bg);
            }
            self.text(
                rect(4., 0., 18., ht),
                if expanded { "\u{e70d}" } else { "\u{e76c}" },
                10.,
                false,
                lerp_rgb(MUTED, TEXT, hover_t),
                true,
            );
            let title_w = self.measure_text_width(&t, 13., true);
            self.text(rect(28., 0., title_w + 4., ht), &t, 13., true, TEXT, false);
            if let Some(rel) = h.changelog_releases.get(i) {
                if rel.version == APP_VERSION {
                    let suffix = format!("· {}", s.labels.whats_new_installed);
                    self.text(
                        rect(28. + title_w + 8., 0., 140., ht),
                        &suffix,
                        12.,
                        false,
                        MUTED,
                        false,
                    );
                }
                if let Some(date) = rel.date.as_deref().filter(|d| !d.trim().is_empty()) {
                    self.right(rect(w - 150., 0., 140., ht), date);
                }
            }
        } else if id == ID_BTN_CHANGELOG {
            if hover_t > 0.01 || down {
                let bg = if down {
                    0x32323a
                } else {
                    lerp_rgb(CARD, 0x2c2c33, hover_t)
                };
                self.fill(full, 8., bg);
            }
            let label = t.trim_end_matches(['↗', '→']).trim_end();
            let fg = lerp_rgb(BLUE, TEXT, hover_t);
            self.text(rect(10., 0., w - 40., ht), label, 13., false, fg, false);
            self.type_text(
                rect(w - 30., 0., 20., ht),
                "↗",
                13.,
                false,
                fg,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );
        } else if id == ID_BTN_REPO {
            self.text(full, &t, 13., false, lerp_rgb(BLUE, TEXT, hover_t), false);
        } else if id == ID_CAL_CLEAR_IMPORTED {
            let fg = if disabled {
                0x6f6f78
            } else if down {
                0xff6b6b
            } else {
                lerp_rgb(MUTED, 0xff8989, hover_t)
            };
            self.type_text(
                full,
                &t,
                12.,
                false,
                fg,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );
        } else {
            let primary = id == ID_BTN_RELEASE || (id == ID_CAL_SAVE_URL && !disabled);
            let fill_col = if primary {
                if down {
                    0xd4d4dc
                } else {
                    lerp_rgb(0xf0f0f4, action, hover_t)
                }
            } else if disabled
                && matches!(
                    id,
                    ID_CAL_SAVE_URL
                        | ID_CAL_REMOVE_URL
                        | ID_CAL_SYNC_NOW
                        | ID_CAL_AUTO_REFRESH
                        | ID_CAL_IMPORT
                )
            {
                0x2c2c31
            } else {
                action
            };
            let radius = if matches!(id, ID_CAL_SYNC_NOW | ID_CAL_IMPORT) {
                9.
            } else {
                7.
            };
            self.fill(full, radius, fill_col);
            if matches!(id, ID_BTN_MONITOR | ID_CAL_AUTO_REFRESH) {
                let fg = if disabled { MUTED } else { TEXT };
                self.text(rect(11., 0., w - 34., ht), &t, 12., false, fg, false);
                self.text(rect(w - 24., 0., 18., ht), "\u{e70d}", 10., false, fg, true);
            } else if matches!(id, ID_WROW_0_DN | ID_WROW_1_UP) {
                self.text(
                    full,
                    if id == ID_WROW_0_DN { "↓" } else { "↑" },
                    17.,
                    false,
                    TEXT,
                    true,
                );
            } else {
                let fg = if disabled {
                    0x7d7d86
                } else if primary {
                    lerp_rgb(BG, TEXT, hover_t)
                } else if id == ID_CAL_REMOVE_URL {
                    lerp_rgb(0xd8a3a3, 0xff8989, hover_t)
                } else {
                    TEXT
                };
                self.text(full, &t, 12., true, fg, true);
            }
        }
        if h.keyboard_focus.get() && d.itemState.0 & ODS_FOCUS.0 != 0 {
            self.outline(rect(1., 1., w - 2., ht - 2.), 7., BLUE);
        }
    }
}
pub(super) unsafe fn draw(h: &WindowHost, dc: HDC, rc: RECT, item: Option<&DRAWITEMSTRUCT>) {
    if rc.right <= rc.left || rc.bottom <= rc.top {
        return;
    }
    let fallback_bg = item.map(|d| button_bg(d.CtlID as i32)).unwrap_or(BG);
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
        let top = h.s(78. - h.scroll_y.get());
        let bot = h.s(234. - h.scroll_y.get());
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
        let bullet_x = INNER_X + 18.;
        let text_x = INNER_X + 30.;
        (
            rect(bullet_x, self.y, 10., 18.),
            rect(text_x, self.y, INNER_W - (text_x - INNER_X), self.h),
        )
    }
}

#[test]
fn editorial_bullet_aligns_with_first_line_of_descriptions() {
    for h in [20., 37., 54.5] {
        let row = AboutEntryLayout { y: 37., h };
        let (bullet, text) = row.editorial_rects();
        assert_eq!(bullet.top, row.y);
        assert_eq!(text.top, row.y);
        assert!(bullet.right <= text.left);
        assert_eq!(text.right, INNER_X + INNER_W);
        assert_eq!(text.bottom - text.top, h);
    }
}
