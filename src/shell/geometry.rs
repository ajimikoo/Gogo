//! Single Source of Truth for Dynamic Island geometry (R01-D).
//!
//! All surface bounds, control rects, focus rings, slider track ratios,
//! pointer hit-testing, and UI layout bindings derive from this module.

pub use crate::core::layout::{
    compute_geometry, compute_geometry_ext, hit_test_local_dip, hit_test_local_dip_with,
    interactive_controls, point_in_rounded_rect, point_in_surface_contour, HitZone,
    OverlayGeometry, PanelLayoutVariant, RectDip, RectPx, StateMetricsDip, WorkAreaDip,
    CAPSULE_TOP_GAP_DIP, COMPACT_HEIGHT_DIP, COMPACT_LYRICS_MAX_WIDTH_DIP,
    COMPACT_LYRICS_MIN_WIDTH_DIP, COMPACT_MUSIC_WIDTH_DIP, COVER_COMPACT_DIP, COVER_EXPANDED_DIP,
    EXPANDED_RADIUS_DIP, EXPANDED_WIDTH_DIP, GENERAL_PANEL_HEIGHT_DIP, HUD_HEIGHT_DIP,
    HUD_WIDTH_DIP, IDLE_WIDTH_DIP, MIN_BUTTON_TARGET_DIP, MUSIC_LYRICS_HEIGHT_DIP,
    MUSIC_PANEL_HEIGHT_DIP, NOTCH_EXPANDED_SHOULDER_DIP, NOTCH_SHOULDER_DIP, SHADOW_PADDING_DIP,
};

use crate::core::model::{AppState, VisualState};

/// Keep the DirectWrite dependency outside the deterministic layout engine.
pub fn compute_geometry_for_state(
    state: &AppState,
    area: WorkAreaDip,
    dpi: f32,
) -> OverlayGeometry {
    compute_geometry_for_state_with_width(state, area, dpi, estimate_compact_width_dip(state))
}
pub fn compute_geometry_for_state_with_width(
    state: &AppState,
    area: WorkAreaDip,
    dpi: f32,
    compact_width: f32,
) -> OverlayGeometry {
    let width = if state.visual_state == VisualState::Hud {
        hud_width(state).unwrap_or_default() * state.config.scale.factor()
    } else {
        compact_width
    };
    crate::core::layout::compute_geometry_for_state_with_width(state, area, dpi, width)
}
/// Measure only the current synchronized line. Clock mode uses the base width.
pub fn estimate_compact_width_dip(state: &AppState) -> f32 {
    use crate::core::model::LyricsStatus;
    if state.caller.is_some()
        || state.visual_state != VisualState::CompactMusic
        || !state
            .signal()
            .lyrics(state.media.as_ref().is_some_and(|m| m.playing))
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
    let width = measure_weighted(text, 13., 550)
        .or_else(|_| measure_line(text, 13.))
        .unwrap_or(296.)
        .ceil();
    (width + 100.).clamp(174., 390.) * state.config.scale.factor()
}

pub fn status_label(kind: crate::core::model::HudKind, flag: bool, id: bool) -> &'static str {
    use crate::core::model::HudKind::*;
    match (kind, flag, id) {
        (MicMute, true, true) => "Mikrofon nonaktif",
        (MicMute, false, true) => "Mikrofon aktif",
        (MicMute, true, false) => "Microphone muted",
        (MicMute, false, false) => "Microphone active",
        (CapsLock, true, true) => "Caps Lock aktif",
        (CapsLock, false, true) => "Caps Lock nonaktif",
        (CapsLock, true, false) => "Caps Lock on",
        (CapsLock, false, false) => "Caps Lock off",
        (PowerSaver, _, true) => "Hemat daya aktif",
        (PowerSaver, _, false) => "Power saver on",
        (CallEnded, _, true) => "Panggilan selesai",
        (CallEnded, _, false) => "Call ended",
        (Charging, _, true) => "Mengisi daya",
        (Charging, _, false) => "Charging",
        _ => "",
    }
}
pub fn battery_warning(pct: i32, id: bool) -> String {
    if id {
        format!("{pct}% baterai tersisa")
    } else {
        format!("{pct}% battery remaining")
    }
}
pub fn hud_detail(state: &AppState) -> Option<String> {
    use crate::core::model::{HudKind, Language};
    match state.hud.as_ref()?.kind {
        HudKind::IncomingCall | HudKind::ConnectedCall => state.call_source.clone(),
        HudKind::PowerSaver if state.device.brightness_supported => {
            let prefix = if state.config.language == Language::Id {
                "Kecerahan layar"
            } else {
                "Brightness"
            };
            Some(format!("{prefix} {}%", state.device.brightness_pct))
        }
        _ => None,
    }
}
pub fn hud_width(state: &AppState) -> Option<f32> {
    use crate::core::model::{HudKind::*, Language};
    let h = state.hud.as_ref()?;
    let id = state.config.language == Language::Id;
    let label = status_label(h.kind, h.flag, id);
    let w = |s: &str| measure_line(s, 14.).unwrap_or(180.);
    let detail_width = hud_detail(state)
        .and_then(|s| measure_weighted(&s, 12., 400).ok())
        .unwrap_or_default();
    let width = match h.kind {
        MicMute | CapsLock | CallEnded => w(label),
        PowerSaver => w(label),
        BatteryWarning => {
            let txt = if id { "Baterai lemah" } else { "Low battery" };
            w(txt) + 18. + measure_line(&format!("{}%", h.value_pct), 19.).unwrap_or(46.)
        }
        IncomingCall => {
            return Some((w(state.incoming.as_deref()?).max(detail_width) + 180.).max(280.))
        }
        ConnectedCall => {
            let prefix = if id { "Terhubung · " } else { "Connected · " };
            w(&format!("{prefix}{}", state.caller.as_deref()?)) + 10.
        }
        Charging => w(label) + 18. + measure_line(&format!("{}%", h.value_pct), 19.).unwrap_or(46.),
        BluetoothConnected => {
            let p = state.connected.as_ref()?;
            let sub = match (id, p.battery) {
                (true, Some(v)) => format!("Terhubung · {v}%"),
                (false, Some(v)) => format!("Connected · {v}%"),
                (true, None) => "Terhubung".into(),
                (false, None) => "Connected".into(),
            };
            w(&p.name).max(measure_weighted(&sub, 12., 400).unwrap_or(96.))
        }
        _ => return None,
    };
    Some((width.round() + 82.).max(144.))
}
// Natural DIP advances are independent of the destination monitor. Bound the
// cache and avoid retaining large or obsolete lyric strings indefinitely.
pub(crate) fn measure_line(text: &str, size: f32) -> windows::core::Result<f32> {
    measure_weighted(text, size, 600)
}
fn measure_weighted(text: &str, size: f32, weight: i32) -> windows::core::Result<f32> {
    thread_local! {static ADVANCES:std::cell::RefCell<std::collections::VecDeque<(String,f32,i32,f32)>>=const{std::cell::RefCell::new(std::collections::VecDeque::new())};}
    ADVANCES.with_borrow_mut(|cache| {
        if let Some((_, _, _, width)) = cache
            .iter()
            .find(|(label, em, wt, _)| label == text && *em == size && *wt == weight)
        {
            return Ok(*width);
        }
        let width = directwrite_width(text, size, weight)?;
        if text.len() <= 1024 {
            if cache.len() >= 32 {
                cache.pop_front();
            }
            cache.push_back((text.to_owned(), size, weight, width));
        }
        Ok(width)
    })
}
fn directwrite_width(text: &str, size: f32, weight: i32) -> windows::core::Result<f32> {
    use windows::{core::w, Win32::Graphics::DirectWrite::*};
    thread_local! {static FORMAT:windows::core::Result<(IDWriteFactory,IDWriteTextFormat)>=(||unsafe{
    let factory:IDWriteFactory=DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let format=factory.CreateTextFormat(w!("Segoe UI"),None,DWRITE_FONT_WEIGHT_SEMI_BOLD,DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,12.,w!(""))?;
    Ok((factory,format))})(); }
    FORMAT.with(|pair| unsafe {
        let (factory, format) = pair.as_ref().map_err(Clone::clone)?;
        let utf16 = text.encode_utf16().collect::<Vec<_>>();
        let layout = factory.CreateTextLayout(&utf16, format, 16384., 36.)?;
        layout.SetFontWeight(
            DWRITE_FONT_WEIGHT(weight),
            DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: utf16.len() as u32,
            },
        )?;
        layout.SetFontSize(
            size,
            DWRITE_TEXT_RANGE {
                startPosition: 0,
                length: utf16.len() as u32,
            },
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

#[cfg(test)]
mod detail_metrics {
    use super::*;
    #[test]
    fn detail_uses_regular_text_advances() {
        let widths = ["Discord", "Kecerahan layar 45%"]
            .map(|s| measure_weighted(s, 12., 400).unwrap().round() as i32);
        assert_eq!(widths, [40, 109]);
    }
}
