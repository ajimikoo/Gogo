#include "island_compositor.hpp"

#include <algorithm>
#include <chrono>
#include <windows.graphics.interop.h>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <winrt/Windows.Graphics.h>
#include <winrt/Windows.UI.h>

namespace gogo::ui {

using namespace winrt::Windows::Foundation::Numerics;
using namespace winrt::Windows::UI;
using namespace winrt::Windows::UI::Composition;

namespace {

inline Color make_color(core::Rgb rgb, uint8_t a = 255) {
    return Color{a, rgb.r, rgb.g, rgb.b};
}

inline Color from_d2d_color(D2D1_COLOR_F c) {
    return Color{
        static_cast<uint8_t>(std::clamp(c.a * 255.0f, 0.0f, 255.0f)),
        static_cast<uint8_t>(std::clamp(c.r * 255.0f, 0.0f, 255.0f)),
        static_cast<uint8_t>(std::clamp(c.g * 255.0f, 0.0f, 255.0f)),
        static_cast<uint8_t>(std::clamp(c.b * 255.0f, 0.0f, 255.0f)),
    };
}

constexpr float kFilletBaseDip = core::NOTCH_EXPANDED_SHOULDER_DIP;
constexpr float kFilletOverlapDip = 2.0f;
constexpr float kFilletWidthDip = kFilletBaseDip + kFilletOverlapDip;

struct FilletGeometrySource
    : winrt::implements<FilletGeometrySource,
          winrt::Windows::Graphics::IGeometrySource2D,
          ABI::Windows::Graphics::IGeometrySource2DInterop> {
    explicit FilletGeometrySource(winrt::com_ptr<ID2D1Geometry> geometry)
        : geometry_(std::move(geometry)) {}

    IFACEMETHODIMP GetGeometry(ID2D1Geometry** value) override {
        geometry_.copy_to(value);
        return S_OK;
    }

    IFACEMETHODIMP TryGetGeometryUsingFactory(ID2D1Factory*, ID2D1Geometry** result) override {
        *result = nullptr;
        return E_NOTIMPL;
    }

private:
    winrt::com_ptr<ID2D1Geometry> geometry_;
};

CompositionPathGeometry make_fillet_geometry(
    ID2D1Factory* factory, const Compositor& compositor, bool is_right, bool rim_only) {
    winrt::com_ptr<ID2D1PathGeometry> path;
    winrt::check_hresult(factory->CreatePathGeometry(path.put()));
    winrt::com_ptr<ID2D1GeometrySink> sink;
    winrt::check_hresult(path->Open(sink.put()));

    if (rim_only) {
        if (!is_right) {
            sink->BeginFigure(D2D1::Point2F(kFilletBaseDip, kFilletBaseDip), D2D1_FIGURE_BEGIN_HOLLOW);
            sink->AddArc(D2D1::ArcSegment(
                D2D1::Point2F(0.0f, 0.0f),
                D2D1::SizeF(kFilletBaseDip, kFilletBaseDip),
                0.0f,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_ARC_SIZE_SMALL));
        } else {
            sink->BeginFigure(D2D1::Point2F(kFilletOverlapDip + kFilletBaseDip, 0.0f), D2D1_FIGURE_BEGIN_HOLLOW);
            sink->AddArc(D2D1::ArcSegment(
                D2D1::Point2F(kFilletOverlapDip, kFilletBaseDip),
                D2D1::SizeF(kFilletBaseDip, kFilletBaseDip),
                0.0f,
                D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                D2D1_ARC_SIZE_SMALL));
        }
        sink->EndFigure(D2D1_FIGURE_END_OPEN);
    } else if (!is_right) {
        sink->BeginFigure(D2D1::Point2F(0.0f, 0.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(kFilletWidthDip, 0.0f));
        sink->AddLine(D2D1::Point2F(kFilletWidthDip, kFilletBaseDip));
        sink->AddLine(D2D1::Point2F(kFilletBaseDip, kFilletBaseDip));
        sink->AddArc(D2D1::ArcSegment(
            D2D1::Point2F(0.0f, 0.0f),
            D2D1::SizeF(kFilletBaseDip, kFilletBaseDip),
            0.0f,
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            D2D1_ARC_SIZE_SMALL));
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
    } else {
        sink->BeginFigure(D2D1::Point2F(0.0f, 0.0f), D2D1_FIGURE_BEGIN_FILLED);
        sink->AddLine(D2D1::Point2F(kFilletWidthDip, 0.0f));
        sink->AddArc(D2D1::ArcSegment(
            D2D1::Point2F(kFilletOverlapDip, kFilletBaseDip),
            D2D1::SizeF(kFilletBaseDip, kFilletBaseDip),
            0.0f,
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
            D2D1_ARC_SIZE_SMALL));
        sink->AddLine(D2D1::Point2F(0.0f, kFilletBaseDip));
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);
    }
    winrt::check_hresult(sink->Close());

    auto geometry = compositor.CreatePathGeometry();
    auto source = winrt::make<FilletGeometrySource>(path.as<ID2D1Geometry>());
    geometry.Path(CompositionPath{source.as<winrt::Windows::Graphics::IGeometrySource2D>()});
    return geometry;
}

core::OverlayGeometry compute_expanded_geom(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    const bool lyrics_open = state.config.lyrics_enabled && state.media.has_value();
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const auto& modes = state.grid_modes;
    return core::compute_geometry(
        state.config.shape,
        core::VisualState::Expanded,
        state.config.scale,
        work_area,
        dpi_scale,
        lyrics_open,
        state.active_tab,
        state.media.has_value(),
        state.mode_grid_open,
        multi_sess,
        static_cast<int>(modes.size()));
}

} // namespace

IslandCompositor::IslandCompositor(HWND hwnd, UINT settle_notify_msg)
    : hwnd_(hwnd), settle_notify_msg_(settle_notify_msg) {
    DispatcherQueueOptions opts{};
    opts.dwSize = sizeof(DispatcherQueueOptions);
    opts.threadType = DQTYPE_THREAD_CURRENT;
    opts.apartmentType = DQTAT_COM_STA;

    winrt::check_hresult(CreateDispatcherQueueController(
        opts,
        reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(winrt::put_abi(dq_ctrl_))));

    compositor_ = Compositor();
    auto desktop_interop = compositor_.as<ABI::Windows::UI::Composition::Desktop::ICompositorDesktopInterop>();
    winrt::check_hresult(desktop_interop->CreateDesktopWindowTarget(
        hwnd_, TRUE,
        reinterpret_cast<ABI::Windows::UI::Composition::Desktop::IDesktopWindowTarget**>(winrt::put_abi(target_))));

    surfaces_ = std::make_unique<D2DSurfaceFactory>(compositor_);
    core::AppState boot{};
    surfaces_->recreate_device_resources(1.0f, boot);
    build_visual_tree(boot);
    bind_expressions();
    ++commits_;
}

IslandCompositor::~IslandCompositor() = default;

void IslandCompositor::build_visual_tree(const core::AppState& state) {
    root_ = compositor_.CreateContainerVisual();
    root_top_clip_ = compositor_.CreateInsetClip();
    root_top_clip_.TopInset(0.0f);
    root_.Clip(root_top_clip_);
    target_.Root(root_);

    props_ = compositor_.CreatePropertySet();
    const auto idle = core::base_metrics_dip(core::OverlayShape::Notch, core::VisualState::Idle, core::PanelScale::Standard);
    set_scalar_prop(L"Width", idle.width);
    set_scalar_prop(L"Height", idle.height);
    set_scalar_prop(L"CornerRadius", idle.corner_radius);
    set_scalar_prop(L"IsNotch", 1.0f);
    set_scalar_prop(L"TopGap", 0.0f);
    set_scalar_prop(L"CenterX", 280.0f);
    set_scalar_prop(L"Shoulder", idle.shoulder);
    set_scalar_prop(L"EarOpacity", 1.0f);
    set_scalar_prop(L"CoverX", 150.0f);
    set_scalar_prop(L"CoverY", 6.0f);
    set_scalar_prop(L"CoverSize", 22.0f);
    set_scalar_prop(L"CoverRadius", 6.0f);
    set_scalar_prop(L"WaveX", 260.0f);
    set_scalar_prop(L"WaveY", 10.0f);
    set_scalar_prop(L"WaveScale", 1.0f);
    set_scalar_prop(L"IdleY", idle.top_gap + (idle.height - 22.0f) * 0.5f);

    shadow_brush_ = compositor_.CreateNineGridBrush();
    shadow_brush_.SetInsets(32.0f, 32.0f, 32.0f, 32.0f);
    shadow_visual_ = compositor_.CreateSpriteVisual();
    shadow_visual_.Brush(shadow_brush_);
    shadow_visual_.Opacity(0.0f);
    root_.Children().InsertAtTop(shadow_visual_);

    body_geom_ = compositor_.CreateRoundedRectangleGeometry();
    body_shape_ = compositor_.CreateSpriteShape(body_geom_);
    body_shape_visual_ = compositor_.CreateShapeVisual();
    body_shape_visual_.Shapes().Append(body_shape_);
    root_.Children().InsertAtTop(body_shape_visual_);

    winrt::com_ptr<ID2D1Factory> fillet_factory;
    winrt::check_hresult(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, fillet_factory.put()));

    left_ear_geom_ = make_fillet_geometry(fillet_factory.get(), compositor_, false, false);
    left_ear_shape_ = compositor_.CreateSpriteShape(left_ear_geom_);
    left_ear_rim_geom_ = make_fillet_geometry(fillet_factory.get(), compositor_, false, true);
    left_ear_rim_shape_ = compositor_.CreateSpriteShape(left_ear_rim_geom_);
    left_ear_ = compositor_.CreateShapeVisual();
    left_ear_.Size({kFilletWidthDip, kFilletBaseDip});
    left_ear_.Shapes().Append(left_ear_shape_);
    left_ear_.Shapes().Append(left_ear_rim_shape_);
    root_.Children().InsertAtTop(left_ear_);

    right_ear_geom_ = make_fillet_geometry(fillet_factory.get(), compositor_, true, false);
    right_ear_shape_ = compositor_.CreateSpriteShape(right_ear_geom_);
    right_ear_rim_geom_ = make_fillet_geometry(fillet_factory.get(), compositor_, true, true);
    right_ear_rim_shape_ = compositor_.CreateSpriteShape(right_ear_rim_geom_);
    right_ear_ = compositor_.CreateShapeVisual();
    right_ear_.Size({kFilletWidthDip, kFilletBaseDip});
    right_ear_.Shapes().Append(right_ear_shape_);
    right_ear_.Shapes().Append(right_ear_rim_shape_);
    root_.Children().InsertAtTop(right_ear_);

    content_clip_ = compositor_.CreateContainerVisual();
    content_clip_.Clip(compositor_.CreateGeometricClip(body_geom_));
    root_.Children().InsertAtTop(content_clip_);

    idle_clock_ = compositor_.CreateSpriteVisual();
    idle_clock_.Size({108.0f, 22.0f});
    idle_clock_.CenterPoint({54.0f, 11.0f, 0.0f});
    content_clip_.Children().InsertAtTop(idle_clock_);

    // Compact HUD visual layer
    hud_group_ = compositor_.CreateContainerVisual();
    hud_group_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(hud_group_);

    hud_icon_ = compositor_.CreateSpriteVisual();
    hud_icon_.Size({24.0f, 24.0f});
    hud_bar_track_ = compositor_.CreateSpriteVisual();
    hud_bar_clip_ = compositor_.CreateRoundedRectangleGeometry();
    hud_bar_track_.Clip(compositor_.CreateGeometricClip(hud_bar_clip_));
    hud_bar_fill_ = compositor_.CreateSpriteVisual();
    hud_bar_fill_.CenterPoint({0.0f, 0.0f, 0.0f});
    hud_bar_track_.Children().InsertAtTop(hud_bar_fill_);
    hud_text_ = compositor_.CreateSpriteVisual();
    hud_text_.Size({46.0f, 20.0f});
    hud_group_.Children().InsertAtTop(hud_icon_);
    hud_group_.Children().InsertAtTop(hud_bar_track_);
    hud_group_.Children().InsertAtTop(hud_text_);

    expanded_group_ = compositor_.CreateContainerVisual();
    expanded_group_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(expanded_group_);

    music_tab_container_ = compositor_.CreateContainerVisual();
    expanded_group_.Children().InsertAtTop(music_tab_container_);

    // Shared morphing cover + badge overlay + compact title + waveform
    cover_visual_ = compositor_.CreateSpriteVisual();
    cover_clip_ = compositor_.CreateRoundedRectangleGeometry();
    cover_visual_.Clip(compositor_.CreateGeometricClip(cover_clip_));
    cover_visual_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(cover_visual_);

    app_badge_visual_ = compositor_.CreateSpriteVisual();
    app_badge_visual_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(app_badge_visual_);

    title_compact_ = compositor_.CreateSpriteVisual();
    title_compact_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(title_compact_);

    wave_group_ = compositor_.CreateContainerVisual();
    wave_group_.Size({22.0f, 14.0f});
    wave_group_.CenterPoint({0.0f, 7.0f, 0.0f});
    wave_group_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(wave_group_);
    for (int i = 0; i < 5; ++i) {
        auto bar = compositor_.CreateSpriteVisual();
        bar.Size({core::WAVE_BAR_WIDTH_DIP, 12.0f});
        bar.Offset({i * core::WAVE_PITCH_DIP, 1.0f, 0.0f});
        bar.CenterPoint({1.1f, 6.0f, 0.0f});
        bar.Scale({1.0f, 0.22f, 1.0f});
        auto pill_clip = compositor_.CreateRoundedRectangleGeometry();
        pill_clip.Size({2.2f, 12.0f});
        pill_clip.CornerRadius({1.1f, 1.1f});
        bar.Clip(compositor_.CreateGeometricClip(pill_clip));
        wave_group_.Children().InsertAtTop(bar);
        wave_bars_[i] = bar;
    }

    auto make_hover_pill = [&](float dim) {
        auto g = compositor_.CreateEllipseGeometry();
        g.Center({dim * 0.5f, dim * 0.5f});
        g.Radius({dim * 0.5f - 0.5f, dim * 0.5f - 0.5f});
        auto sh = compositor_.CreateSpriteShape(g);
        sh.FillBrush(compositor_.CreateColorBrush(Color{32, 255, 255, 255}));
        auto vis = compositor_.CreateShapeVisual();
        vis.Size({dim, dim});
        vis.CenterPoint({dim * 0.5f, dim * 0.5f, 0.0f});
        vis.Opacity(0.0f);
        vis.Shapes().Append(sh);
        return vis;
    };

    // Selat 05 Stable Header Layer (topmost inside expanded_group_)
    header_layer_ = compositor_.CreateContainerVisual();
    header_layer_.Opacity(0.0f);

    header_mode_hover_geom_ = compositor_.CreateRoundedRectangleGeometry();
    auto hm_sh = compositor_.CreateSpriteShape(header_mode_hover_geom_);
    hm_sh.FillBrush(compositor_.CreateColorBrush(Color{26, 255, 255, 255}));
    header_mode_hover_bg_ = compositor_.CreateShapeVisual();
    header_mode_hover_bg_.Opacity(0.0f);
    header_mode_hover_bg_.Shapes().Append(hm_sh);
    header_mode_visual_ = compositor_.CreateSpriteVisual();
    header_eyes_visual_ = compositor_.CreateSpriteVisual();
    header_clock_visual_ = compositor_.CreateSpriteVisual();
    header_pin_hover_bg_ = make_hover_pill(24.0f);
    header_pin_visual_ = compositor_.CreateSpriteVisual();
    header_settings_hover_bg_ = make_hover_pill(24.0f);
    header_settings_visual_ = compositor_.CreateSpriteVisual();

    // Move edge controls with any horizontal width resize.
    // The eyes and transport remain on the fixed centerline.
    props_.InsertScalar(L"PanelWidth", 392.0f);
    props_.InsertScalar(L"WidthRange", 0.0f);
    auto edge = [&](const ContainerVisual& parent, bool right) {
        auto layer = compositor_.CreateContainerVisual();
        parent.Children().InsertAtTop(layer);
        auto offset = compositor_.CreateExpressionAnimation(
            L"Vector3(side * Clamp(p.Width - p.PanelWidth, -p.WidthRange, p.WidthRange), 0.0, 0.0)");
        offset.SetReferenceParameter(L"p", props_);
        offset.SetScalarParameter(L"side", right ? 0.5f : -0.5f);
        layer.StartAnimation(L"Offset", offset);
        return layer;
    };
    auto left_header = edge(header_layer_, false);
    auto right_header = edge(header_layer_, true);
    left_header.Children().InsertAtTop(header_mode_hover_bg_);
    left_header.Children().InsertAtTop(header_mode_visual_);
    header_layer_.Children().InsertAtTop(header_eyes_visual_);
    right_header.Children().InsertAtTop(header_clock_visual_);
    right_header.Children().InsertAtTop(header_pin_hover_bg_);
    right_header.Children().InsertAtTop(header_pin_visual_);
    right_header.Children().InsertAtTop(header_settings_hover_bg_);
    right_header.Children().InsertAtTop(header_settings_visual_);

    // Music Mode children
    meta_layer_ = compositor_.CreateContainerVisual();
    meta_layer_.Opacity(0.0f);
    music_tab_container_.Children().InsertAtTop(meta_layer_);

    title_expanded_ = compositor_.CreateSpriteVisual();
    artist_visual_ = compositor_.CreateSpriteVisual();
    lyric_divider_visual_ = compositor_.CreateSpriteVisual();
    lyric_divider_visual_.Brush(compositor_.CreateColorBrush(Color{26, 255, 255, 255}));
    lyric_divider_visual_.Opacity(0.0f);
    lyric_line_visual_ = compositor_.CreateSpriteVisual();
    lyric_line_visual_.Opacity(0.0f);

    session_prev_visual_ = compositor_.CreateSpriteVisual();
    session_prev_visual_.Size({24.0f, 24.0f});
    session_prev_visual_.CenterPoint({12.0f, 12.0f, 0.0f});
    session_prev_visual_.Opacity(0.0f);
    session_next_visual_ = compositor_.CreateSpriteVisual();
    session_next_visual_.Size({24.0f, 24.0f});
    session_next_visual_.CenterPoint({12.0f, 12.0f, 0.0f});
    session_next_visual_.Opacity(0.0f);

    auto left_meta = edge(meta_layer_, false);
    auto right_meta = edge(meta_layer_, true);
    left_meta.Children().InsertAtTop(title_expanded_);
    left_meta.Children().InsertAtTop(artist_visual_);
    meta_layer_.Children().InsertAtTop(lyric_divider_visual_);
    meta_layer_.Children().InsertAtTop(lyric_line_visual_);
    left_meta.Children().InsertAtTop(session_prev_visual_);
    right_meta.Children().InsertAtTop(session_next_visual_);

    controls_layer_ = compositor_.CreateContainerVisual();
    controls_layer_.Opacity(0.0f);
    auto transport = compositor_.CreateContainerVisual();
    transport.RelativeSizeAdjustment({1.0f, 1.0f});
    music_tab_container_.Children().InsertAtTop(transport);
    transport.Children().InsertAtTop(controls_layer_);
    props_.InsertScalar(L"PanelHeight", 1.0f);
    auto room = compositor_.CreateExpressionAnimation(
        L"Clamp((p.Height / p.PanelHeight - 0.90) / 0.10, 0.0, 1.0)");
    room.SetReferenceParameter(L"p", props_);
    transport.StartAnimation(L"Opacity", room);

    seek_track_ = compositor_.CreateSpriteVisual();
    seek_clip_ = compositor_.CreateRoundedRectangleGeometry();
    seek_track_.Clip(compositor_.CreateGeometricClip(seek_clip_));
    seek_fill_ = compositor_.CreateSpriteVisual();
    seek_fill_.CenterPoint({0.0f, 0.0f, 0.0f});
    seek_track_.Children().InsertAtTop(seek_fill_);

    seek_thumb_ = compositor_.CreateShapeVisual();
    seek_thumb_.Size({10.0f, 10.0f});
    seek_thumb_.CenterPoint({5.0f, 5.0f, 0.0f});
    seek_thumb_.Scale({0.68f, 0.68f, 1.0f});
    seek_thumb_.Opacity(1.0f);
    auto thumb_geom = compositor_.CreateEllipseGeometry();
    thumb_geom.Center({5.0f, 5.0f});
    thumb_geom.Radius({4.5f, 4.5f});
    auto thumb_shape = compositor_.CreateSpriteShape(thumb_geom);
    thumb_shape.FillBrush(compositor_.CreateColorBrush(Color{255, 255, 255, 255}));
    seek_thumb_.Shapes().Append(thumb_shape);

    time_elapsed_ = compositor_.CreateSpriteVisual();
    time_duration_ = compositor_.CreateSpriteVisual();

    prev_hover_bg_ = make_hover_pill(32.0f);
    play_hover_bg_ = make_hover_pill(34.0f);
    next_hover_bg_ = make_hover_pill(32.0f);
    lyric_hover_bg_ = make_hover_pill(32.0f);
    music_vol_hover_bg_ = make_hover_pill(32.0f);

    prev_visual_ = compositor_.CreateSpriteVisual();
    play_visual_ = compositor_.CreateSpriteVisual();
    next_visual_ = compositor_.CreateSpriteVisual();
    lyric_btn_visual_ = compositor_.CreateSpriteVisual();
    music_vol_btn_visual_ = compositor_.CreateSpriteVisual();

    music_vol_row_ = compositor_.CreateContainerVisual();
    music_vol_row_.Opacity(0.0f);
    music_vol_mute_btn_ = compositor_.CreateSpriteVisual();
    music_vol_mute_btn_.Size({34.0f, 34.0f});
    music_vol_mute_btn_.CenterPoint({17.0f, 17.0f, 0.0f});
    music_vol_track_ = compositor_.CreateSpriteVisual();
    music_vol_clip_ = compositor_.CreateRoundedRectangleGeometry();
    music_vol_track_.Clip(compositor_.CreateGeometricClip(music_vol_clip_));
    music_vol_fill_ = compositor_.CreateSpriteVisual();
    music_vol_fill_.CenterPoint({0.0f, 0.0f, 0.0f});
    music_vol_track_.Children().InsertAtTop(music_vol_fill_);
    music_vol_pct_visual_ = compositor_.CreateSpriteVisual();
    music_vol_pct_visual_.Size({42.0f, 16.0f});
    music_vol_row_.Children().InsertAtTop(music_vol_mute_btn_);
    music_vol_row_.Children().InsertAtTop(music_vol_track_);
    music_vol_row_.Children().InsertAtTop(music_vol_pct_visual_);

    auto left_controls = edge(controls_layer_, false);
    auto right_controls = edge(controls_layer_, true);
    auto progress = compositor_.CreateContainerVisual();
    controls_layer_.Children().InsertAtTop(progress);
    auto progress_center = compositor_.CreateExpressionAnimation(L"Vector3(p.CenterX, 0.0, 0.0)");
    progress_center.SetReferenceParameter(L"p", props_);
    progress.StartAnimation(L"CenterPoint", progress_center);
    auto stretch = compositor_.CreateExpressionAnimation(
        L"Vector3(1.0 + Clamp(p.Width - p.PanelWidth, -p.WidthRange, p.WidthRange) / p.PanelWidth, 1.0, 1.0)");
    stretch.SetReferenceParameter(L"p", props_);
    progress.StartAnimation(L"Scale", stretch);
    progress.Children().InsertAtTop(seek_track_);
    progress.Children().InsertAtTop(seek_thumb_);
    progress.Children().InsertAtTop(time_elapsed_);
    progress.Children().InsertAtTop(time_duration_);
    progress.Children().InsertAtTop(music_vol_row_);
    left_controls.Children().InsertAtTop(lyric_hover_bg_);
    controls_layer_.Children().InsertAtTop(prev_hover_bg_);
    controls_layer_.Children().InsertAtTop(play_hover_bg_);
    controls_layer_.Children().InsertAtTop(next_hover_bg_);
    right_controls.Children().InsertAtTop(music_vol_hover_bg_);
    left_controls.Children().InsertAtTop(lyric_btn_visual_);
    controls_layer_.Children().InsertAtTop(prev_visual_);
    controls_layer_.Children().InsertAtTop(play_visual_);
    controls_layer_.Children().InsertAtTop(next_visual_);
    right_controls.Children().InsertAtTop(music_vol_btn_visual_);

    no_media_prompt_ = compositor_.CreateSpriteVisual();
    no_media_prompt_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(no_media_prompt_);

    device_layer_ = compositor_.CreateContainerVisual();
    device_layer_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(device_layer_);

    device_info_visual_ = compositor_.CreateSpriteVisual();
    device_mute_btn_ = compositor_.CreateSpriteVisual();
    device_mute_btn_.Size({34.0f, 34.0f});
    device_mute_btn_.CenterPoint({17.0f, 17.0f, 0.0f});

    device_vol_track_ = compositor_.CreateSpriteVisual();
    device_vol_clip_ = compositor_.CreateRoundedRectangleGeometry();
    device_vol_track_.Clip(compositor_.CreateGeometricClip(device_vol_clip_));
    device_vol_fill_ = compositor_.CreateSpriteVisual();
    device_vol_fill_.CenterPoint({0.0f, 0.0f, 0.0f});
    device_vol_track_.Children().InsertAtTop(device_vol_fill_);

    device_layer_.Children().InsertAtTop(device_info_visual_);
    device_layer_.Children().InsertAtTop(device_mute_btn_);
    device_layer_.Children().InsertAtTop(device_vol_track_);

    // 4x2 Mode Grid Layer
    grid_layer_ = compositor_.CreateContainerVisual();
    grid_layer_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(grid_layer_);

    for (size_t i = 0; i < core::MODE_COUNT; ++i) {
        grid_hover_geoms_[i] = compositor_.CreateRoundedRectangleGeometry();
        auto sh = compositor_.CreateSpriteShape(grid_hover_geoms_[i]);
        sh.FillBrush(compositor_.CreateColorBrush(Color{26, 255, 255, 255}));
        grid_hover_bgs_[i] = compositor_.CreateShapeVisual();
        grid_hover_bgs_[i].Opacity(0.0f);
        grid_hover_bgs_[i].Shapes().Append(sh);
        grid_tile_visuals_[i] = compositor_.CreateSpriteVisual();
        grid_layer_.Children().InsertAtTop(grid_hover_bgs_[i]);
        grid_layer_.Children().InsertAtTop(grid_tile_visuals_[i]);
    }

    // Header sits above content and grid so it stays stable & unobstructed
    auto header_room = compositor_.CreateContainerVisual();
    expanded_group_.Children().InsertAtTop(header_room);
    header_room.Children().InsertAtTop(header_layer_);
    auto reveal = compositor_.CreateExpressionAnimation(
        L"Clamp((p.Width / p.PanelWidth - 0.78) / 0.07, 0.0, 1.0)");
    reveal.SetReferenceParameter(L"p", props_);
    header_room.StartAnimation(L"Opacity", reveal);

    // Keyboard focus ring
    focus_ring_geom_ = compositor_.CreateRoundedRectangleGeometry();
    auto fsh = compositor_.CreateSpriteShape(focus_ring_geom_);
    fsh.StrokeBrush(compositor_.CreateColorBrush(Color{245, 0x39, 0xBC, 0xFF}));
    fsh.StrokeThickness(2.0f);
    focus_ring_visual_ = compositor_.CreateShapeVisual();
    focus_ring_visual_.Opacity(0.0f);
    focus_ring_visual_.Shapes().Append(fsh);
    expanded_group_.Children().InsertAtTop(focus_ring_visual_);

    sync_static_chrome_brushes(state);
}

void IslandCompositor::bind_expressions() {
    auto make_expr = [&](const wchar_t* expr) {
        auto anim = compositor_.CreateExpressionAnimation(expr);
        anim.SetReferenceParameter(L"p", props_);
        return anim;
    };

    shadow_visual_.StartAnimation(L"Size",
        make_expr(L"Vector2(p.Width + 36.0, p.Height + (p.IsNotch > 0.5 ? p.CornerRadius : 0.0) + 28.0)"));
    shadow_visual_.StartAnimation(L"Offset",
        make_expr(L"Vector3(p.CenterX - p.Width * 0.5 - 18.0, (p.IsNotch > 0.5 ? -p.CornerRadius : p.TopGap) - 8.0, 0.0)"));

    body_geom_.StartAnimation(L"Size",
        make_expr(L"Vector2(p.Width, p.Height + (p.IsNotch > 0.5 ? p.CornerRadius : 0.0))"));
    body_geom_.StartAnimation(L"Offset",
        make_expr(L"Vector2(p.CenterX - p.Width * 0.5, p.IsNotch > 0.5 ? -p.CornerRadius : p.TopGap)"));
    body_geom_.StartAnimation(L"CornerRadius", make_expr(L"Vector2(p.CornerRadius, p.CornerRadius)"));

    auto make_ear_scale = [&]() {
        auto anim = make_expr(L"Vector3(p.Shoulder / base, p.Shoulder / base, 1.0)");
        anim.SetScalarParameter(L"base", kFilletBaseDip);
        return anim;
    };
    left_ear_.StartAnimation(L"Scale", make_ear_scale());
    right_ear_.StartAnimation(L"Scale", make_ear_scale());
    left_ear_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CenterX - p.Width * 0.5 - p.Shoulder, 0.0, 0.0)"));
    left_ear_.StartAnimation(L"Opacity", make_expr(L"p.EarOpacity"));

    auto right_ear_offset = make_expr(L"Vector3(p.CenterX + p.Width * 0.5 - p.Shoulder * overlapRatio, 0.0, 0.0)");
    right_ear_offset.SetScalarParameter(L"overlapRatio", kFilletOverlapDip / kFilletBaseDip);
    right_ear_.StartAnimation(L"Offset", right_ear_offset);
    right_ear_.StartAnimation(L"Opacity", make_expr(L"p.EarOpacity"));

    idle_clock_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CenterX - 54.0, p.IdleY, 0.0)"));

    cover_visual_.StartAnimation(L"Size", make_expr(L"Vector2(p.CoverSize, p.CoverSize)"));
    cover_visual_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CoverX, p.CoverY, 0.0)"));
    cover_clip_.StartAnimation(L"Size", make_expr(L"Vector2(p.CoverSize, p.CoverSize)"));
    cover_clip_.StartAnimation(L"CornerRadius", make_expr(L"Vector2(p.CoverRadius, p.CoverRadius)"));

    wave_group_.StartAnimation(L"Offset", make_expr(L"Vector3(p.WaveX, p.WaveY, 0.0)"));
    wave_group_.StartAnimation(L"Scale", make_expr(L"Vector3(p.WaveScale, p.WaveScale, 1.0)"));

    // Keep the badge attached even while the cover is retargeting.
    app_badge_visual_.StartAnimation(L"Offset", make_expr(
        L"Vector3(p.CoverX + p.CoverSize * (58.0 / 78.0), p.CoverY + p.CoverSize * (58.0 / 78.0), 0.0)"));
    auto badge_op_expr = compositor_.CreateExpressionAnimation(L"exp.Opacity * mtc.Opacity * meta.Opacity");
    badge_op_expr.SetReferenceParameter(L"exp", expanded_group_);
    badge_op_expr.SetReferenceParameter(L"mtc", music_tab_container_);
    badge_op_expr.SetReferenceParameter(L"meta", meta_layer_);
    app_badge_visual_.StartAnimation(L"Opacity", badge_op_expr);
}

void IslandCompositor::sync_static_chrome_brushes(const core::AppState& state) {
    const auto pal = resolve_theme_palette(state.high_contrast);
    const auto& r = surfaces_->resources();

    shadow_brush_.Source(compositor_.CreateSurfaceBrush(r.shadow_atlas));

    body_shape_.FillBrush(compositor_.CreateColorBrush(from_d2d_color(pal.bg)));
    if (state.high_contrast) {
        body_shape_.StrokeBrush(compositor_.CreateColorBrush(from_d2d_color(pal.rim)));
        body_shape_.StrokeThickness(1.0f);
    } else {
        body_shape_.StrokeThickness(0.0f);
    }

    const auto ear_fill = compositor_.CreateColorBrush(from_d2d_color(pal.bg));
    left_ear_shape_.FillBrush(ear_fill);
    right_ear_shape_.FillBrush(ear_fill);
    if (pal.rim.a > 0.01f) {
        const auto ear_rim = compositor_.CreateColorBrush(from_d2d_color(pal.rim));
        left_ear_rim_shape_.StrokeBrush(ear_rim);
        right_ear_rim_shape_.StrokeBrush(ear_rim);
        left_ear_rim_shape_.StrokeThickness(1.0f);
        right_ear_rim_shape_.StrokeThickness(1.0f);
    } else {
        left_ear_rim_shape_.StrokeThickness(0.0f);
        right_ear_rim_shape_.StrokeThickness(0.0f);
    }

    idle_clock_.Brush(make_surface_brush(r.idle_clock, true));
    prev_visual_.Brush(make_surface_brush(r.prev_icon, false));
    next_visual_.Brush(make_surface_brush(r.next_icon, false));
    if (r.session_prev_icon) session_prev_visual_.Brush(make_surface_brush(r.session_prev_icon, false));
    if (r.session_next_icon) session_next_visual_.Brush(make_surface_brush(r.session_next_icon, false));
    seek_track_.Brush(compositor_.CreateColorBrush(Color{38, 255, 255, 255}));
    hud_bar_track_.Brush(compositor_.CreateColorBrush(Color{42, 255, 255, 255}));
    device_vol_track_.Brush(compositor_.CreateColorBrush(Color{42, 255, 255, 255}));
    music_vol_track_.Brush(compositor_.CreateColorBrush(Color{42, 255, 255, 255}));
    no_media_prompt_.Brush(make_surface_brush(r.no_media_prompt, true));
}

float IslandCompositor::measure_compact_width_dip(const core::AppState& state) const {
    return surfaces_ ? surfaces_->measure_compact_width_dip(state) : 0.0f;
}

CompositionSurfaceBrush IslandCompositor::make_surface_brush(
    const winrt::Windows::UI::Composition::CompositionDrawingSurface& surface,
    bool crisp_nearest) const {
    auto brush = compositor_.CreateSurfaceBrush(surface);
    brush.Stretch(CompositionStretch::Fill);
    brush.BitmapInterpolationMode(crisp_nearest
        ? CompositionBitmapInterpolationMode::NearestNeighbor
        : CompositionBitmapInterpolationMode::Linear);
    return brush;
}

void IslandCompositor::SetDpiAndSurface(
    float dpi_scale, const core::OverlayGeometry& expanded_geom, const core::AppState& state) {
    dpi_scale_ = dpi_scale;
    props_.InsertScalar(L"PanelHeight", expanded_geom.metrics.height);
    const float sw = expanded_geom.surface_dip.width;
    const float sh = expanded_geom.surface_dip.height;
    auto snap = [dpi_scale](float v) { return std::round(v * dpi_scale) / dpi_scale; };
    auto snap_size = [dpi_scale](float v) { return std::max(4.0f, std::ceil(v * dpi_scale)) / dpi_scale; };

    root_.Scale({dpi_scale_, dpi_scale_, 1.0f});
    root_.Size({sw, sh});
    body_shape_visual_.Size({sw, sh});
    content_clip_.Size({sw, sh});
    expanded_group_.Size({sw, sh});
    header_layer_.Size({sw, sh});
    grid_layer_.Size({sw, sh});
    music_tab_container_.Size({sw, sh});
    meta_layer_.Size({sw, sh});
    controls_layer_.Size({sw, sh});
    idle_clock_.Size({snap_size(108.0f), snap_size(22.0f)});
    idle_clock_.CenterPoint({snap(54.0f), snap(11.0f), 0.0f});

    set_scalar_prop(L"CenterX", snap(sw * 0.5f));

    surfaces_->recreate_device_resources(dpi_scale_, state);
    sync_static_chrome_brushes(state);
    ++commits_;
}

void IslandCompositor::set_scalar_prop(const wchar_t* prop_name, float value) {
    props_.InsertScalar(prop_name, value);
    prop_targets_[prop_name] = value;
}

void IslandCompositor::stop_all_animations() {
    static constexpr const wchar_t* kScalarProps[] = {
        L"Width", L"Height", L"CornerRadius", L"TopGap", L"Shoulder", L"EarOpacity",
        L"CoverX", L"CoverY", L"CoverSize", L"CoverRadius", L"WaveX", L"WaveY", L"WaveScale", L"IdleY",
    };
    for (const wchar_t* p : kScalarProps) {
        props_.StopAnimation(p);
    }
    root_.StopAnimation(L"Opacity");
    shadow_visual_.StopAnimation(L"Opacity");
    idle_clock_.StopAnimation(L"Opacity");
    idle_clock_.StopAnimation(L"Scale");
    cover_visual_.StopAnimation(L"Opacity");
    title_compact_.StopAnimation(L"Opacity");
    title_compact_.StopAnimation(L"Offset");
    wave_group_.StopAnimation(L"Opacity");
    for (int i = 0; i < 5; ++i) {
        wave_bars_[i].StopAnimation(L"Scale");
    }
    wave_running_ = false;
    hud_group_.StopAnimation(L"Opacity");
    expanded_group_.StopAnimation(L"Opacity");
    header_layer_.StopAnimation(L"Opacity");
    grid_layer_.StopAnimation(L"Opacity");
    grid_layer_.StopAnimation(L"Offset");
    meta_layer_.StopAnimation(L"Opacity");
    meta_layer_.StopAnimation(L"Offset");
    meta_layer_.StopAnimation(L"Scale");
    controls_layer_.StopAnimation(L"Opacity");
    controls_layer_.StopAnimation(L"Offset");
    controls_layer_.StopAnimation(L"Scale");
    lyric_line_visual_.StopAnimation(L"Opacity");
    lyric_line_visual_.StopAnimation(L"Offset");
    session_prev_visual_.StopAnimation(L"Opacity");
    session_next_visual_.StopAnimation(L"Opacity");
    music_vol_row_.StopAnimation(L"Opacity");
    seek_track_.StopAnimation(L"Opacity");
    time_elapsed_.StopAnimation(L"Opacity");
    time_duration_.StopAnimation(L"Opacity");
}

SpringScalarNaturalMotionAnimation IslandCompositor::make_scalar_spring(
    float target, core::SpringTuning tuning, bool slow_motion) const {
    auto spring = compositor_.CreateSpringScalarAnimation();
    spring.FinalValue(target);
    spring.DampingRatio(tuning.damping_ratio);
    const int effective_ms = slow_motion ? static_cast<int>(tuning.period_ms * 4) : tuning.period_ms;
    spring.Period(std::chrono::milliseconds(std::max(1, effective_ms)));
    return spring;
}

void IslandCompositor::start_scalar_spring(
    const wchar_t* prop_name,
    float target,
    core::SpringTuning tuning,
    bool slow_motion,
    bool immediate,
    float velocity,
    float initial) {
    const auto it = prop_targets_.find(prop_name);
    const bool same = (it != prop_targets_.end() && std::abs(it->second - target) < 0.01f);
    if (immediate) {
        props_.StopAnimation(prop_name);
        set_scalar_prop(prop_name, target);
        return;
    }
    if (same) {
        return;
    }
    prop_targets_[prop_name] = target;
    auto spring = make_scalar_spring(target, tuning, slow_motion);
    if (initial > 0.0f) spring.InitialValue(initial);
    if (velocity != 0.0f) spring.InitialVelocity(velocity);
    props_.StartAnimation(prop_name, spring);
}

void IslandCompositor::sync_header_brushes_and_positions(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    const auto g = compute_expanded_geom(state, dpi_scale, work_area);
    const auto& r = surfaces_->resources();
    const float f = core::scale_factor(state.config.scale);

    const float pill_w = 104.0f * f;
    const float pill_h = 24.0f * f;
    auto snap = [dpi_scale](float v) { return std::round(v * dpi_scale) / dpi_scale; };
    auto snap_size = [dpi_scale](float v) { return std::max(4.0f, std::ceil(v * dpi_scale)) / dpi_scale; };
    const float pill_x = snap(g.header_mode_hit.x);
    const float pill_y = snap(g.header_mode_hit.center_y() - pill_h * 0.5f);

    header_mode_hover_bg_.Size({pill_w, pill_h});
    header_mode_hover_bg_.Offset({pill_x, pill_y, 0.0f});
    header_mode_hover_geom_.Size({pill_w, pill_h});
    header_mode_hover_geom_.CornerRadius({pill_h * 0.5f, pill_h * 0.5f});

    header_mode_visual_.Size({snap_size(pill_w), snap_size(pill_h)});
    header_mode_visual_.Offset({pill_x, pill_y, 0.0f});
    header_mode_visual_.CenterPoint({pill_w * 0.5f, pill_h * 0.5f, 0.0f});
    if (r.header_mode_pill) header_mode_visual_.Brush(make_surface_brush(r.header_mode_pill, false));

    header_eyes_visual_.Size({snap_size(g.header_eyes_rect.width), snap_size(g.header_eyes_rect.height)});
    header_eyes_visual_.Offset({snap(g.header_eyes_rect.x), snap(g.header_eyes_rect.y), 0.0f});
    if (r.header_eyes) header_eyes_visual_.Brush(make_surface_brush(r.header_eyes, false));

    header_clock_visual_.Size({snap_size(g.header_clock_rect.width), snap_size(g.header_clock_rect.height)});
    header_clock_visual_.Offset({snap(g.header_clock_rect.x), snap(g.header_clock_rect.y), 0.0f});
    if (r.header_clock) header_clock_visual_.Brush(make_surface_brush(r.header_clock, true));

    const float btn_x_pin = snap(g.header_pin_hit.center_x() - 12.0f);
    const float btn_y_pin = snap(g.header_pin_hit.center_y() - 12.0f);
    header_pin_hover_bg_.Offset({btn_x_pin, btn_y_pin, 0.0f});
    header_pin_visual_.Size({snap_size(24.0f), snap_size(24.0f)});
    header_pin_visual_.CenterPoint({12.0f, 12.0f, 0.0f});
    header_pin_visual_.Offset({btn_x_pin, btn_y_pin, 0.0f});
    if (r.header_pin_on && r.header_pin_off) {
        header_pin_visual_.Brush(make_surface_brush(
            state.panel_pinned ? r.header_pin_on : r.header_pin_off, false));
    }

    const float btn_x_set = snap(g.header_settings_hit.center_x() - 12.0f);
    const float btn_y_set = snap(g.header_settings_hit.center_y() - 12.0f);
    header_settings_hover_bg_.Offset({btn_x_set, btn_y_set, 0.0f});
    header_settings_visual_.Size({snap_size(24.0f), snap_size(24.0f)});
    header_settings_visual_.CenterPoint({12.0f, 12.0f, 0.0f});
    header_settings_visual_.Offset({btn_x_set, btn_y_set, 0.0f});
    if (r.header_settings_icon) {
        header_settings_visual_.Brush(make_surface_brush(r.header_settings_icon, false));
    }
}

void IslandCompositor::sync_grid_brushes_and_positions(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    const auto g = compute_expanded_geom(state, dpi_scale, work_area);
    const auto& r = surfaces_->resources();
    const float f = core::scale_factor(state.config.scale);
    const auto& modes = state.grid_modes;
    auto snap = [dpi_scale](float v) { return std::round(v * dpi_scale) / dpi_scale; };
    auto snap_size = [dpi_scale](float v) { return std::max(4.0f, std::ceil(v * dpi_scale)) / dpi_scale; };

    for (size_t i = 0; i < core::MODE_COUNT; ++i) {
        if (i < modes.size() && r.grid_tiles[i]) {
            const auto& cell = g.grid_cells[i];
            const float cx = snap(cell.x);
            const float cy = snap(cell.y);
            grid_hover_geoms_[i].Size({cell.width, cell.height});
            grid_hover_geoms_[i].CornerRadius({15.0f * f, 15.0f * f});
            grid_hover_bgs_[i].Size({cell.width, cell.height});
            grid_hover_bgs_[i].Offset({cx, cy, 0.0f});

            grid_tile_visuals_[i].Size({snap_size(cell.width), snap_size(cell.height)});
            grid_tile_visuals_[i].CenterPoint({cell.width * 0.5f, cell.height * 0.5f, 0.0f});
            grid_tile_visuals_[i].Offset({cx, cy, 0.0f});
            grid_tile_visuals_[i].Brush(make_surface_brush(r.grid_tiles[i], false));
            grid_tile_visuals_[i].Opacity(1.0f);
        } else {
            grid_tile_visuals_[i].Opacity(0.0f);
            grid_hover_bgs_[i].Opacity(0.0f);
        }
    }
}

void IslandCompositor::sync_content_visibility(
    const core::AppState& state, const core::AppEffects& effects, float dpi_scale, const core::WorkAreaDip& work_area) {
    const auto g = compute_expanded_geom(state, dpi_scale, work_area);
    const float f = core::scale_factor(state.config.scale);
    const bool exp = (state.visual_state == core::VisualState::Expanded);
    const bool grid_open = exp && state.mode_grid_open;
    const bool show_music_card = exp && !grid_open && (state.active_mode == core::PanelMode::Music) && state.media.has_value();
    const bool show_empty = exp && !grid_open && (state.active_mode == core::PanelMode::Music) && !state.media.has_value();
    const bool show_dev = exp && !grid_open && (state.active_mode == core::PanelMode::Device);

    auto snap = [dpi_scale](float v) { return std::round(v * dpi_scale) / dpi_scale; };
    auto snap_size = [dpi_scale](float v) { return std::max(4.0f, std::ceil(v * dpi_scale)) / dpi_scale; };
    const float pad_h = std::min(16.0f * f, std::max(10.0f, g.local_body.width * 0.042f));
    const float card_w = g.local_body.width - pad_h * 2.0f;
    const float card_h = 78.0f * f;
    const float card_x = snap(g.local_body.x + pad_h);
    const float card_y = snap(std::max(g.header_mode_hit.bottom() + 4.0f * f, g.local_body.y + 40.0f * f));
    no_media_prompt_.Size({snap_size(card_w), snap_size(card_h)});
    device_layer_.Size({snap_size(card_w), snap_size(card_h)});

    const bool reduced = state.effective_reduced_motion();
    const bool mode_or_grid_anim = (effects.mode_changed || grid_open != last_grid_open_ || effects.tab_changed) && !effects.immediate && !reduced && exp;

    if (mode_or_grid_anim) {
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.18f, 0.86f}, {0.20f, 1.0f});
        const int mul = state.config.slow_motion ? 4 : 1;
        const float dir = (effects.mode_switch_dir != 0) ? static_cast<float>(effects.mode_switch_dir) : 0.0f;

        auto anim_layer = [&](auto&& vis, float base_x, float base_y, bool show, bool is_grid) {
            auto fa = compositor_.CreateScalarKeyFrameAnimation();
            fa.InsertKeyFrame(1.0f, show ? 1.0f : 0.0f, ease);
            fa.Duration(std::chrono::milliseconds((show ? 260 : 95) * mul));
            if (show) fa.DelayTime(std::chrono::milliseconds(55 * mul));
            vis.StartAnimation(L"Opacity", fa);
            if (show) {
                auto sa = compositor_.CreateVector3KeyFrameAnimation();
                const float dx = is_grid ? 0.0f : (dir * 18.0f);
                const float dy = is_grid ? 7.0f : 0.0f;
                sa.InsertKeyFrame(0.0f, float3{base_x + dx, base_y + dy, 0.0f}, ease);
                sa.InsertKeyFrame(1.0f, float3{base_x, base_y, 0.0f}, ease);
                sa.Duration(std::chrono::milliseconds(280 * mul));
                vis.StartAnimation(L"Offset", sa);
            } else {
                vis.Offset({base_x, base_y, 0.0f});
            }
        };

        anim_layer(grid_layer_, 0.0f, 0.0f, grid_open, true);
        anim_layer(music_tab_container_, 0.0f, 0.0f, show_music_card, false);
        anim_layer(no_media_prompt_, card_x, card_y, show_empty, false);
        anim_layer(device_layer_, card_x, card_y, show_dev, false);
    } else {
        grid_layer_.Offset({0.0f, 0.0f, 0.0f});
        grid_layer_.Opacity(grid_open ? 1.0f : 0.0f);
        music_tab_container_.Offset({0.0f, 0.0f, 0.0f});
        music_tab_container_.Opacity(show_music_card ? 1.0f : 0.0f);
        no_media_prompt_.Offset({card_x, card_y, 0.0f});
        no_media_prompt_.Opacity(show_empty ? 1.0f : 0.0f);
        device_layer_.Offset({card_x, card_y, 0.0f});
        device_layer_.Opacity(show_dev ? 1.0f : 0.0f);
    }
}

void IslandCompositor::sync_device_and_hud_brushes(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area, bool animate_row_swap) {
    const auto& r = surfaces_->resources();
    const bool lyrics_open = state.config.lyrics_enabled && state.media.has_value();
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, work_area, dpi_scale,
        lyrics_open, core::PanelTab::Music, true, false, multi_sess);
    const auto dev_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, work_area, dpi_scale,
        false, core::PanelTab::Device, false, false, false);
    const auto hud_g = core::compute_geometry(
        state.config.shape, core::VisualState::Hud, state.config.scale, work_area, dpi_scale);
    const float f = core::scale_factor(state.config.scale);
    const float pad_h = std::min(16.0f * f, std::max(10.0f, dev_g.local_body.width * 0.042f));
    const float card_x = dev_g.local_body.x + pad_h;
    const float card_y = std::max(dev_g.header_mode_hit.bottom() + 4.0f * f, dev_g.local_body.y + 40.0f * f);
    const float card_w = dev_g.local_body.width - pad_h * 2.0f;
    auto snap = [dpi_scale](float v) { return std::round(v * dpi_scale) / dpi_scale; };
    auto snap_size = [dpi_scale](float v) { return std::max(4.0f, std::ceil(v * dpi_scale)) / dpi_scale; };

    device_info_visual_.Size({snap_size(card_w), snap_size(78.0f * f)});
    device_info_visual_.Offset({0.0f, 0.0f, 0.0f});
    if (r.device_info) device_info_visual_.Brush(make_surface_brush(r.device_info, true));

    const float mute_x = dev_g.device_mute_hit.x - card_x;
    const float mute_y = dev_g.device_mute_hit.y - card_y;
    device_mute_btn_.Size({dev_g.device_mute_hit.width, dev_g.device_mute_hit.height});
    device_mute_btn_.CenterPoint({dev_g.device_mute_hit.width * 0.5f, dev_g.device_mute_hit.height * 0.5f, 0.0f});
    device_mute_btn_.Offset({mute_x, mute_y, 0.0f});
    if (r.device_mute_icon && r.device_muted_icon) {
        auto spk = compositor_.CreateSurfaceBrush(state.device.muted ? r.device_muted_icon : r.device_mute_icon);
        device_mute_btn_.Brush(spk);
    }
    if (r.music_vol_icon_on && r.music_vol_icon_off) {
        music_vol_btn_visual_.Brush(compositor_.CreateSurfaceBrush(
            state.music_volume_open ? r.music_vol_icon_on : r.music_vol_icon_off));
    }
    if (r.device_mute_icon && r.device_muted_icon) {
        music_vol_mute_btn_.Brush(compositor_.CreateSurfaceBrush(
            state.device.muted ? r.device_muted_icon : r.device_mute_icon));
    }

    const float tr_x = dev_g.device_vol_track.x - card_x;
    const float tr_y = dev_g.device_vol_track.y - card_y;
    const float tr_w = dev_g.device_vol_track.width;
    const float tr_h = dev_g.device_vol_track.height;
    device_vol_track_.Size({tr_w, tr_h});
    device_vol_track_.Offset({tr_x, tr_y, 0.0f});
    device_vol_clip_.Size({tr_w, tr_h});
    device_vol_clip_.CornerRadius({tr_h * 0.5f, tr_h * 0.5f});
    device_vol_fill_.Size({tr_w, tr_h});
    auto dev_fill_brush = compositor_.CreateColorBrush(
        state.device.muted ? make_color(core::WARNING_AMBER) : make_color(core::mode_accent(core::PanelMode::Device)));
    device_vol_fill_.Brush(dev_fill_brush);
    const float vol_ratio = state.device.audio_available
        ? std::clamp(static_cast<float>(state.device.volume_pct) / 100.0f, 0.0f, 1.0f)
        : 0.0f;
    device_vol_fill_.Scale({vol_ratio, 1.0f, 1.0f});
    device_vol_track_.Opacity(state.device.audio_available ? 1.0f : 0.25f);

    const core::Rgb music_acc = state.media.has_value() ? state.media->accent : core::FALLBACK_ACCENT;
    auto mvol_brush = compositor_.CreateColorBrush(
        state.device.muted ? make_color(core::WARNING_AMBER) : make_color(music_acc));

    music_vol_mute_btn_.Size({exp_g.music_vol_mute_hit.width, exp_g.music_vol_mute_hit.height});
    music_vol_mute_btn_.CenterPoint({exp_g.music_vol_mute_hit.width * 0.5f, exp_g.music_vol_mute_hit.height * 0.5f, 0.0f});
    music_vol_mute_btn_.Offset({exp_g.music_vol_mute_hit.x, exp_g.music_vol_mute_hit.y, 0.0f});
    const float mvw = exp_g.music_vol_track.width;
    const float mvh = exp_g.music_vol_track.height;
    music_vol_track_.Size({mvw, mvh});
    music_vol_track_.Offset({exp_g.music_vol_track.x, exp_g.music_vol_track.y, 0.0f});
    music_vol_clip_.Size({mvw, mvh});
    music_vol_clip_.CornerRadius({mvh * 0.5f, mvh * 0.5f});
    music_vol_fill_.Size({mvw, mvh});
    music_vol_fill_.Brush(mvol_brush);
    music_vol_fill_.Scale({vol_ratio, 1.0f, 1.0f});
    music_vol_track_.Opacity(state.device.audio_available ? 1.0f : 0.25f);
    music_vol_pct_visual_.Size({snap_size(42.0f), snap_size(16.0f)});
    music_vol_pct_visual_.Offset({
        snap(exp_g.local_body.right() - pad_h - 40.0f),
        snap(exp_g.music_vol_track.center_y() - 8.0f),
        0.0f});
    if (r.music_vol_pct) {
        music_vol_pct_visual_.Brush(make_surface_brush(r.music_vol_pct, true));
    }

    sync_seek_or_volume_row(state, animate_row_swap);

    hud_group_.Size({hud_g.local_body.width, hud_g.local_body.height});
    hud_group_.Offset({snap(hud_g.local_body.x), snap(hud_g.local_body.y), 0.0f});
    if (state.hud.has_value()) {
        if (r.hud_icon) hud_icon_.Brush(make_surface_brush(r.hud_icon, false));
        if (r.hud_text) hud_text_.Brush(make_surface_brush(r.hud_text, true));
        const float cy = hud_g.local_body.height * 0.5f;
        hud_icon_.Offset({snap(14.0f), snap(cy - 12.0f), 0.0f});
        hud_text_.Size({snap_size(46.0f), snap_size(20.0f)});
        hud_text_.Offset({snap(hud_g.local_body.width - 58.0f), snap(cy - 10.0f), 0.0f});

        const float bx = 46.0f;
        const float bw = std::max(40.0f, hud_g.local_body.width - 110.0f);
        const float bh = 6.0f;
        hud_bar_track_.Size({bw, bh});
        hud_bar_track_.Offset({bx, cy - bh * 0.5f, 0.0f});
        hud_bar_clip_.Size({bw, bh});
        hud_bar_clip_.CornerRadius({bh * 0.5f, bh * 0.5f});
        hud_bar_fill_.Size({bw, bh});
        const bool is_mute = (state.hud->kind == core::HudKind::Mute);
        hud_bar_fill_.Brush(compositor_.CreateColorBrush(
            is_mute ? make_color(core::WARNING_AMBER) : make_color(core::FALLBACK_ACCENT)));
        const float hr = is_mute ? 0.0f : std::clamp(static_cast<float>(state.hud->value_pct) / 100.0f, 0.0f, 1.0f);
        hud_bar_fill_.Scale({hr, 1.0f, 1.0f});
    }
}

void IslandCompositor::sync_media_brushes_and_positions(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    if (!state.media.has_value()) {
        return;
    }
    const auto& track = *state.media;
    const auto& r = surfaces_->resources();
    const float compact_w_override = measure_compact_width_dip(state);
    const auto compact_g = core::compute_geometry(
        state.config.shape, core::VisualState::CompactMusic, state.config.scale, work_area, dpi_scale,
        false, core::PanelTab::Music, true, false, false, 2, compact_w_override);
    const bool lyrics_open = state.config.lyrics_enabled && state.media.has_value();
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, work_area, dpi_scale,
        lyrics_open, core::PanelTab::Music, true, false, multi_sess);
    const float f = core::scale_factor(state.config.scale);

    cover_visual_.Brush(make_surface_brush(r.cover_art, false));
    play_visual_.Brush(make_surface_brush(track.playing ? r.pause_btn : r.play_btn, false));
    if (r.app_badge) {
        app_badge_visual_.Size({exp_g.badge_rect.width, exp_g.badge_rect.height});
        app_badge_visual_.Brush(make_surface_brush(r.app_badge, false));
    }
    title_compact_.Brush(make_surface_brush(r.title_compact, true));
    title_expanded_.Brush(make_surface_brush(r.title_expanded, true));
    artist_visual_.Brush(make_surface_brush(r.artist_line, true));
    time_elapsed_.Brush(make_surface_brush(r.time_elapsed, true));
    time_duration_.Brush(make_surface_brush(r.time_duration, true));
    if (r.lyric_line) lyric_line_visual_.Brush(make_surface_brush(r.lyric_line, true));
    if (r.lyric_icon_on && r.lyric_icon_off) {
        lyric_btn_visual_.Brush(make_surface_brush(
            state.config.lyrics_enabled ? r.lyric_icon_on : r.lyric_icon_off, false));
    }
    if (r.music_vol_icon_on && r.music_vol_icon_off) {
        music_vol_btn_visual_.Brush(make_surface_brush(
            state.music_volume_open ? r.music_vol_icon_on : r.music_vol_icon_off, false));
    }

    auto accent_brush = compositor_.CreateColorBrush(make_color(track.accent));
    seek_fill_.Brush(accent_brush);
    for (int i = 0; i < 5; ++i) {
        const uint8_t a = (i == 2) ? 255 : (i == 1 || i == 3) ? 220 : 185;
        wave_bars_[i].Brush(compositor_.CreateColorBrush(make_color(track.accent, a)));
    }

    auto snap_size_dip = [&](float dip) {
        return std::max(4.0f, std::ceil(dip * dpi_scale)) / dpi_scale;
    };
    auto snap_pos_dip = [&](float dip) {
        return std::round(dip * dpi_scale) / dpi_scale;
    };

    title_compact_.Size({snap_size_dip(compact_g.title_w), snap_size_dip(compact_g.title_h)});
    if (state.visual_state != core::VisualState::CompactMusic) {
        title_compact_.Offset({snap_pos_dip(compact_g.title_x), snap_pos_dip(compact_g.title_y), 0.0f});
    }

    title_expanded_.Size({snap_size_dip(exp_g.title_w), snap_size_dip(exp_g.title_h)});
    title_expanded_.Offset({snap_pos_dip(exp_g.title_x), snap_pos_dip(exp_g.title_y), 0.0f});

    const float artist_w = exp_g.title_w;
    artist_visual_.Size({snap_size_dip(artist_w), snap_size_dip(18.0f * f)});
    artist_visual_.Offset({snap_pos_dip(exp_g.title_x), snap_pos_dip(exp_g.title_y + 21.0f * f), 0.0f});

    seek_left_dip_ = exp_g.seek_track.x;
    seek_width_dip_ = exp_g.seek_track.width;
    seek_center_y_dip_ = exp_g.seek_track.center_y();

    seek_track_.Size({exp_g.seek_track.width, exp_g.seek_track.height});
    seek_track_.Offset({exp_g.seek_track.x, exp_g.seek_track.y, 0.0f});
    seek_track_.CenterPoint({exp_g.seek_track.width * 0.5f, exp_g.seek_track.height * 0.5f, 0.0f});
    seek_clip_.Size({exp_g.seek_track.width, exp_g.seek_track.height});
    seek_clip_.CornerRadius({exp_g.seek_track.height * 0.5f, exp_g.seek_track.height * 0.5f});
    seek_fill_.Size({exp_g.seek_track.width, exp_g.seek_track.height});

    time_elapsed_.Size({snap_size_dip(42.0f), snap_size_dip(16.0f)});
    time_elapsed_.Offset({snap_pos_dip(exp_g.time_elapsed_x), snap_pos_dip(exp_g.time_y), 0.0f});
    time_duration_.Size({snap_size_dip(42.0f), snap_size_dip(16.0f)});
    time_duration_.Offset({snap_pos_dip(exp_g.time_duration_x), snap_pos_dip(exp_g.time_y), 0.0f});

    lyric_divider_visual_.Opacity(0.0f);
    if (lyrics_open) {
        lyric_line_visual_.Size({snap_size_dip(exp_g.lyric_rect.width), snap_size_dip(exp_g.lyric_rect.height)});
        lyric_line_visual_.Offset({snap_pos_dip(exp_g.lyric_rect.x), snap_pos_dip(exp_g.lyric_rect.y), 0.0f});
        lyric_line_visual_.Opacity(1.0f);
    } else {
        lyric_line_visual_.Opacity(0.0f);
    }

    lyric_hover_bg_.Offset({exp_g.lyric_hit.center_x() - 16.0f, exp_g.lyric_hit.center_y() - 16.0f, 0.0f});
    lyric_btn_visual_.Size({exp_g.lyric_hit.width, exp_g.lyric_hit.height});
    lyric_btn_visual_.Offset({exp_g.lyric_hit.x, exp_g.lyric_hit.y, 0.0f});
    lyric_btn_visual_.CenterPoint({exp_g.lyric_hit.width * 0.5f, exp_g.lyric_hit.height * 0.5f, 0.0f});

    music_vol_hover_bg_.Offset({exp_g.music_vol_hit.center_x() - 16.0f, exp_g.music_vol_hit.center_y() - 16.0f, 0.0f});
    music_vol_btn_visual_.Size({exp_g.music_vol_hit.width, exp_g.music_vol_hit.height});
    music_vol_btn_visual_.Offset({exp_g.music_vol_hit.x, exp_g.music_vol_hit.y, 0.0f});
    music_vol_btn_visual_.CenterPoint({exp_g.music_vol_hit.width * 0.5f, exp_g.music_vol_hit.height * 0.5f, 0.0f});

    prev_hover_bg_.Offset({exp_g.prev_hit.center_x() - 16.0f, exp_g.prev_hit.center_y() - 16.0f, 0.0f});
    play_hover_bg_.Offset({exp_g.play_hit.center_x() - 17.0f, exp_g.play_hit.center_y() - 17.0f, 0.0f});
    next_hover_bg_.Offset({exp_g.next_hit.center_x() - 16.0f, exp_g.next_hit.center_y() - 16.0f, 0.0f});

    prev_visual_.Size({exp_g.prev_hit.width, exp_g.prev_hit.height});
    prev_visual_.Offset({exp_g.prev_hit.x, exp_g.prev_hit.y, 0.0f});
    prev_visual_.CenterPoint({exp_g.prev_hit.width * 0.5f, exp_g.prev_hit.height * 0.5f, 0.0f});

    play_visual_.Size({exp_g.play_hit.width, exp_g.play_hit.height});
    play_visual_.Offset({exp_g.play_hit.x, exp_g.play_hit.y, 0.0f});
    play_visual_.CenterPoint({exp_g.play_hit.width * 0.5f, exp_g.play_hit.height * 0.5f, 0.0f});

    next_visual_.Size({exp_g.next_hit.width, exp_g.next_hit.height});
    next_visual_.Offset({exp_g.next_hit.x, exp_g.next_hit.y, 0.0f});
    next_visual_.CenterPoint({exp_g.next_hit.width * 0.5f, exp_g.next_hit.height * 0.5f, 0.0f});

    prev_visual_.Opacity(track.can_prev ? 1.0f : 0.28f);
    play_visual_.Opacity(track.can_play_pause ? 1.0f : 0.28f);
    next_visual_.Opacity(track.can_next ? 1.0f : 0.28f);

    if (multi_sess) {
        session_prev_visual_.Offset({
            exp_g.session_prev_hit.x + (exp_g.session_prev_hit.width - 24.0f) * 0.5f,
            exp_g.session_prev_hit.y + (exp_g.session_prev_hit.height - 24.0f) * 0.5f,
            0.0f});
        session_next_visual_.Offset({
            exp_g.session_next_hit.x + (exp_g.session_next_hit.width - 24.0f) * 0.5f,
            exp_g.session_next_hit.y + (exp_g.session_next_hit.height - 24.0f) * 0.5f,
            0.0f});
    }
    sync_session_arrows_visibility(state, false);
    sync_seek_or_volume_row(state, false);
}

void IslandCompositor::sync_seek_or_volume_row(const core::AppState& state, bool animate_row_swap) {
    const bool seek_avail = state.media.has_value() && state.media->can_seek && state.media->duration_sec > 0;
    const bool show_vol_row = state.music_volume_open;
    const float vol_op = show_vol_row ? 1.0f : 0.0f;
    const float seek_vis = (!show_vol_row && seek_avail) ? 1.0f : 0.0f;

    if (animate_row_swap && !state.effective_reduced_motion()) {
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
        const int dur = state.config.slow_motion ? 520 : 160;
        auto fade_to = [&](auto&& vis, float target) {
            auto fa = compositor_.CreateScalarKeyFrameAnimation();
            fa.InsertKeyFrame(1.0f, target, ease);
            fa.Duration(std::chrono::milliseconds(dur));
            vis.StartAnimation(L"Opacity", fa);
        };
        fade_to(music_vol_row_, vol_op);
        fade_to(seek_track_, seek_vis);
        fade_to(seek_thumb_, seek_vis);
        fade_to(time_elapsed_, seek_vis);
        fade_to(time_duration_, seek_vis);
    } else {
        music_vol_row_.Opacity(vol_op);
        seek_track_.Opacity(seek_vis);
        seek_thumb_.Opacity(seek_vis);
        time_elapsed_.Opacity(seek_vis);
        time_duration_.Opacity(seek_vis);
    }
}

void IslandCompositor::sync_session_arrows_visibility(const core::AppState& state, bool animate) {
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const bool show = multi_sess &&
        (state.visual_state == core::VisualState::Expanded) &&
        !state.mode_grid_open &&
        (state.active_mode == core::PanelMode::Music) &&
        state.media.has_value() &&
        (state.hover_inside || state.panel_pinned);
    if (animate && show == arrows_visible_) return;
    arrows_visible_ = show;
    const float op = show ? 1.0f : 0.0f;
    if (animate && !state.effective_reduced_motion()) {
        auto anim = compositor_.CreateScalarKeyFrameAnimation();
        anim.InsertKeyFrame(1.0f, op);
        anim.Duration(std::chrono::milliseconds(160));
        session_prev_visual_.StartAnimation(L"Opacity", anim);
        session_next_visual_.StartAnimation(L"Opacity", anim);
    } else {
        session_prev_visual_.StopAnimation(L"Opacity");
        session_next_visual_.StopAnimation(L"Opacity");
        session_prev_visual_.Opacity(op);
        session_next_visual_.Opacity(op);
    }
}

void IslandCompositor::reset_hover_visuals() {
    if (hovered_zone_ == core::HitZone::Outside) {
        return;
    }
    hovered_zone_ = core::HitZone::Outside;
    header_mode_hover_bg_.Opacity(0.0f);
    header_pin_hover_bg_.Opacity(0.0f);
    header_settings_hover_bg_.Opacity(0.0f);
    header_mode_visual_.Scale({1.0f, 1.0f, 1.0f});
    header_pin_visual_.Scale({1.0f, 1.0f, 1.0f});
    header_settings_visual_.Scale({1.0f, 1.0f, 1.0f});
    for (size_t i = 0; i < core::MODE_COUNT; ++i) {
        grid_hover_bgs_[i].Opacity(0.0f);
        grid_tile_visuals_[i].Scale({1.0f, 1.0f, 1.0f});
    }
    lyric_hover_bg_.Opacity(0.0f);
    prev_hover_bg_.Opacity(0.0f);
    play_hover_bg_.Opacity(0.0f);
    next_hover_bg_.Opacity(0.0f);
    music_vol_hover_bg_.Opacity(0.0f);
    lyric_btn_visual_.Scale({1.0f, 1.0f, 1.0f});
    prev_visual_.Scale({1.0f, 1.0f, 1.0f});
    play_visual_.Scale({1.0f, 1.0f, 1.0f});
    next_visual_.Scale({1.0f, 1.0f, 1.0f});
    music_vol_btn_visual_.Scale({1.0f, 1.0f, 1.0f});
    music_vol_mute_btn_.Scale({1.0f, 1.0f, 1.0f});
    device_mute_btn_.Scale({1.0f, 1.0f, 1.0f});
    session_prev_visual_.Scale({1.0f, 1.0f, 1.0f});
    session_next_visual_.Scale({1.0f, 1.0f, 1.0f});
    seek_track_.Scale({1.0f, 1.0f, 1.0f});
    seek_thumb_.Scale({0.68f, 0.68f, 1.0f});
}

void IslandCompositor::sync_playback_progress(
    const core::AppState& state, float dpi_scale, bool update_text_surface) {
    if (!state.media.has_value()) {
        return;
    }
    const auto& track = *state.media;
    const auto& r = surfaces_->resources();
    if (r.play_btn && r.pause_btn && last_playing_ != track.playing) {
        play_visual_.Brush(compositor_.CreateSurfaceBrush(track.playing ? r.pause_btn : r.play_btn));
    }
    seek_ratio_ = (track.duration_sec > 0)
        ? std::clamp(static_cast<float>(track.position_sec) / static_cast<float>(track.duration_sec), 0.0f, 1.0f)
        : 0.0f;
    seek_fill_.Scale({seek_ratio_, 1.0f, 1.0f});
    seek_thumb_.Offset({seek_left_dip_ + seek_ratio_ * seek_width_dip_ - 5.0f, seek_center_y_dip_ - 5.0f, 0.0f});

    if (update_text_surface) {
        surfaces_->update_time_labels(track.position_sec, track.duration_sec, dpi_scale, state.high_contrast);
    }
}

void IslandCompositor::ScrubPlaybackLive(const core::AppState& state, float dpi_scale, bool update_text) {
    sync_playback_progress(state, dpi_scale, update_text);
    ++commits_;
}

void IslandCompositor::set_wave_animation(bool playing, bool compact_visible, bool reduced_motion, bool /*trigger_pulse*/) {
    static constexpr float kPlayingRest[5] = {0.46f, 0.84f, 1.00f, 0.72f, 0.38f};
    if (playing && compact_visible && !reduced_motion) {
        if (!wave_running_) {
            const int durations[5] = {470, 390, 560, 430, 510};
            const float mins[5] = {0.26f, 0.36f, 0.44f, 0.30f, 0.24f};
            const float maxs[5] = {0.72f, 0.96f, 1.00f, 0.88f, 0.68f};
            auto ease = compositor_.CreateCubicBezierEasingFunction({0.42f, 0.0f}, {0.58f, 1.0f});
            for (int i = 0; i < 5; ++i) {
                auto anim = compositor_.CreateVector3KeyFrameAnimation();
                anim.InsertKeyFrame(0.0f, {1.0f, mins[i], 1.0f}, ease);
                anim.InsertKeyFrame(0.5f, {1.0f, maxs[i], 1.0f}, ease);
                anim.InsertKeyFrame(1.0f, {1.0f, mins[i], 1.0f}, ease);
                anim.Duration(std::chrono::milliseconds(durations[i]));
                anim.IterationBehavior(AnimationIterationBehavior::Forever);
                wave_bars_[i].StartAnimation(L"Scale", anim);
            }
            wave_running_ = true;
        }
        return;
    }
    if (wave_running_) {
        for (int i = 0; i < 5; ++i) {
            wave_bars_[i].StopAnimation(L"Scale");
            wave_bars_[i].Scale({1.0f, playing ? kPlayingRest[i] : 0.22f, 1.0f});
        }
        wave_running_ = false;
    } else {
        for (int i = 0; i < 5; ++i) {
            wave_bars_[i].Scale({1.0f, playing ? kPlayingRest[i] : 0.22f, 1.0f});
        }
    }
}

void IslandCompositor::sync_focus_ring(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    if (keyboard_focus_zone_ == core::HitZone::Outside ||
        state.visual_state != core::VisualState::Expanded ||
        state.mode_grid_open) {
        focus_ring_visual_.Opacity(0.0f);
        return;
    }
    const auto g = compute_expanded_geom(state, dpi_scale, work_area);
    core::RectDip rc{};
    float rad = 10.0f;
    switch (keyboard_focus_zone_) {
        case core::HitZone::HeaderMode: rc = g.header_mode_hit; rad = 14.0f; break;
        case core::HitZone::HeaderPin: rc = g.header_pin_hit; rad = 16.0f; break;
        case core::HitZone::HeaderSettings: rc = g.header_settings_hit; rad = 16.0f; break;
        case core::HitZone::SessionPrev: rc = g.session_prev_hit; rad = 16.0f; break;
        case core::HitZone::SessionNext: rc = g.session_next_hit; rad = 16.0f; break;
        case core::HitZone::MusicLyric: rc = g.lyric_hit; rad = 18.0f; break;
        case core::HitZone::Prev: rc = g.prev_hit; rad = 18.0f; break;
        case core::HitZone::PlayPause: rc = g.play_hit; rad = 20.5f; break;
        case core::HitZone::Next: rc = g.next_hit; rad = 18.0f; break;
        case core::HitZone::MusicVolume: rc = g.music_vol_hit; rad = 18.0f; break;
        case core::HitZone::DeviceMute:
            rc = (state.active_mode == core::PanelMode::Device) ? g.device_mute_hit : g.music_vol_mute_hit;
            rad = 16.0f;
            break;
        default:
            focus_ring_visual_.Opacity(0.0f);
            return;
    }
    if (rc.width <= 0.0f || rc.height <= 0.0f) {
        focus_ring_visual_.Opacity(0.0f);
        return;
    }
    focus_ring_visual_.Size({rc.width, rc.height});
    focus_ring_visual_.Offset({rc.x, rc.y, 0.0f});
    focus_ring_geom_.Size({rc.width, rc.height});
    focus_ring_geom_.CornerRadius({rad, rad});
    focus_ring_visual_.Opacity(1.0f);
}

uint64_t IslandCompositor::ApplyState(
    const core::AppState& state,
    const core::AppEffects& effects,
    float dpi_scale,
    const core::WorkAreaDip& work_area,
    int track_switch_dir,
    core::ShellStart start) {
    const bool width_changed = cached_work_area_.width != work_area.width;
    cached_work_area_ = work_area;
    surfaces_->set_work_area(work_area);
    surfaces_->check_or_recover_device(dpi_scale, state);

    const bool expanded = (state.visual_state == core::VisualState::Expanded);
    const bool hud_active = (state.visual_state == core::VisualState::Hud);
    const bool compact = (state.visual_state == core::VisualState::CompactMusic);
    const bool idle = (state.visual_state == core::VisualState::Idle);
    const bool hidden = (state.visual_state == core::VisualState::Hidden);
    const bool reduced = state.effective_reduced_motion();
    const bool immediate = effects.immediate || reduced;
    const bool slow_motion = state.config.slow_motion;
    const bool show_music_hero = state.media.has_value() &&
        (compact || (expanded && !state.mode_grid_open && state.active_mode == core::PanelMode::Music)) &&
        !hidden && !hud_active;

    if (hidden && !effects.visual_changed && !effects.theme_changed) {
        if (wave_running_) {
            set_wave_animation(false, false, true, false);
        }
        return anim_gen_;
    }

    const bool shape_or_scale_changed = (last_shape_ != state.config.shape || last_scale_ != state.config.scale);
    bool lyric_line_changed = false;

    if (effects.grid_changed && !effects.visual_changed && !effects.track_changed &&
        !effects.theme_changed && !effects.mode_changed && state.mode_grid_open) {
        // Keyboard focus changes must not restart the shell or grid entrance.
        surfaces_->rebuild_grid_surfaces(state, dpi_scale);
        sync_grid_brushes_and_positions(state, dpi_scale, work_area);
        ++commits_;
        return anim_gen_;
    }
    if (effects.theme_changed || shape_or_scale_changed || width_changed) {
        surfaces_->rebuild_chrome_and_tabs(dpi_scale, state);
        surfaces_->rebuild_header_surfaces(state, dpi_scale);
        if (state.mode_grid_open) surfaces_->rebuild_grid_surfaces(state, dpi_scale);
        surfaces_->rebuild_media_surfaces(state, dpi_scale);
        surfaces_->rebuild_device_surfaces(state, dpi_scale);
        surfaces_->rebuild_hud_surfaces(state, dpi_scale);
        surfaces_->update_idle_status(state, dpi_scale);
        lyric_line_changed = surfaces_->update_lyric_surface(state, dpi_scale);
        surfaces_->update_music_volume_label(state, dpi_scale);
        sync_static_chrome_brushes(state);
        sync_header_brushes_and_positions(state, dpi_scale, work_area);
        sync_grid_brushes_and_positions(state, dpi_scale, work_area);
        sync_media_brushes_and_positions(state, dpi_scale, work_area);
        sync_device_and_hud_brushes(state, dpi_scale, work_area, false);
    } else {
        if (effects.clock_changed) {
            surfaces_->update_idle_status(state, dpi_scale);
        }
        if (effects.clock_changed || effects.header_changed || effects.mode_changed || effects.grid_changed || effects.track_changed) {
            surfaces_->rebuild_header_surfaces(state, dpi_scale);
            sync_header_brushes_and_positions(state, dpi_scale, work_area);
        }
        if (state.mode_grid_open && (effects.grid_changed || effects.mode_changed ||
            effects.device_changed || effects.track_changed)) {
            surfaces_->rebuild_grid_surfaces(state, dpi_scale);
            sync_grid_brushes_and_positions(state, dpi_scale, work_area);
        }
        if (effects.track_changed || state.config.lyrics_enabled != last_lyrics_enabled_) {
            surfaces_->rebuild_media_surfaces(state, dpi_scale);
            lyric_line_changed = surfaces_->update_lyric_surface(state, dpi_scale);
            sync_media_brushes_and_positions(state, dpi_scale, work_area);
            sync_device_and_hud_brushes(state, dpi_scale, work_area, false);
        } else if (effects.lyrics_changed && state.config.lyrics_enabled) {
            // Text-only updates reuse the bound drawing surface.
            lyric_line_changed = surfaces_->update_lyric_surface(state, dpi_scale);
            if (surfaces_->update_compact_title_surface(state, dpi_scale)) {
                sync_media_brushes_and_positions(state, dpi_scale, work_area);
            }
        }
        if (effects.device_changed || effects.hud_changed) {
            if (effects.device_changed) {
                surfaces_->rebuild_device_surfaces(state, dpi_scale);
                surfaces_->update_music_volume_label(state, dpi_scale);
            }
            if (effects.hud_changed) surfaces_->rebuild_hud_surfaces(state, dpi_scale);
            const bool vol_row_toggled = (last_music_vol_open_ != state.music_volume_open);
            sync_device_and_hud_brushes(state, dpi_scale, work_area, vol_row_toggled);
        }
    }

    if (effects.visual_changed || effects.tab_changed || effects.mode_changed || effects.grid_changed ||
        effects.theme_changed || effects.track_changed || shape_or_scale_changed) {
        sync_content_visibility(state, effects, dpi_scale, work_area);
    }

    const bool switching_lyrics = expanded && last_visual_ == core::VisualState::Expanded &&
        state.config.lyrics_enabled != last_lyrics_enabled_;
    last_lyrics_enabled_ = state.config.lyrics_enabled;
    // Animate lyric line rise + fade ONLY when the active lyric line/text actually changed (MOTION_SPEC 180-320ms, 7 DIP rise)
    if (lyric_line_changed && expanded && show_music_hero && state.config.lyrics_enabled && !immediate) {
        const auto exp_g = compute_expanded_geom(state, dpi_scale, work_area);
        const float lx = std::round(exp_g.lyric_rect.x * dpi_scale) / dpi_scale;
        const float ly = std::round(exp_g.lyric_rect.y * dpi_scale) / dpi_scale;
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.20f, 0.75f}, {0.20f, 1.0f});
        const int mul = slow_motion ? 4 : 1;

        auto fa = compositor_.CreateScalarKeyFrameAnimation();
        fa.InsertKeyFrame(0.0f, 0.0f, ease);
        fa.InsertKeyFrame(1.0f, 1.0f, ease);
        fa.Duration(std::chrono::milliseconds(240 * mul));
        lyric_line_visual_.StartAnimation(L"Opacity", fa);

        auto sa = compositor_.CreateVector3KeyFrameAnimation();
        sa.InsertKeyFrame(0.0f, float3{lx, ly + 7.0f, 0.0f}, ease);
        sa.InsertKeyFrame(1.0f, float3{lx, ly, 0.0f}, ease);
        sa.Duration(std::chrono::milliseconds(240 * mul));
        lyric_line_visual_.StartAnimation(L"Offset", sa);
    }

    sync_playback_progress(state, dpi_scale, expanded && !state.mode_grid_open && state.active_mode == core::PanelMode::Music);
    sync_session_arrows_visibility(state, !immediate);
    sync_focus_ring(state, dpi_scale, work_area);

    const bool playing = state.media.has_value() && state.media->playing;
    const bool trigger_wave = playing && show_music_hero &&
        (effects.track_changed || (effects.visual_changed && expanded) || (!last_playing_ && playing));

    // Directional slide on session switch (38 DIP) or track Prev/Next (20 DIP)
    const int slide_px = (effects.session_switch_dir != 0) ? (effects.session_switch_dir * 38)
        : (track_switch_dir != 0) ? (track_switch_dir * 20)
        : 0;
    if (effects.track_changed && slide_px != 0 && !immediate && show_music_hero) {
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.18f, 0.86f}, {0.20f, 1.0f});
        const int mul = slow_motion ? 4 : 1;
        const int dur_ms = (effects.session_switch_dir != 0) ? 290 : 180;
        auto fade = compositor_.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0.0f, 0.18f, ease);
        fade.InsertKeyFrame(1.0f, 1.0f, ease);
        fade.Duration(std::chrono::milliseconds(dur_ms * mul));
        cover_visual_.StartAnimation(L"Opacity", fade);

        auto slide_meta = compositor_.CreateVector3KeyFrameAnimation();
        slide_meta.InsertKeyFrame(0.0f, float3{static_cast<float>(slide_px), 0.0f, 0.0f}, ease);
        slide_meta.InsertKeyFrame(1.0f, float3{0.0f, 0.0f, 0.0f}, ease);
        slide_meta.Duration(std::chrono::milliseconds(dur_ms * mul));
        meta_layer_.StartAnimation(L"Offset", slide_meta);
        if (compact) title_compact_.StartAnimation(L"Opacity", fade);
    }

    const bool compact_wave = state.media.has_value() && compact && !hidden && !hud_active &&
        (playing || state.config.lyrics_enabled);
    if (!effects.visual_changed && !effects.track_changed && !effects.tab_changed &&
        !effects.mode_changed && !effects.grid_changed && !effects.theme_changed && !effects.hud_changed &&
        !(effects.lyrics_changed && compact)) {
        set_wave_animation(playing, compact_wave, reduced, trigger_wave);
        last_playing_ = playing;
        last_reduced_motion_ = reduced;
        last_music_vol_open_ = state.music_volume_open;
        if (effects.playback_ticked || effects.clock_changed || effects.device_changed ||
            effects.lyrics_changed || effects.header_changed || effects.grid_changed) {
            ++commits_;
        }
        return anim_gen_;
    }

    if (immediate) {
        stop_all_animations();
    }

    const bool shell_only_resize = (effects.tab_changed || effects.mode_changed || effects.grid_changed) &&
        (last_visual_ == core::VisualState::Expanded) && expanded;

    const uint64_t gen = ++anim_gen_;
    CompositionScopedBatch batch{nullptr};
    if (!immediate && settle_notify_msg_ != 0 && !shell_only_resize) {
        batch = compositor_.CreateScopedBatch(CompositionBatchTypes::Animation);
        batch.Completed([hwnd = hwnd_, msg = settle_notify_msg_, gen](auto&&, auto&&) {
            if (hwnd && IsWindow(hwnd)) {
                PostMessageW(hwnd, msg, static_cast<WPARAM>(gen), 0);
            }
        });
        ++anim_batches_;
    }

    const bool has_compact = state.media.has_value() && (state.media->playing || state.config.lyrics_enabled);
    const bool lyrics_open = expanded && !state.mode_grid_open && state.active_mode == core::PanelMode::Music &&
        state.config.lyrics_enabled && state.media.has_value();
    const core::VisualState geom_state = hidden
        ? (has_compact ? core::VisualState::CompactMusic : core::VisualState::Idle)
        : state.visual_state;
    const float compact_w_override = (geom_state == core::VisualState::CompactMusic)
        ? measure_compact_width_dip(state)
        : 0.0f;
    const bool multi_sess = (core::count_controllable_sessions(state.sessions) > 1);
    const auto g = core::compute_geometry(
        state.config.shape, geom_state, state.config.scale, work_area, dpi_scale,
        lyrics_open || (expanded && state.mode_grid_open && state.active_mode == core::PanelMode::Music && state.config.lyrics_enabled && state.media.has_value()),
        state.active_tab, state.media.has_value(), state.mode_grid_open, multi_sess,
        static_cast<int>(state.grid_modes.size()), compact_w_override);
    const auto& m = g.metrics;
    if (expanded) {
        props_.InsertScalar(L"PanelHeight", m.height);
        props_.InsertScalar(L"PanelWidth", m.width);
        props_.InsertScalar(L"WidthRange", 88.0f * core::scale_factor(state.config.scale));
    }

    const bool compact_lyric_resize = compact && (last_visual_ == core::VisualState::CompactMusic) &&
        !effects.visual_changed;
    const bool is_opening = expanded && !shell_only_resize;
    const bool is_closing = !expanded && !shell_only_resize && !compact_lyric_resize;
    const auto w_tune = is_opening ? core::SELAT05_MOTION.open_width
        : is_closing ? core::SELAT05_MOTION.close_width
        : core::SELAT05_MOTION.tab_resize;
    const auto h_tune = is_opening ? core::SELAT05_MOTION.open_height
        : is_closing ? core::SELAT05_MOTION.close_height
        : core::SELAT05_MOTION.tab_resize;
    const auto r_tune = is_opening ? core::SELAT05_MOTION.open_radius : core::SELAT05_MOTION.close_radius;

    start_scalar_spring(L"Width", m.width, w_tune, slow_motion, immediate, start.width, start.initial_width);
    start_scalar_spring(L"Height", m.height, h_tune, slow_motion, immediate, start.height, start.initial_height);
    start_scalar_spring(L"CornerRadius", m.corner_radius, r_tune, slow_motion, immediate);

    const bool is_notch = (state.config.shape == core::OverlayShape::Notch);
    set_scalar_prop(L"IsNotch", is_notch ? 1.0f : 0.0f);
    start_scalar_spring(L"TopGap", m.top_gap, core::SELAT05_MOTION.auxiliary, slow_motion, immediate);
    const float ear_op = (is_notch && !hidden) ? 1.0f : 0.0f;
    const float shoulder = is_notch ? m.shoulder : 0.0f;
    start_scalar_spring(L"Shoulder", shoulder, core::SELAT05_MOTION.auxiliary, slow_motion, immediate);
    start_scalar_spring(L"EarOpacity", ear_op, {0.92f, 32}, slow_motion, immediate);

    const float idle_y = std::round((m.top_gap + (m.height - 22.0f) * 0.5f) * dpi_scale) / dpi_scale;
    start_scalar_spring(L"IdleY", idle_y, core::SELAT05_MOTION.auxiliary, slow_motion, immediate);

    const auto cov_g = (show_music_hero && expanded) || (expanded && state.mode_grid_open)
        ? g
        : core::compute_geometry(state.config.shape, core::VisualState::CompactMusic, state.config.scale, work_area, dpi_scale,
            false, core::PanelTab::Music, has_compact, false, false, 2, measure_compact_width_dip(state));
    start_scalar_spring(L"CoverX", cov_g.cover_x, w_tune, slow_motion, immediate);
    start_scalar_spring(L"CoverY", cov_g.cover_y, h_tune, slow_motion, immediate);
    start_scalar_spring(L"CoverSize", cov_g.cover_size, h_tune, slow_motion, immediate);
    start_scalar_spring(L"CoverRadius", cov_g.cover_radius, {0.86f, 50}, slow_motion, immediate);

    const float f = core::scale_factor(state.config.scale);
    const float wave_x = cov_g.compact_wave_x;
    const float wave_y = cov_g.local_body.y + cov_g.local_body.height * 0.5f - 7.0f;
    const float wave_sc = 1.0f;
    start_scalar_spring(L"WaveX", wave_x, w_tune, slow_motion, immediate);
    start_scalar_spring(L"WaveY", wave_y, h_tune, slow_motion, immediate);
    start_scalar_spring(L"WaveScale", wave_sc, core::SELAT05_MOTION.tab_resize, slow_motion, immediate);

    const float root_op = hidden ? 0.0f : 1.0f;
    const float idle_op = (idle && !hidden) ? 1.0f : 0.0f;
    const float compact_op = (compact && !hidden && has_compact) ? 1.0f : 0.0f;
    const float compact_wave_op = (compact && !hidden && has_compact) ? (playing ? 1.0f : 0.45f) : 0.0f;
    const float hero_op = show_music_hero ? 1.0f : 0.0f;
    const float exp_op = (expanded && !hidden) ? 1.0f : 0.0f;
    const float hud_op = (hud_active && !hidden) ? 1.0f : 0.0f;
    const float shadow_op = (expanded && !hidden && !state.high_contrast) ? 0.82f : 0.0f;

    const int mul = slow_motion ? 4 : 1;
    expanded_group_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.local_body.y + 20.0f, 0.0f});
    header_layer_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.header_mode_hit.center_y(), 0.0f});
    meta_layer_.CenterPoint({g.cover_x + 90.0f, g.cover_y + 24.0f, 0.0f});
    controls_layer_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.play_hit.center_y(), 0.0f});

    if (immediate) {
        const float sx = std::round(cov_g.title_x * dpi_scale) / dpi_scale;
        const float sy = std::round(cov_g.title_y * dpi_scale) / dpi_scale;
        root_.Opacity(root_op);
        shadow_visual_.Opacity(shadow_op);
        idle_clock_.Opacity(idle_op);
        idle_clock_.Scale(float3{1.0f, 1.0f, 1.0f});
        cover_visual_.Opacity(hero_op);
        title_compact_.Opacity(compact_op);
        title_compact_.Offset({sx, sy, 0.0f});
        wave_group_.Opacity(compact_wave_op);
        hud_group_.Opacity(hud_op);
        expanded_group_.Opacity(exp_op);
        header_layer_.Opacity(exp_op);
        meta_layer_.Opacity(hero_op);
        meta_layer_.Offset({0.0f, 0.0f, 0.0f});
        meta_layer_.Scale(float3{1.0f, 1.0f, 1.0f});
        controls_layer_.Opacity(hero_op);
        controls_layer_.Offset({0.0f, 0.0f, 0.0f});
        controls_layer_.Scale(float3{1.0f, 1.0f, 1.0f});
    } else {
        auto ease_out = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
        auto ease_in = compositor_.CreateCubicBezierEasingFunction({0.40f, 0.0f}, {0.20f, 1.0f});

        auto animate_op = [&](auto&& vis, float target, int delay_ms, int dur_ms, const auto& ease) {
            auto anim = compositor_.CreateScalarKeyFrameAnimation();
            anim.InsertKeyFrame(1.0f, target, ease);
            if (delay_ms > 0) anim.DelayTime(std::chrono::milliseconds(delay_ms * mul));
            anim.Duration(std::chrono::milliseconds(dur_ms * mul));
            vis.StartAnimation(L"Opacity", anim);
        };
        auto animate_vec3 = [&](auto&& vis, const wchar_t* prop, float3 from_val, float3 to_val, int delay_ms, int dur_ms, const auto& ease, bool use_from) {
            auto anim = compositor_.CreateVector3KeyFrameAnimation();
            if (use_from) anim.InsertKeyFrame(0.0f, from_val, ease);
            anim.InsertKeyFrame(1.0f, to_val, ease);
            if (delay_ms > 0) anim.DelayTime(std::chrono::milliseconds(delay_ms * mul));
            anim.Duration(std::chrono::milliseconds(dur_ms * mul));
            vis.StartAnimation(prop, anim);
        };

        animate_op(root_, root_op, 0, hidden ? 140 : 100, ease_out);
        animate_op(shadow_visual_, shadow_op, expanded ? 30 : 0, expanded ? 210 : 120, ease_out);
        animate_op(idle_clock_, idle_op, idle ? 90 : 0, idle ? 160 : 80, ease_out);
        animate_vec3(idle_clock_, L"Scale", float3{0.88f, 0.88f, 1.0f},
            idle ? float3{1.0f, 1.0f, 1.0f} : float3{0.85f, 0.85f, 1.0f}, 0, 150, ease_out, false);
        animate_op(cover_visual_, hero_op, show_music_hero ? 10 : 0, 145, ease_out);
        animate_op(wave_group_, compact_wave_op, compact && !compact_lyric_resize ? 90 : 0, compact ? 140 : 85, ease_out);
        animate_op(hud_group_, hud_op, hud_active ? 15 : 0, hud_active ? 160 : 140, ease_out);

        if (expanded) {
            expanded_group_.Opacity(1.0f);
            if (!shell_only_resize) {
                animate_op(title_compact_, 0.0f, 0, 95, ease_out);
                if (state.media.has_value()) {
                    animate_vec3(title_compact_, L"Offset",
                        float3{cov_g.title_x, cov_g.title_y, 0.0f},
                        float3{cov_g.title_x + 20.0f, cov_g.title_y + 18.0f, 0.0f},
                        0, 130, ease_out, false);
                }

                animate_op(header_layer_, 1.0f, 0, 145, ease_out);
                animate_op(meta_layer_, hero_op, 12, 145, ease_out);
                if (slide_px == 0) {
                    animate_vec3(meta_layer_, L"Offset", float3{}, float3{0.0f, 0.0f, 0.0f}, 12, 155, ease_out, false);
                }
                animate_vec3(meta_layer_, L"Scale", float3{}, float3{1.0f, 1.0f, 1.0f}, 12, 155, ease_out, false);

                animate_op(controls_layer_, hero_op, 24, 145, ease_out);
                animate_vec3(controls_layer_, L"Offset", float3{}, float3{0.0f, 0.0f, 0.0f}, 24, 155, ease_out, false);
                animate_vec3(controls_layer_, L"Scale", float3{}, float3{1.0f, 1.0f, 1.0f}, 24, 155, ease_out, false);
            } else {
                animate_op(meta_layer_, hero_op, 0, 150, ease_out);
                animate_op(controls_layer_, hero_op, 0, 150, ease_out);
                if (switching_lyrics) {
                    const float dy = state.config.lyrics_enabled ? (-62.0f * f) : (62.0f * f);
                    animate_vec3(controls_layer_, L"Offset", float3{0.0f, dy, 0.0f}, float3{0.0f, 0.0f, 0.0f}, 0, 260, ease_out, true);
                }
            }
        } else {
            reset_hover_visuals();

            animate_op(controls_layer_, 0.0f, 0, 85, ease_in);
            animate_vec3(controls_layer_, L"Offset", float3{}, float3{0.0f, -4.0f, 0.0f}, 0, 100, ease_in, false);
            animate_vec3(controls_layer_, L"Scale", float3{}, float3{0.92f, 0.92f, 1.0f}, 0, 100, ease_in, false);

            animate_op(meta_layer_, 0.0f, 10, 95, ease_in);
            animate_vec3(meta_layer_, L"Offset", float3{}, float3{-10.0f, -12.0f, 0.0f}, 10, 105, ease_in, false);

            animate_op(header_layer_, 0.0f, 10, 90, ease_in);
            animate_op(grid_layer_, 0.0f, 0, 90, ease_in);

            animate_op(title_compact_, compact_op, compact_lyric_resize ? 0 : 90, 140, ease_out);
            if (compact && has_compact) {
                const float sx = std::round(cov_g.title_x * dpi_scale) / dpi_scale;
                const float sy = std::round(cov_g.title_y * dpi_scale) / dpi_scale;
                animate_vec3(title_compact_, L"Offset", float3{}, float3{sx, sy, 0.0f},
                    compact_lyric_resize ? 0 : 85, compact_lyric_resize ? 220 : 145, ease_out, false);
            }
        }
    }

    if (batch) {
        batch.End();
    }

    set_wave_animation(playing, compact_wave, reduced, trigger_wave);
    last_visual_ = state.visual_state;
    last_shape_ = state.config.shape;
    last_scale_ = state.config.scale;
    last_mode_ = state.active_mode;
    last_grid_open_ = state.mode_grid_open;
    last_playing_ = playing;
    last_reduced_motion_ = reduced;
    last_slow_motion_ = state.config.slow_motion;
    last_music_vol_open_ = state.music_volume_open;
    ++commits_;
    return gen;
}

void IslandCompositor::SetHoveredZone(core::HitZone zone, bool force) {
    if (!force && hovered_zone_ == zone) {
        return;
    }
    const auto old = hovered_zone_;
    hovered_zone_ = zone;
    auto fade = [&](core::HitZone key, auto& pill) {
        if (!force && key != old && key != zone) return;
        const bool active = key == zone;
        if (last_reduced_motion_) {
            pill.Opacity(active ? 1.0f : 0.0f);
            return;
        }
        auto fa = compositor_.CreateScalarKeyFrameAnimation();
        fa.InsertKeyFrame(1.0f, active ? 1.0f : 0.0f);
        fa.Duration(std::chrono::milliseconds(active ? 120 : 165));
        pill.StartAnimation(L"Opacity", fa);
    };
    using Zone = core::HitZone;
    fade(Zone::HeaderMode, header_mode_hover_bg_);
    fade(Zone::HeaderPin, header_pin_hover_bg_);
    fade(Zone::HeaderSettings, header_settings_hover_bg_);
    for (int i = 0; i < static_cast<int>(core::MODE_COUNT); ++i) {
        fade(core::grid_zone_for_index(i), grid_hover_bgs_[i]);
    }
    fade(Zone::MusicLyric, lyric_hover_bg_);
    fade(Zone::Prev, prev_hover_bg_);
    fade(Zone::PlayPause, play_hover_bg_);
    fade(Zone::Next, next_hover_bg_);
    fade(Zone::MusicVolume, music_vol_hover_bg_);
    if (old != zone) BounceZone(old, false);
    BounceZone(zone, false);

    if (force || old == Zone::SeekBar || zone == Zone::SeekBar) {
        const bool over = zone == Zone::SeekBar;
        auto scale = [&](auto& visual, float3 target) {
            if (last_reduced_motion_) {
                visual.Scale(target);
                return;
            }
            auto anim = compositor_.CreateVector3KeyFrameAnimation();
            anim.InsertKeyFrame(1.0f, target);
            anim.Duration(std::chrono::milliseconds(over ? 110 : 155));
            visual.StartAnimation(L"Scale", anim);
        };
        scale(seek_track_, {1.0f, over ? 1.6f : 1.0f, 1.0f});
        const float thumb = over ? 1.13f : 0.68f;
        scale(seek_thumb_, {thumb, thumb, 1.0f});
    }
    ++commits_;
}

void IslandCompositor::SetKeyboardFocusZone(
    core::HitZone zone, const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    if (keyboard_focus_zone_ == zone) {
        return;
    }
    keyboard_focus_zone_ = zone;
    sync_focus_ring(state, dpi_scale, work_area);
    ++commits_;
}

void IslandCompositor::BounceZone(core::HitZone zone, bool pressed_down) {
    if (last_reduced_motion_) return;

    SpriteVisual target{nullptr};
    float rest = 1.0f;
    if (core::is_grid_cell_zone(zone)) {
        const int idx = core::grid_cell_index(zone);
        if (idx >= 0 && idx < static_cast<int>(core::MODE_COUNT)) {
            target = grid_tile_visuals_[idx];
        }
    } else {
        switch (zone) {
            case core::HitZone::HeaderMode:
                target = header_mode_visual_;
                rest = 1.0f;
                break;
            case core::HitZone::HeaderPin:
                target = header_pin_visual_;
                rest = (hovered_zone_ == core::HitZone::HeaderPin) ? 1.035f : 1.0f;
                break;
            case core::HitZone::HeaderSettings:
                target = header_settings_visual_;
                rest = (hovered_zone_ == core::HitZone::HeaderSettings) ? 1.035f : 1.0f;
                break;
            case core::HitZone::Prev:
                target = prev_visual_;
                rest = (hovered_zone_ == core::HitZone::Prev) ? 1.035f : 1.0f;
                break;
            case core::HitZone::PlayPause:
                target = play_visual_;
                rest = (hovered_zone_ == core::HitZone::PlayPause) ? 1.035f : 1.0f;
                break;
            case core::HitZone::Next:
                target = next_visual_;
                rest = (hovered_zone_ == core::HitZone::Next) ? 1.035f : 1.0f;
                break;
            case core::HitZone::DeviceMute:
                target = last_music_vol_open_ && last_mode_ == core::PanelMode::Music ? music_vol_mute_btn_ : device_mute_btn_;
                rest = 1.06f;
                break;
            case core::HitZone::MusicLyric:
                target = lyric_btn_visual_;
                rest = (hovered_zone_ == core::HitZone::MusicLyric) ? 1.035f : 1.0f;
                break;
            case core::HitZone::MusicVolume:
                target = music_vol_btn_visual_;
                rest = (hovered_zone_ == core::HitZone::MusicVolume) ? 1.035f : 1.0f;
                break;
            case core::HitZone::SessionPrev:
                target = session_prev_visual_;
                rest = (hovered_zone_ == core::HitZone::SessionPrev) ? 1.07f : 1.0f;
                break;
            case core::HitZone::SessionNext:
            case core::HitZone::SessionCycle:
                target = session_next_visual_;
                rest = (hovered_zone_ == core::HitZone::SessionNext) ? 1.07f : 1.0f;
                break;
            default: return;
        }
    }
    if (!target) return;
    if (!pressed_down) {
        auto spring = compositor_.CreateSpringVector3Animation();
        spring.FinalValue(float3{rest, rest, 1.0f});
        spring.DampingRatio(0.88f);
        spring.Period(std::chrono::milliseconds(115));
        target.StartAnimation(L"Scale", spring);
        ++commits_;
        return;
    }

    auto ease = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
    auto anim = compositor_.CreateVector3KeyFrameAnimation();
    constexpr float end_s = 0.96f;
    anim.InsertKeyFrame(1.0f, float3{end_s, end_s, 1.0f}, ease);
    anim.Duration(std::chrono::milliseconds(90));
    target.StartAnimation(L"Scale", anim);
    ++commits_;
}

} // namespace gogo::ui
