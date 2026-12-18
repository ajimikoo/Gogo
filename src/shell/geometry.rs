//! Single Source of Truth for Dynamic Island geometry (R01-D).
//!
//! All surface bounds, control rects, focus rings, slider track ratios,
//! pointer hit-testing, and UI layout bindings derive from this module.

pub use crate::core::layout::{
    compute_geometry, compute_geometry_ext, compute_geometry_for_state,
    compute_geometry_for_state_with_width, hit_test_local_dip, hit_test_local_dip_with,
    interactive_controls, point_in_rounded_rect, point_in_surface_contour, HitZone,
    OverlayGeometry, PanelLayoutVariant, RectDip, RectPx, StateMetricsDip, WorkAreaDip,
    CAPSULE_TOP_GAP_DIP, COMPACT_HEIGHT_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP,
    COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_MUSIC_WIDTH_DIP, COVER_COMPACT_DIP, COVER_EXPANDED_DIP,
    EXPANDED_RADIUS_DIP, EXPANDED_WIDTH_DIP, GENERAL_PANEL_HEIGHT_DIP, HUD_HEIGHT_DIP,
    HUD_WIDTH_DIP, IDLE_WIDTH_DIP, MIN_BUTTON_TARGET_DIP, MUSIC_LYRICS_HEIGHT_DIP,
    MUSIC_PANEL_HEIGHT_DIP, NOTCH_EXPANDED_SHOULDER_DIP, NOTCH_SHOULDER_DIP, SHADOW_PADDING_DIP,
};

use crate::core::model::{AppState, VisualState};

/// Measure only the current synchronized line. Clock mode uses the base width.
pub fn estimate_compact_width_dip(state: &AppState) -> f32 {
    use crate::core::model::LyricsStatus;
    if state.visual_state != VisualState::CompactMusic
        || !state.config.lyrics_enabled
        || !matches!(
            state.lyrics.status,
            LyricsStatus::Synced | LyricsStatus::Simulated
        )
    {
        return 0.;
    }
    let Some(text) = state
        .lyrics
        .lines
        .get(state.active_lyric_idx as usize)
        .map(|l| l.text.trim())
        .filter(|s| !s.is_empty())
    else {
        return 0.;
    };
    let width = measure_line(text).unwrap_or_else(|_| text.chars().count() as f32 * 6.5);
    (width + 64.).clamp(186., 390.) * state.config.scale.factor()
}

fn measure_line(text: &str) -> windows::core::Result<f32> {
    use windows::{core::w, Win32::Graphics::DirectWrite::*};
    thread_local! {static FORMAT:windows::core::Result<(IDWriteFactory,IDWriteTextFormat)>=(||unsafe{
    let factory:IDWriteFactory=DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let format=factory.CreateTextFormat(w!("Segoe UI"),None,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.,w!(""))?;
    Ok((factory,format))})(); }
    FORMAT.with(|pair| unsafe {
        let (factory, format) = pair.as_ref().map_err(Clone::clone)?;
        let layout = factory.CreateTextLayout(
            &text.encode_utf16().collect::<Vec<_>>(),
            format,
            16384.,
            36.,
        )?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics)?;
        Ok(metrics.width)
    })
}

/// Convert a surface-local DIP X coordinate along `track` into a `[0.0, 1.0]` ratio.
pub fn track_ratio(track: RectDip, local_dip_x: f32) -> f32 {
    if track.width <= 1.0 {
        return 0.0;
    }
    ((local_dip_x - track.x) / track.width).clamp(0.0, 1.0)
}
