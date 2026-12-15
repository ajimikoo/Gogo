use gogoisland_core::{
    color::{
        CONTROL_SECONDARY, DARK_GLYPH, SURFACE_BLACK, TEXT_PRIMARY, TEXT_SECONDARY, TIME_WHITE,
    },
    i18n::strings,
    layout::OverlayGeometry,
    model::{AppState, OverlayShape, OverlayVisualState, PanelTab, ResizeStrategy},
};
use gogoisland_graphics::{
    artwork::generate_simulated_pasang_cover,
    contour::{ContourMetrics, build_contour_polygon_px},
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::{
    Common::{
        D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
        D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_PIXEL_FORMAT,
    },
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, D2D1CreateFactory,
    ID2D1Bitmap, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1Layer,
    ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::{
    Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, DXGI_ERROR_DEVICE_REMOVED,
    DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
    IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor};
use windows::core::{HSTRING, Interface, Result};

use crate::win_util::to_wide_null;

const IDENTITY_MATRIX: Matrix3x2 = Matrix3x2 {
    M11: 1.0,
    M12: 0.0,
    M21: 0.0,
    M22: 1.0,
    M31: 0.0,
    M32: 0.0,
};

pub struct Renderer {
    hwnd: HWND,
    _d3d_device: ID3D11Device,
    d2d_factory: ID2D1Factory1,
    d2d_ctx: ID2D1DeviceContext,
    d2d_rt: ID2D1RenderTarget,
    dwrite: IDWriteFactory,
    dcomp: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    target_bitmap: Option<ID2D1Bitmap1>,
    cover_bitmap: Option<ID2D1Bitmap>,
    format_title: IDWriteTextFormat,
    format_sub: IDWriteTextFormat,
    format_time: IDWriteTextFormat,
    format_tab: IDWriteTextFormat,
    ellipsis_sign: IDWriteInlineObject,
    buf_w: u32,
    buf_h: u32,
    pub total_frames_rendered: u64,
    recovery_attempts: u8,
}

impl Renderer {
    pub fn new(hwnd: HWND, init_w: u32, init_h: u32) -> Result<Self> {
        let w = init_w.max(16);
        let h = init_h.max(16);
        unsafe {
            let mut d3d_opt: Option<ID3D11Device> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_opt),
                None,
                None,
            )?;
            let d3d_device = d3d_opt.expect("D3D11 device");
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;

            let sc_desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };
            let swap_chain =
                dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &sc_desc, None)?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device: ID2D1Device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx: ID2D1DeviceContext = d2d_device.CreateDeviceContext(Default::default())?;
            let d2d_rt: ID2D1RenderTarget = d2d_ctx.cast()?;

            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format_title = create_text_format(&dwrite, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let format_sub = create_text_format(&dwrite, 12.0, DWRITE_FONT_WEIGHT_REGULAR)?;
            let format_time = create_text_format(&dwrite, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let format_tab = create_text_format(&dwrite, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let ellipsis_sign = dwrite.CreateEllipsisTrimmingSign(&format_title)?;

            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp.Commit()?;

            let mut renderer = Self {
                hwnd,
                _d3d_device: d3d_device,
                d2d_factory,
                d2d_ctx,
                d2d_rt,
                dwrite,
                dcomp,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                swap_chain,
                target_bitmap: None,
                cover_bitmap: None,
                format_title,
                format_sub,
                format_time,
                format_tab,
                ellipsis_sign,
                buf_w: w,
                buf_h: h,
                total_frames_rendered: 0,
                recovery_attempts: 0,
            };
            renderer.bind_swapchain_target()?;
            renderer.build_simulated_cover_bitmap()?;
            Ok(renderer)
        }
    }

    pub fn ensure_size(
        &mut self,
        target_w: u32,
        target_h: u32,
        strategy: ResizeStrategy,
    ) -> Result<()> {
        let w = target_w.max(16);
        let h = target_h.max(16);
        if self.buf_w == w && self.buf_h == h {
            return Ok(());
        }
        if strategy == ResizeStrategy::FixedMaxSurface && w <= self.buf_w && h <= self.buf_h {
            return Ok(());
        }
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.target_bitmap = None;
            self.swap_chain.ResizeBuffers(
                2,
                w,
                h,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            self.buf_w = w;
            self.buf_h = h;
            self.bind_swapchain_target()?;
        }
        Ok(())
    }

    pub fn render(
        &mut self,
        state: &AppState,
        geom: &OverlayGeometry,
        press_scale: f32,
        window_origin_px: (i32, i32),
    ) -> Result<()> {
        let surface_w = (geom.surface_px.width.max(16)) as u32;
        let surface_h = (geom.surface_px.height.max(16)) as u32;
        let desired_w = match state.config.resize_strategy {
            ResizeStrategy::FixedMaxSurface => surface_w,
            ResizeStrategy::PerStateResize => (geom.body_px.width
                + ((geom.shoulder_dip * 2.0 + 4.0) * geom.dpi_scale).ceil() as i32)
                .max(32) as u32,
        };
        let desired_h = match state.config.resize_strategy {
            ResizeStrategy::FixedMaxSurface => surface_h,
            ResizeStrategy::PerStateResize => (geom.body_px.height
                + ((geom.top_gap_dip + 4.0) * geom.dpi_scale).ceil() as i32)
                .max(32) as u32,
        };

        if let Err(err) = self.ensure_size(desired_w, desired_h, state.config.resize_strategy) {
            return self.handle_render_error(err, state, geom, press_scale, window_origin_px);
        }

        let res = self.draw_frame(state, geom, press_scale, window_origin_px);
        match res {
            Ok(()) => {
                self.recovery_attempts = 0;
                self.total_frames_rendered += 1;
                Ok(())
            }
            Err(err) => self.handle_render_error(err, state, geom, press_scale, window_origin_px),
        }
    }

    fn handle_render_error(
        &mut self,
        err: windows::core::Error,
        state: &AppState,
        geom: &OverlayGeometry,
        press_scale: f32,
        window_origin_px: (i32, i32),
    ) -> Result<()> {
        let code = err.code();
        if (code == DXGI_ERROR_DEVICE_REMOVED || code == DXGI_ERROR_DEVICE_RESET)
            && self.recovery_attempts < 3
        {
            self.recovery_attempts += 1;
            let rebuilt = Self::new(self.hwnd, self.buf_w, self.buf_h)?;
            *self = rebuilt;
            self.draw_frame(state, geom, press_scale, window_origin_px)?;
            self.total_frames_rendered += 1;
            return Ok(());
        }
        Err(err)
    }

    fn draw_frame(
        &mut self,
        state: &AppState,
        geom: &OverlayGeometry,
        press_scale: f32,
        window_origin_px: (i32, i32),
    ) -> Result<()> {
        let origin_dip_x = window_origin_px.0 as f32 / geom.dpi_scale;
        let origin_dip_y = window_origin_px.1 as f32 / geom.dpi_scale;
        let dpi = 96.0 * geom.dpi_scale;

        unsafe {
            let ctx = &self.d2d_ctx;
            let rt = &self.d2d_rt;
            rt.SetDpi(dpi, dpi);
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            if geom.visible {
                let pal = palette_for_state(state);
                let local_body = D2D_RECT_F {
                    left: geom.body_dip.x - origin_dip_x,
                    top: geom.body_dip.y - origin_dip_y,
                    right: geom.body_dip.right() - origin_dip_x,
                    bottom: geom.body_dip.bottom() - origin_dip_y,
                };

                let contour =
                    self.build_d2d_contour_geometry(geom, (origin_dip_x, origin_dip_y))?;
                let bg_brush = rt.CreateSolidColorBrush(&color_f(pal.bg, 1.0), None)?;
                let border_brush = rt.CreateSolidColorBrush(&color_f(pal.border, 1.0), None)?;
                rt.FillGeometry(&contour, &bg_brush, None);

                let layer: ID2D1Layer = rt.CreateLayer(None)?;
                let layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.buf_w as f32 / geom.dpi_scale,
                        bottom: self.buf_h as f32 / geom.dpi_scale,
                    },
                    geometricMask: std::mem::ManuallyDrop::new(Some(contour.clone().into())),
                    maskAntialiasMode: Default::default(),
                    maskTransform: IDENTITY_MATRIX,
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                ctx.PushLayer(&layer_params, &layer);

                match geom.visual_state {
                    OverlayVisualState::Idle => {
                        self.draw_idle(rt, state, local_body, pal.fg)?;
                    }
                    OverlayVisualState::CompactMusic | OverlayVisualState::Peek => {
                        self.draw_compact_or_peek(
                            ctx,
                            rt,
                            state,
                            geom,
                            (origin_dip_x, origin_dip_y),
                            local_body,
                            pal.fg,
                            pal.sec,
                            press_scale,
                        )?;
                    }
                    OverlayVisualState::Expanded => {
                        self.draw_expanded(
                            ctx,
                            rt,
                            state,
                            geom,
                            (origin_dip_x, origin_dip_y),
                            local_body,
                            pal.fg,
                            pal.sec,
                            pal.ctrl,
                            press_scale,
                        )?;
                    }
                    OverlayVisualState::Hud => {
                        self.draw_hud(rt, state, local_body, pal.fg)?;
                    }
                    OverlayVisualState::Hidden => {}
                }

                rt.PopLayer();
                let _ = std::mem::ManuallyDrop::into_inner(layer_params.geometricMask);
                let _ = std::mem::ManuallyDrop::into_inner(layer_params.opacityBrush);

                rt.DrawGeometry(&contour, &border_brush, 1.0 / geom.dpi_scale, None);
            }

            rt.EndDraw(None, None)?;
            self.swap_chain.Present(1, DXGI_PRESENT(0)).ok()?;
            self.dcomp.Commit()?;
        }
        Ok(())
    }

    fn draw_idle(
        &self,
        rt: &ID2D1RenderTarget,
        state: &AppState,
        body: D2D_RECT_F,
        fg_rgb: (u8, u8, u8),
    ) -> Result<()> {
        let time_text = format!("{:02}:{:02}", state.clock_hour, state.clock_minute);
        let fg_brush = unsafe { rt.CreateSolidColorBrush(&color_f(fg_rgb, 1.0), None)? };
        self.draw_text_rect(
            rt,
            &time_text,
            &self.format_time,
            body,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            &fg_brush,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_or_peek(
        &self,
        ctx: &ID2D1DeviceContext,
        rt: &ID2D1RenderTarget,
        state: &AppState,
        geom: &OverlayGeometry,
        origin_dip: (f32, f32),
        body: D2D_RECT_F,
        fg_rgb: (u8, u8, u8),
        sec_rgb: (u8, u8, u8),
        press_scale: f32,
    ) -> Result<()> {
        let pp = D2D_RECT_F {
            left: geom.play_pause_rect_dip.x - origin_dip.0,
            top: geom.play_pause_rect_dip.y - origin_dip.1,
            right: geom.play_pause_rect_dip.right() - origin_dip.0,
            bottom: geom.play_pause_rect_dip.bottom() - origin_dip.1,
        };

        if let Some(media) = &state.media {
            let art_size = (body.bottom - body.top - 16.0).clamp(24.0, 38.0);
            let art_x = body.left + 12.0;
            let art_y = body.top + (body.bottom - body.top - art_size) * 0.5;
            let art_rect = D2D_RECT_F {
                left: art_x,
                top: art_y,
                right: art_x + art_size,
                bottom: art_y + art_size,
            };
            self.draw_cover_rounded(ctx, rt, art_rect, 8.0)?;

            let accent_brush =
                unsafe { rt.CreateSolidColorBrush(&color_f(media.accent_rgb, 1.0), None)? };
            let fg_brush = unsafe { rt.CreateSolidColorBrush(&color_f(fg_rgb, 1.0), None)? };
            let sec_brush = unsafe { rt.CreateSolidColorBrush(&color_f(sec_rgb, 1.0), None)? };

            let wave_w = 24.0;
            let text_left = art_rect.right + 10.0;
            let show_wave = pp.left - text_left > 76.0;
            let text_right = if show_wave {
                let wave_right = pp.left - 8.0;
                let wave_left = wave_right - wave_w;
                let cy = (body.top + body.bottom) * 0.5;
                self.draw_static_waveform(rt, wave_left, cy, &accent_brush, media.playing);
                wave_left - 8.0
            } else {
                pp.left - 6.0
            };

            if geom.visual_state == OverlayVisualState::Peek {
                let title_rect = D2D_RECT_F {
                    left: text_left,
                    top: body.top + 8.0,
                    right: text_right.max(text_left + 12.0),
                    bottom: body.top + 28.0,
                };
                let artist_rect = D2D_RECT_F {
                    left: text_left,
                    top: body.top + 27.0,
                    right: text_right.max(text_left + 12.0),
                    bottom: body.bottom - 6.0,
                };
                self.draw_text_rect(
                    rt,
                    &media.title,
                    &self.format_title,
                    title_rect,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    &fg_brush,
                    false,
                )?;
                self.draw_text_rect(
                    rt,
                    &media.artist,
                    &self.format_sub,
                    artist_rect,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    &sec_brush,
                    false,
                )?;
            } else {
                let title_rect = D2D_RECT_F {
                    left: text_left,
                    top: body.top,
                    right: text_right.max(text_left + 12.0),
                    bottom: body.bottom,
                };
                self.draw_text_rect(
                    rt,
                    &media.title,
                    &self.format_title,
                    title_rect,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    &fg_brush,
                    false,
                )?;
            }

            self.draw_play_pause_circle(
                rt,
                pp,
                media.accent_rgb,
                DARK_GLYPH,
                media.playing,
                press_scale,
            )?;
        } else {
            self.draw_idle(rt, state, body, fg_rgb)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_expanded(
        &self,
        ctx: &ID2D1DeviceContext,
        rt: &ID2D1RenderTarget,
        state: &AppState,
        geom: &OverlayGeometry,
        origin_dip: (f32, f32),
        body: D2D_RECT_F,
        fg_rgb: (u8, u8, u8),
        sec_rgb: (u8, u8, u8),
        ctrl_rgb: (u8, u8, u8),
        press_scale: f32,
    ) -> Result<()> {
        let s = strings(state.config.language);
        let fg_brush = unsafe { rt.CreateSolidColorBrush(&color_f(fg_rgb, 1.0), None)? };
        let sec_brush = unsafe { rt.CreateSolidColorBrush(&color_f(sec_rgb, 1.0), None)? };
        let ctrl_brush = unsafe { rt.CreateSolidColorBrush(&color_f(ctrl_rgb, 1.0), None)? };

        let to_local = |r: gogoisland_core::layout::RectDip| D2D_RECT_F {
            left: r.x - origin_dip.0,
            top: r.y - origin_dip.1,
            right: r.right() - origin_dip.0,
            bottom: r.bottom() - origin_dip.1,
        };

        let tabs = [
            (
                PanelTab::Music,
                s.tab_music,
                to_local(geom.tab_music_rect_dip),
            ),
            (PanelTab::Time, s.tab_time, to_local(geom.tab_time_rect_dip)),
            (
                PanelTab::Device,
                s.tab_device,
                to_local(geom.tab_device_rect_dip),
            ),
        ];
        for (tab, label, rect) in tabs {
            if state.active_tab == tab {
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: 16.0,
                    radiusY: 16.0,
                };
                unsafe { rt.FillRoundedRectangle(&rr, &ctrl_brush) };
                self.draw_text_rect(
                    rt,
                    label,
                    &self.format_tab,
                    rect,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    &fg_brush,
                    false,
                )?;
            } else {
                self.draw_text_rect(
                    rt,
                    label,
                    &self.format_tab,
                    rect,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    &sec_brush,
                    false,
                )?;
            }
        }

        let close_r = to_local(geom.close_rect_dip);
        self.draw_text_rect(
            rt,
            "×",
            &self.format_title,
            close_r,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            &sec_brush,
            false,
        )?;

        match state.active_tab {
            PanelTab::Music => {
                if let Some(media) = &state.media {
                    let accent_brush =
                        unsafe { rt.CreateSolidColorBrush(&color_f(media.accent_rgb, 1.0), None)? };
                    let art_rect = D2D_RECT_F {
                        left: body.left + 20.0,
                        top: body.top + 56.0,
                        right: body.left + 76.0,
                        bottom: body.top + 112.0,
                    };
                    self.draw_cover_rounded(ctx, rt, art_rect, 12.0)?;

                    let meta_right = body.right - 64.0;
                    let title_rect = D2D_RECT_F {
                        left: art_rect.right + 14.0,
                        top: art_rect.top + 4.0,
                        right: meta_right,
                        bottom: art_rect.top + 28.0,
                    };
                    let artist_rect = D2D_RECT_F {
                        left: art_rect.right + 14.0,
                        top: art_rect.top + 28.0,
                        right: meta_right,
                        bottom: art_rect.top + 48.0,
                    };
                    let badge_rect = D2D_RECT_F {
                        left: art_rect.right + 14.0,
                        top: art_rect.top + 46.0,
                        right: meta_right,
                        bottom: art_rect.top + 62.0,
                    };
                    self.draw_text_rect(
                        rt,
                        &media.title,
                        &self.format_title,
                        title_rect,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        &fg_brush,
                        false,
                    )?;
                    self.draw_text_rect(
                        rt,
                        &media.artist,
                        &self.format_sub,
                        artist_rect,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        &sec_brush,
                        false,
                    )?;
                    self.draw_text_rect(
                        rt,
                        s.simulated_badge,
                        &self.format_sub,
                        badge_rect,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        &accent_brush,
                        false,
                    )?;

                    self.draw_static_waveform(
                        rt,
                        body.right - 48.0,
                        art_rect.top + 28.0,
                        &accent_brush,
                        media.playing,
                    );

                    let seek_r = to_local(geom.seek_bar_rect_dip);
                    let bar_y = (seek_r.top + seek_r.bottom) * 0.5 - 4.0;
                    let track_bg = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: seek_r.left,
                            top: bar_y - 2.0,
                            right: seek_r.right,
                            bottom: bar_y + 2.0,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    };
                    unsafe { rt.FillRoundedRectangle(&track_bg, &ctrl_brush) };
                    let frac = if media.duration_secs > 0 {
                        (media.position_secs as f32 / media.duration_secs as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let fill_x = seek_r.left + (seek_r.right - seek_r.left) * frac;
                    let track_fg = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: seek_r.left,
                            top: bar_y - 2.0,
                            right: fill_x.max(seek_r.left + 4.0),
                            bottom: bar_y + 2.0,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    };
                    unsafe { rt.FillRoundedRectangle(&track_fg, &accent_brush) };
                    unsafe {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: fill_x,
                                    y: bar_y,
                                },
                                radiusX: 4.5,
                                radiusY: 4.5,
                            },
                            &accent_brush,
                        );
                    }

                    let elapsed_str = format_mm_ss(media.position_secs);
                    let total_str = format_mm_ss(media.duration_secs);
                    let time_row = D2D_RECT_F {
                        left: seek_r.left,
                        top: bar_y + 5.0,
                        right: seek_r.right,
                        bottom: bar_y + 22.0,
                    };
                    self.draw_text_rect(
                        rt,
                        &elapsed_str,
                        &self.format_sub,
                        time_row,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        &sec_brush,
                        true,
                    )?;
                    self.draw_text_rect(
                        rt,
                        &total_str,
                        &self.format_sub,
                        time_row,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                        &sec_brush,
                        true,
                    )?;

                    let prev_r = to_local(geom.prev_rect_dip);
                    let next_r = to_local(geom.next_rect_dip);
                    let pp_r = to_local(geom.play_pause_rect_dip);
                    self.draw_skip_icon(rt, prev_r, false, &fg_brush)?;
                    self.draw_play_pause_circle(
                        rt,
                        pp_r,
                        media.accent_rgb,
                        DARK_GLYPH,
                        media.playing,
                        press_scale,
                    )?;
                    self.draw_skip_icon(rt, next_r, true, &fg_brush)?;
                } else {
                    let msg_rect = D2D_RECT_F {
                        left: body.left + 24.0,
                        top: body.top + 70.0,
                        right: body.right - 24.0,
                        bottom: body.bottom - 24.0,
                    };
                    self.draw_wrapped_text(
                        rt,
                        s.no_media_prompt,
                        &self.format_title,
                        msg_rect,
                        &sec_brush,
                    )?;
                }
            }
            PanelTab::Time => {
                let msg_rect = D2D_RECT_F {
                    left: body.left + 24.0,
                    top: body.top + 70.0,
                    right: body.right - 24.0,
                    bottom: body.bottom - 24.0,
                };
                self.draw_wrapped_text(
                    rt,
                    s.m0_time_notice,
                    &self.format_sub,
                    msg_rect,
                    &sec_brush,
                )?;
            }
            PanelTab::Device => {
                let info = format!(
                    "{}\n\nDPI: {:.0}% · Shape: {:?}\nStrategy: {:?}",
                    s.m0_device_notice,
                    geom.dpi_scale * 100.0,
                    state.config.shape,
                    state.config.resize_strategy
                );
                let msg_rect = D2D_RECT_F {
                    left: body.left + 24.0,
                    top: body.top + 64.0,
                    right: body.right - 24.0,
                    bottom: body.bottom - 24.0,
                };
                self.draw_wrapped_text(rt, &info, &self.format_sub, msg_rect, &sec_brush)?;
            }
        }
        Ok(())
    }

    fn draw_hud(
        &self,
        rt: &ID2D1RenderTarget,
        state: &AppState,
        body: D2D_RECT_F,
        fg_rgb: (u8, u8, u8),
    ) -> Result<()> {
        let pct = state.hud.map_or(0, |h| h.percent);
        let fg_brush = unsafe { rt.CreateSolidColorBrush(&color_f(fg_rgb, 1.0), None)? };
        let label = format!(
            "{}: {}%",
            strings(state.config.language).hud_volume_label,
            pct
        );
        self.draw_text_rect(
            rt,
            &label,
            &self.format_sub,
            body,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            &fg_brush,
            true,
        )
    }

    fn draw_play_pause_circle(
        &self,
        rt: &ID2D1RenderTarget,
        rect: D2D_RECT_F,
        accent_rgb: (u8, u8, u8),
        glyph_rgb: (u8, u8, u8),
        playing: bool,
        press_scale: f32,
    ) -> Result<()> {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let radius = ((rect.right - rect.left).min(rect.bottom - rect.top) * 0.44) * press_scale;

        let accent_brush = unsafe { rt.CreateSolidColorBrush(&color_f(accent_rgb, 1.0), None)? };
        let glyph_brush = unsafe { rt.CreateSolidColorBrush(&color_f(glyph_rgb, 1.0), None)? };

        unsafe {
            rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                },
                &accent_brush,
            );
        }

        if playing {
            let bar_w = radius * 0.24;
            let bar_h = radius * 0.78;
            let gap = radius * 0.22;
            for side in [-1.0_f32, 1.0_f32] {
                let bx = cx + side * (gap * 0.5 + bar_w * 0.5);
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: bx - bar_w * 0.5,
                        top: cy - bar_h * 0.5,
                        right: bx + bar_w * 0.5,
                        bottom: cy + bar_h * 0.5,
                    },
                    radiusX: bar_w * 0.35,
                    radiusY: bar_w * 0.35,
                };
                unsafe { rt.FillRoundedRectangle(&rr, &glyph_brush) };
            }
        } else {
            let r = radius * 0.48;
            let tri = unsafe { self.d2d_factory.CreatePathGeometry()? };
            let sink = unsafe { tri.Open()? };
            unsafe {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: cx - r * 0.55,
                        y: cy - r * 0.85,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                sink.AddLines(&[
                    D2D_POINT_2F {
                        x: cx + r * 0.95,
                        y: cy,
                    },
                    D2D_POINT_2F {
                        x: cx - r * 0.55,
                        y: cy + r * 0.85,
                    },
                ]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                rt.FillGeometry(&tri, &glyph_brush, None);
            }
        }
        Ok(())
    }

    fn draw_skip_icon(
        &self,
        rt: &ID2D1RenderTarget,
        rect: D2D_RECT_F,
        forward: bool,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let s = 5.5_f32;
        let bar_w = 2.2_f32;
        let dir = if forward { 1.0_f32 } else { -1.0_f32 };

        unsafe {
            let tri = self.d2d_factory.CreatePathGeometry()?;
            let sink = tri.Open()?;
            sink.BeginFigure(
                D2D_POINT_2F {
                    x: cx - dir * s,
                    y: cy - s,
                },
                D2D1_FIGURE_BEGIN_FILLED,
            );
            sink.AddLines(&[
                D2D_POINT_2F {
                    x: cx + dir * (s * 0.55),
                    y: cy,
                },
                D2D_POINT_2F {
                    x: cx - dir * s,
                    y: cy + s,
                },
            ]);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            rt.FillGeometry(&tri, brush, None);

            let bar_x = cx + dir * (s * 0.65);
            let bar_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: bar_x.min(bar_x + dir * bar_w),
                    top: cy - s,
                    right: bar_x.max(bar_x + dir * bar_w),
                    bottom: cy + s,
                },
                radiusX: 1.0,
                radiusY: 1.0,
            };
            rt.FillRoundedRectangle(&bar_rr, brush);
        }
        Ok(())
    }

    fn draw_static_waveform(
        &self,
        rt: &ID2D1RenderTarget,
        left_x: f32,
        center_y: f32,
        brush: &ID2D1SolidColorBrush,
        playing: bool,
    ) {
        let heights = if playing {
            [8.0_f32, 14.0, 20.0, 12.0, 7.0]
        } else {
            [5.0_f32, 7.0, 9.0, 7.0, 5.0]
        };
        for (i, &h) in heights.iter().enumerate() {
            let x = left_x + i as f32 * 5.0;
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: x,
                    top: center_y - h * 0.5,
                    right: x + 2.6,
                    bottom: center_y + h * 0.5,
                },
                radiusX: 1.3,
                radiusY: 1.3,
            };
            unsafe { rt.FillRoundedRectangle(&rr, brush) };
        }
    }

    fn draw_cover_rounded(
        &self,
        ctx: &ID2D1DeviceContext,
        rt: &ID2D1RenderTarget,
        rect: D2D_RECT_F,
        radius: f32,
    ) -> Result<()> {
        let Some(bmp) = &self.cover_bitmap else {
            return Ok(());
        };
        let clip_rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        let rr_geom = unsafe { self.d2d_factory.CreateRoundedRectangleGeometry(&clip_rr)? };
        let layer: ID2D1Layer = unsafe { rt.CreateLayer(None)? };
        let params = D2D1_LAYER_PARAMETERS1 {
            contentBounds: rect,
            geometricMask: std::mem::ManuallyDrop::new(Some(rr_geom.into())),
            maskAntialiasMode: Default::default(),
            maskTransform: IDENTITY_MATRIX,
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
        };
        unsafe {
            ctx.PushLayer(&params, &layer);
            ctx.DrawBitmap(
                bmp,
                Some(&rect),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
            rt.PopLayer();
            let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
            let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_rect(
        &self,
        rt: &ID2D1RenderTarget,
        text: &str,
        format: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        align: DWRITE_TEXT_ALIGNMENT,
        brush: &ID2D1SolidColorBrush,
        tabular: bool,
    ) -> Result<()> {
        let w = (rect.right - rect.left).max(4.0);
        let h = (rect.bottom - rect.top).max(4.0);
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout: IDWriteTextLayout = self.dwrite.CreateTextLayout(&wide, format, w, h)?;
            layout.SetTextAlignment(align)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            layout.SetTrimming(&trim, &self.ellipsis_sign)?;
            if tabular {
                let typog = self.dwrite.CreateTypography()?;
                typog.AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })?;
                let range = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: wide.len() as u32,
                };
                layout.SetTypography(&typog, range)?;
            }
            rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    fn draw_wrapped_text(
        &self,
        rt: &ID2D1RenderTarget,
        text: &str,
        format: &IDWriteTextFormat,
        rect: D2D_RECT_F,
        brush: &ID2D1SolidColorBrush,
    ) -> Result<()> {
        let w = (rect.right - rect.left).max(4.0);
        let h = (rect.bottom - rect.top).max(4.0);
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let layout: IDWriteTextLayout = self.dwrite.CreateTextLayout(&wide, format, w, h)?;
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            rt.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }
        Ok(())
    }

    fn build_d2d_contour_geometry(
        &self,
        geom: &OverlayGeometry,
        window_origin_dip: (f32, f32),
    ) -> Result<ID2D1PathGeometry> {
        let metrics = ContourMetrics {
            shape: geom.shape,
            visible: geom.visible,
            dpi_scale: 1.0,
            left_dip: geom.body_dip.x - window_origin_dip.0,
            top_dip: geom.body_dip.y - window_origin_dip.1,
            right_dip: geom.body_dip.right() - window_origin_dip.0,
            bottom_dip: geom.body_dip.bottom() - window_origin_dip.1,
            corner_radius_dip: geom.corner_radius_dip,
            shoulder_dip: geom.shoulder_dip,
        };
        let pts = build_contour_polygon_px(&metrics, (0.0, 0.0));
        unsafe {
            let path = self.d2d_factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            if let Some((&first, rest)) = pts.split_first() {
                sink.BeginFigure(
                    D2D_POINT_2F {
                        x: first.0 as f32,
                        y: first.1 as f32,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                let d2d_pts: Vec<D2D_POINT_2F> = rest
                    .iter()
                    .map(|&(x, y)| D2D_POINT_2F {
                        x: x as f32,
                        y: y as f32,
                    })
                    .collect();
                sink.AddLines(&d2d_pts);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
            sink.Close()?;
            Ok(path.into())
        }
    }

    unsafe fn bind_swapchain_target(&mut self) -> Result<()> {
        let surface: IDXGISurface = unsafe { self.swap_chain.GetBuffer(0)? };
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let bmp = unsafe {
            self.d2d_ctx
                .CreateBitmapFromDxgiSurface(&surface, Some(&props))?
        };
        unsafe { self.d2d_ctx.SetTarget(&bmp) };
        self.target_bitmap = Some(bmp);
        Ok(())
    }

    unsafe fn build_simulated_cover_bitmap(&mut self) -> Result<()> {
        let size = 112u32;
        let rgba = generate_simulated_pasang_cover(size);
        let mut bgra = vec![0u8; rgba.len()];
        for (dst, src) in bgra
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rgba.as_chunks::<4>().0)
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let bmp1 = unsafe {
            self.d2d_ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: size,
                    height: size,
                },
                Some(bgra.as_ptr().cast()),
                size * 4,
                &props,
            )?
        };
        self.cover_bitmap = Some(bmp1.cast()?);
        Ok(())
    }
}

unsafe fn create_text_format(
    dwrite: &IDWriteFactory,
    size_dip: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat> {
    let family = HSTRING::from("Segoe UI");
    let locale = HSTRING::from("en-US");
    unsafe {
        dwrite.CreateTextFormat(
            &family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_dip,
            &locale,
        )
    }
}

fn color_f(rgb: (u8, u8, u8), a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: rgb.0 as f32 / 255.0,
        g: rgb.1 as f32 / 255.0,
        b: rgb.2 as f32 / 255.0,
        a,
    }
}

fn format_mm_ss(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

struct RenderPalette {
    bg: (u8, u8, u8),
    fg: (u8, u8, u8),
    sec: (u8, u8, u8),
    ctrl: (u8, u8, u8),
    border: (u8, u8, u8),
}

fn palette_for_state(state: &AppState) -> RenderPalette {
    if state.high_contrast {
        let unpack = |cr: u32| {
            (
                (cr & 0xFF) as u8,
                ((cr >> 8) & 0xFF) as u8,
                ((cr >> 16) & 0xFF) as u8,
            )
        };
        let bg = unsafe { unpack(GetSysColor(COLOR_WINDOW)) };
        let fg = unsafe { unpack(GetSysColor(COLOR_WINDOWTEXT)) };
        let hl = unsafe { unpack(GetSysColor(COLOR_HIGHLIGHT)) };
        return RenderPalette {
            bg,
            fg,
            sec: fg,
            ctrl: hl,
            border: fg,
        };
    }
    RenderPalette {
        bg: SURFACE_BLACK,
        fg: TEXT_PRIMARY,
        sec: TEXT_SECONDARY,
        ctrl: CONTROL_SECONDARY,
        border: (0x2B, 0x2B, 0x32),
    }
}

#[allow(dead_code)]
fn _unused_check(_shape: OverlayShape, _time_white: (u8, u8, u8), _w: &[u16]) {
    let _ = TIME_WHITE;
    let _ = to_wide_null("");
}
