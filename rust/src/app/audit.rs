//! Deterministic native visual snapshot suite (`--snapshot-dir`) and runtime
//! metrics / memory audit helper (`--perf-audit`) using real `OverlayHost` renders.

use std::fs;
use std::path::Path;

use crate::core::model::AppEvent::*;
use crate::core::model::{
    DeviceStatus, Language, MediaSessionInfo, OverlayShape, PanelMode, PanelScale,
};
use crate::runtime::metrics;
use crate::ui::snapshot::save_overlay_png;

use super::{now, widgets, App};

fn snap_immediate(app: &mut App) {
    let t = now();
    let g = app.geometry();
    app.motion.snap_to(&g.metrics, g.shape, g.visible, t);
    let ui = widgets::snapshot_with_target(app.sm.state(), &g, &g, t);
    app.overlay.apply(&ui);
    let _ = app.overlay.render_now();
}

pub(super) fn run_snapshot_suite(app: &mut App, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;

    // Match C++ Selat-05 snapshot fixture parameters deterministically.
    let t0 = now();
    app.sm.handle_event(&SetReducedMotion(true), t0);
    app.sm.handle_event(&SetScale(PanelScale::Standard), t0);
    app.sm.handle_event(&SetLanguage(Language::En), t0);
    app.sm.handle_event(
        &ClockUpdated {
            hour: 21,
            minute: 43,
            text: "21:43".into(),
        },
        t0,
    );

    let capture = |app: &mut App, name: &str| -> Result<(), String> {
        snap_immediate(app);
        let g = app.geometry();
        save_overlay_png(&app.overlay, &g, &out_dir.join(format!("{name}.png")))
    };

    // 01. Idle notch
    app.sm.handle_event(&SetShape(OverlayShape::Notch), t0);
    app.sm.handle_event(&ClearMedia, t0);
    app.sm.handle_event(&PointerHoverChanged(false), t0);
    capture(app, "01_idle_notch")?;

    // 02. Idle capsule
    app.sm.handle_event(&SetShape(OverlayShape::Capsule), t0);
    capture(app, "02_idle_capsule")?;

    // Back to Notch for core scenarios
    app.sm.handle_event(&SetShape(OverlayShape::Notch), t0);

    // 03. Compact music
    app.sm.handle_event(&ToggleSimulatedMedia, t0);
    if app.sm.state().media.is_none() {
        app.sm.handle_event(&ToggleSimulatedMedia, t0);
    }
    capture(app, "03_compact_music")?;

    // 04. Expanded music (single session, lyrics off)
    app.sm.handle_event(&PointerHoverChanged(true), t0);
    capture(app, "04_expanded_music")?;

    // 08. Multiple media sessions (Spotify + YouTube)
    if let Some(track) = app.sm.state().playlist.first().cloned() {
        let mut spotify_track = track.clone();
        spotify_track.playing = true;
        spotify_track.session_id = "spotify.exe".into();
        spotify_track.source_app = "Spotify".into();
        let sessions = vec![
            MediaSessionInfo {
                id: "spotify.exe".into(),
                app_name: "Spotify".into(),
                title: spotify_track.title.clone(),
                artist: spotify_track.artist.clone(),
                playing: true,
                controllable: true,
            },
            MediaSessionInfo {
                id: "youtube.exe".into(),
                app_name: "YouTube".into(),
                title: "Video".into(),
                artist: "Creator".into(),
                playing: false,
                controllable: true,
            },
        ];
        app.sm.handle_event(
            &RealMediaUpdated {
                media: Some(spotify_track),
                sessions,
            },
            t0,
        );
        app.sm.handle_event(&ToggleLyricsClicked, t0);
        capture(app, "05_expanded_music_lyrics")?;

        // 08b: Multiple sessions without lyrics box (and capture multi-session view)
        app.sm.handle_event(&ToggleLyricsClicked, t0);
        capture(app, "08_multiple_media_sessions")?;
    }

    // 06. Compact lyrics
    app.sm.handle_event(&ToggleSimulatedMedia, t0);
    if app.sm.state().media.is_none() {
        app.sm.handle_event(&ToggleSimulatedMedia, t0);
    }
    if !app.sm.state().config.lyrics_enabled {
        app.sm.handle_event(&ToggleLyricsClicked, t0);
    }
    app.sm.handle_event(&EscapePressed, t0);
    app.sm.handle_event(&PointerHoverChanged(false), t0);
    app.sm.tick(t0 + 200);
    capture(app, "06_compact_lyrics")?;
    if app.sm.state().config.lyrics_enabled {
        app.sm.handle_event(&ToggleLyricsClicked, t0 + 200);
    }

    // 07. Device (Audio 72% + battery + brightness)
    app.sm.handle_event(&PointerHoverChanged(true), t0 + 210);
    app.sm
        .handle_event(&SelectMode(PanelMode::Device), t0 + 210);
    app.sm.handle_event(
        &RealDeviceUpdated {
            device: DeviceStatus {
                audio_available: true,
                volume_pct: 72,
                muted: false,
                output_name: "Speakers (Realtek Audio)".into(),
                has_battery: true,
                battery_pct: 84,
                charging: true,
                brightness_supported: true,
                brightness_pct: 65,
            },
            suppress_hud: true,
        },
        t0 + 210,
    );
    capture(app, "07_device")?;

    // Mode Grid check shot (auxiliary)
    app.sm.handle_event(&ToggleModeGrid, t0 + 220);
    capture(app, "extra_mode_grid")?;
    app.sm.handle_event(&ToggleModeGrid, t0 + 225);

    // 09. Timer (Focus mode)
    app.sm.handle_event(&SelectMode(PanelMode::Focus), t0 + 230);
    app.sm.handle_event(&TimeSelectStopwatch(false), t0 + 230);
    capture(app, "09_timer")?;

    // 10. Stopwatch (Focus mode)
    app.sm.handle_event(&TimeSelectStopwatch(true), t0 + 240);
    app.sm.handle_event(&StopwatchToggle, t0 + 240);
    app.sm.tick(t0 + 14_740);
    capture(app, "10_stopwatch")?;

    println!("snapshots saved to {}", out_dir.display());
    Ok(())
}

pub(super) fn run_perf_audit(app: &mut App, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }

    metrics::set_enabled(true);
    metrics::reset();

    let t0 = now();
    app.sm.handle_event(&ClearMedia, t0);
    snap_immediate(app);
    let m_after_initial = metrics::snapshot();

    // 100 static idle cycles must produce 0 actual renders & 0 artwork conversions.
    for _ in 0..100 {
        let g = app.geometry();
        let ui = widgets::snapshot_with_target(app.sm.state(), &g, &g, t0);
        app.overlay.apply(&ui);
        let _ = app.overlay.render_now();
    }
    let m_static = metrics::snapshot();

    // Compact + Expanded music transitions with cached 2x2 synthetic cover.
    app.sm.handle_event(&ToggleSimulatedMedia, t0);
    snap_immediate(app);
    app.sm.handle_event(&PointerHoverChanged(true), t0);
    snap_immediate(app);
    let mut track = app.sm.state().playlist[0].clone();
    let pixels: std::sync::Arc<[u8]> = [220u8, 80, 90, 255].repeat(64 * 64).into();
    track.cover_w = 64;
    track.cover_h = 64;
    track.cover_hash = 0xCAFE_BABE_1234_5678;
    track.cover_rgba = std::sync::Arc::clone(&pixels);
    app.sm.handle_event(
        &RealMediaUpdated {
            media: Some(track.clone()),
            sessions: Vec::new(),
        },
        t0,
    );
    snap_immediate(app);
    // Re-apply different state then switch back to same cover hash to confirm cache hit.
    let mut track2 = track.clone();
    track2.cover_hash = 0xDEAD_BEEF_9999_0001;
    app.sm.handle_event(
        &RealMediaUpdated {
            media: Some(track2),
            sessions: Vec::new(),
        },
        t0,
    );
    snap_immediate(app);
    app.sm.handle_event(
        &RealMediaUpdated {
            media: Some(track),
            sessions: Vec::new(),
        },
        t0,
    );
    snap_immediate(app);
    let m_final = metrics::snapshot();

    let report = format!(
        "static_extra_renders={}\nstatic_extra_presents={}\nartwork_conversions={}\nartwork_cache_hits={}\ntotal_render_requests={}\ntotal_actual_renders={}\ntotal_present_calls={}\nwidget_updates={}\nscheduler_wakeups={}\n",
        m_static.actual_renders - m_after_initial.actual_renders,
        m_static.present_calls - m_after_initial.present_calls,
        m_final.artwork_conversions,
        m_final.artwork_cache_hits,
        m_final.render_requests,
        m_final.actual_renders,
        m_final.present_calls,
        m_final.widget_updates,
        m_final.scheduler_wakeups,
    );
    fs::write(out_path, &report).map_err(|e| format!("write perf report failed: {e}"))?;
    print!("{report}");
    Ok(())
}
