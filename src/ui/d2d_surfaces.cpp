#include "d2d_surfaces.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>

namespace gogo::ui {

namespace {

inline D2D1_COLOR_F to_d2d(core::Rgb c, float alpha = 1.0f) {
    return D2D1::ColorF(c.r / 255.0f, c.g / 255.0f, c.b / 255.0f, alpha);
}

inline D2D1_COLOR_F syscolor_d2d(int idx, float alpha = 1.0f) {
    const DWORD c = GetSysColor(idx);
    return D2D1::ColorF(GetRValue(c) / 255.0f, GetGValue(c) / 255.0f, GetBValue(c) / 255.0f, alpha);
}

inline std::wstring format_mmss(uint32_t total_sec) {
    wchar_t buf[16]{};
    swprintf_s(buf, L"%02u:%02u", total_sec / 60, total_sec % 60);
    return std::wstring(buf);
}

inline std::wstring format_hhmm(uint8_t hh, uint8_t mm) {
    wchar_t buf[16]{};
    swprintf_s(buf, L"%02u:%02u", hh, mm);
    return std::wstring(buf);
}

// Smooth 9-slice soft shadow tile (80x80 DIP, matching 32 DIP expanded pill corners)
void draw_ninegrid_shadow(ID2D1DeviceContext* dc) {
    constexpr int kLayers = 14;
    for (int i = 0; i < kLayers; ++i) {
        const float t = static_cast<float>(i) / static_cast<float>(kLayers - 1);
        const float inset = t * 20.0f;
        const float alpha = 0.042f * (1.0f - std::cos(t * 3.14159265f * 0.5f));
        winrt::com_ptr<ID2D1SolidColorBrush> br;
        winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0.0f, 0.0f, 0.0f, alpha), br.put()));
        const float r = std::max(6.0f, 36.0f - inset);
        dc->FillRoundedRectangle(
            D2D1::RoundedRect(D2D1::RectF(inset, inset, 80.0f - inset, 80.0f - inset), r, r),
            br.get());
    }
}

void draw_concavity_fillet(ID2D1DeviceContext* dc, float size_dip, bool is_right, const ThemePalette& pal) {
    winrt::com_ptr<ID2D1Factory> factory;
    dc->GetFactory(factory.put());

    winrt::com_ptr<ID2D1PathGeometry> path;
    winrt::check_hresult(factory->CreatePathGeometry(path.put()));
    winrt::com_ptr<ID2D1GeometrySink> sink;
    winrt::check_hresult(path->Open(sink.put()));

    constexpr float kOverlap = 2.0f;
    if (!is_right) {
        sink->BeginFigure(D2D1::Point2F(0.0f, 0.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(size_dip + kOverlap, 0.0f));
        sink->AddLine(D2D1::Point2F(size_dip + kOverlap, size_dip));
        sink->AddLine(D2D1::Point2F(size_dip, size_dip));
        sink->AddArc(D2D1::ArcSegment(
            D2D1::Point2F(0.0f, 0.0f),
            D2D1::SizeF(size_dip, size_dip),
            0.0f,
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            D2D1_ARC_SIZE_SMALL));
    } else {
        sink->BeginFigure(D2D1::Point2F(0.0f, 0.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(kOverlap + size_dip, 0.0f));
        sink->AddArc(D2D1::ArcSegment(
            D2D1::Point2F(kOverlap, size_dip),
            D2D1::SizeF(size_dip, size_dip),
            0.0f,
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            D2D1_ARC_SIZE_SMALL));
        sink->AddLine(D2D1::Point2F(0.0f, size_dip));
    }
    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
    winrt::check_hresult(sink->Close());

    winrt::com_ptr<ID2D1SolidColorBrush> fill_brush;
    winrt::check_hresult(dc->CreateSolidColorBrush(pal.bg, fill_brush.put()));
    dc->FillGeometry(path.get(), fill_brush.get());

    // Only draw outer stroke rim on ears in High Contrast mode; normal OLED mode stays seamless black.
    if (pal.rim.a > 0.01f) {
        winrt::com_ptr<ID2D1PathGeometry> arc_path;
        winrt::check_hresult(factory->CreatePathGeometry(arc_path.put()));
        winrt::com_ptr<ID2D1GeometrySink> arc_sink;
        winrt::check_hresult(arc_path->Open(arc_sink.put()));
        if (!is_right) {
            arc_sink->BeginFigure(D2D1::Point2F(size_dip, size_dip), D2D1_FIGURE_BEGIN_HOLLOW);
            arc_sink->AddArc(D2D1::ArcSegment(
                D2D1::Point2F(0.0f, 0.0f),
                D2D1::SizeF(size_dip, size_dip),
                0.0f,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_ARC_SIZE_SMALL));
        } else {
            arc_sink->BeginFigure(D2D1::Point2F(kOverlap + size_dip, 0.0f), D2D1_FIGURE_BEGIN_HOLLOW);
            arc_sink->AddArc(D2D1::ArcSegment(
                D2D1::Point2F(kOverlap, size_dip),
                D2D1::SizeF(size_dip, size_dip),
                0.0f,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_ARC_SIZE_SMALL));
        }
        arc_sink->EndFigure(D2D1_FIGURE_END_OPEN);
        winrt::check_hresult(arc_sink->Close());

        winrt::com_ptr<ID2D1SolidColorBrush> rim;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.rim, rim.put()));
        dc->DrawGeometry(arc_path.get(), rim.get(), 1.0f);
    }
}

void draw_procedural_cover(ID2D1DeviceContext* dc, float size_dip, uint32_t seed, core::Rgb accent) {
    D2D1_GRADIENT_STOP stops[3]{};
    if (seed % 2 == 1) {
        stops[0] = {0.0f, D2D1::ColorF(0.05f, 0.09f, 0.22f, 1.0f)};
        stops[1] = {0.52f, D2D1::ColorF(0.09f, 0.34f, 0.56f, 1.0f)};
        stops[2] = {1.0f, to_d2d(accent, 1.0f)};
    } else {
        stops[0] = {0.0f, D2D1::ColorF(0.16f, 0.06f, 0.22f, 1.0f)};
        stops[1] = {0.52f, D2D1::ColorF(0.62f, 0.21f, 0.24f, 1.0f)};
        stops[2] = {1.0f, to_d2d(accent, 1.0f)};
    }
    winrt::com_ptr<ID2D1GradientStopCollection> sc;
    winrt::check_hresult(dc->CreateGradientStopCollection(stops, 3, sc.put()));

    winrt::com_ptr<ID2D1LinearGradientBrush> bg;
    winrt::check_hresult(dc->CreateLinearGradientBrush(
        D2D1::LinearGradientBrushProperties(D2D1::Point2F(0.0f, 0.0f), D2D1::Point2F(size_dip, size_dip)),
        sc.get(),
        bg.put()));
    dc->FillRectangle(D2D1::RectF(0.0f, 0.0f, size_dip, size_dip), bg.get());

    // Luminous orb & smooth ocean/horizon depth
    winrt::com_ptr<ID2D1SolidColorBrush> moon;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.22f), moon.put()));
    dc->FillEllipse(
        D2D1::Ellipse(D2D1::Point2F(size_dip * 0.71f, size_dip * 0.29f), size_dip * 0.26f, size_dip * 0.26f),
        moon.get());

    winrt::com_ptr<ID2D1SolidColorBrush> wave;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0.02f, 0.04f, 0.08f, 0.36f), wave.put()));
    dc->FillEllipse(
        D2D1::Ellipse(D2D1::Point2F(size_dip * 0.30f, size_dip * 0.94f), size_dip * 0.78f, size_dip * 0.44f),
        wave.get());

    // Top specular glass highlight inside cover artwork
    winrt::com_ptr<ID2D1SolidColorBrush> rim;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.16f), rim.put()));
    dc->DrawRectangle(D2D1::RectF(0.5f, 0.5f, size_dip - 0.5f, size_dip - 0.5f), rim.get(), 1.0f);
}

void draw_text_block(
    ID2D1DeviceContext* dc,
    IDWriteFactory* dwrite,
    IDWriteTextFormat* fmt,
    IDWriteInlineObject* ellipsis,
    const std::wstring& text,
    float w_dip,
    float h_dip,
    DWRITE_TEXT_ALIGNMENT align,
    D2D1_COLOR_F color,
    bool tabular = false,
    bool wrap = false) {
    winrt::com_ptr<IDWriteTextLayout> layout;
    winrt::check_hresult(dwrite->CreateTextLayout(
        text.c_str(),
        static_cast<UINT32>(text.size()),
        fmt,
        std::max(1.0f, w_dip),
        std::max(1.0f, h_dip),
        layout.put()));

    layout->SetTextAlignment(align);
    layout->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
    layout->SetWordWrapping(wrap ? DWRITE_WORD_WRAPPING_WRAP : DWRITE_WORD_WRAPPING_NO_WRAP);

    if (!wrap && ellipsis) {
        DWRITE_TRIMMING trimming{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
        layout->SetTrimming(&trimming, ellipsis);
    }

    if (tabular && !text.empty()) {
        winrt::com_ptr<IDWriteTypography> typo;
        if (SUCCEEDED(dwrite->CreateTypography(typo.put()))) {
            DWRITE_FONT_FEATURE feat{DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, 1};
            typo->AddFontFeature(feat);
            layout->SetTypography(typo.get(), DWRITE_TEXT_RANGE{0, static_cast<UINT32>(text.size())});
        }
    }

    winrt::com_ptr<ID2D1SolidColorBrush> brush;
    winrt::check_hresult(dc->CreateSolidColorBrush(color, brush.put()));
    dc->DrawTextLayout(D2D1::Point2F(0.0f, 0.0f), layout.get(), brush.get(), D2D1_DRAW_TEXT_OPTIONS_NONE);
}

} // namespace

ThemePalette resolve_theme_palette(bool high_contrast) {
    if (high_contrast) {
        return ThemePalette{
            syscolor_d2d(COLOR_WINDOW, 1.0f),
            syscolor_d2d(COLOR_WINDOWTEXT, 1.0f),
            syscolor_d2d(COLOR_WINDOWTEXT, 0.80f),
            syscolor_d2d(COLOR_HIGHLIGHT, 1.0f),
            syscolor_d2d(COLOR_WINDOWTEXT, 0.85f),
        };
    }
    return ThemePalette{
        D2D1::ColorF(0x03 / 255.0f, 0x03 / 255.0f, 0x05 / 255.0f, 1.0f),
        D2D1::ColorF(1.0f, 1.0f, 1.0f, 1.0f),
        D2D1::ColorF(0xAC / 255.0f, 0xAA / 255.0f, 0xB5 / 255.0f, 1.0f),
        D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.10f),
        D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.0f),
    };
}

D2DSurfaceFactory::D2DSurfaceFactory(const winrt::Windows::UI::Composition::Compositor& compositor)
    : compositor_(compositor) {
    winrt::check_hresult(DWriteCreateFactory(
        DWRITE_FACTORY_TYPE_SHARED,
        __uuidof(IDWriteFactory),
        reinterpret_cast<IUnknown**>(dwrite_.put())));

    auto make_fmt = [&](float size, DWRITE_FONT_WEIGHT weight, IDWriteTextFormat** out) {
        const wchar_t* family = L"Segoe UI";
        winrt::com_ptr<IDWriteFontCollection> sys_fonts;
        if (SUCCEEDED(dwrite_->GetSystemFontCollection(sys_fonts.put())) && sys_fonts) {
            UINT32 idx = 0;
            BOOL exists = FALSE;
            if (SUCCEEDED(sys_fonts->FindFamilyName(L"Segoe UI Variable Text", &idx, &exists)) && exists) {
                family = L"Segoe UI Variable Text";
            }
        }
        winrt::check_hresult(dwrite_->CreateTextFormat(
            family, nullptr, weight, DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL, size, L"id-ID", out));
    };

    make_fmt(13.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_title_.put());
    make_fmt(11.5f, DWRITE_FONT_WEIGHT_REGULAR, fmt_sub_.put());
    make_fmt(12.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_idle_clock_.put());
    make_fmt(11.0f, DWRITE_FONT_WEIGHT_MEDIUM, fmt_time_.put());
    make_fmt(11.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_tab_.put());
    make_fmt(28.0f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_badge_.put());

    winrt::check_hresult(dwrite_->CreateEllipsisTrimmingSign(fmt_title_.get(), ellipsis_.put()));
}

void D2DSurfaceFactory::recreate_device_resources(float dpi_scale, const core::AppState& state) {
    d3d_device_ = nullptr;
    d2d_device_ = nullptr;
    gfx_device_ = nullptr;
    res_ = SurfaceResources{};
    has_cover_cache_ = false;
    cached_pos_sec_ = UINT32_MAX;
    cached_dur_sec_ = UINT32_MAX;
    cached_lyric_idx_ = -2;
    cached_lyric_w_ = 0.0f;

    winrt::check_hresult(D3D11CreateDevice(
        nullptr,
        D3D_DRIVER_TYPE_HARDWARE,
        nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
        nullptr,
        0,
        D3D11_SDK_VERSION,
        d3d_device_.put(),
        nullptr,
        nullptr));

    auto dxgi_dev = d3d_device_.as<IDXGIDevice>();
    winrt::check_hresult(D2D1CreateDevice(dxgi_dev.get(), nullptr, d2d_device_.put()));

    auto interop = compositor_.as<ABI::Windows::UI::Composition::ICompositorInterop>();
    winrt::com_ptr<ABI::Windows::UI::Composition::ICompositionGraphicsDevice> abi_gfx;
    winrt::check_hresult(interop->CreateGraphicsDevice(d2d_device_.get(), abi_gfx.put()));
    gfx_device_ = abi_gfx.as<winrt::Windows::UI::Composition::CompositionGraphicsDevice>();

    rebuild_chrome_and_tabs(dpi_scale, state);
    rebuild_media_surfaces(state, dpi_scale);
    rebuild_device_surfaces(state, dpi_scale);
    rebuild_hud_surfaces(state, dpi_scale);
    update_idle_status(state, dpi_scale);
    update_lyric_surface(state, dpi_scale);
    update_music_volume_label(state, dpi_scale);
}

void D2DSurfaceFactory::check_or_recover_device(float dpi_scale, const core::AppState& state) {
    if (!d3d_device_ || FAILED(d3d_device_->GetDeviceRemovedReason())) {
        recreate_device_resources(dpi_scale, state);
    }
}

winrt::Windows::UI::Composition::CompositionDrawingSurface D2DSurfaceFactory::create_surface(
    float width_dip, float height_dip, float dpi_scale) {
    const float w_px = std::max(4.0f, std::ceil(width_dip * dpi_scale));
    const float h_px = std::max(4.0f, std::ceil(height_dip * dpi_scale));
    return gfx_device_.CreateDrawingSurface(
        winrt::Windows::Foundation::Size{w_px, h_px},
        winrt::Windows::Graphics::DirectX::DirectXPixelFormat::B8G8R8A8UIntNormalized,
        winrt::Windows::Graphics::DirectX::DirectXAlphaMode::Premultiplied);
}

template <typename Fn>
void D2DSurfaceFactory::draw_to_surface(
    const winrt::Windows::UI::Composition::CompositionDrawingSurface& surface,
    float dpi_scale,
    Fn&& fn) {
    auto interop = surface.as<ABI::Windows::UI::Composition::ICompositionDrawingSurfaceInterop>();
    winrt::com_ptr<ID2D1DeviceContext> dc;
    POINT offset{};
    winrt::check_hresult(interop->BeginDraw(nullptr, __uuidof(ID2D1DeviceContext), dc.put_void(), &offset));
    dc->SetDpi(96.0f * dpi_scale, 96.0f * dpi_scale);
    dc->SetTransform(D2D1::Matrix3x2F::Translation(offset.x / dpi_scale, offset.y / dpi_scale));
    dc->Clear(D2D1::ColorF(0.0f, 0.0f, 0.0f, 0.0f));
    fn(dc.get());
    dc->SetTransform(D2D1::Matrix3x2F::Identity());
    winrt::check_hresult(interop->EndDraw());
}

void D2DSurfaceFactory::rebuild_chrome_and_tabs(float dpi_scale, const core::AppState& state) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    // Cache the largest shoulder once. Composition scales both ears with the live radius.
    const float shoulder = core::NOTCH_EXPANDED_SHOULDER_DIP;

    res_.shadow_atlas = create_surface(80.0f, 80.0f, 1.0f);
    draw_to_surface(res_.shadow_atlas, 1.0f, [&](ID2D1DeviceContext* dc) {
        draw_ninegrid_shadow(dc);
    });

    res_.left_ear = create_surface(shoulder + 2.0f, shoulder, dpi_scale);
    draw_to_surface(res_.left_ear, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_concavity_fillet(dc, shoulder, false, pal);
    });

    res_.right_ear = create_surface(shoulder + 2.0f, shoulder, dpi_scale);
    draw_to_surface(res_.right_ear, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_concavity_fillet(dc, shoulder, true, pal);
    });

    res_.prev_icon = create_surface(34.0f, 34.0f, dpi_scale);
    draw_to_surface(res_.prev_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> fg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fg.put()));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(9.6f, 11.4f, 11.8f, 22.6f), 1.0f, 1.0f), fg.get());
        winrt::com_ptr<ID2D1Factory> f;
        dc->GetFactory(f.put());
        winrt::com_ptr<ID2D1PathGeometry> tri;
        winrt::check_hresult(f->CreatePathGeometry(tri.put()));
        winrt::com_ptr<ID2D1GeometrySink> sink;
        winrt::check_hresult(tri->Open(sink.put()));
        sink->BeginFigure(D2D1::Point2F(12.6f, 17.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(23.6f, 11.0f));
        sink->AddLine(D2D1::Point2F(23.6f, 23.0f));
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
        winrt::check_hresult(sink->Close());
        dc->FillGeometry(tri.get(), fg.get());
    });

    res_.next_icon = create_surface(34.0f, 34.0f, dpi_scale);
    draw_to_surface(res_.next_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> fg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fg.put()));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(22.2f, 11.4f, 24.4f, 22.6f), 1.0f, 1.0f), fg.get());
        winrt::com_ptr<ID2D1Factory> f;
        dc->GetFactory(f.put());
        winrt::com_ptr<ID2D1PathGeometry> tri;
        winrt::check_hresult(f->CreatePathGeometry(tri.put()));
        winrt::com_ptr<ID2D1GeometrySink> sink;
        winrt::check_hresult(tri->Open(sink.put()));
        sink->BeginFigure(D2D1::Point2F(21.4f, 17.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(10.4f, 11.0f));
        sink->AddLine(D2D1::Point2F(10.4f, 23.0f));
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
        winrt::check_hresult(sink->Close());
        dc->FillGeometry(tri.get(), fg.get());
    });

    const auto g = core::compute_geometry(
        state.config.shape,
        core::VisualState::Expanded,
        state.config.scale,
        core::WorkAreaDip{},
        dpi_scale,
        false,
        core::PanelTab::Device,
        false);
    const float tab_w = g.tab_music.width;
    const float tab_h = g.tab_music.height;
    const auto& str = core::ui_strings(state.config.language);
    const wchar_t* labels[3] = {str.tab_music, str.tab_time, str.tab_device};

    for (int i = 0; i < 3; ++i) {
        res_.tab_labels[i] = create_surface(tab_w, tab_h, dpi_scale);
        draw_to_surface(res_.tab_labels[i], dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                labels[i], tab_w, tab_h, DWRITE_TEXT_ALIGNMENT_CENTER, pal.fg);
        });
    }

    const float card_w = g.local_body.width - 46.0f * core::scale_factor(state.config.scale);
    const float card_h = 136.0f * core::scale_factor(state.config.scale);
    // Sleek minimalist Time view aligned cleanly inside Selat 05 480x218 panel
    res_.placeholder_time = create_surface(card_w, card_h, dpi_scale);
    draw_to_surface(res_.placeholder_time, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<IDWriteTextLayout> big_l;
        const wchar_t* digits = L"00:25:00";
        winrt::check_hresult(dwrite_->CreateTextLayout(
            digits, static_cast<UINT32>(wcslen(digits)), fmt_badge_.get(), card_w, 42.0f, big_l.put()));
        big_l->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        winrt::com_ptr<IDWriteTypography> typo;
        if (SUCCEEDED(dwrite_->CreateTypography(typo.put()))) {
            typo->AddFontFeature(DWRITE_FONT_FEATURE{DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, 1});
            big_l->SetTypography(typo.get(), DWRITE_TEXT_RANGE{0, static_cast<UINT32>(wcslen(digits))});
        }
        winrt::com_ptr<ID2D1SolidColorBrush> fb;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fb.put()));
        dc->DrawTextLayout(D2D1::Point2F(0.0f, 24.0f), big_l.get(), fb.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);

        winrt::com_ptr<IDWriteTextLayout> sub_l;
        winrt::check_hresult(dwrite_->CreateTextLayout(
            str.time_placeholder_desc, static_cast<UINT32>(wcslen(str.time_placeholder_desc)),
            fmt_sub_.get(), card_w - 24.0f, 40.0f, sub_l.put()));
        sub_l->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        winrt::com_ptr<ID2D1SolidColorBrush> sb;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.sec, sb.put()));
        dc->DrawTextLayout(D2D1::Point2F(12.0f, 74.0f), sub_l.get(), sb.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
    });

    res_.no_media_prompt = create_surface(card_w, card_h, dpi_scale);
    draw_to_surface(res_.no_media_prompt, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), nullptr,
            str.no_media_prompt, card_w, card_h, DWRITE_TEXT_ALIGNMENT_CENTER, pal.sec, false, true);
    });

    auto draw_speaker = [&](bool muted) {
        auto s = create_surface(34.0f, 34.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            winrt::com_ptr<ID2D1SolidColorBrush> br;
            winrt::check_hresult(dc->CreateSolidColorBrush(muted ? to_d2d(core::WARNING_AMBER, 1.0f) : pal.fg, br.put()));
            winrt::com_ptr<ID2D1Factory> f;
            dc->GetFactory(f.put());
            winrt::com_ptr<ID2D1PathGeometry> body;
            winrt::check_hresult(f->CreatePathGeometry(body.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(body->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(9.0f, 14.0f), D2D1_FIGURE_BEGIN_FILLED);
            sink->AddLine(D2D1::Point2F(13.2f, 14.0f));
            sink->AddLine(D2D1::Point2F(18.5f, 9.5f));
            sink->AddLine(D2D1::Point2F(18.5f, 24.5f));
            sink->AddLine(D2D1::Point2F(13.2f, 20.0f));
            sink->AddLine(D2D1::Point2F(9.0f, 20.0f));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->FillGeometry(body.get(), br.get());
            if (muted) {
                dc->DrawLine(D2D1::Point2F(21.0f, 13.5f), D2D1::Point2F(26.5f, 20.5f), br.get(), 1.8f);
                dc->DrawLine(D2D1::Point2F(26.5f, 13.5f), D2D1::Point2F(21.0f, 20.5f), br.get(), 1.8f);
            } else {
                winrt::com_ptr<ID2D1PathGeometry> arc;
                winrt::check_hresult(f->CreatePathGeometry(arc.put()));
                winrt::com_ptr<ID2D1GeometrySink> as;
                winrt::check_hresult(arc->Open(as.put()));
                as->BeginFigure(D2D1::Point2F(21.2f, 13.2f), D2D1_FIGURE_BEGIN_HOLLOW);
                as->AddArc(D2D1::ArcSegment(D2D1::Point2F(21.2f, 20.8f), D2D1::SizeF(5.5f, 5.5f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
                as->EndFigure(D2D1_FIGURE_END_OPEN);
                winrt::check_hresult(as->Close());
                dc->DrawGeometry(arc.get(), br.get(), 1.7f);
            }
        });
        return s;
    };
    res_.device_mute_icon = draw_speaker(false);
    res_.device_muted_icon = draw_speaker(true);

    auto draw_session_arrow = [&](bool right_dir) {
        auto s = create_surface(24.0f, 24.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            winrt::com_ptr<ID2D1SolidColorBrush> bg;
            winrt::com_ptr<ID2D1SolidColorBrush> fg;
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, bg.put()));
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fg.put()));
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(12.0f, 12.0f), 11.0f, 11.0f), bg.get());
            winrt::com_ptr<ID2D1Factory> f;
            dc->GetFactory(f.put());
            winrt::com_ptr<ID2D1PathGeometry> chev;
            winrt::check_hresult(f->CreatePathGeometry(chev.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(chev->Open(sink.put()));
            if (right_dir) {
                sink->BeginFigure(D2D1::Point2F(10.0f, 7.6f), D2D1_FIGURE_BEGIN_HOLLOW);
                sink->AddLine(D2D1::Point2F(14.6f, 12.0f));
                sink->AddLine(D2D1::Point2F(10.0f, 16.4f));
            } else {
                sink->BeginFigure(D2D1::Point2F(14.0f, 7.6f), D2D1_FIGURE_BEGIN_HOLLOW);
                sink->AddLine(D2D1::Point2F(9.4f, 12.0f));
                sink->AddLine(D2D1::Point2F(14.0f, 16.4f));
            }
            sink->EndFigure(D2D1_FIGURE_END_OPEN);
            winrt::check_hresult(sink->Close());
            dc->DrawGeometry(chev.get(), fg.get(), 1.8f);
        });
        return s;
    };
    res_.session_prev_icon = draw_session_arrow(false);
    res_.session_next_icon = draw_session_arrow(true);

    auto draw_lyric_btn = [&](bool active) {
        auto s = create_surface(34.0f, 34.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.16f), pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(17.0f, 17.0f), 14.0f, 14.0f), pill.get());
            }
            const D2D1_COLOR_F col = active ? pal.fg : pal.sec;
            winrt::com_ptr<ID2D1SolidColorBrush> br;
            winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
            // Clean iOS quote-speech / lyrics lines glyph
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(10.0f, 11.2f, 24.0f, 13.0f), 0.9f, 0.9f), br.get());
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(10.0f, 15.8f, 22.0f, 17.6f), 0.9f, 0.9f), br.get());
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(10.0f, 20.4f, 18.0f, 22.2f), 0.9f, 0.9f), br.get());
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> dot;
                winrt::check_hresult(dc->CreateSolidColorBrush(to_d2d(core::FALLBACK_ACCENT, 1.0f), dot.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(22.2f, 21.3f), 2.0f, 2.0f), dot.get());
            }
        });
        return s;
    };
    res_.lyric_icon_off = draw_lyric_btn(false);
    res_.lyric_icon_on = draw_lyric_btn(true);
}

void D2DSurfaceFactory::update_idle_status(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    if (!res_.idle_clock) {
        res_.idle_clock = create_surface(108.0f, 22.0f, dpi_scale);
    }
    if (state.config.show_mascot) {
        // Selat 05 DESIGN_SYSTEM.md: Laguna eyes 4 x 9 DIP per eye, 6 DIP center-gap, #146EFF -> #51FCFF
        draw_to_surface(res_.idle_clock, dpi_scale, [&](ID2D1DeviceContext* dc) {
            const D2D1_GRADIENT_STOP colors[] = {
                {0.0f, state.high_contrast ? pal.fg : D2D1::ColorF(0x51 / 255.0f, 0xFC / 255.0f, 0xFF / 255.0f, 1.0f)},
                {1.0f, state.high_contrast ? pal.fg : to_d2d(core::LAGUNA_BLUE)},
            };
            winrt::com_ptr<ID2D1GradientStopCollection> stops;
            winrt::check_hresult(dc->CreateGradientStopCollection(colors, 2, stops.put()));
            winrt::com_ptr<ID2D1LinearGradientBrush> eyes;
            winrt::check_hresult(dc->CreateLinearGradientBrush(
                D2D1::LinearGradientBrushProperties(D2D1::Point2F(54.0f, 6.5f), D2D1::Point2F(54.0f, 15.5f)),
                stops.get(), eyes.put()));
            const float scale = core::scale_factor(state.config.scale);
            const float rx = 2.0f * scale;
            const float ry = 4.5f * scale;
            const float half_span = 5.0f * scale; // 4 DIP eye + 6 DIP inner gap => centers at +/-5 DIP
            for (float sign : {-1.0f, 1.0f}) {
                const float x = 54.0f + sign * half_span;
                dc->FillRoundedRectangle(D2D1::RoundedRect(
                    D2D1::RectF(x - rx, 11.0f - ry, x + rx, 11.0f + ry), rx, rx), eyes.get());
            }
        });
        return;
    }
    std::wstring label = !state.clock_text.empty()
        ? state.clock_text
        : format_hhmm(state.clock_hour, state.clock_minute);
    if (state.config.show_battery && state.device.has_battery) {
        label += L" \x00B7 " + std::to_wstring(state.device.battery_pct) + L"%";
    }
    draw_to_surface(res_.idle_clock, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(
            dc, dwrite_.get(), fmt_idle_clock_.get(), ellipsis_.get(),
            label, 108.0f, 22.0f,
            DWRITE_TEXT_ALIGNMENT_CENTER, pal.fg, true);
    });
}

void D2DSurfaceFactory::rebuild_media_surfaces(const core::AppState& state, float dpi_scale) {
    if (!state.media.has_value()) {
        res_.session_pill = nullptr;
        has_cover_cache_ = false;
        return;
    }
    const auto& track = *state.media;
    const auto pal = resolve_theme_palette(state.high_contrast);

    const auto compact_g = core::compute_geometry(
        state.config.shape, core::VisualState::CompactMusic, state.config.scale, core::WorkAreaDip{}, dpi_scale);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale, false, core::PanelTab::Music, true);

    const float cover_dip = exp_g.cover_size;
    const bool bgra_empty = track.cover_bgra.empty();
    const bool same_cover = has_cover_cache_ && res_.cover_art &&
        cached_cover_hash_ == track.cover_hash &&
        cached_cover_seed_ == track.cover_seed &&
        cached_cover_accent_ == track.accent &&
        std::abs(cached_cover_dip_ - cover_dip) < 0.05f &&
        cached_cover_bgra_empty_ == bgra_empty;

    if (!same_cover) {
        res_.cover_art = create_surface(cover_dip, cover_dip, dpi_scale);
        draw_to_surface(res_.cover_art, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (!track.cover_bgra.empty() && track.cover_w > 0 && track.cover_h > 0) {
                D2D1_BITMAP_PROPERTIES props{};
                props.pixelFormat = D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED);
                props.dpiX = 96.0f;
                props.dpiY = 96.0f;
                winrt::com_ptr<ID2D1Bitmap> bmp;
                if (SUCCEEDED(dc->CreateBitmap(
                        D2D1::SizeU(static_cast<UINT32>(track.cover_w), static_cast<UINT32>(track.cover_h)),
                        track.cover_bgra.data(),
                        static_cast<UINT32>(track.cover_w * 4),
                        &props,
                        bmp.put())) && bmp) {
                    const float sw = static_cast<float>(track.cover_w);
                    const float sh = static_cast<float>(track.cover_h);
                    const float side = std::min(sw, sh);
                    const float sx = (sw - side) * 0.5f;
                    const float sy = (sh - side) * 0.5f;
                    dc->DrawBitmap(
                        bmp.get(),
                        D2D1::RectF(0.0f, 0.0f, cover_dip, cover_dip),
                        1.0f,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        D2D1::RectF(sx, sy, sx + side, sy + side));
                    return;
                }
            }
            draw_procedural_cover(dc, cover_dip, track.cover_seed, track.accent);
        });
        has_cover_cache_ = true;
        cached_cover_hash_ = track.cover_hash;
        cached_cover_seed_ = track.cover_seed;
        cached_cover_accent_ = track.accent;
        cached_cover_dip_ = cover_dip;
        cached_cover_bgra_empty_ = bgra_empty;
    }

    res_.title_compact = create_surface(compact_g.title_w, compact_g.title_h, dpi_scale);
    draw_to_surface(res_.title_compact, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_title_.get(), ellipsis_.get(),
            track.title, compact_g.title_w, compact_g.title_h, DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg);
    });

    res_.title_expanded = create_surface(exp_g.title_w, exp_g.title_h, dpi_scale);
    draw_to_surface(res_.title_expanded, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_title_.get(), ellipsis_.get(),
            track.title, exp_g.title_w, exp_g.title_h, DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg);
    });

    const float artist_w = std::max(80.0f, exp_g.title_w);
    res_.artist_line = create_surface(artist_w, 18.0f, dpi_scale);
    draw_to_surface(res_.artist_line, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), ellipsis_.get(),
            track.artist, artist_w, 18.0f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec);
    });

    if (state.sessions.size() > 1) {
        const float sw = exp_g.session_hit.width;
        const float sh = 20.0f;
        res_.session_pill = create_surface(sw, sh, dpi_scale);
        const std::wstring app = (!track.source_app.empty() ? track.source_app : L"Media") + L" \x203A";
        draw_to_surface(res_.session_pill, dpi_scale, [&](ID2D1DeviceContext* dc) {
            winrt::com_ptr<ID2D1SolidColorBrush> bg;
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, bg.put()));
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.0f, 0.0f, sw, sh), 10.0f, 10.0f), bg.get());
            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                app, sw - 8.0f, sh, DWRITE_TEXT_ALIGNMENT_CENTER, pal.sec);
        });
    } else {
        res_.session_pill = nullptr;
    }

    // Sleek minimalist iOS Play / Pause white glyphs (hover/tap highlight pill lives on GPU compositor)
    auto draw_circle_btn = [&](bool is_pause) {
        auto surf = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(surf, dpi_scale, [&](ID2D1DeviceContext* dc) {
            winrt::com_ptr<ID2D1SolidColorBrush> glyph;
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, glyph.put()));
            if (is_pause) {
                dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(11.5f, 9.5f, 15.6f, 26.5f), 1.6f, 1.6f), glyph.get());
                dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(20.4f, 9.5f, 24.5f, 26.5f), 1.6f, 1.6f), glyph.get());
            } else {
                winrt::com_ptr<ID2D1Factory> f;
                dc->GetFactory(f.put());
                winrt::com_ptr<ID2D1PathGeometry> tri;
                winrt::check_hresult(f->CreatePathGeometry(tri.put()));
                winrt::com_ptr<ID2D1GeometrySink> sink;
                winrt::check_hresult(tri->Open(sink.put()));
                sink->BeginFigure(D2D1::Point2F(13.0f, 9.2f), D2D1_FIGURE_BEGIN_FILLED);
                sink->AddLine(D2D1::Point2F(26.6f, 18.0f));
                sink->AddLine(D2D1::Point2F(13.0f, 26.8f));
                sink->EndFigure(D2D1_FIGURE_END_CLOSED);
                winrt::check_hresult(sink->Close());
                dc->FillGeometry(tri.get(), glyph.get());
            }
        });
        return surf;
    };

    if (!res_.play_btn) {
        res_.play_btn = draw_circle_btn(false);
    }
    if (!res_.pause_btn) {
        res_.pause_btn = draw_circle_btn(true);
    }
    cached_pos_sec_ = UINT32_MAX;
    cached_dur_sec_ = UINT32_MAX;
    update_time_labels(track.position_sec, track.duration_sec, dpi_scale, state.high_contrast);
}

void D2DSurfaceFactory::rebuild_device_surfaces(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const auto g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale, false, core::PanelTab::Device, false);
    const float card_w = g.local_body.width - 46.0f * core::scale_factor(state.config.scale);
    const float card_h = 136.0f * core::scale_factor(state.config.scale);

    res_.device_info = create_surface(card_w, card_h, dpi_scale);
    draw_to_surface(res_.device_info, dpi_scale, [&](ID2D1DeviceContext* dc) {
        const auto& dev = state.device;
        std::wstring vol_pct_txt = dev.audio_available
            ? (dev.muted ? std::wstring(str.device_muted) : (std::to_wstring(dev.volume_pct) + L"%"))
            : std::wstring(str.device_unavailable);

        winrt::com_ptr<IDWriteTextLayout> pct_l;
        winrt::check_hresult(dwrite_->CreateTextLayout(
            vol_pct_txt.c_str(), static_cast<UINT32>(vol_pct_txt.size()),
            fmt_time_.get(), 72.0f, 22.0f, pct_l.put()));
        pct_l->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
        pct_l->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        DWRITE_TRIMMING pct_trim{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
        pct_l->SetTrimming(&pct_trim, ellipsis_.get());
        winrt::com_ptr<ID2D1SolidColorBrush> fb;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fb.put()));
        dc->DrawTextLayout(D2D1::Point2F(card_w - 72.0f, 16.0f), pct_l.get(), fb.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);

        std::wstring line1 = dev.output_name.empty() ? std::wstring(str.device_volume) : dev.output_name;
        winrt::com_ptr<IDWriteTextLayout> out_l;
        winrt::check_hresult(dwrite_->CreateTextLayout(
            line1.c_str(), static_cast<UINT32>(line1.size()),
            fmt_sub_.get(), card_w - 12.0f, 20.0f, out_l.put()));
        DWRITE_TRIMMING trim{DWRITE_TRIMMING_GRANULARITY_CHARACTER, 0, 0};
        out_l->SetTrimming(&trim, ellipsis_.get());
        out_l->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        winrt::com_ptr<ID2D1SolidColorBrush> sb;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.sec, sb.put()));
        dc->DrawTextLayout(D2D1::Point2F(4.0f, 48.0f), out_l.get(), sb.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);

        std::wstring line2;
        if (state.config.show_battery && dev.has_battery) {
            line2 = std::wstring(str.device_battery) + L": " + std::to_wstring(dev.battery_pct) + L"%";
            if (dev.charging) line2 += L" · " + std::wstring(str.device_charging);
        }
        if (dev.brightness_supported) {
            if (!line2.empty()) line2 += L"   ·   ";
            line2 += std::wstring(str.device_brightness) + L": " + std::to_wstring(dev.brightness_pct) + L"%";
        }
        if (!line2.empty()) {
            winrt::com_ptr<IDWriteTextLayout> b_l;
            winrt::check_hresult(dwrite_->CreateTextLayout(
                line2.c_str(), static_cast<UINT32>(line2.size()),
                fmt_sub_.get(), card_w - 8.0f, 20.0f, b_l.put()));
            b_l->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            dc->DrawTextLayout(D2D1::Point2F(4.0f, 70.0f), b_l.get(), sb.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        }
    });
}

void D2DSurfaceFactory::rebuild_hud_surfaces(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    if (!state.hud.has_value()) {
        return;
    }
    const auto& hud = *state.hud;

    res_.hud_icon = create_surface(24.0f, 24.0f, dpi_scale);
    draw_to_surface(res_.hud_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        const D2D1_COLOR_F col = (hud.kind == core::HudKind::Mute)
            ? to_d2d(core::WARNING_AMBER, 1.0f)
            : pal.fg;
        winrt::com_ptr<ID2D1SolidColorBrush> br;
        winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
        if (hud.kind == core::HudKind::Brightness) {
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(12.0f, 12.0f), 4.2f, 4.2f), br.get());
            for (int i = 0; i < 8; ++i) {
                const float a = static_cast<float>(i) * (3.14159265f / 4.0f);
                dc->DrawLine(
                    D2D1::Point2F(12.0f + 6.5f * std::cos(a), 12.0f + 6.5f * std::sin(a)),
                    D2D1::Point2F(12.0f + 9.2f * std::cos(a), 12.0f + 9.2f * std::sin(a)),
                    br.get(), 1.5f);
            }
        } else {
            winrt::com_ptr<ID2D1Factory> f;
            dc->GetFactory(f.put());
            winrt::com_ptr<ID2D1PathGeometry> body;
            winrt::check_hresult(f->CreatePathGeometry(body.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(body->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(5.0f, 9.5f), D2D1_FIGURE_BEGIN_FILLED);
            sink->AddLine(D2D1::Point2F(8.8f, 9.5f));
            sink->AddLine(D2D1::Point2F(13.5f, 5.5f));
            sink->AddLine(D2D1::Point2F(13.5f, 18.5f));
            sink->AddLine(D2D1::Point2F(8.8f, 14.5f));
            sink->AddLine(D2D1::Point2F(5.0f, 14.5f));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->FillGeometry(body.get(), br.get());
            if (hud.kind == core::HudKind::Mute) {
                dc->DrawLine(D2D1::Point2F(16.0f, 9.0f), D2D1::Point2F(20.5f, 15.0f), br.get(), 1.6f);
                dc->DrawLine(D2D1::Point2F(20.5f, 9.0f), D2D1::Point2F(16.0f, 15.0f), br.get(), 1.6f);
            }
        }
    });

    std::wstring txt;
    if (hud.kind == core::HudKind::Mute) {
        txt = str.hud_muted;
    } else if (hud.kind == core::HudKind::Brightness) {
        txt = std::to_wstring(hud.value_pct) + L"%";
    } else {
        txt = std::to_wstring(hud.value_pct) + L"%";
    }
    res_.hud_text = create_surface(46.0f, 20.0f, dpi_scale);
    draw_to_surface(res_.hud_text, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_time_.get(), nullptr,
            txt, 46.0f, 20.0f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.fg, true);
    });
}

void D2DSurfaceFactory::update_time_labels(
    uint32_t position_sec, uint32_t duration_sec, float dpi_scale, bool high_contrast) {
    const auto pal = resolve_theme_palette(high_contrast);
    const bool hc_changed = (cached_time_hc_ != high_contrast);
    if (!res_.time_elapsed || cached_pos_sec_ != position_sec || hc_changed) {
        if (!res_.time_elapsed) {
            res_.time_elapsed = create_surface(42.0f, 16.0f, dpi_scale);
        }
        draw_to_surface(res_.time_elapsed, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_time_.get(), nullptr,
                format_mmss(position_sec), 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.sec, true);
        });
        cached_pos_sec_ = position_sec;
    }

    if (!res_.time_duration || cached_dur_sec_ != duration_sec || hc_changed) {
        if (!res_.time_duration) {
            res_.time_duration = create_surface(42.0f, 16.0f, dpi_scale);
        }
        draw_to_surface(res_.time_duration, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_time_.get(), nullptr,
                format_mmss(duration_sec), 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec, true);
        });
        cached_dur_sec_ = duration_sec;
    }
    cached_time_hc_ = high_contrast;
}

void D2DSurfaceFactory::update_lyric_surface(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale, true, core::PanelTab::Music, true);
    const float lw = exp_g.lyric_rect.width;
    const float lh = exp_g.lyric_rect.height;

    std::wstring line;
    D2D1_COLOR_F col = pal.sec;
    if (state.config.lyrics_enabled && state.media.has_value()) {
        if (state.lyrics.status == core::LyricsStatus::Loading) {
            line = str.lyrics_loading;
        } else if (state.lyrics.status == core::LyricsStatus::NotFound) {
            line = str.lyrics_not_found;
        } else if (!state.lyrics.lines.empty()) {
            const int idx = std::clamp(state.active_lyric_idx, 0, static_cast<int>(state.lyrics.lines.size()) - 1);
            line = state.lyrics.lines[static_cast<size_t>(idx)].text;
            if (state.active_lyric_idx >= 0) {
                col = pal.fg;
            }
        }
    }

    if (res_.lyric_line &&
        std::abs(cached_lyric_w_ - lw) < 0.1f &&
        cached_lyric_text_ == line &&
        cached_lyric_idx_ == state.active_lyric_idx &&
        cached_lyric_status_ == state.lyrics.status &&
        cached_lyric_enabled_ == state.config.lyrics_enabled &&
        cached_lyric_hc_ == state.high_contrast) {
        return;
    }

    if (!res_.lyric_line || std::abs(cached_lyric_w_ - lw) >= 0.1f) {
        res_.lyric_line = create_surface(lw, lh, dpi_scale);
    }

    draw_to_surface(res_.lyric_line, dpi_scale, [&](ID2D1DeviceContext* dc) {
        if (!line.empty()) {
            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                line, lw, lh, DWRITE_TEXT_ALIGNMENT_CENTER, col);
        }
    });
    cached_lyric_text_ = std::move(line);
    cached_lyric_idx_ = state.active_lyric_idx;
    cached_lyric_status_ = state.lyrics.status;
    cached_lyric_enabled_ = state.config.lyrics_enabled;
    cached_lyric_hc_ = state.high_contrast;
    cached_lyric_w_ = lw;
}

void D2DSurfaceFactory::update_music_volume_label(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    if (!res_.music_vol_pct) {
        res_.music_vol_pct = create_surface(42.0f, 16.0f, dpi_scale);
    }
    const auto& dev = state.device;
    std::wstring txt = dev.audio_available
        ? (dev.muted ? std::wstring(str.hud_muted) : (std::to_wstring(dev.volume_pct) + L"%"))
        : L"--";
    draw_to_surface(res_.music_vol_pct, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_time_.get(), nullptr,
            txt, 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec, true);
    });
}

} // namespace gogo::ui
