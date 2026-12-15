#include "island_compositor.hpp"

#include <algorithm>
#include <chrono>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.Foundation.Numerics.h>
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
    props_.InsertScalar(L"Width", 120.0f);
    props_.InsertScalar(L"Height", 30.0f);
    props_.InsertScalar(L"CornerRadius", 11.0f);
    props_.InsertScalar(L"IsNotch", 1.0f);
    props_.InsertScalar(L"TopGap", 0.0f);
    props_.InsertScalar(L"CenterX", 230.0f);
    props_.InsertScalar(L"Shoulder", core::NOTCH_SHOULDER_DIP);
    props_.InsertScalar(L"EarOpacity", 1.0f);
    props_.InsertScalar(L"CoverX", 150.0f);
    props_.InsertScalar(L"CoverY", 6.0f);
    props_.InsertScalar(L"CoverSize", 22.0f);
    props_.InsertScalar(L"CoverRadius", 6.0f);
    props_.InsertScalar(L"WaveX", 260.0f);
    props_.InsertScalar(L"WaveY", 10.0f);
    props_.InsertScalar(L"IdleY", 1.0f);

    // Soft floating OLED shadow stretched via NineGrid on GPU (only shown during Expanded)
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

    left_ear_ = compositor_.CreateSpriteVisual();
    left_ear_.Size({core::NOTCH_SHOULDER_DIP + 2.0f, core::NOTCH_SHOULDER_DIP});
    root_.Children().InsertAtTop(left_ear_);

    right_ear_ = compositor_.CreateSpriteVisual();
    right_ear_.Size({core::NOTCH_SHOULDER_DIP + 2.0f, core::NOTCH_SHOULDER_DIP});
    root_.Children().InsertAtTop(right_ear_);

    content_clip_ = compositor_.CreateContainerVisual();
    content_clip_.Clip(compositor_.CreateGeometricClip(body_geom_));
    root_.Children().InsertAtTop(content_clip_);

    idle_clock_ = compositor_.CreateSpriteVisual();
    idle_clock_.Size({96.0f, 28.0f});
    idle_clock_.CenterPoint({48.0f, 14.0f, 0.0f});
    content_clip_.Children().InsertAtTop(idle_clock_);

    cover_visual_ = compositor_.CreateSpriteVisual();
    cover_clip_ = compositor_.CreateRoundedRectangleGeometry();
    cover_visual_.Clip(compositor_.CreateGeometricClip(cover_clip_));
    cover_visual_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(cover_visual_);

    title_compact_ = compositor_.CreateSpriteVisual();
    title_compact_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(title_compact_);

    // 5-bar rounded Apple pill equalizer
    wave_group_ = compositor_.CreateContainerVisual();
    wave_group_.Size({22.0f, 14.0f});
    wave_group_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(wave_group_);
    for (int i = 0; i < 5; ++i) {
        auto bar = compositor_.CreateSpriteVisual();
        bar.Size({2.2f, 12.0f});
        bar.Offset({i * 4.2f, 1.0f, 0.0f});
        bar.CenterPoint({1.1f, 6.0f, 0.0f});
        bar.Scale({1.0f, 0.22f, 1.0f});
        auto pill_clip = compositor_.CreateRoundedRectangleGeometry();
        pill_clip.Size({2.2f, 12.0f});
        pill_clip.CornerRadius({1.1f, 1.1f});
        bar.Clip(compositor_.CreateGeometricClip(pill_clip));
        wave_group_.Children().InsertAtTop(bar);
        wave_bars_[i] = bar;
    }

    expanded_group_ = compositor_.CreateContainerVisual();
    expanded_group_.Opacity(0.0f);
    content_clip_.Children().InsertAtTop(expanded_group_);

    // Layer 1 inside Expanded: SegmentedControl tabs with sliding active pill
    tabs_layer_ = compositor_.CreateContainerVisual();
    tabs_layer_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(tabs_layer_);

    tabs_row_ = compositor_.CreateContainerVisual();
    tabs_layer_.Children().InsertAtTop(tabs_row_);

    active_tab_geom_ = compositor_.CreateRoundedRectangleGeometry();
    active_tab_shape_ = compositor_.CreateSpriteShape(active_tab_geom_);
    active_tab_shape_.FillBrush(compositor_.CreateColorBrush(Color{255, 0x24, 0x24, 0x2A}));
    active_tab_pill_ = compositor_.CreateShapeVisual();
    active_tab_pill_.Shapes().Append(active_tab_shape_);
    tabs_row_.Children().InsertAtTop(active_tab_pill_);

    for (int i = 0; i < 3; ++i) {
        tab_visuals_[i] = compositor_.CreateSpriteVisual();
        tabs_row_.Children().InsertAtTop(tab_visuals_[i]);
    }

    // Music tab content split into meta_layer_ and controls_layer_ for staggered waterfall
    music_tab_container_ = compositor_.CreateContainerVisual();
    expanded_group_.Children().InsertAtTop(music_tab_container_);

    meta_layer_ = compositor_.CreateContainerVisual();
    meta_layer_.Opacity(0.0f);
    music_tab_container_.Children().InsertAtTop(meta_layer_);

    title_expanded_ = compositor_.CreateSpriteVisual();
    artist_visual_ = compositor_.CreateSpriteVisual();
    meta_layer_.Children().InsertAtTop(title_expanded_);
    meta_layer_.Children().InsertAtTop(artist_visual_);

    controls_layer_ = compositor_.CreateContainerVisual();
    controls_layer_.Opacity(0.0f);
    music_tab_container_.Children().InsertAtTop(controls_layer_);

    seek_track_ = compositor_.CreateSpriteVisual();
    seek_clip_ = compositor_.CreateRoundedRectangleGeometry();
    seek_track_.Clip(compositor_.CreateGeometricClip(seek_clip_));
    seek_fill_ = compositor_.CreateSpriteVisual();
    seek_fill_.CenterPoint({0.0f, 0.0f, 0.0f});
    seek_track_.Children().InsertAtTop(seek_fill_);

    // Seek thumb knob (pops in when hovering/scrubbing seekbar)
    seek_thumb_ = compositor_.CreateShapeVisual();
    seek_thumb_.Size({10.0f, 10.0f});
    seek_thumb_.CenterPoint({5.0f, 5.0f, 0.0f});
    seek_thumb_.Scale({0.0f, 0.0f, 1.0f});
    seek_thumb_.Opacity(0.0f);
    auto thumb_geom = compositor_.CreateEllipseGeometry();
    thumb_geom.Center({5.0f, 5.0f});
    thumb_geom.Radius({4.5f, 4.5f});
    auto thumb_shape = compositor_.CreateSpriteShape(thumb_geom);
    thumb_shape.FillBrush(compositor_.CreateColorBrush(Color{255, 255, 255, 255}));
    seek_thumb_.Shapes().Append(thumb_shape);

    time_elapsed_ = compositor_.CreateSpriteVisual();
    time_duration_ = compositor_.CreateSpriteVisual();

    auto make_hover_pill = [&](float dim) {
        auto g = compositor_.CreateEllipseGeometry();
        g.Center({dim * 0.5f, dim * 0.5f});
        g.Radius({dim * 0.5f - 0.5f, dim * 0.5f - 0.5f});
        auto sh = compositor_.CreateSpriteShape(g);
        sh.FillBrush(compositor_.CreateColorBrush(Color{30, 255, 255, 255}));
        auto vis = compositor_.CreateShapeVisual();
        vis.Size({dim, dim});
        vis.CenterPoint({dim * 0.5f, dim * 0.5f, 0.0f});
        vis.Opacity(0.0f);
        vis.Scale({0.86f, 0.86f, 1.0f});
        vis.Shapes().Append(sh);
        return vis;
    };
    prev_hover_bg_ = make_hover_pill(34.0f);
    play_hover_bg_ = make_hover_pill(36.0f);
    next_hover_bg_ = make_hover_pill(34.0f);

    prev_visual_ = compositor_.CreateSpriteVisual();
    play_visual_ = compositor_.CreateSpriteVisual();
    next_visual_ = compositor_.CreateSpriteVisual();

    controls_layer_.Children().InsertAtTop(seek_track_);
    controls_layer_.Children().InsertAtTop(seek_thumb_);
    controls_layer_.Children().InsertAtTop(time_elapsed_);
    controls_layer_.Children().InsertAtTop(time_duration_);
    controls_layer_.Children().InsertAtTop(prev_hover_bg_);
    controls_layer_.Children().InsertAtTop(play_hover_bg_);
    controls_layer_.Children().InsertAtTop(next_hover_bg_);
    controls_layer_.Children().InsertAtTop(prev_visual_);
    controls_layer_.Children().InsertAtTop(play_visual_);
    controls_layer_.Children().InsertAtTop(next_visual_);

    no_media_prompt_ = compositor_.CreateSpriteVisual();
    no_media_prompt_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(no_media_prompt_);

    placeholder_time_ = compositor_.CreateSpriteVisual();
    placeholder_time_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(placeholder_time_);

    placeholder_device_ = compositor_.CreateSpriteVisual();
    placeholder_device_.Opacity(0.0f);
    expanded_group_.Children().InsertAtTop(placeholder_device_);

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

    left_ear_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CenterX - p.Width * 0.5 - p.Shoulder, 0.0, 0.0)"));
    left_ear_.StartAnimation(L"Opacity", make_expr(L"p.EarOpacity"));

    right_ear_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CenterX + p.Width * 0.5 - 2.0, 0.0, 0.0)"));
    right_ear_.StartAnimation(L"Opacity", make_expr(L"p.EarOpacity"));

    idle_clock_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CenterX - 48.0, p.IdleY, 0.0)"));

    cover_visual_.StartAnimation(L"Size", make_expr(L"Vector2(p.CoverSize, p.CoverSize)"));
    cover_visual_.StartAnimation(L"Offset", make_expr(L"Vector3(p.CoverX, p.CoverY, 0.0)"));
    cover_clip_.StartAnimation(L"Size", make_expr(L"Vector2(p.CoverSize, p.CoverSize)"));
    cover_clip_.StartAnimation(L"CornerRadius", make_expr(L"Vector2(p.CoverRadius, p.CoverRadius)"));

    wave_group_.StartAnimation(L"Offset", make_expr(L"Vector3(p.WaveX, p.WaveY, 0.0)"));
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

    const float shoulder = core::NOTCH_SHOULDER_DIP * core::scale_factor(state.config.scale);
    left_ear_.Size({shoulder + 2.0f, shoulder});
    right_ear_.Size({shoulder + 2.0f, shoulder});
    left_ear_.Brush(compositor_.CreateSurfaceBrush(r.left_ear));
    right_ear_.Brush(compositor_.CreateSurfaceBrush(r.right_ear));

    idle_clock_.Brush(compositor_.CreateSurfaceBrush(r.idle_clock));
    prev_visual_.Brush(compositor_.CreateSurfaceBrush(r.prev_icon));
    next_visual_.Brush(compositor_.CreateSurfaceBrush(r.next_icon));
    seek_track_.Brush(compositor_.CreateColorBrush(Color{38, 255, 255, 255}));
    no_media_prompt_.Brush(compositor_.CreateSurfaceBrush(r.no_media_prompt));
    placeholder_time_.Brush(compositor_.CreateSurfaceBrush(r.placeholder_time));
    placeholder_device_.Brush(compositor_.CreateSurfaceBrush(r.placeholder_device));
}

void IslandCompositor::SetDpiAndSurface(
    float dpi_scale, const core::OverlayGeometry& expanded_geom, const core::AppState& state) {
    dpi_scale_ = dpi_scale;
    const float sw = expanded_geom.surface_dip.width;
    const float sh = expanded_geom.surface_dip.height;

    root_.Scale({dpi_scale_, dpi_scale_, 1.0f});
    root_.Size({sw, sh});
    body_shape_visual_.Size({sw, sh});
    content_clip_.Size({sw, sh});
    expanded_group_.Size({sw, sh});
    tabs_layer_.Size({sw, sh});
    music_tab_container_.Size({sw, sh});
    meta_layer_.Size({sw, sh});
    controls_layer_.Size({sw, sh});

    props_.InsertScalar(L"CenterX", sw * 0.5f);

    surfaces_->recreate_device_resources(dpi_scale_, state);
    sync_static_chrome_brushes(state);
    ++commits_;
}

SpringScalarNaturalMotionAnimation IslandCompositor::make_scalar_spring(
    float target, float damping_ratio, int period_ms, bool slow_motion) const {
    auto spring = compositor_.CreateSpringScalarAnimation();
    spring.FinalValue(target);
    spring.DampingRatio(damping_ratio);
    const int effective_ms = slow_motion ? static_cast<int>(period_ms * 3.0f) : period_ms;
    spring.Period(std::chrono::milliseconds(std::max(1, effective_ms)));
    return spring;
}

void IslandCompositor::start_scalar_spring(
    const wchar_t* prop_name,
    float target,
    float damping_ratio,
    int period_ms,
    bool slow_motion,
    bool immediate) {
    if (immediate) {
        props_.StopAnimation(prop_name);
        props_.InsertScalar(prop_name, target);
        return;
    }
    props_.StartAnimation(prop_name, make_scalar_spring(target, damping_ratio, period_ms, slow_motion));
}

void IslandCompositor::sync_tab_visuals(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area, bool animate_pill) {
    const auto g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, work_area, dpi_scale);
    const auto& r = surfaces_->resources();

    const core::RectDip rects[3] = {g.tab_music, g.tab_time, g.tab_device};
    const core::PanelTab tabs[3] = {core::PanelTab::Music, core::PanelTab::Time, core::PanelTab::Device};
    const int active_idx = (state.active_tab == core::PanelTab::Music) ? 0
        : (state.active_tab == core::PanelTab::Time) ? 1 : 2;

    const float f = core::scale_factor(state.config.scale);
    const float row_x = rects[0].x;
    const float row_y = rects[0].y;
    const float row_w = rects[2].right() - rects[0].x;
    const float row_h = rects[0].height;
    tabs_row_.Offset({row_x, row_y, 0.0f});
    tabs_row_.Size({row_w, row_h});

    const float pill_h = 22.0f * f;
    const float local_pill_y = (row_h - pill_h) * 0.5f;
    active_tab_pill_.Size({rects[0].width, pill_h});
    active_tab_geom_.Size({rects[0].width, pill_h});
    active_tab_geom_.CornerRadius({pill_h * 0.5f, pill_h * 0.5f});

    const float local_pill_x = rects[active_idx].x - row_x;
    if (animate_pill && !state.config.reduced_motion && state.visual_state == core::VisualState::Expanded) {
        auto slide = compositor_.CreateSpringVector3Animation();
        slide.FinalValue(float3{local_pill_x, local_pill_y, 0.0f});
        slide.DampingRatio(0.75f);
        slide.Period(std::chrono::milliseconds(state.config.slow_motion ? 105 : 36));
        active_tab_pill_.StartAnimation(L"Offset", slide);
    } else {
        auto snap = compositor_.CreateVector3KeyFrameAnimation();
        snap.InsertKeyFrame(1.0f, float3{local_pill_x, local_pill_y, 0.0f});
        snap.Duration(std::chrono::milliseconds(1));
        active_tab_pill_.StartAnimation(L"Offset", snap);
        active_tab_pill_.Offset({local_pill_x, local_pill_y, 0.0f});
    }

    for (int i = 0; i < 3; ++i) {
        tab_visuals_[i].Size({rects[i].width, rects[i].height});
        tab_visuals_[i].Offset({rects[i].x - row_x, 0.0f, 0.0f});
        tab_visuals_[i].CenterPoint({rects[i].width * 0.5f, rects[i].height * 0.5f, 0.0f});
        tab_visuals_[i].Brush(compositor_.CreateSurfaceBrush(r.tab_labels[i]));

        const float op = (state.active_tab == tabs[i]) ? 1.0f : 0.56f;
        if (animate_pill && !state.config.reduced_motion) {
            auto f_anim = compositor_.CreateScalarKeyFrameAnimation();
            f_anim.InsertKeyFrame(1.0f, op);
            f_anim.Duration(std::chrono::milliseconds(140));
            tab_visuals_[i].StartAnimation(L"Opacity", f_anim);
        } else {
            tab_visuals_[i].Opacity(op);
        }
    }

    const float card_w = g.local_body.width - 40.0f;
    const float card_x = g.local_body.x + 20.0f;
    const float card_y = g.tab_music.bottom() + 6.0f;
    no_media_prompt_.Size({card_w, 96.0f});
    placeholder_time_.Size({card_w, 96.0f});
    placeholder_device_.Size({card_w, 96.0f});

    const bool exp = (state.visual_state == core::VisualState::Expanded);
    const bool show_music_card = (state.active_tab == core::PanelTab::Music) && state.media.has_value();
    const float music_op = show_music_card ? 1.0f : 0.0f;
    const float empty_op = (exp && state.active_tab == core::PanelTab::Music && !state.media.has_value()) ? 1.0f : 0.0f;
    const float time_op = (exp && state.active_tab == core::PanelTab::Time) ? 1.0f : 0.0f;
    const float dev_op = (exp && state.active_tab == core::PanelTab::Device) ? 1.0f : 0.0f;

    if (animate_pill && !state.config.reduced_motion && exp) {
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
        const int prev_idx = (last_tab_ == core::PanelTab::Music) ? 0 : (last_tab_ == core::PanelTab::Time) ? 1 : 2;
        const float dir = (active_idx >= prev_idx) ? 1.0f : -1.0f;
        auto fade_tab = [&](auto&& vis, float base_x, float base_y, float op) {
            auto fa = compositor_.CreateScalarKeyFrameAnimation();
            fa.InsertKeyFrame(1.0f, op, ease);
            fa.Duration(std::chrono::milliseconds(160));
            vis.StartAnimation(L"Opacity", fa);
            if (op > 0.5f && active_idx != prev_idx) {
                auto sa = compositor_.CreateVector3KeyFrameAnimation();
                sa.InsertKeyFrame(0.0f, float3{base_x + dir * 16.0f, base_y, 0.0f}, ease);
                sa.InsertKeyFrame(1.0f, float3{base_x, base_y, 0.0f}, ease);
                sa.Duration(std::chrono::milliseconds(200));
                vis.StartAnimation(L"Offset", sa);
            } else {
                vis.Offset({base_x, base_y, 0.0f});
            }
        };
        fade_tab(music_tab_container_, 0.0f, 0.0f, music_op);
        fade_tab(no_media_prompt_, card_x, card_y, empty_op);
        fade_tab(placeholder_time_, card_x, card_y, time_op);
        fade_tab(placeholder_device_, card_x, card_y, dev_op);
    } else {
        music_tab_container_.Offset({0.0f, 0.0f, 0.0f});
        music_tab_container_.Opacity(music_op);
        no_media_prompt_.Offset({card_x, card_y, 0.0f});
        no_media_prompt_.Opacity(empty_op);
        placeholder_time_.Offset({card_x, card_y, 0.0f});
        placeholder_time_.Opacity(time_op);
        placeholder_device_.Offset({card_x, card_y, 0.0f});
        placeholder_device_.Opacity(dev_op);
    }
}

void IslandCompositor::sync_media_brushes_and_positions(
    const core::AppState& state, float dpi_scale, const core::WorkAreaDip& work_area) {
    if (!state.media.has_value()) {
        return;
    }
    const auto& track = *state.media;
    const auto& r = surfaces_->resources();
    const auto compact_g = core::compute_geometry(
        state.config.shape, core::VisualState::CompactMusic, state.config.scale, work_area, dpi_scale);
    const auto exp_g = core::compute_geometry(
        state.config.shape, core::VisualState::Expanded, state.config.scale, work_area, dpi_scale);
    const float f = core::scale_factor(state.config.scale);

    cover_visual_.Brush(compositor_.CreateSurfaceBrush(r.cover_art));
    title_compact_.Brush(compositor_.CreateSurfaceBrush(r.title_compact));
    title_expanded_.Brush(compositor_.CreateSurfaceBrush(r.title_expanded));
    artist_visual_.Brush(compositor_.CreateSurfaceBrush(r.artist_line));
    time_elapsed_.Brush(compositor_.CreateSurfaceBrush(r.time_elapsed));
    time_duration_.Brush(compositor_.CreateSurfaceBrush(r.time_duration));

    auto accent_brush = compositor_.CreateColorBrush(make_color(track.accent));
    seek_fill_.Brush(accent_brush);
    for (int i = 0; i < 5; ++i) {
        const uint8_t a = (i == 2) ? 255 : (i == 1 || i == 3) ? 220 : 185;
        wave_bars_[i].Brush(compositor_.CreateColorBrush(make_color(track.accent, a)));
    }

    title_compact_.Size({compact_g.title_w, compact_g.title_h});
    title_compact_.Offset({compact_g.title_x, compact_g.title_y, 0.0f});

    title_expanded_.Size({exp_g.title_w, exp_g.title_h});
    title_expanded_.Offset({exp_g.title_x, exp_g.title_y, 0.0f});

    const float artist_w = std::max(80.0f, exp_g.title_w);
    artist_visual_.Size({artist_w, 18.0f});
    artist_visual_.Offset({exp_g.title_x, exp_g.title_y + 21.0f * f, 0.0f});

    seek_left_dip_ = exp_g.seek_track.x;
    seek_width_dip_ = exp_g.seek_track.width;
    seek_center_y_dip_ = exp_g.seek_track.center_y();

    seek_track_.Size({exp_g.seek_track.width, exp_g.seek_track.height});
    seek_track_.Offset({exp_g.seek_track.x, exp_g.seek_track.y, 0.0f});
    seek_track_.CenterPoint({exp_g.seek_track.width * 0.5f, exp_g.seek_track.height * 0.5f, 0.0f});
    seek_clip_.Size({exp_g.seek_track.width, exp_g.seek_track.height});
    seek_clip_.CornerRadius({exp_g.seek_track.height * 0.5f, exp_g.seek_track.height * 0.5f});
    seek_fill_.Size({exp_g.seek_track.width, exp_g.seek_track.height});

    // Inline timestamps left & right of seek_track on one tight iOS row
    time_elapsed_.Size({42.0f, 16.0f});
    time_elapsed_.Offset({exp_g.seek_track.x - 48.0f * f, exp_g.seek_track.center_y() - 8.0f, 0.0f});
    time_duration_.Size({42.0f, 16.0f});
    time_duration_.Offset({exp_g.seek_track.right() + 6.0f * f, exp_g.seek_track.center_y() - 8.0f, 0.0f});

    prev_hover_bg_.Offset({exp_g.prev_hit.x, exp_g.prev_hit.y, 0.0f});
    play_hover_bg_.Offset({exp_g.play_hit.x, exp_g.play_hit.y, 0.0f});
    next_hover_bg_.Offset({exp_g.next_hit.x, exp_g.next_hit.y, 0.0f});

    prev_visual_.Size({exp_g.prev_hit.width, exp_g.prev_hit.height});
    prev_visual_.Offset({exp_g.prev_hit.x, exp_g.prev_hit.y, 0.0f});
    prev_visual_.CenterPoint({exp_g.prev_hit.width * 0.5f, exp_g.prev_hit.height * 0.5f, 0.0f});

    play_visual_.Size({exp_g.play_hit.width, exp_g.play_hit.height});
    play_visual_.Offset({exp_g.play_hit.x, exp_g.play_hit.y, 0.0f});
    play_visual_.CenterPoint({exp_g.play_hit.width * 0.5f, exp_g.play_hit.height * 0.5f, 0.0f});

    next_visual_.Size({exp_g.next_hit.width, exp_g.next_hit.height});
    next_visual_.Offset({exp_g.next_hit.x, exp_g.next_hit.y, 0.0f});
    next_visual_.CenterPoint({exp_g.next_hit.width * 0.5f, exp_g.next_hit.height * 0.5f, 0.0f});
}

void IslandCompositor::sync_playback_progress(
    const core::AppState& state, float dpi_scale, bool update_text_surface) {
    if (!state.media.has_value()) {
        return;
    }
    const auto& track = *state.media;
    const auto& r = surfaces_->resources();
    if (r.play_btn && r.pause_btn) {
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

void IslandCompositor::set_wave_animation(bool playing, bool compact_visible, bool reduced_motion) {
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
    } else if (wave_running_) {
        const float rest_h = playing ? 0.65f : 0.22f;
        for (int i = 0; i < 5; ++i) {
            wave_bars_[i].StopAnimation(L"Scale");
            auto relax = compositor_.CreateSpringVector3Animation();
            relax.FinalValue(float3{1.0f, rest_h, 1.0f});
            relax.DampingRatio(0.85f);
            relax.Period(std::chrono::milliseconds(32));
            wave_bars_[i].StartAnimation(L"Scale", relax);
        }
        wave_running_ = false;
    } else {
        const float rest_h = playing ? 0.65f : 0.22f;
        for (int i = 0; i < 5; ++i) {
            wave_bars_[i].Scale({1.0f, rest_h, 1.0f});
        }
    }
}

uint64_t IslandCompositor::ApplyState(
    const core::AppState& state,
    const core::AppEffects& effects,
    float dpi_scale,
    const core::WorkAreaDip& work_area,
    int track_switch_dir) {
    cached_work_area_ = work_area;
    surfaces_->check_or_recover_device(dpi_scale, state);

    const bool shape_or_scale_changed = (last_shape_ != state.config.shape || last_scale_ != state.config.scale);
    if (effects.theme_changed || shape_or_scale_changed) {
        surfaces_->rebuild_chrome_and_tabs(dpi_scale, state);
        surfaces_->rebuild_media_surfaces(state, dpi_scale);
        surfaces_->update_idle_clock(state.clock_hour, state.clock_minute, dpi_scale, state.high_contrast);
        sync_static_chrome_brushes(state);
        sync_media_brushes_and_positions(state, dpi_scale, work_area);
    } else {
        if (effects.clock_changed) {
            surfaces_->update_idle_clock(state.clock_hour, state.clock_minute, dpi_scale, state.high_contrast);
        }
        if (effects.track_changed) {
            surfaces_->rebuild_media_surfaces(state, dpi_scale);
            sync_media_brushes_and_positions(state, dpi_scale, work_area);
        }
    }

    const bool tab_only_switch = effects.tab_changed && !effects.visual_changed;
    sync_tab_visuals(state, dpi_scale, work_area, tab_only_switch || effects.tab_changed);

    const bool expanded = (state.visual_state == core::VisualState::Expanded);
    const bool compact = (state.visual_state == core::VisualState::CompactMusic);
    const bool idle = (state.visual_state == core::VisualState::Idle);
    const bool hidden = (state.visual_state == core::VisualState::Hidden);
    const bool immediate = effects.immediate || state.config.reduced_motion;
    const bool slow_motion = state.config.slow_motion;
    const bool show_music_hero = state.media.has_value() && (compact || (expanded && state.active_tab == core::PanelTab::Music)) && !hidden;

    sync_playback_progress(state, dpi_scale, expanded && state.active_tab == core::PanelTab::Music);

    if (tab_only_switch) {
        if (immediate) {
            cover_visual_.Opacity(show_music_hero ? 1.0f : 0.0f);
            wave_group_.Opacity(show_music_hero ? 1.0f : 0.0f);
            meta_layer_.Opacity(show_music_hero ? 1.0f : 0.0f);
            controls_layer_.Opacity(show_music_hero ? 1.0f : 0.0f);
        } else {
            auto ease_out = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
            auto fade = [&](auto&& vis, float target) {
                auto a = compositor_.CreateScalarKeyFrameAnimation();
                a.InsertKeyFrame(1.0f, target, ease_out);
                a.Duration(std::chrono::milliseconds(150));
                vis.StartAnimation(L"Opacity", a);
            };
            fade(cover_visual_, show_music_hero ? 1.0f : 0.0f);
            fade(wave_group_, show_music_hero ? 1.0f : 0.0f);
            meta_layer_.Opacity(show_music_hero ? 1.0f : 0.0f);
            controls_layer_.Opacity(show_music_hero ? 1.0f : 0.0f);
        }
        const bool playing = state.media.has_value() && state.media->playing;
        set_wave_animation(playing, show_music_hero, state.config.reduced_motion);
        last_tab_ = state.active_tab;
        ++commits_;
        return anim_gen_;
    }

    // Directional vinyl card slide when switching Prev / Next track
    if (effects.track_changed && track_switch_dir != 0 && !immediate) {
        auto ease = compositor_.CreateCubicBezierEasingFunction({0.22f, 1.0f}, {0.36f, 1.0f});
        const int mul = slow_motion ? 3 : 1;
        auto fade = compositor_.CreateScalarKeyFrameAnimation();
        fade.InsertKeyFrame(0.0f, 0.20f, ease);
        fade.InsertKeyFrame(1.0f, 1.0f, ease);
        fade.Duration(std::chrono::milliseconds(175 * mul));
        cover_visual_.StartAnimation(L"Opacity", fade);

        auto slide_meta = compositor_.CreateVector3KeyFrameAnimation();
        slide_meta.InsertKeyFrame(0.0f, float3{track_switch_dir * 22.0f, 0.0f, 0.0f}, ease);
        slide_meta.InsertKeyFrame(1.0f, float3{0.0f, 0.0f, 0.0f}, ease);
        slide_meta.Duration(std::chrono::milliseconds(210 * mul));
        meta_layer_.StartAnimation(L"Offset", slide_meta);
        title_compact_.StartAnimation(L"Opacity", fade);
    }

    if (!effects.visual_changed && !effects.track_changed && !effects.tab_changed && !effects.theme_changed) {
        const bool playing = state.media.has_value() && state.media->playing;
        set_wave_animation(playing, show_music_hero, state.config.reduced_motion);
        ++commits_;
        return anim_gen_;
    }

    const uint64_t gen = ++anim_gen_;
    CompositionScopedBatch batch{nullptr};
    if (!immediate && settle_notify_msg_ != 0) {
        batch = compositor_.CreateScopedBatch(CompositionBatchTypes::Animation);
        batch.Completed([hwnd = hwnd_, msg = settle_notify_msg_, gen](auto&&, auto&&) {
            if (hwnd && IsWindow(hwnd)) {
                PostMessageW(hwnd, msg, static_cast<WPARAM>(gen), 0);
            }
        });
    }

    const core::VisualState geom_state = hidden
        ? (state.media.has_value() ? core::VisualState::CompactMusic : core::VisualState::Idle)
        : state.visual_state;
    const auto g = core::compute_geometry(state.config.shape, geom_state, state.config.scale, work_area, dpi_scale);
    const auto& m = g.metrics;

    // Liquid Apple Dynamic Island spring physics (~240ms main open swing + gentle cushion settle)
    const int w_period = expanded ? 48 : 34;
    const float w_damp = expanded ? 0.70f : 0.84f;
    const int h_period = expanded ? 56 : 32;
    const float h_damp = expanded ? 0.72f : 0.85f;

    start_scalar_spring(L"Width", m.width, w_damp, w_period, slow_motion, immediate);
    start_scalar_spring(L"Height", m.height, h_damp, h_period, slow_motion, immediate);
    start_scalar_spring(L"CornerRadius", m.corner_radius, expanded ? 0.74f : 0.84f, expanded ? 52 : 34, slow_motion, immediate);

    const bool is_notch = (state.config.shape == core::OverlayShape::Notch);
    props_.InsertScalar(L"IsNotch", is_notch ? 1.0f : 0.0f);
    start_scalar_spring(L"TopGap", m.top_gap, 0.82f, expanded ? 42 : 32, slow_motion, immediate);
    const float ear_op = (is_notch && !hidden) ? 1.0f : 0.0f;
    const float shoulder = is_notch ? m.shoulder : 0.0f;
    start_scalar_spring(L"Shoulder", shoulder, 0.84f, 34, slow_motion, immediate);
    start_scalar_spring(L"EarOpacity", ear_op, 0.90f, 26, slow_motion, immediate);

    const float idle_y = m.top_gap + (m.height - 28.0f) * 0.5f;
    start_scalar_spring(L"IdleY", idle_y, 0.84f, 34, slow_motion, immediate);

    const auto cov_g = expanded
        ? g
        : core::compute_geometry(state.config.shape, core::VisualState::CompactMusic, state.config.scale, work_area, dpi_scale);
    start_scalar_spring(L"CoverX", cov_g.cover_x, w_damp, expanded ? 50 : 34, slow_motion, immediate);
    start_scalar_spring(L"CoverY", cov_g.cover_y, h_damp, expanded ? 54 : 32, slow_motion, immediate);
    start_scalar_spring(L"CoverSize", cov_g.cover_size, 0.74f, expanded ? 52 : 34, slow_motion, immediate);
    start_scalar_spring(L"CoverRadius", cov_g.cover_radius, 0.80f, expanded ? 48 : 34, slow_motion, immediate);

    // Persistent connected waveform position: Compact right pill <-> Expanded song row right
    const float f = core::scale_factor(state.config.scale);
    const float wave_x = expanded
        ? (g.local_body.right() - 42.0f * f)
        : (cov_g.local_body.right() - 30.0f * f);
    const float wave_y = expanded
        ? (g.cover_y + 11.0f * f)
        : (cov_g.local_body.y + cov_g.local_body.height * 0.5f - 7.0f);
    start_scalar_spring(L"WaveX", wave_x, w_damp, expanded ? 50 : 34, slow_motion, immediate);
    start_scalar_spring(L"WaveY", wave_y, h_damp, expanded ? 54 : 32, slow_motion, immediate);

    const float root_op = hidden ? 0.0f : 1.0f;
    const float idle_op = (idle && !hidden) ? 1.0f : 0.0f;
    const float compact_op = (compact && !hidden && state.media.has_value()) ? 1.0f : 0.0f;
    const float hero_op = show_music_hero ? 1.0f : 0.0f;
    const float exp_op = (expanded && !hidden) ? 1.0f : 0.0f;
    const float shadow_op = (expanded && !hidden && !state.high_contrast) ? 0.82f : 0.0f;

    const int mul = slow_motion ? 3 : 1;
    expanded_group_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.local_body.y + 20.0f, 0.0f});
    tabs_layer_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.tab_music.center_y(), 0.0f});
    meta_layer_.CenterPoint({g.cover_x + 90.0f, g.cover_y + 24.0f, 0.0f});
    controls_layer_.CenterPoint({g.local_body.x + g.local_body.width * 0.5f, g.play_hit.center_y(), 0.0f});

    if (immediate) {
        root_.StopAnimation(L"Opacity");
        root_.Opacity(root_op);
        shadow_visual_.StopAnimation(L"Opacity");
        shadow_visual_.Opacity(shadow_op);
        idle_clock_.StopAnimation(L"Opacity");
        idle_clock_.StopAnimation(L"Scale");
        idle_clock_.Opacity(idle_op);
        idle_clock_.Scale(float3{1.0f, 1.0f, 1.0f});
        cover_visual_.StopAnimation(L"Opacity");
        cover_visual_.Opacity(hero_op);
        title_compact_.StopAnimation(L"Opacity");
        title_compact_.StopAnimation(L"Offset");
        title_compact_.Opacity(compact_op);
        title_compact_.Offset({cov_g.title_x, cov_g.title_y, 0.0f});
        wave_group_.StopAnimation(L"Opacity");
        wave_group_.Opacity(hero_op);
        expanded_group_.Opacity(exp_op);
        tabs_layer_.Opacity(exp_op);
        tabs_layer_.Offset({0.0f, 0.0f, 0.0f});
        tabs_layer_.Scale(float3{1.0f, 1.0f, 1.0f});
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
        auto spring_vec3 = [&](auto&& vis, const wchar_t* prop, float3 to_val, float damp, int period_ms, int delay_ms) {
            auto s = compositor_.CreateSpringVector3Animation();
            s.FinalValue(to_val);
            s.DampingRatio(damp);
            s.Period(std::chrono::milliseconds(period_ms * mul));
            if (delay_ms > 0) s.DelayTime(std::chrono::milliseconds(delay_ms * mul));
            vis.StartAnimation(prop, s);
        };

        animate_op(root_, root_op, 0, hidden ? 140 : 110, ease_out);
        animate_op(shadow_visual_, shadow_op, expanded ? 30 : 0, expanded ? 220 : 120, ease_out);
        animate_op(idle_clock_, idle_op, idle ? 95 : 0, idle ? 160 : 80, ease_out);
        animate_vec3(idle_clock_, L"Scale", float3{0.85f, 0.85f, 1.0f},
            idle ? float3{1.0f, 1.0f, 1.0f} : float3{0.82f, 0.82f, 1.0f}, 0, 150, ease_out, false);
        animate_op(cover_visual_, hero_op, show_music_hero ? 15 : 0, 140, ease_out);
        animate_op(wave_group_, hero_op, show_music_hero ? 15 : 0, 140, ease_out);

        if (expanded) {
            expanded_group_.Opacity(1.0f);

            // Compact title carries softly toward expanded slot as it crossfades out
            animate_op(title_compact_, 0.0f, 0, 90, ease_out);
            if (state.media.has_value()) {
                animate_vec3(title_compact_, L"Offset",
                    float3{cov_g.title_x, cov_g.title_y, 0.0f},
                    float3{cov_g.title_x + 24.0f, cov_g.title_y + 22.0f, 0.0f},
                    0, 125, ease_out, false);
            }

            // Cascade Layer 1 (~25ms): Minimalist slim tabs glide cleanly in
            if (tabs_layer_.Opacity() < 0.08f) {
                tabs_layer_.Offset({0.0f, -10.0f, 0.0f});
                tabs_layer_.Scale(float3{0.94f, 0.94f, 1.0f});
            }
            animate_op(tabs_layer_, 1.0f, 25, 175, ease_out);
            spring_vec3(tabs_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, 0.76f, 44, 25);
            spring_vec3(tabs_layer_, L"Scale", float3{1.0f, 1.0f, 1.0f}, 0.76f, 44, 25);

            // Cascade Layer 2 (~50ms): Song title + artist glide cleanly into expanded slot without overlapping cover
            if (meta_layer_.Opacity() < 0.08f) {
                meta_layer_.Offset({8.0f, -14.0f, 0.0f});
                meta_layer_.Scale(float3{0.93f, 0.93f, 1.0f});
            }
            animate_op(meta_layer_, 1.0f, 50, 195, ease_out);
            spring_vec3(meta_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, 0.74f, 48, 50);
            spring_vec3(meta_layer_, L"Scale", float3{1.0f, 1.0f, 1.0f}, 0.74f, 48, 50);

            // Cascade Layer 3 (~80ms): Inline seekbar & transport rise up with Apple spring
            if (controls_layer_.Opacity() < 0.08f) {
                controls_layer_.Offset({0.0f, 16.0f, 0.0f});
                controls_layer_.Scale(float3{0.91f, 0.91f, 1.0f});
            }
            animate_op(controls_layer_, 1.0f, 80, 200, ease_out);
            spring_vec3(controls_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, 0.73f, 52, 80);
            spring_vec3(controls_layer_, L"Scale", float3{1.0f, 1.0f, 1.0f}, 0.73f, 52, 80);
        } else {
            // Reverse cascade tuck: controls vanish smoothly before container shrinks around them
            SetHoveredZone(core::HitZone::Outside, true);

            animate_op(controls_layer_, 0.0f, 0, 90, ease_in);
            animate_vec3(controls_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, float3{0.0f, 10.0f, 0.0f}, 0, 105, ease_in, false);
            animate_vec3(controls_layer_, L"Scale", float3{1.0f, 1.0f, 1.0f}, float3{0.90f, 0.90f, 1.0f}, 0, 105, ease_in, false);

            animate_op(meta_layer_, 0.0f, 10, 100, ease_in);
            animate_vec3(meta_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, float3{-14.0f, -16.0f, 0.0f}, 10, 110, ease_in, false);

            animate_op(tabs_layer_, 0.0f, 10, 95, ease_in);
            animate_vec3(tabs_layer_, L"Offset", float3{0.0f, 0.0f, 0.0f}, float3{0.0f, -8.0f, 0.0f}, 10, 100, ease_in, false);

            animate_op(title_compact_, compact_op, 100, 145, ease_out);
            if (compact && state.media.has_value()) {
                animate_vec3(title_compact_, L"Offset",
                    float3{cov_g.title_x + 18.0f, cov_g.title_y + 14.0f, 0.0f},
                    float3{cov_g.title_x, cov_g.title_y, 0.0f},
                    95, 145, ease_out, true);
            }
        }
    }

    if (batch) {
        batch.End();
    }

    const bool playing = state.media.has_value() && state.media->playing;
    set_wave_animation(playing, show_music_hero, state.config.reduced_motion);
    last_visual_ = state.visual_state;
    last_shape_ = state.config.shape;
    last_scale_ = state.config.scale;
    last_tab_ = state.active_tab;
    last_playing_ = playing;
    last_reduced_motion_ = state.config.reduced_motion;
    last_slow_motion_ = state.config.slow_motion;
    ++commits_;
    return gen;
}

void IslandCompositor::SetHoveredZone(core::HitZone zone, bool force) {
    if (!force && hovered_zone_ == zone) {
        return;
    }
    hovered_zone_ = zone;
    if (last_reduced_motion_) {
        return;
    }

    auto spring_scale = [&](auto&& vis, float s) {
        auto anim = compositor_.CreateSpringVector3Animation();
        anim.FinalValue(float3{s, s, 1.0f});
        anim.DampingRatio(0.72f);
        anim.Period(std::chrono::milliseconds(30));
        vis.StartAnimation(L"Scale", anim);
    };
    auto fade_pill = [&](auto&& pill, bool active) {
        auto fa = compositor_.CreateScalarKeyFrameAnimation();
        fa.InsertKeyFrame(1.0f, active ? 1.0f : 0.0f);
        fa.Duration(std::chrono::milliseconds(110));
        pill.StartAnimation(L"Opacity", fa);
        spring_scale(pill, active ? 1.0f : 0.86f);
    };

    fade_pill(prev_hover_bg_, zone == core::HitZone::Prev);
    fade_pill(play_hover_bg_, zone == core::HitZone::PlayPause);
    fade_pill(next_hover_bg_, zone == core::HitZone::Next);
    spring_scale(prev_visual_, (zone == core::HitZone::Prev) ? 1.08f : 1.0f);
    spring_scale(play_visual_, (zone == core::HitZone::PlayPause) ? 1.08f : 1.0f);
    spring_scale(next_visual_, (zone == core::HitZone::Next) ? 1.08f : 1.0f);

    const bool over_seek = (zone == core::HitZone::SeekBar);
    {
        auto s = compositor_.CreateSpringVector3Animation();
        s.FinalValue(float3{1.0f, over_seek ? 1.65f : 1.0f, 1.0f});
        s.DampingRatio(0.76f);
        s.Period(std::chrono::milliseconds(30));
        seek_track_.StartAnimation(L"Scale", s);
    }
    {
        auto fa = compositor_.CreateScalarKeyFrameAnimation();
        fa.InsertKeyFrame(1.0f, over_seek ? 1.0f : 0.0f);
        fa.Duration(std::chrono::milliseconds(115));
        seek_thumb_.StartAnimation(L"Opacity", fa);
        spring_scale(seek_thumb_, over_seek ? 1.0f : 0.2f);
    }
    ++commits_;
}

void IslandCompositor::BounceZone(core::HitZone zone, bool pressed_down) {
    if (last_reduced_motion_) return;

    SpriteVisual target{nullptr};
    float rest = 1.0f;
    switch (zone) {
        case core::HitZone::Prev:
            target = prev_visual_;
            rest = (hovered_zone_ == core::HitZone::Prev) ? 1.08f : 1.0f;
            break;
        case core::HitZone::PlayPause:
            target = play_visual_;
            rest = (hovered_zone_ == core::HitZone::PlayPause) ? 1.08f : 1.0f;
            break;
        case core::HitZone::Next:
            target = next_visual_;
            rest = (hovered_zone_ == core::HitZone::Next) ? 1.08f : 1.0f;
            break;
        case core::HitZone::TabMusic: target = tab_visuals_[0]; break;
        case core::HitZone::TabTime: target = tab_visuals_[1]; break;
        case core::HitZone::TabDevice: target = tab_visuals_[2]; break;
        default: return;
    }
    if (!target) return;

    auto bounce = compositor_.CreateSpringVector3Animation();
    if (pressed_down) {
        bounce.FinalValue(float3{0.89f, 0.89f, 1.0f});
        bounce.DampingRatio(0.75f);
        bounce.Period(std::chrono::milliseconds(24));
    } else {
        bounce.InitialValue(float3{0.91f, 0.91f, 1.0f});
        bounce.FinalValue(float3{rest, rest, 1.0f});
        bounce.DampingRatio(0.64f);
        bounce.Period(std::chrono::milliseconds(34));
    }
    target.StartAnimation(L"Scale", bounce);
    ++commits_;
}

} // namespace gogo::ui
