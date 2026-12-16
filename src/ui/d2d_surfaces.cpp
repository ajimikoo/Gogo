#include "d2d_surfaces.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cwctype>

namespace gogo::ui {

namespace {

inline D2D1_COLOR_F to_d2d(core::Rgb c, float alpha = 1.0f) {
    return D2D1::ColorF(c.r / 255.0f, c.g / 255.0f, c.b / 255.0f, alpha);
}

inline D2D1_COLOR_F syscolor_d2d(int idx, float alpha = 1.0f) {
    const DWORD c = GetSysColor(idx);
    return D2D1::ColorF(GetRValue(c) / 255.0f, GetGValue(c) / 255.0f, GetBValue(c) / 255.0f, alpha);
}

inline std::wstring format_m_ss(uint32_t total_sec) {
    wchar_t buf[16]{};
    swprintf_s(buf, L"%u:%02u", total_sec / 60, total_sec % 60);
    return std::wstring(buf);
}

inline std::wstring format_remaining_mmss(uint32_t pos_sec, uint32_t dur_sec) {
    const uint32_t rem = (dur_sec > pos_sec) ? (dur_sec - pos_sec) : 0u;
    return L"\x2212" + format_m_ss(rem);
}

inline std::wstring format_hhmm(uint8_t hh, uint8_t mm) {
    wchar_t buf[16]{};
    swprintf_s(buf, L"%02u:%02u", hh, mm);
    return std::wstring(buf);
}

bool contains_ci(const std::wstring& hay, const wchar_t* needle) {
    std::wstring lh = hay;
    for (wchar_t& ch : lh) ch = static_cast<wchar_t>(std::towlower(ch));
    std::wstring ln = needle;
    for (wchar_t& ch : ln) ch = static_cast<wchar_t>(std::towlower(ch));
    return lh.find(ln) != std::wstring::npos;
}

core::Rgb active_music_or_mode_accent(const core::AppState& state) {
    if (state.active_mode == core::PanelMode::Music && state.media.has_value()) {
        return state.media->accent;
    }
    return core::mode_accent(state.active_mode);
}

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

void draw_procedural_cover(ID2D1DeviceContext* dc, float size_dip, uint32_t seed, core::Rgb accent) {
    D2D1_GRADIENT_STOP stops[3]{};
    if (seed % 2 == 1) {
        stops[0] = {0.0f, D2D1::ColorF(0.18f, 0.08f, 0.24f, 1.0f)};
        stops[1] = {0.52f, D2D1::ColorF(0.68f, 0.26f, 0.28f, 1.0f)};
        stops[2] = {1.0f, to_d2d(accent, 1.0f)};
    } else {
        stops[0] = {0.0f, D2D1::ColorF(0.05f, 0.14f, 0.30f, 1.0f)};
        stops[1] = {0.52f, D2D1::ColorF(0.11f, 0.42f, 0.62f, 1.0f)};
        stops[2] = {1.0f, to_d2d(accent, 1.0f)};
    }
    winrt::com_ptr<ID2D1GradientStopCollection> sc;
    winrt::check_hresult(dc->CreateGradientStopCollection(stops, 3, sc.put()));

    winrt::com_ptr<ID2D1LinearGradientBrush> bg;
    winrt::check_hresult(dc->CreateLinearGradientBrush(
        D2D1::LinearGradientBrushProperties(D2D1::Point2F(0.0f, 0.0f), D2D1::Point2F(0.0f, size_dip)),
        sc.get(),
        bg.put()));
    dc->FillRectangle(D2D1::RectF(0.0f, 0.0f, size_dip, size_dip), bg.get());

    winrt::com_ptr<ID2D1SolidColorBrush> moon;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 0.96f, 0.84f, 0.88f), moon.put()));
    dc->FillEllipse(
        D2D1::Ellipse(D2D1::Point2F(size_dip * 0.60f, size_dip * 0.48f), size_dip * 0.24f, size_dip * 0.24f),
        moon.get());

    winrt::com_ptr<ID2D1SolidColorBrush> wave;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0.08f, 0.06f, 0.14f, 0.68f), wave.put()));
    dc->FillEllipse(
        D2D1::Ellipse(D2D1::Point2F(size_dip * 0.35f, size_dip * 0.95f), size_dip * 0.82f, size_dip * 0.38f),
        wave.get());

    winrt::com_ptr<ID2D1SolidColorBrush> rim;
    winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.14f), rim.put()));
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
    bool wrap = false,
    float origin_x = 0.0f,
    float origin_y = 0.0f,
    DWRITE_PARAGRAPH_ALIGNMENT valign = DWRITE_PARAGRAPH_ALIGNMENT_CENTER) {
    winrt::com_ptr<IDWriteTextLayout> layout;
    winrt::check_hresult(dwrite->CreateTextLayout(
        text.c_str(),
        static_cast<UINT32>(text.size()),
        fmt,
        std::max(1.0f, w_dip),
        std::max(1.0f, h_dip),
        layout.put()));

    layout->SetTextAlignment(align);
    layout->SetParagraphAlignment(valign);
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
    dc->DrawTextLayout(D2D1::Point2F(origin_x, origin_y), layout.get(), brush.get(), D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
}

void draw_laguna_eyes(ID2D1DeviceContext* dc, float cx, float cy, float scale, bool high_contrast, D2D1_COLOR_F hc_fg) {
    const D2D1_GRADIENT_STOP colors[] = {
        {0.0f, high_contrast ? hc_fg : D2D1::ColorF(0x51 / 255.0f, 0xFC / 255.0f, 0xFF / 255.0f, 1.0f)},
        {1.0f, high_contrast ? hc_fg : to_d2d(core::LAGUNA_BLUE)},
    };
    winrt::com_ptr<ID2D1GradientStopCollection> stops;
    winrt::check_hresult(dc->CreateGradientStopCollection(colors, 2, stops.put()));
    winrt::com_ptr<ID2D1LinearGradientBrush> eyes;
    winrt::check_hresult(dc->CreateLinearGradientBrush(
        D2D1::LinearGradientBrushProperties(D2D1::Point2F(cx, cy - 4.5f * scale), D2D1::Point2F(cx, cy + 4.5f * scale)),
        stops.get(), eyes.put()));
    const float rx = 2.0f * scale;
    const float ry = 4.5f * scale;
    const float half_span = 5.0f * scale; // 4 DIP eye + 6 DIP inner gap => centers at +/-5 DIP
    for (float sign : {-1.0f, 1.0f}) {
        const float x = cx + sign * half_span;
        dc->FillRoundedRectangle(
            D2D1::RoundedRect(D2D1::RectF(x - rx, cy - ry, x + rx, cy + ry), rx, rx),
            eyes.get());
    }
}

void draw_speaker_glyph(ID2D1DeviceContext* dc, float s, D2D1_COLOR_F col, bool muted) {
    const float sc = s / 34.0f;
    winrt::com_ptr<ID2D1SolidColorBrush> br;
    winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
    winrt::com_ptr<ID2D1Factory> f;
    dc->GetFactory(f.put());
    winrt::com_ptr<ID2D1PathGeometry> body;
    winrt::check_hresult(f->CreatePathGeometry(body.put()));
    winrt::com_ptr<ID2D1GeometrySink> sink;
    winrt::check_hresult(body->Open(sink.put()));
    sink->BeginFigure(D2D1::Point2F(9.0f * sc, 14.0f * sc), D2D1_FIGURE_BEGIN_FILLED);
    sink->AddLine(D2D1::Point2F(13.2f * sc, 14.0f * sc));
    sink->AddLine(D2D1::Point2F(18.5f * sc, 9.5f * sc));
    sink->AddLine(D2D1::Point2F(18.5f * sc, 24.5f * sc));
    sink->AddLine(D2D1::Point2F(13.2f * sc, 20.0f * sc));
    sink->AddLine(D2D1::Point2F(9.0f * sc, 20.0f * sc));
    sink->EndFigure(D2D1_FIGURE_END_CLOSED);
    winrt::check_hresult(sink->Close());
    dc->FillGeometry(body.get(), br.get());
    if (muted) {
        dc->DrawLine(D2D1::Point2F(21.0f * sc, 13.5f * sc), D2D1::Point2F(26.5f * sc, 20.5f * sc), br.get(), 1.8f * sc);
        dc->DrawLine(D2D1::Point2F(26.5f * sc, 13.5f * sc), D2D1::Point2F(21.0f * sc, 20.5f * sc), br.get(), 1.8f * sc);
    } else {
        winrt::com_ptr<ID2D1PathGeometry> arc;
        winrt::check_hresult(f->CreatePathGeometry(arc.put()));
        winrt::com_ptr<ID2D1GeometrySink> as;
        winrt::check_hresult(arc->Open(as.put()));
        as->BeginFigure(D2D1::Point2F(21.2f * sc, 13.0f * sc), D2D1_FIGURE_BEGIN_HOLLOW);
        as->AddArc(D2D1::ArcSegment(D2D1::Point2F(21.2f * sc, 21.0f * sc), D2D1::SizeF(5.5f * sc, 5.5f * sc), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
        as->EndFigure(D2D1_FIGURE_END_OPEN);
        winrt::check_hresult(as->Close());
        dc->DrawGeometry(arc.get(), br.get(), 1.7f * sc);
    }
}

void draw_music_note_glyph(ID2D1DeviceContext* dc, float cx, float cy, float size, D2D1_COLOR_F col) {
    const float u = size / 24.0f;
    const float ox = cx - size * 0.5f;
    const float oy = cy - size * 0.5f;
    winrt::com_ptr<ID2D1SolidColorBrush> br;
    winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
    // Two noteheads + stems + angled top beam
    dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(ox + 7.2f * u, oy + 17.5f * u), 2.8f * u, 2.2f * u), br.get());
    dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(ox + 17.2f * u, oy + 15.5f * u), 2.8f * u, 2.2f * u), br.get());
    dc->DrawLine(D2D1::Point2F(ox + 9.4f * u, oy + 17.2f * u), D2D1::Point2F(ox + 9.4f * u, oy + 6.2f * u), br.get(), 2.0f * u);
    dc->DrawLine(D2D1::Point2F(ox + 19.4f * u, oy + 15.2f * u), D2D1::Point2F(ox + 19.4f * u, oy + 4.2f * u), br.get(), 2.0f * u);
    dc->DrawLine(D2D1::Point2F(ox + 9.0f * u, oy + 6.6f * u), D2D1::Point2F(ox + 19.8f * u, oy + 4.6f * u), br.get(), 2.8f * u);
}

void draw_headphones_glyph(ID2D1DeviceContext* dc, float cx, float cy, float size, D2D1_COLOR_F col) {
    const float u = size / 24.0f;
    const float ox = cx - size * 0.5f;
    const float oy = cy - size * 0.5f;
    winrt::com_ptr<ID2D1SolidColorBrush> br;
    winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
    winrt::com_ptr<ID2D1Factory> f;
    dc->GetFactory(f.put());
    winrt::com_ptr<ID2D1PathGeometry> arc;
    winrt::check_hresult(f->CreatePathGeometry(arc.put()));
    winrt::com_ptr<ID2D1GeometrySink> sink;
    winrt::check_hresult(arc->Open(sink.put()));
    sink->BeginFigure(D2D1::Point2F(ox + 4.2f * u, oy + 15.5f * u), D2D1_FIGURE_BEGIN_HOLLOW);
    sink->AddArc(D2D1::ArcSegment(
        D2D1::Point2F(ox + 19.8f * u, oy + 15.5f * u),
        D2D1::SizeF(7.8f * u, 8.2f * u),
        0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_LARGE));
    sink->EndFigure(D2D1_FIGURE_END_OPEN);
    winrt::check_hresult(sink->Close());
    dc->DrawGeometry(arc.get(), br.get(), 2.0f * u);
    dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(ox + 3.2f * u, oy + 12.5f * u, ox + 7.4f * u, oy + 20.0f * u), 2.0f * u, 2.0f * u), br.get());
    dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(ox + 16.6f * u, oy + 12.5f * u, ox + 20.8f * u, oy + 20.0f * u), 2.0f * u, 2.0f * u), br.get());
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
    make_fmt(20.0f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_title_lg_.put());
    make_fmt(13.0f, DWRITE_FONT_WEIGHT_REGULAR, fmt_sub_.put());
    make_fmt(12.0f, DWRITE_FONT_WEIGHT_MEDIUM, fmt_idle_clock_.put());
    make_fmt(11.0f, DWRITE_FONT_WEIGHT_MEDIUM, fmt_time_.put());
    make_fmt(13.0f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_tab_.put());
    make_fmt(13.5f, DWRITE_FONT_WEIGHT_SEMI_BOLD, fmt_lyric_active_.put());
    make_fmt(11.5f, DWRITE_FONT_WEIGHT_REGULAR, fmt_lyric_dim_.put());
    make_fmt(11.0f, DWRITE_FONT_WEIGHT_REGULAR, fmt_grid_sub_.put());

    winrt::check_hresult(dwrite_->CreateEllipsisTrimmingSign(fmt_title_.get(), ellipsis_.put()));
}

void D2DSurfaceFactory::recreate_device_resources(float dpi_scale, const core::AppState& state) {
    d3d_device_ = nullptr;
    d2d_device_ = nullptr;
    gfx_device_ = nullptr;
    res_ = SurfaceResources{};
    has_cover_cache_ = false;
    cached_exp_title_w_ = 0.0f;
    cached_exp_title_.clear();
    cached_exp_artist_.clear();
    cached_pos_sec_ = UINT32_MAX;
    cached_dur_sec_ = UINT32_MAX;
    cached_lyric_idx_ = -2;
    cached_lyric_w_ = 0.0f;
    cached_lyric_text_.clear();
    cached_lyric_prev_.clear();
    cached_lyric_next_.clear();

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
    rebuild_header_surfaces(state, dpi_scale);
    rebuild_grid_surfaces(state, dpi_scale);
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
    const float f = core::scale_factor(state.config.scale);

    res_.shadow_atlas = create_surface(80.0f, 80.0f, 1.0f);
    draw_to_surface(res_.shadow_atlas, 1.0f, [&](ID2D1DeviceContext* dc) {
        draw_ninegrid_shadow(dc);
    });

    res_.prev_icon = create_surface(36.0f, 36.0f, dpi_scale);
    draw_to_surface(res_.prev_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> fg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fg.put()));
        // Double left-pointing fast-rewind / prev triangles (matches Selat-05.html)
        winrt::com_ptr<ID2D1Factory> fac;
        dc->GetFactory(fac.put());
        auto draw_tri = [&](float tip_x) {
            winrt::com_ptr<ID2D1PathGeometry> tri;
            winrt::check_hresult(fac->CreatePathGeometry(tri.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(tri->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(tip_x, 18.0f), D2D1_FIGURE_BEGIN_FILLED);
            sink->AddLine(D2D1::Point2F(tip_x + 8.5f, 12.0f));
            sink->AddLine(D2D1::Point2F(tip_x + 8.5f, 24.0f));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->FillGeometry(tri.get(), fg.get());
        };
        draw_tri(9.0f);
        draw_tri(17.5f);
    });

    res_.next_icon = create_surface(36.0f, 36.0f, dpi_scale);
    draw_to_surface(res_.next_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> fg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, fg.put()));
        winrt::com_ptr<ID2D1Factory> fac;
        dc->GetFactory(fac.put());
        auto draw_tri = [&](float base_x) {
            winrt::com_ptr<ID2D1PathGeometry> tri;
            winrt::check_hresult(fac->CreatePathGeometry(tri.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(tri->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(base_x, 12.0f), D2D1_FIGURE_BEGIN_FILLED);
            sink->AddLine(D2D1::Point2F(base_x + 8.5f, 18.0f));
            sink->AddLine(D2D1::Point2F(base_x, 24.0f));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->FillGeometry(tri.get(), fg.get());
        };
        draw_tri(10.0f);
        draw_tri(18.5f);
    });

    const auto& str = core::ui_strings(state.config.language);
    const float card_w = (480.0f - 46.0f) * f;
    const float card_h = 136.0f * f;
    res_.no_media_prompt = create_surface(card_w, card_h, dpi_scale);
    draw_to_surface(res_.no_media_prompt, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), nullptr,
            str.no_media_prompt, card_w, card_h, DWRITE_TEXT_ALIGNMENT_CENTER, pal.sec, false, true);
    });

    auto draw_speaker = [&](bool muted) {
        auto s = create_surface(34.0f, 34.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_speaker_glyph(dc, 34.0f, muted ? to_d2d(core::WARNING_AMBER, 1.0f) : pal.fg, muted);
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
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            winrt::com_ptr<ID2D1PathGeometry> chev;
            winrt::check_hresult(fac->CreatePathGeometry(chev.put()));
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

    auto draw_lyric_btn = [&](bool active, core::Rgb accent) {
        auto s = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(18.0f, 18.0f), 16.0f, 16.0f), pill.get());
            }
            const D2D1_COLOR_F col = active ? to_d2d(accent, 1.0f) : pal.sec;
            winrt::com_ptr<ID2D1SolidColorBrush> br;
            winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
            // Speech-bubble with quote lines (matches Selat-05.html)
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            winrt::com_ptr<ID2D1PathGeometry> bubble;
            winrt::check_hresult(fac->CreatePathGeometry(bubble.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(bubble->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(10.5f, 10.0f), D2D1_FIGURE_BEGIN_HOLLOW);
            sink->AddLine(D2D1::Point2F(25.5f, 10.0f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(26.8f, 11.3f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(26.8f, 21.2f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(25.5f, 22.5f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(17.5f, 22.5f));
            sink->AddLine(D2D1::Point2F(13.2f, 26.2f));
            sink->AddLine(D2D1::Point2F(13.2f, 22.5f));
            sink->AddLine(D2D1::Point2F(10.5f, 22.5f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(9.2f, 21.2f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(9.2f, 11.3f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(10.5f, 10.0f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->EndFigure(D2D1_FIGURE_END_OPEN);
            winrt::check_hresult(sink->Close());
            dc->DrawGeometry(bubble.get(), br.get(), 1.65f);
            dc->DrawLine(D2D1::Point2F(13.2f, 14.5f), D2D1::Point2F(22.8f, 14.5f), br.get(), 1.65f);
            dc->DrawLine(D2D1::Point2F(13.2f, 18.3f), D2D1::Point2F(19.2f, 18.3f), br.get(), 1.65f);
        });
        return s;
    };
    const core::Rgb accent = active_music_or_mode_accent(state);
    res_.lyric_icon_off = draw_lyric_btn(false, accent);
    res_.lyric_icon_on = draw_lyric_btn(true, accent);

    auto draw_vol_btn = [&](bool active, core::Rgb acc) {
        auto s = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(18.0f, 18.0f), 16.0f, 16.0f), pill.get());
            }
            const D2D1_COLOR_F col = state.device.muted
                ? to_d2d(core::WARNING_AMBER, 1.0f)
                : (active ? to_d2d(acc, 1.0f) : pal.fg);
            draw_speaker_glyph(dc, 36.0f, col, state.device.muted);
        });
        return s;
    };
    res_.music_vol_icon_off = draw_vol_btn(false, accent);
    res_.music_vol_icon_on = draw_vol_btn(true, accent);
}

void D2DSurfaceFactory::rebuild_header_surfaces(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const float f = core::scale_factor(state.config.scale);
    const core::Rgb accent = active_music_or_mode_accent(state);

    const float pill_w = 118.0f * f;
    const float pill_h = 28.0f * f;
    res_.header_mode_pill = create_surface(pill_w, pill_h, dpi_scale);
    draw_to_surface(res_.header_mode_pill, dpi_scale, [&](ID2D1DeviceContext* dc) {
        const D2D1_COLOR_F pill_col = state.high_contrast
            ? pal.ctrl
            : (state.mode_grid_open
                ? D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.11f)
                : D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.065f));
        winrt::com_ptr<ID2D1SolidColorBrush> bg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pill_col, bg.put()));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.0f, 0.0f, pill_w, pill_h), pill_h * 0.5f, pill_h * 0.5f), bg.get());
        if (!state.high_contrast) {
            winrt::com_ptr<ID2D1SolidColorBrush> rim;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.09f), rim.put()));
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.5f, 0.5f, pill_w - 0.5f, pill_h - 0.5f), pill_h * 0.5f, pill_h * 0.5f), rim.get(), 1.0f);
        }

        if (state.mode_grid_open) {
            winrt::com_ptr<ID2D1SolidColorBrush> chev_br;
            winrt::check_hresult(dc->CreateSolidColorBrush(to_d2d(accent, 1.0f), chev_br.put()));
            const float cy = pill_h * 0.5f;
            const float cx = 14.0f * f;
            dc->DrawLine(D2D1::Point2F(cx + 3.0f * f, cy - 4.0f * f), D2D1::Point2F(cx - 1.5f * f, cy), chev_br.get(), 1.7f * f);
            dc->DrawLine(D2D1::Point2F(cx - 1.5f * f, cy), D2D1::Point2F(cx + 3.0f * f, cy + 4.0f * f), chev_br.get(), 1.7f * f);

            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                str.all_modes_title, pill_w - 28.0f * f, pill_h,
                DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg, false, false, 24.0f * f, 0.0f);
        } else {
            // 4-square grid icon tinted with active mode accent
            winrt::com_ptr<ID2D1SolidColorBrush> gbr;
            winrt::check_hresult(dc->CreateSolidColorBrush(to_d2d(accent, 1.0f), gbr.put()));
            const float gx = 11.0f * f;
            const float gy = pill_h * 0.5f - 5.5f * f;
            const float sq = 4.5f * f;
            const float gap = 2.0f * f;
            for (int r = 0; r < 2; ++r) {
                for (int c = 0; c < 2; ++c) {
                    const float rx = gx + c * (sq + gap);
                    const float ry = gy + r * (sq + gap);
                    dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(rx, ry, rx + sq, ry + sq), 1.1f * f, 1.1f * f), gbr.get(), 1.35f * f);
                }
            }
            const wchar_t* mode_lbl = str.mode_names[static_cast<size_t>(state.active_mode)];
            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                mode_lbl, pill_w - 46.0f * f, pill_h,
                DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg, false, false, 28.0f * f, 0.0f);

            // Subtle down chevron
            winrt::com_ptr<ID2D1SolidColorBrush> sec_br;
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.sec, sec_br.put()));
            const float vx = pill_w - 16.0f * f;
            const float vy = pill_h * 0.5f;
            dc->DrawLine(D2D1::Point2F(vx - 3.2f * f, vy - 1.5f * f), D2D1::Point2F(vx, vy + 2.0f * f), sec_br.get(), 1.4f * f);
            dc->DrawLine(D2D1::Point2F(vx, vy + 2.0f * f), D2D1::Point2F(vx + 3.2f * f, vy - 1.5f * f), sec_br.get(), 1.4f * f);
        }
    });

    res_.header_eyes = create_surface(24.0f * f, 22.0f * f, dpi_scale);
    draw_to_surface(res_.header_eyes, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_laguna_eyes(dc, 12.0f * f, 11.0f * f, f, state.high_contrast, pal.fg);
    });

    const std::wstring clk = !state.clock_text.empty()
        ? state.clock_text
        : format_hhmm(state.clock_hour, state.clock_minute);
    res_.header_clock = create_surface(46.0f * f, 18.0f * f, dpi_scale);
    draw_to_surface(res_.header_clock, dpi_scale, [&](ID2D1DeviceContext* dc) {
        draw_text_block(dc, dwrite_.get(), fmt_idle_clock_.get(), nullptr,
            clk, 46.0f * f, 18.0f * f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.sec, true);
    });

    auto draw_pin = [&](bool lit) {
        auto s = create_surface(28.0f, 28.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (lit) {
                winrt::com_ptr<ID2D1SolidColorBrush> bg;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, bg.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(14.0f, 14.0f), 13.0f, 13.0f), bg.get());
            }
            winrt::com_ptr<ID2D1SolidColorBrush> br;
            winrt::check_hresult(dc->CreateSolidColorBrush(lit ? pal.fg : pal.sec, br.put()));
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            winrt::com_ptr<ID2D1PathGeometry> pin;
            winrt::check_hresult(fac->CreatePathGeometry(pin.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(pin->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(10.5f, 7.5f), D2D1_FIGURE_BEGIN_HOLLOW);
            sink->AddLine(D2D1::Point2F(17.5f, 7.5f));
            sink->AddLine(D2D1::Point2F(16.6f, 13.0f));
            sink->AddLine(D2D1::Point2F(19.5f, 16.0f));
            sink->AddLine(D2D1::Point2F(8.5f, 16.0f));
            sink->AddLine(D2D1::Point2F(11.4f, 13.0f));
            sink->AddLine(D2D1::Point2F(10.5f, 7.5f));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->DrawGeometry(pin.get(), br.get(), 1.45f);
            dc->DrawLine(D2D1::Point2F(14.0f, 16.0f), D2D1::Point2F(14.0f, 21.5f), br.get(), 1.55f);
        });
        return s;
    };
    res_.header_pin_off = draw_pin(false);
    res_.header_pin_on = draw_pin(true);

    res_.header_settings_icon = create_surface(28.0f, 28.0f, dpi_scale);
    draw_to_surface(res_.header_settings_icon, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> br;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.sec, br.put()));
        dc->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(14.0f, 14.0f), 2.8f, 2.8f), br.get(), 1.5f);
        dc->DrawEllipse(D2D1::Ellipse(D2D1::Point2F(14.0f, 14.0f), 6.2f, 6.2f), br.get(), 1.5f);
        for (int i = 0; i < 6; ++i) {
            const float a = static_cast<float>(i) * (3.14159265f / 3.0f);
            dc->DrawLine(
                D2D1::Point2F(14.0f + 6.4f * std::cos(a), 14.0f + 6.4f * std::sin(a)),
                D2D1::Point2F(14.0f + 8.4f * std::cos(a), 14.0f + 8.4f * std::sin(a)),
                br.get(), 1.8f);
        }
    });
}

void D2DSurfaceFactory::rebuild_grid_surfaces(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const float f = core::scale_factor(state.config.scale);
    const bool lyrics_open = state.config.lyrics_enabled && state.media.has_value();
    const auto grid_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale,
        lyrics_open, state.active_tab, state.media.has_value(), true);

    const auto modes = core::available_modes();
    for (size_t i = 0; i < core::MODE_COUNT; ++i) {
        res_.grid_tiles[i] = nullptr;
    }

    for (size_t idx = 0; idx < modes.size() && idx < core::MODE_COUNT; ++idx) {
        const core::PanelMode m = modes[idx];
        const auto& cell = grid_g.grid_cells[idx];
        const float cw = cell.width;
        const float ch = cell.height;
        const bool is_selected = (m == state.active_mode);
        const bool is_focused = state.grid_keyboard_focus && (static_cast<int>(idx) == state.grid_focus_idx);

        res_.grid_tiles[idx] = create_surface(cw, ch, dpi_scale);
        draw_to_surface(res_.grid_tiles[idx], dpi_scale, [&](ID2D1DeviceContext* dc) {
            const core::Rgb acc = core::mode_accent(m);
            if (is_selected) {
                winrt::com_ptr<ID2D1SolidColorBrush> bg;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, bg.put()));
                dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.0f, 0.0f, cw, ch), 19.0f * f, 19.0f * f), bg.get());
                winrt::com_ptr<ID2D1SolidColorBrush> rim;
                winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.14f), rim.put()));
                dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.5f, 0.5f, cw - 0.5f, ch - 0.5f), 19.0f * f, 19.0f * f), rim.get(), 1.0f);
            }
            if (is_focused) {
                winrt::com_ptr<ID2D1SolidColorBrush> fbr;
                winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0x39 / 255.0f, 0xBC / 255.0f, 1.0f, 0.92f), fbr.put()));
                dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(1.0f, 1.0f, cw - 1.0f, ch - 1.0f), 18.0f * f, 18.0f * f), fbr.get(), 1.8f);
            }

            if (is_selected) {
                // Active mode checkmark top-right (non-color indicator in addition to fill)
                winrt::com_ptr<ID2D1SolidColorBrush> chk;
                winrt::check_hresult(dc->CreateSolidColorBrush(to_d2d(acc, 1.0f), chk.put()));
                const float x0 = cw - 18.0f * f;
                const float y0 = 13.0f * f;
                dc->DrawLine(D2D1::Point2F(x0, y0 + 2.5f * f), D2D1::Point2F(x0 + 3.0f * f, y0 + 5.5f * f), chk.get(), 2.0f * f);
                dc->DrawLine(D2D1::Point2F(x0 + 3.0f * f, y0 + 5.5f * f), D2D1::Point2F(x0 + 8.5f * f, y0), chk.get(), 2.0f * f);
            }

            // 36x36 rounded-10 gradient badge
            const float gs = 36.0f * f;
            const float gx = (cw - gs) * 0.5f;
            const float gy = 10.0f * f;
            const D2D1_GRADIENT_STOP stops[2] = {
                {0.0f, to_d2d(acc, 1.0f)},
                {1.0f, (m == core::PanelMode::Music) ? D2D1::ColorF(0xFA / 255.0f, 0x21 / 255.0f, 0x49 / 255.0f, 1.0f)
                                                     : D2D1::ColorF(0x00 / 255.0f, 0xA7 / 255.0f, 0x76 / 255.0f, 1.0f)},
            };
            winrt::com_ptr<ID2D1GradientStopCollection> sc;
            winrt::check_hresult(dc->CreateGradientStopCollection(stops, 2, sc.put()));
            winrt::com_ptr<ID2D1LinearGradientBrush> gbr;
            winrt::check_hresult(dc->CreateLinearGradientBrush(
                D2D1::LinearGradientBrushProperties(D2D1::Point2F(gx, gy), D2D1::Point2F(gx + gs * 0.4f, gy + gs)),
                sc.get(), gbr.put()));
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(gx, gy, gx + gs, gy + gs), 10.0f * f, 10.0f * f), gbr.get());
            winrt::com_ptr<ID2D1SolidColorBrush> spec;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 0.25f), spec.put()));
            dc->DrawRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(gx + 0.5f, gy + 0.5f, gx + gs - 0.5f, gy + gs - 0.5f), 9.5f * f, 9.5f * f), spec.get(), 1.0f);

            if (m == core::PanelMode::Music) {
                draw_music_note_glyph(dc, gx + gs * 0.5f, gy + gs * 0.5f, 20.0f * f, D2D1::ColorF(1.0f, 1.0f, 1.0f, 1.0f));
            } else {
                draw_headphones_glyph(dc, gx + gs * 0.5f, gy + gs * 0.5f, 20.0f * f, D2D1::ColorF(1.0f, 1.0f, 1.0f, 1.0f));
            }

            const wchar_t* title = str.mode_names[static_cast<size_t>(m)];
            draw_text_block(dc, dwrite_.get(), fmt_tab_.get(), ellipsis_.get(),
                title, cw - 12.0f * f, 17.0f * f, DWRITE_TEXT_ALIGNMENT_CENTER, pal.fg,
                false, false, 6.0f * f, gy + gs + 4.0f * f, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            std::wstring summary;
            if (m == core::PanelMode::Music) {
                summary = state.media.has_value() ? state.media->title : std::wstring(str.mode_no_media_short);
            } else {
                if (state.device.audio_available) {
                    summary = state.device.muted
                        ? std::wstring(str.device_muted)
                        : (std::to_wstring(state.device.volume_pct) + L"%");
                } else if (state.config.show_battery && state.device.has_battery) {
                    summary = std::to_wstring(state.device.battery_pct) + L"%";
                } else {
                    summary = str.mode_audio_short;
                }
            }
            draw_text_block(dc, dwrite_.get(), fmt_grid_sub_.get(), ellipsis_.get(),
                summary, cw - 12.0f * f, 14.0f * f, DWRITE_TEXT_ALIGNMENT_CENTER, pal.sec,
                true, false, 6.0f * f, gy + gs + 21.0f * f, DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        });
    }
}

void D2DSurfaceFactory::update_idle_status(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    if (!res_.idle_clock) {
        res_.idle_clock = create_surface(108.0f, 22.0f, dpi_scale);
    }
    if (state.config.show_mascot) {
        draw_to_surface(res_.idle_clock, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_laguna_eyes(dc, 54.0f, 11.0f, core::scale_factor(state.config.scale), state.high_contrast, pal.fg);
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
        has_cover_cache_ = false;
        res_.app_badge = nullptr;
        res_.music_glow = nullptr;
        return;
    }
    const auto& track = *state.media;
    const auto pal = resolve_theme_palette(state.high_contrast);
    const float f = core::scale_factor(state.config.scale);
    const bool lyrics_open = state.config.lyrics_enabled && state.media.has_value();
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);

    const auto compact_g = core::compute_geometry(
        state.config.shape, core::VisualState::CompactMusic, state.config.scale, core::WorkAreaDip{}, dpi_scale);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale,
        lyrics_open, core::PanelTab::Music, true, false, multi_sess);

    // Subtle internal radial accent glow behind artwork (Selat-05.html .page.p0)
    const float gw = std::max(120.0f, exp_g.music_glow_rect.width);
    const float gh = std::max(120.0f, exp_g.music_glow_rect.height);
    res_.music_glow = create_surface(gw, gh, dpi_scale);
    draw_to_surface(res_.music_glow, dpi_scale, [&](ID2D1DeviceContext* dc) {
        if (state.high_contrast) return;
        const D2D1_GRADIENT_STOP stops[2] = {
            {0.0f, to_d2d(track.accent, 0.17f)},
            {1.0f, to_d2d(track.accent, 0.0f)},
        };
        winrt::com_ptr<ID2D1GradientStopCollection> sc;
        winrt::check_hresult(dc->CreateGradientStopCollection(stops, 2, sc.put()));
        winrt::com_ptr<ID2D1RadialGradientBrush> rbr;
        const float cx = (exp_g.cover_x - exp_g.local_body.x) + exp_g.cover_size * 0.5f;
        const float cy = (exp_g.cover_y - exp_g.local_body.y) + exp_g.cover_size * 0.5f;
        winrt::check_hresult(dc->CreateRadialGradientBrush(
            D2D1::RadialGradientBrushProperties(D2D1::Point2F(cx, cy), D2D1::Point2F(0.0f, 0.0f), 190.0f * f, 150.0f * f),
            sc.get(), rbr.put()));
        dc->FillRectangle(D2D1::RectF(0.0f, 0.0f, gw, gh), rbr.get());
    });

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

    // Source App Badge at bottom-right corner of artwork (S05-04)
    const float bs = exp_g.badge_rect.width;
    res_.app_badge = create_surface(bs, bs, dpi_scale);
    draw_to_surface(res_.app_badge, dpi_scale, [&](ID2D1DeviceContext* dc) {
        const float u = bs / 23.0f;
        const bool is_spotify = contains_ci(track.source_app, L"spotify");
        const bool is_video = contains_ci(track.source_app, L"youtube") ||
            contains_ci(track.source_app, L"chrome") ||
            contains_ci(track.source_app, L"edge") ||
            contains_ci(track.source_app, L"firefox") ||
            contains_ci(track.source_app, L"brave") ||
            contains_ci(track.source_app, L"opera");

        winrt::com_ptr<ID2D1SolidColorBrush> ring;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.bg, ring.put()));

        if (is_spotify) {
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(11.5f * u, 11.5f * u), 11.2f * u, 11.2f * u), ring.get());
            winrt::com_ptr<ID2D1SolidColorBrush> green;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0x25 / 255.0f, 0xDF / 255.0f, 0x71 / 255.0f, 1.0f), green.put()));
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(11.5f * u, 11.5f * u), 9.6f * u, 9.6f * u), green.get());
            winrt::com_ptr<ID2D1SolidColorBrush> dark;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0.02f, 0.04f, 0.03f, 1.0f), dark.put()));
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            for (int k = 0; k < 3; ++k) {
                const float y = (8.2f + k * 3.4f) * u;
                const float dx = (6.2f - k * 0.8f) * u;
                winrt::com_ptr<ID2D1PathGeometry> arc;
                winrt::check_hresult(fac->CreatePathGeometry(arc.put()));
                winrt::com_ptr<ID2D1GeometrySink> sink;
                winrt::check_hresult(arc->Open(sink.put()));
                sink->BeginFigure(D2D1::Point2F(11.5f * u - dx, y), D2D1_FIGURE_BEGIN_HOLLOW);
                sink->AddQuadraticBezier(D2D1::QuadraticBezierSegment(
                    D2D1::Point2F(11.5f * u, y - 2.2f * u),
                    D2D1::Point2F(11.5f * u + dx, y + 0.5f * u)));
                sink->EndFigure(D2D1_FIGURE_END_OPEN);
                winrt::check_hresult(sink->Close());
                dc->DrawGeometry(arc.get(), dark.get(), (1.9f - k * 0.25f) * u);
            }
        } else if (is_video) {
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.3f * u, 0.3f * u, 22.7f * u, 22.7f * u), 7.5f * u, 7.5f * u), ring.get());
            winrt::com_ptr<ID2D1SolidColorBrush> red;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 0x37 / 255.0f, 0x49 / 255.0f, 1.0f), red.put()));
            dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(1.8f * u, 1.8f * u, 21.2f * u, 21.2f * u), 6.2f * u, 6.2f * u), red.get());
            winrt::com_ptr<ID2D1SolidColorBrush> wh;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(1.0f, 1.0f, 1.0f, 1.0f), wh.put()));
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            winrt::com_ptr<ID2D1PathGeometry> tri;
            winrt::check_hresult(fac->CreatePathGeometry(tri.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(tri->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(8.6f * u, 7.0f * u), D2D1_FIGURE_BEGIN_FILLED);
            sink->AddLine(D2D1::Point2F(16.6f * u, 11.5f * u));
            sink->AddLine(D2D1::Point2F(8.6f * u, 16.0f * u));
            sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            winrt::check_hresult(sink->Close());
            dc->FillGeometry(tri.get(), wh.get());
        } else {
            // Generic media badge fallback (S05-04)
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(11.5f * u, 11.5f * u), 11.2f * u, 11.2f * u), ring.get());
            winrt::com_ptr<ID2D1SolidColorBrush> bg;
            winrt::check_hresult(dc->CreateSolidColorBrush(D2D1::ColorF(0x28 / 255.0f, 0x2C / 255.0f, 0x3D / 255.0f, 1.0f), bg.put()));
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(11.5f * u, 11.5f * u), 9.6f * u, 9.6f * u), bg.get());
            draw_music_note_glyph(dc, 11.5f * u, 11.5f * u, 12.0f * u, D2D1::ColorF(1.0f, 1.0f, 1.0f, 1.0f));
        }
    });

    const bool same_text = res_.title_compact && res_.title_expanded && res_.artist_line &&
        std::abs(cached_exp_title_w_ - exp_g.title_w) < 0.5f &&
        cached_exp_title_ == track.title &&
        cached_exp_artist_ == track.artist &&
        cached_exp_text_hc_ == state.high_contrast;
    if (!same_text) {
        if (!res_.title_compact || cached_exp_title_ != track.title || cached_exp_text_hc_ != state.high_contrast) {
            res_.title_compact = create_surface(compact_g.title_w, compact_g.title_h, dpi_scale);
            draw_to_surface(res_.title_compact, dpi_scale, [&](ID2D1DeviceContext* dc) {
                draw_text_block(dc, dwrite_.get(), fmt_title_.get(), ellipsis_.get(),
                    track.title, compact_g.title_w, compact_g.title_h, DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg);
            });
        }

        res_.title_expanded = create_surface(exp_g.title_w, exp_g.title_h, dpi_scale);
        draw_to_surface(res_.title_expanded, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_title_lg_.get(), ellipsis_.get(),
                track.title, exp_g.title_w, exp_g.title_h, DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg);
        });

        const float artist_w = std::max(60.0f, exp_g.title_w);
        res_.artist_line = create_surface(artist_w, 18.0f * f, dpi_scale);
        draw_to_surface(res_.artist_line, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), ellipsis_.get(),
                track.artist, artist_w, 18.0f * f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec);
        });

        cached_exp_title_w_ = exp_g.title_w;
        cached_exp_title_ = track.title;
        cached_exp_artist_ = track.artist;
        cached_exp_text_hc_ = state.high_contrast;
    }

    // Solid white circular Play / Pause button (41x41 DIP, dark #080810 icon matching Selat-05.html)
    auto draw_circle_btn = [&](bool is_pause) {
        auto surf = create_surface(41.0f, 41.0f, dpi_scale);
        draw_to_surface(surf, dpi_scale, [&](ID2D1DeviceContext* dc) {
            winrt::com_ptr<ID2D1SolidColorBrush> circle;
            winrt::check_hresult(dc->CreateSolidColorBrush(pal.fg, circle.put()));
            dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(20.5f, 20.5f), 20.0f, 20.0f), circle.get());

            const D2D1_COLOR_F glyph_col = state.high_contrast
                ? pal.bg
                : D2D1::ColorF(0x08 / 255.0f, 0x08 / 255.0f, 0x10 / 255.0f, 1.0f);
            winrt::com_ptr<ID2D1SolidColorBrush> glyph;
            winrt::check_hresult(dc->CreateSolidColorBrush(glyph_col, glyph.put()));
            if (is_pause) {
                dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(14.0f, 12.5f, 18.2f, 28.5f), 1.4f, 1.4f), glyph.get());
                dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(22.8f, 12.5f, 27.0f, 28.5f), 1.4f, 1.4f), glyph.get());
            } else {
                winrt::com_ptr<ID2D1Factory> fac;
                dc->GetFactory(fac.put());
                winrt::com_ptr<ID2D1PathGeometry> tri;
                winrt::check_hresult(fac->CreatePathGeometry(tri.put()));
                winrt::com_ptr<ID2D1GeometrySink> sink;
                winrt::check_hresult(tri->Open(sink.put()));
                sink->BeginFigure(D2D1::Point2F(15.5f, 12.0f), D2D1_FIGURE_BEGIN_FILLED);
                sink->AddLine(D2D1::Point2F(28.5f, 20.5f));
                sink->AddLine(D2D1::Point2F(15.5f, 29.0f));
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

    // Refresh accent-tinted Lyrics & Volume buttons to match current track accent
    auto draw_accent_lyric = [&](bool active) {
        auto s = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(18.0f, 18.0f), 16.0f, 16.0f), pill.get());
            }
            const D2D1_COLOR_F col = active ? to_d2d(track.accent, 1.0f) : pal.sec;
            winrt::com_ptr<ID2D1SolidColorBrush> br;
            winrt::check_hresult(dc->CreateSolidColorBrush(col, br.put()));
            winrt::com_ptr<ID2D1Factory> fac;
            dc->GetFactory(fac.put());
            winrt::com_ptr<ID2D1PathGeometry> bubble;
            winrt::check_hresult(fac->CreatePathGeometry(bubble.put()));
            winrt::com_ptr<ID2D1GeometrySink> sink;
            winrt::check_hresult(bubble->Open(sink.put()));
            sink->BeginFigure(D2D1::Point2F(10.5f, 10.0f), D2D1_FIGURE_BEGIN_HOLLOW);
            sink->AddLine(D2D1::Point2F(25.5f, 10.0f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(26.8f, 11.3f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(26.8f, 21.2f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(25.5f, 22.5f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(17.5f, 22.5f));
            sink->AddLine(D2D1::Point2F(13.2f, 26.2f));
            sink->AddLine(D2D1::Point2F(13.2f, 22.5f));
            sink->AddLine(D2D1::Point2F(10.5f, 22.5f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(9.2f, 21.2f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->AddLine(D2D1::Point2F(9.2f, 11.3f));
            sink->AddArc(D2D1::ArcSegment(D2D1::Point2F(10.5f, 10.0f), D2D1::SizeF(1.3f, 1.3f), 0.0f, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL));
            sink->EndFigure(D2D1_FIGURE_END_OPEN);
            winrt::check_hresult(sink->Close());
            dc->DrawGeometry(bubble.get(), br.get(), 1.65f);
            dc->DrawLine(D2D1::Point2F(13.2f, 14.5f), D2D1::Point2F(22.8f, 14.5f), br.get(), 1.65f);
            dc->DrawLine(D2D1::Point2F(13.2f, 18.3f), D2D1::Point2F(19.2f, 18.3f), br.get(), 1.65f);
        });
        return s;
    };
    res_.lyric_icon_off = draw_accent_lyric(false);
    res_.lyric_icon_on = draw_accent_lyric(true);

    auto draw_accent_vol = [&](bool active) {
        auto s = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(18.0f, 18.0f), 16.0f, 16.0f), pill.get());
            }
            const D2D1_COLOR_F col = state.device.muted
                ? to_d2d(core::WARNING_AMBER, 1.0f)
                : (active ? to_d2d(track.accent, 1.0f) : pal.fg);
            draw_speaker_glyph(dc, 36.0f, col, state.device.muted);
        });
        return s;
    };
    res_.music_vol_icon_off = draw_accent_vol(false);
    res_.music_vol_icon_on = draw_accent_vol(true);

    cached_pos_sec_ = UINT32_MAX;
    cached_dur_sec_ = UINT32_MAX;
    update_time_labels(track.position_sec, track.duration_sec, dpi_scale, state.high_contrast);
}

void D2DSurfaceFactory::rebuild_device_surfaces(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const float f = core::scale_factor(state.config.scale);
    const auto g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale, false, core::PanelTab::Device, false);
    const float card_w = g.local_body.width - 46.0f * f;
    const float card_h = 136.0f * f;

    res_.device_info = create_surface(card_w, card_h, dpi_scale);
    draw_to_surface(res_.device_info, dpi_scale, [&](ID2D1DeviceContext* dc) {
        winrt::com_ptr<ID2D1SolidColorBrush> card_bg;
        winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, card_bg.put()));
        dc->FillRoundedRectangle(D2D1::RoundedRect(D2D1::RectF(0.0f, 0.0f, card_w, card_h), 19.0f * f, 19.0f * f), card_bg.get());

        const auto& dev = state.device;
        std::wstring vol_pct_txt = dev.audio_available
            ? (dev.muted ? std::wstring(str.device_muted) : (std::to_wstring(dev.volume_pct) + L"%"))
            : std::wstring(str.device_unavailable);

        draw_text_block(dc, dwrite_.get(), fmt_time_.get(), ellipsis_.get(),
            vol_pct_txt, 54.0f * f, 20.0f * f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.fg,
            true, false, card_w - 66.0f * f, 98.0f * f);

        std::wstring line1 = dev.output_name.empty() ? std::wstring(str.device_volume) : dev.output_name;
        draw_text_block(dc, dwrite_.get(), fmt_title_.get(), ellipsis_.get(),
            line1, card_w - 32.0f * f, 24.0f * f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.fg,
            false, false, 16.0f * f, 16.0f * f);

        std::wstring line2;
        if (state.config.show_battery && dev.has_battery) {
            line2 = std::wstring(str.device_battery) + L": " + std::to_wstring(dev.battery_pct) + L"%";
            if (dev.charging) line2 += L" \x00B7 " + std::wstring(str.device_charging);
        }
        if (dev.brightness_supported) {
            if (!line2.empty()) line2 += L"   \x00B7   ";
            line2 += std::wstring(str.device_brightness) + L": " + std::to_wstring(dev.brightness_pct) + L"%";
        }
        if (!line2.empty()) {
            draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), ellipsis_.get(),
                line2, card_w - 32.0f * f, 20.0f * f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec,
                true, false, 16.0f * f, 44.0f * f);
        }
    });

    const core::Rgb accent = active_music_or_mode_accent(state);
    auto draw_accent_vol = [&](bool active) {
        auto s = create_surface(36.0f, 36.0f, dpi_scale);
        draw_to_surface(s, dpi_scale, [&](ID2D1DeviceContext* dc) {
            if (active) {
                winrt::com_ptr<ID2D1SolidColorBrush> pill;
                winrt::check_hresult(dc->CreateSolidColorBrush(pal.ctrl, pill.put()));
                dc->FillEllipse(D2D1::Ellipse(D2D1::Point2F(18.0f, 18.0f), 16.0f, 16.0f), pill.get());
            }
            const D2D1_COLOR_F col = state.device.muted
                ? to_d2d(core::WARNING_AMBER, 1.0f)
                : (active ? to_d2d(accent, 1.0f) : pal.fg);
            draw_speaker_glyph(dc, 36.0f, col, state.device.muted);
        });
        return s;
    };
    res_.music_vol_icon_off = draw_accent_vol(false);
    res_.music_vol_icon_on = draw_accent_vol(true);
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
                format_m_ss(position_sec), 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_LEADING, pal.sec, true);
        });
    }

    if (!res_.time_duration || cached_pos_sec_ != position_sec || cached_dur_sec_ != duration_sec || hc_changed) {
        if (!res_.time_duration) {
            res_.time_duration = create_surface(42.0f, 16.0f, dpi_scale);
        }
        draw_to_surface(res_.time_duration, dpi_scale, [&](ID2D1DeviceContext* dc) {
            draw_text_block(dc, dwrite_.get(), fmt_time_.get(), nullptr,
                format_remaining_mmss(position_sec, duration_sec), 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.sec, true);
        });
    }
    cached_pos_sec_ = position_sec;
    cached_dur_sec_ = duration_sec;
    cached_time_hc_ = high_contrast;
}

bool D2DSurfaceFactory::update_lyric_surface(const core::AppState& state, float dpi_scale) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& str = core::ui_strings(state.config.language);
    const float f = core::scale_factor(state.config.scale);
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, core::WorkAreaDip{}, dpi_scale,
        true, core::PanelTab::Music, true, false, multi_sess);
    const float lw = std::max(80.0f, exp_g.lyric_rect.width);
    const float lh = std::max(40.0f, exp_g.lyric_rect.height);

    std::wstring prev_line;
    std::wstring active_line;
    std::wstring next_line;
    D2D1_COLOR_F active_col = pal.sec;
    bool has_three_lines = false;

    if (state.config.lyrics_enabled && state.media.has_value()) {
        if (state.lyrics.status == core::LyricsStatus::Loading) {
            active_line = str.lyrics_loading;
        } else if (state.lyrics.status == core::LyricsStatus::LocalOnly) {
            active_line = str.lyrics_local_only;
        } else if (state.lyrics.status == core::LyricsStatus::Offline) {
            active_line = str.lyrics_offline;
        } else if (state.lyrics.status == core::LyricsStatus::NotFound) {
            active_line = str.lyrics_not_found;
        } else if (!state.lyrics.lines.empty()) {
            const int n = static_cast<int>(state.lyrics.lines.size());
            const int idx = std::clamp(state.active_lyric_idx, 0, n - 1);
            active_line = state.lyrics.lines[static_cast<size_t>(idx)].text;
            if (state.active_lyric_idx >= 0) {
                active_col = pal.fg;
            }
            if (state.lyrics.status == core::LyricsStatus::Synced || state.lyrics.status == core::LyricsStatus::Simulated) {
                has_three_lines = true;
                if (idx > 0) {
                    prev_line = state.lyrics.lines[static_cast<size_t>(idx - 1)].text;
                }
                if (idx + 1 < n) {
                    next_line = state.lyrics.lines[static_cast<size_t>(idx + 1)].text;
                }
            }
        }
    }

    const bool unchanged = res_.lyric_line &&
        std::abs(cached_lyric_w_ - lw) < 0.1f &&
        cached_lyric_text_ == active_line &&
        cached_lyric_prev_ == prev_line &&
        cached_lyric_next_ == next_line &&
        cached_lyric_idx_ == state.active_lyric_idx &&
        cached_lyric_status_ == state.lyrics.status &&
        cached_lyric_enabled_ == state.config.lyrics_enabled &&
        cached_lyric_hc_ == state.high_contrast;
    if (unchanged) {
        return false;
    }

    const bool line_changed = (cached_lyric_text_ != active_line || cached_lyric_idx_ != state.active_lyric_idx) &&
        state.config.lyrics_enabled && !active_line.empty();

    if (!res_.lyric_line || std::abs(cached_lyric_w_ - lw) >= 0.1f) {
        res_.lyric_line = create_surface(lw, lh, dpi_scale);
    }

    draw_to_surface(res_.lyric_line, dpi_scale, [&](ID2D1DeviceContext* dc) {
        if (active_line.empty()) return;
        const D2D1_COLOR_F dim_col = D2D1::ColorF(pal.sec.r, pal.sec.g, pal.sec.b, pal.sec.a * 0.72f);
        if (has_three_lines) {
            const float row_dim_h = 17.0f * f;
            const float row_act_h = 22.0f * f;
            const float total_h = row_dim_h * 2.0f + row_act_h + 8.0f * f;
            const float y0 = std::max(0.0f, (lh - total_h) * 0.5f);
            if (!prev_line.empty()) {
                draw_text_block(dc, dwrite_.get(), fmt_lyric_dim_.get(), ellipsis_.get(),
                    prev_line, lw, row_dim_h, DWRITE_TEXT_ALIGNMENT_LEADING, dim_col,
                    false, false, 0.0f, y0);
            }
            draw_text_block(dc, dwrite_.get(), fmt_lyric_active_.get(), ellipsis_.get(),
                active_line, lw, row_act_h, DWRITE_TEXT_ALIGNMENT_LEADING, active_col,
                false, false, 0.0f, y0 + row_dim_h + 4.0f * f);
            if (!next_line.empty()) {
                draw_text_block(dc, dwrite_.get(), fmt_lyric_dim_.get(), ellipsis_.get(),
                    next_line, lw, row_dim_h, DWRITE_TEXT_ALIGNMENT_LEADING, dim_col,
                    false, false, 0.0f, y0 + row_dim_h + row_act_h + 8.0f * f);
            }
        } else {
            draw_text_block(dc, dwrite_.get(), fmt_sub_.get(), ellipsis_.get(),
                active_line, lw, lh, DWRITE_TEXT_ALIGNMENT_LEADING, active_col,
                false, true, 0.0f, 0.0f);
        }
    });

    cached_lyric_text_ = std::move(active_line);
    cached_lyric_prev_ = std::move(prev_line);
    cached_lyric_next_ = std::move(next_line);
    cached_lyric_idx_ = state.active_lyric_idx;
    cached_lyric_status_ = state.lyrics.status;
    cached_lyric_enabled_ = state.config.lyrics_enabled;
    cached_lyric_hc_ = state.high_contrast;
    cached_lyric_w_ = lw;
    return line_changed;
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
            txt, 42.0f, 16.0f, DWRITE_TEXT_ALIGNMENT_TRAILING, pal.sec, true);
    });
}

} // namespace gogo::ui
