#pragma once

#include "core/color.hpp"
#include "core/i18n.hpp"
#include "core/layout.hpp"
#include "core/model.hpp"

#include <d2d1_1.h>
#include <d3d11.h>
#include <dwrite_1.h>
#include <windows.ui.composition.interop.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/base.h>

namespace gogo::ui {

struct ThemePalette {
    D2D1_COLOR_F bg{};
    D2D1_COLOR_F fg{};
    D2D1_COLOR_F sec{};
    D2D1_COLOR_F ctrl{};
    D2D1_COLOR_F rim{};
};

ThemePalette resolve_theme_palette(bool high_contrast);

struct SurfaceResources {
    winrt::Windows::UI::Composition::CompositionDrawingSurface shadow_atlas{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface idle_clock{nullptr};

    // Selat 05 Stable Header
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_mode_pill{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_eyes{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_clock{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_pin_off{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_pin_on{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface header_settings_icon{nullptr};

    // 4x2 Mode Grid Tiles (Sprint 02 shows implemented modes)
    winrt::Windows::UI::Composition::CompositionDrawingSurface grid_tiles[core::MODE_COUNT]{
        nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr, nullptr};

    // Music Expanded
    winrt::Windows::UI::Composition::CompositionDrawingSurface cover_art{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface app_badge{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface title_compact{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface title_expanded{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface artist_line{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface no_media_prompt{nullptr};

    winrt::Windows::UI::Composition::CompositionDrawingSurface time_elapsed{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface time_duration{nullptr};

    winrt::Windows::UI::Composition::CompositionDrawingSurface prev_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface play_btn{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface pause_btn{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface next_icon{nullptr};

    winrt::Windows::UI::Composition::CompositionDrawingSurface session_prev_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface session_next_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface lyric_icon_off{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface lyric_icon_on{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface lyric_line{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface music_vol_icon_off{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface music_vol_icon_on{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface music_vol_pct{nullptr};

    winrt::Windows::UI::Composition::CompositionDrawingSurface device_mute_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface device_muted_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface device_info{nullptr};

    winrt::Windows::UI::Composition::CompositionDrawingSurface hud_icon{nullptr};
    winrt::Windows::UI::Composition::CompositionDrawingSurface hud_text{nullptr};
};

class D2DSurfaceFactory {
public:
    void set_work_area(core::WorkAreaDip area) { work_area_ = area; }
    explicit D2DSurfaceFactory(const winrt::Windows::UI::Composition::Compositor& compositor);

    void recreate_device_resources(float dpi_scale, const core::AppState& state);
    void rebuild_chrome_and_tabs(float dpi_scale, const core::AppState& state);
    void rebuild_header_surfaces(const core::AppState& state, float dpi_scale);
    void rebuild_grid_surfaces(const core::AppState& state, float dpi_scale);
    void update_idle_status(const core::AppState& state, float dpi_scale);
    void rebuild_media_surfaces(const core::AppState& state, float dpi_scale);
    void rebuild_device_surfaces(const core::AppState& state, float dpi_scale);
    void rebuild_hud_surfaces(const core::AppState& state, float dpi_scale);
    void update_time_labels(uint32_t position_sec, uint32_t duration_sec, float dpi_scale, bool high_contrast);
    bool update_lyric_surface(const core::AppState& state, float dpi_scale);
    void update_music_volume_label(const core::AppState& state, float dpi_scale);
    void check_or_recover_device(float dpi_scale, const core::AppState& state);
    float measure_compact_width_dip(const core::AppState& state) const;
    bool update_compact_title_surface(const core::AppState& state, float dpi_scale);

    SurfaceResources& resources() { return res_; }
    const SurfaceResources& resources() const { return res_; }

private:
    winrt::com_ptr<ID2D1StrokeStyle> rounded_;
    core::WorkAreaDip work_area_{};
    core::Rgb icon_accent_{};
    bool icon_muted_ = false;
    bool icon_high_contrast_ = false;
    void rebuild_music_icons(const core::AppState& state, float dpi_scale);
    winrt::Windows::UI::Composition::CompositionDrawingSurface create_surface(float width_dip, float height_dip, float dpi_scale);
    template <typename Fn>
    void draw_to_surface(
        const winrt::Windows::UI::Composition::CompositionDrawingSurface& surface,
        float dpi_scale,
        Fn&& fn);

    winrt::Windows::UI::Composition::Compositor compositor_{nullptr};
    winrt::Windows::UI::Composition::CompositionGraphicsDevice gfx_device_{nullptr};

    winrt::com_ptr<ID3D11Device> d3d_device_;
    winrt::com_ptr<ID2D1Device> d2d_device_;
    winrt::com_ptr<IDWriteFactory> dwrite_;
    winrt::com_ptr<IDWriteTextFormat> fmt_title_;
    winrt::com_ptr<IDWriteTextFormat> fmt_title_lg_;
    winrt::com_ptr<IDWriteTextFormat> fmt_sub_;
    winrt::com_ptr<IDWriteTextFormat> fmt_idle_clock_;
    winrt::com_ptr<IDWriteTextFormat> fmt_time_;
    winrt::com_ptr<IDWriteTextFormat> fmt_tab_;
    winrt::com_ptr<IDWriteTextFormat> fmt_lyric_active_;
    winrt::com_ptr<IDWriteTextFormat> fmt_lyric_dim_;
    winrt::com_ptr<IDWriteTextFormat> fmt_grid_sub_;
    winrt::com_ptr<IDWriteInlineObject> ellipsis_;

    bool has_cover_cache_ = false;
    uint64_t cached_cover_hash_ = 0;
    uint32_t cached_cover_seed_ = 0;
    core::Rgb cached_cover_accent_{};
    float cached_cover_dip_ = 0.0f;
    bool cached_cover_bgra_empty_ = true;

    float cached_exp_title_w_ = 0.0f;
    std::wstring cached_exp_title_;
    std::wstring cached_exp_artist_;
    float cached_compact_title_w_ = 0.0f;
    std::wstring cached_compact_title_;
    bool cached_compact_hc_ = false;
    bool cached_exp_text_hc_ = false;
    core::Rgb cached_media_btn_accent_{};
    bool cached_media_btn_muted_ = false;
    bool cached_media_btn_hc_ = false;

    uint32_t cached_pos_sec_ = UINT32_MAX;
    uint32_t cached_dur_sec_ = UINT32_MAX;
    bool cached_time_hc_ = false;

    std::vector<DWRITE_LINE_METRICS> lyric_metrics_;
    std::wstring cached_lyric_text_;
    std::wstring cached_lyric_prev_;
    std::wstring cached_lyric_next_;
    int cached_lyric_idx_ = -2;
    core::LyricsStatus cached_lyric_status_ = core::LyricsStatus::Disabled;
    bool cached_lyric_enabled_ = false;
    bool cached_lyric_hc_ = false;
    float cached_lyric_h_ = 0.0f;
    float cached_lyric_w_ = 0.0f;

    SurfaceResources res_{};
};

} // namespace gogo::ui
