//! Deterministic native visual snapshot suite (`--snapshot-dir`) and runtime
//! metrics / memory audit helper (`--perf-audit`) using real `OverlayHost` renders.

use std::fs;
use std::path::Path;

use crate::core::model::AppEvent::*;
use crate::core::model::{
    AppEvent, DeviceStatus, Language, MediaSessionInfo, OverlayShape, PanelMode, PanelScale,
    PomodoroMode,
};
use crate::runtime::metrics;
use crate::shell::geometry::HitZone;
use crate::ui::snapshot::save_overlay_png;

use super::{now, widgets, App};

fn snap_immediate(app: &mut App) {
    snap_at(app, now());
}
fn snap_at(app: &mut App, t: u64) {
    let g = app.geometry();
    app.motion.snap_to(&g.metrics, g.shape, g.visible, t);
    let ui = widgets::snapshot_with_target(app.sm.state(), &g, &g, t);
    app.overlay.apply(&ui);
    let _ = app.overlay.render_now();
}

pub(super) fn run_snapshot_suite(app: &mut App, out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;

    // Use Laguna fixture values without affecting production state.
    let t0 = now();
    app.sm.handle_event(&SetReducedMotion(true), t0);
    app.sm.handle_event(&SetScale(PanelScale::Standard), t0);
    app.sm.handle_event(&SetLanguage(Language::Id), t0);
    app.sm.handle_event(
        &ClockUpdated {
            hour: 21,
            minute: 43,
            text: "21:43".into(),
        },
        t0,
    );

    let visible = std::env::var_os("GOGO_VISIBLE_SNAPSHOTS").is_some();
    let capture = |app: &mut App, name: &str| -> Result<(), String> {
        snap_immediate(app);
        if visible {
            app.overlay.show_overlay();
            for _ in 0..24 {
                crate::render::pump_capture();
            }
        }
        let g = app.geometry();
        eprintln!(
            "{name} body={}x{} shoulder={} dpi={} center={} play=({}, {})",
            g.metrics.width,
            g.metrics.height,
            g.metrics.shoulder,
            g.dpi_scale,
            g.local_body.center_x(),
            g.play_hit.center_x() - g.local_body.x,
            g.play_hit.center_y() - g.local_body.y
        );
        save_overlay_png(&app.overlay, &g, &out_dir.join(format!("{name}.png")))?;
        eprintln!(
            "{name} source={:?}",
            app.overlay.compositor_capture_provenance()
        );
        Ok(())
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
    if let Some(m) = app.sm.state_mut().media.as_mut() {
        m.title = "Midnight Espresso".into();
        m.artist = "Kazuo & The Tapes".into();
        m.duration_sec = 212;
        m.position_sec = 74;
        m.anchor_position_sec = 74;
    }
    capture(app, "03_compact_music")?;
    app.sm.handle_event(&PlayPauseClicked, t0);
    capture(app, "paused")?;
    app.sm.handle_event(&PlayPauseClicked, t0);

    // 04. Expanded music (single session, lyrics off)
    app.sm.handle_event(&PointerHoverChanged(true), t0);
    capture(app, "04_expanded_music")?;
    app.sm
        .handle_event(&PointerZoneChanged(HitZone::HeaderMode), t0);
    capture(app, "header_hover")?;
    app.sm
        .handle_event(&PointerZoneChanged(HitZone::Outside), t0);

    // 08. Multiple media sessions (Spotify + YouTube)
    if let Some(track) = app.sm.state().playlist.first().cloned() {
        let mut spotify_track = track.clone();
        spotify_track.playing = true;
        spotify_track.title = "Midnight Espresso".into();
        spotify_track.artist = "Kazuo & The Tapes".into();
        spotify_track.duration_sec = 212;
        spotify_track.position_sec = 74;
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
    app.sm.tick(t0 + crate::core::state_machine::HOVER_CLOSE_MS);
    capture(app, "06_compact_lyrics")?;
    if app.sm.state().config.lyrics_enabled {
        app.sm.handle_event(&ToggleLyricsClicked, t0 + 200);
    }

    for (name, flag) in [
        ("mic_live", false),
        ("mic_muted", true),
        ("mic_live_again", false),
    ] {
        let s = app.sm.state_mut();
        s.config.language = crate::core::model::Language::Id;
        s.hud = Some(crate::core::model::HudState {
            kind: crate::core::model::HudKind::MicMute,
            value_pct: 0,
            flag,
            expires_ms: t0 + 1650,
        });
        app.sm.tick(t0 + 310);
        capture(app, name)?;
    }
    app.sm.tick(t0 + 1700);
    app.sm.handle_event(&PointerHoverChanged(true), t0 + 1710);
    // Mode Grid check shot (auxiliary)
    app.sm.handle_event(&ToggleModeGrid, t0 + 220);
    capture(app, "extra_mode_grid")?;
    app.sm.handle_event(&ToggleModeGrid, t0 + 225);

    app.sm.handle_event(&SetLanguage(Language::En), t0);
    app.sm.handle_event(&SelectMode(PanelMode::Today), t0);
    app.sm.handle_event(&ToggleModeGrid, t0);
    capture(app, "today-picker-oled")?;
    app.sm.handle_event(&ToggleModeGrid, t0);
    capture(app, "today-agenda-empty")?;
    let calendar = crate::core::today::parse_ics(b"BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:today-audit\nDTSTART:20261221T070000Z\nDTEND:20261221T073000Z\nSUMMARY:Design standup\nLOCATION:Google Meet\nURL:https://meet.google.com/abc-defg-hij\nEND:VEVENT\nEND:VCALENDAR")
        .expect("valid Today fixture");
    let wall = 1797836220;
    app.sm.state_mut().agenda_now = wall;
    app.sm.state_mut().agenda = crate::core::today::upcoming(&calendar, wall);
    capture(app, "today-agenda-ready")?;
    app.sm.state_mut().today_tab = crate::core::today::TodayTab::Tasks;
    app.sm.state_mut().tasks.save_task(
        None,
        "Submit database report",
        Some(crate::core::today::wall_now() + 900),
    );
    app.sm.state_mut().tasks.save_task(None, "Buy coffee", None);
    capture(app, "today-tasks")?;

    // 09. Timer (Focus mode)
    app.sm.handle_event(&SelectMode(PanelMode::Focus), t0 + 230);
    app.sm.handle_event(&TimeSelectStopwatch(false), t0 + 230);
    app.sm.state_mut().timer.sessions_done = 1;
    capture(app, "09_timer")?;

    app.sm.handle_event(
        &SelectPomodoroMode(crate::core::model::PomodoroMode::Break),
        t0 + 1800,
    );
    capture(app, "break")?;
    app.sm = fixture(15, t0);
    app.sm.handle_event(&SetReducedMotion(true), t0);
    app.sm.handle_event(
        &RealDeviceUpdated {
            device: DeviceStatus {
                audio_available: true,
                volume_pct: 61,
                ..Default::default()
            },
            suppress_hud: false,
        },
        t0,
    );
    capture(app, "11_volume_hud")?;
    app.sm = fixture(1, t0);
    app.sm.handle_event(&SetReducedMotion(true), t0);
    app.sm.handle_event(&PointerHoverChanged(true), t0);
    app.sm.state_mut().config.language = Language::Id;
    capture(app, "12_no_media")?;
    use crate::core::model::{HudKind, HudState, Peripheral, SurfaceSkin};
    for (name, skin) in [
        ("paper", SurfaceSkin::WarmPaper),
        ("frost_dark", SurfaceSkin::FrostedGlass),
        ("frost_light", SurfaceSkin::FrostLight),
    ] {
        app.sm.handle_event(&SetSurfaceSkin(skin), t0);
        capture(app, name)?;
    }
    for (name, kind, pct) in [
        ("mic_muted", HudKind::MicMute, 0),
        ("mic_active", HudKind::MicMute, 0),
        ("mute", HudKind::Mute, 0),
        ("volume", HudKind::Volume, 61),
        ("brightness", HudKind::Brightness, 45),
        ("caps_off", HudKind::CapsLock, 0),
        ("break_done", HudKind::PomodoroDone, 0),
        ("caps", HudKind::CapsLock, 0),
        ("charging", HudKind::Charging, 76),
        ("bluetooth", HudKind::BluetoothConnected, 84),
        ("warning", HudKind::BatteryWarning, 20),
        ("battery", HudKind::LowBattery, 12),
        ("focus_done", HudKind::PomodoroDone, 0),
        ("saver", HudKind::PowerSaver, 0),
        ("incoming", HudKind::IncomingCall, 0),
        ("connected", HudKind::ConnectedCall, 0),
        ("ended", HudKind::CallEnded, 0),
    ] {
        app.sm = fixture(1, t0);
        let s = app.sm.state_mut();
        s.config.reduced_motion = true;
        s.config.language = Language::Id;
        s.hud = Some(HudState {
            kind,
            value_pct: pct,
            flag: !matches!(name, "mic_active" | "caps_off"),
            expires_ms: u64::MAX,
        });
        s.visual_state = crate::core::model::VisualState::Hud;
        s.connected = Some(Peripheral {
            name: "AirPods Pro".into(),
            battery: Some(84),
            ..Default::default()
        });
        s.timer.sessions_done = 1;
        if name == "break_done" {
            s.timer.mode = crate::core::model::PomodoroMode::Break;
            s.timer.configured_sec = 300;
        }
        s.call_source = Some("Discord".into());
        s.device.brightness_supported = true;
        s.device.brightness_pct = 45;
        s.caller = (kind == HudKind::ConnectedCall).then(|| "Ayu".into());
        s.incoming = (kind == HudKind::IncomingCall).then(|| "Ayu".into());
        capture(app, name)?;
        app.sm.state_mut().config.language = Language::En;
        capture(app, &format!("{name}_en"))?;
    }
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
    // 20 hover expand/collapse cycles under reduced-motion deterministic renders.
    let m_before_hover = metrics::snapshot();
    for cycle in 0..20u64 {
        let ts = t0 + 1_000 + cycle * 200;
        app.sm.handle_event(&PointerHoverChanged(true), ts);
        snap_immediate(app);
        app.sm.handle_event(&PointerHoverChanged(false), ts + 100);
        app.sm.tick(ts + 400);
        snap_immediate(app);
    }
    let m_after_hover = metrics::snapshot();

    // Background timer running while hidden/idle must schedule only completion deadline.
    app.sm.handle_event(&ClearMedia, t0 + 10_000);
    app.sm
        .handle_event(&SelectMode(PanelMode::Focus), t0 + 10_000);
    app.sm.handle_event(&TimerToggle, t0 + 10_000);
    app.sm
        .handle_event(&PointerHoverChanged(false), t0 + 10_000);
    app.sm.tick(t0 + 10_300);
    snap_immediate(app);
    let m_final = metrics::snapshot();
    let mem = crate::platform::win_util::query_process_memory_metrics();

    let report = format!(
        "static_extra_renders={}\nstatic_extra_presents={}\nartwork_conversions={}\nartwork_cache_hits={}\nhover_20_cycles_renders={}\nhover_20_cycles_presents={}\ntotal_render_requests={}\ntotal_actual_renders={}\ntotal_present_calls={}\nwidget_updates={}\nscheduler_wakeups={}\nnative_timer_deliveries={}\nempty_timer_deliveries={}\nnative_timer_arms={}\nnative_timer_cancels={}\nscheduler_tasks_executed={}\nscheduler_tasks_cancelled={}\nworker_wakeups={}\nworking_set_bytes={}\nprivate_working_set_bytes={}\nprivate_commit_bytes={}\n",
        m_static.actual_renders - m_after_initial.actual_renders,
        m_static.present_calls - m_after_initial.present_calls,
        m_final.artwork_conversions,
        m_final.artwork_cache_hits,
        m_after_hover.actual_renders - m_before_hover.actual_renders,
        m_after_hover.present_calls - m_before_hover.present_calls,
        m_final.render_requests,
        m_final.actual_renders,
        m_final.present_calls,
        m_final.widget_updates,
        m_final.scheduler_wakeups,
        m_final.native_timer_deliveries,
        m_final.empty_timer_deliveries,
        m_final.native_timer_arms,
        m_final.native_timer_cancels,
        m_final.scheduler_tasks_executed,
        m_final.scheduler_tasks_cancelled,
        m_final.worker_wakeups,
        mem.working_set_bytes,
        mem.private_working_set_bytes,
        mem.private_commit_bytes,
    );
    fs::write(out_path, &report).map_err(|e| format!("write perf report failed: {e}"))?;
    print!("{report}");
    Ok(())
}

/// Real Windows message-loop integration test for Win32 timer lifecycle (R01.1 P1).
///
/// Exercises expand -> settle -> collapse -> settle -> rapid hover reversals -> settle,
/// observes native `WM_TIMER` deliveries for `observe_secs` seconds (default 30s) with
/// zero recurring timers allowed, and verifies legitimate background timer arming/disarming.
pub(super) fn run_idle_timer_test(
    _hwnd: windows::Win32::Foundation::HWND,
    observe_secs: u64,
) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG,
        PM_REMOVE, QS_ALLINPUT,
    };

    fn pump_for_ms(duration_ms: u64) {
        let end = now().saturating_add(duration_ms);
        let mut msg = MSG::default();
        loop {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let cur = now();
            if cur >= end {
                break;
            }
            let wait_ms = (end - cur).min(250) as u32;
            unsafe {
                let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
            }
        }
    }

    fn wait_until_settled(max_ms: u64) -> Result<(), String> {
        let end = now().saturating_add(max_ms);
        let mut msg = MSG::default();
        loop {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let settled = super::APP.with(|slot| {
                let g = slot.borrow();
                let Some(app) = g.as_ref() else {
                    return true;
                };
                app.motion.is_settled(now())
                    && !app.native_timer.is_armed()
                    && app.scheduler.pending_count() == 0
            });
            if settled {
                return Ok(());
            }
            if now() >= end {
                let diag = super::APP.with(|slot| {
                    let g = slot.borrow();
                    g.as_ref().map(|app| {
                        format!(
                            "visual={:?} settled={} armed={} pending={}",
                            app.sm.state().visual_state,
                            app.motion.is_settled(now()),
                            app.native_timer.is_armed(),
                            app.scheduler.pending_count()
                        )
                    })
                });
                return Err(format!(
                    "island did not settle and disarm timer within {max_ms}ms ({diag:?})"
                ));
            }
            unsafe {
                let _ = MsgWaitForMultipleObjects(None, false, 15, QS_ALLINPUT);
            }
        }
    }

    metrics::set_enabled(true);
    metrics::reset();

    // 1. Ensure real spring motion, mascot enabled, no media (so idle has zero clock/media deadlines).
    super::APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            app.dispatch(SetReducedMotion(false));
            app.dispatch(SetShowMascot(true));
            app.dispatch(ClearMedia);
            app.dispatch(PointerHoverChanged(false));
        }
    });
    wait_until_settled(3_000)?;

    // 2. Expand -> let spring animate -> collapse -> settle to idle.
    super::APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            app.dispatch(PointerHoverChanged(true));
        }
    });
    pump_for_ms(600);
    super::APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            app.dispatch(PointerHoverChanged(false));
        }
    });
    wait_until_settled(3_000)?;

    // 3. Rapid hover reversals -> settle to idle.
    for hover in [true, false, true, false, true, false] {
        super::APP.with(|slot| {
            if let Some(app) = slot.borrow_mut().as_mut() {
                app.dispatch(PointerHoverChanged(hover));
            }
        });
        pump_for_ms(45);
    }
    wait_until_settled(3_000)?;

    // 4. Observe actual native WM_TIMER messages for `observe_secs` seconds.
    let m_before = metrics::snapshot();
    pump_for_ms(observe_secs.saturating_mul(1_000));
    let m_after = metrics::snapshot();

    let idle_deliveries = m_after
        .native_timer_deliveries
        .saturating_sub(m_before.native_timer_deliveries);
    let idle_empty = m_after
        .empty_timer_deliveries
        .saturating_sub(m_before.empty_timer_deliveries);
    let idle_renders = m_after
        .actual_renders
        .saturating_sub(m_before.actual_renders);
    let idle_presents = m_after.present_calls.saturating_sub(m_before.present_calls);

    if idle_deliveries != 0 || idle_empty != 0 || idle_renders != 0 || idle_presents != 0 {
        return Err(format!(
            "recurring native timer activity detected during {observe_secs}s idle: deliveries={idle_deliveries}, empty={idle_empty}, renders={idle_renders}, presents={idle_presents}"
        ));
    }

    // 5. Verify legitimate background deadline (study timer) arms native timer and disarms on reset.
    super::APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            app.dispatch(TimerSetMinutes(1));
            app.dispatch(TimerToggle);
        }
    });
    let bg_armed = super::APP.with(|slot| {
        let g = slot.borrow();
        g.as_ref()
            .is_some_and(|app| app.native_timer.is_armed() && app.scheduler.pending_count() >= 1)
    });
    if !bg_armed {
        return Err("background study timer failed to arm native Win32 timer".into());
    }
    super::APP.with(|slot| {
        if let Some(app) = slot.borrow_mut().as_mut() {
            app.dispatch(TimerReset);
        }
    });
    wait_until_settled(2_000)?;

    let m_final = metrics::snapshot();
    println!(
        "idle_timer_test=PASS observe_secs={observe_secs} idle_deliveries={idle_deliveries} idle_empty={idle_empty} idle_renders={idle_renders} idle_presents={idle_presents} total_arms={} total_cancels={} total_deliveries={} total_empty={}",
        m_final.native_timer_arms,
        m_final.native_timer_cancels,
        m_final.native_timer_deliveries,
        m_final.empty_timer_deliveries,
    );
    Ok(())
}

fn fixture(id: u8, t: u64) -> super::StateMachine {
    let mut sm = super::StateMachine::new(super::AppState {
        grid_modes: super::PRODUCTION_WIDGETS.modes().collect(),
        ..Default::default()
    });
    for ev in [
        SetReducedMotion(false),
        SetLanguage(Language::En),
        SetScale(PanelScale::Standard),
        SetShape(if id == 3 {
            OverlayShape::Capsule
        } else {
            OverlayShape::Notch
        }),
        SelectMode(PanelMode::Music),
    ] {
        sm.handle_event(&ev, t);
    }
    if matches!(id, 2 | 4..=13) {
        sm.handle_event(&ToggleSimulatedMedia, t);
    }
    if sm.state().config.lyrics_enabled != (id == 6) {
        sm.handle_event(&ToggleLyricsClicked, t);
    }
    if matches!(id, 2 | 5..=9 | 12 | 13) {
        sm.handle_event(&PointerHoverChanged(true), t);
    }
    if id == 13 {
        for ev in [
            SelectMode(PanelMode::Focus),
            TimeSelectStopwatch(true),
            StopwatchToggle,
        ] {
            sm.handle_event(&ev, t);
        }
    }
    if id == 14 {
        sm.handle_event(&TimerSetMinutes(1), t);
        sm.handle_event(&TimerToggle, t);
    }
    sm
}
#[test]
fn lyrics_fixture_resets_after_grid() {
    for id in [13, 5, 6, 5] {
        let sm = fixture(id, 100);
        assert_eq!(sm.state().config.lyrics_enabled, id == 6);
        assert!(!sm.state().mode_grid_open);
        assert_eq!(sm.state().stopwatch.running, id == 13);
    }
}

#[derive(Clone, Copy)]
struct TransitionCheck {
    ready: bool,
    outcome: bool,
    interrupted: bool,
    intermediate_event: bool,
    settled: bool,
    required: bool,
    frames_submitted: u32,
    post_interrupt_submissions: u32,
    target_geom_changed: bool,
    moved: bool,
    intermediate_submit: bool,
    motion_target_w: f32,
    motion_target_h: f32,
    expected_w: f32,
    expected_h: f32,
    expected_outcome: crate::render::RenderedOutcome,
    submitted_outcome: Option<crate::render::RenderedOutcome>,
}

fn validate_transition_submission(c: TransitionCheck) -> bool {
    let outcome_ok = if c.frames_submitted > 0 {
        match c.submitted_outcome {
            Some(o) => {
                let (sx, sy, sw, sh) = o.body_dip;
                let (ex, ey, ew, eh) = c.expected_outcome.body_dip;
                (sx - ex).abs() <= 1.0
                    && (sy - ey).abs() <= 1.0
                    && (sw - ew).abs() <= 1.0
                    && (sh - eh).abs() <= 1.0
                    && o.visual_state == c.expected_outcome.visual_state
                    && o.active_tab == c.expected_outcome.active_tab
                    && o.lyrics_open == c.expected_outcome.lyrics_open
                    && o.mode_grid_open == c.expected_outcome.mode_grid_open
                    && o.position_sec == c.expected_outcome.position_sec
                    && o.cover_hash == c.expected_outcome.cover_hash
                    && o.title_hash == c.expected_outcome.title_hash
                    && o.layer_count > 0
            }
            None => false,
        }
    } else {
        true
    };
    c.ready
        && c.outcome
        && (!c.interrupted || (c.intermediate_event && c.post_interrupt_submissions > 0))
        && c.settled
        && (!c.required || c.frames_submitted > 0)
        && (!c.target_geom_changed || (c.moved && c.intermediate_submit))
        && (c.motion_target_w - c.expected_w).abs() < 0.01
        && (c.motion_target_h - c.expected_h).abs() < 0.01
        && outcome_ok
}

#[test]
fn motion_validation_rejects_missing_post_interrupt_submission_and_stale_outcome() {
    let expected = crate::render::RenderedOutcome {
        body_dip: (10.0, 0.0, 360.0, 180.0),
        visual_state: 2,
        active_tab: 0,
        lyrics_open: false,
        mode_grid_open: false,
        position_sec: 73,
        cover_hash: 0x1000_0001,
        title_hash: crate::render::outcome_hash_str("Demo Track"),
        layer_count: 12,
    };
    let base = TransitionCheck {
        ready: true,
        outcome: true,
        interrupted: true,
        intermediate_event: true,
        settled: true,
        required: true,
        frames_submitted: 5,
        post_interrupt_submissions: 2,
        target_geom_changed: true,
        moved: true,
        intermediate_submit: true,
        motion_target_w: 360.0,
        motion_target_h: 180.0,
        expected_w: 360.0,
        expected_h: 180.0,
        expected_outcome: expected,
        submitted_outcome: Some(expected),
    };
    assert!(validate_transition_submission(base));

    // Negative: renderer stopped submitting after interruption (e.g. M10/M11 bug).
    assert!(!validate_transition_submission(TransitionCheck {
        post_interrupt_submissions: 0,
        ..base
    }));

    // Negative: renderer reported stale final geometry that disagrees with target by > 1 DIP.
    assert!(!validate_transition_submission(TransitionCheck {
        submitted_outcome: Some(crate::render::RenderedOutcome {
            body_dip: (10.0, 0.0, 220.0, 44.0),
            ..expected
        }),
        ..base
    }));

    // Negative: shell geometry matched, but content did not update after M09 mode-grid close.
    assert!(!validate_transition_submission(TransitionCheck {
        submitted_outcome: Some(crate::render::RenderedOutcome {
            mode_grid_open: true,
            ..expected
        }),
        ..base
    }));

    // Negative: shell geometry matched, but M11 playback tick was not rendered.
    assert!(!validate_transition_submission(TransitionCheck {
        submitted_outcome: Some(crate::render::RenderedOutcome {
            position_sec: 72,
            ..expected
        }),
        ..base
    }));

    // Negative: shell geometry matched, but M12 cover replacement was not uploaded.
    assert!(!validate_transition_submission(TransitionCheck {
        submitted_outcome: Some(crate::render::RenderedOutcome {
            cover_hash: 0,
            ..expected
        }),
        ..base
    }));

    // Negative: shell geometry submitted with zero rendered content layers.
    assert!(!validate_transition_submission(TransitionCheck {
        submitted_outcome: Some(crate::render::RenderedOutcome {
            layer_count: 0,
            ..expected
        }),
        ..base
    }));

    // Non-visual scenarios (M14, M16) remain valid with zero submissions.
    assert!(validate_transition_submission(TransitionCheck {
        ready: true,
        outcome: true,
        interrupted: false,
        intermediate_event: false,
        settled: true,
        required: false,
        frames_submitted: 0,
        post_interrupt_submissions: 0,
        target_geom_changed: false,
        moved: false,
        intermediate_submit: false,
        motion_target_w: 196.0,
        motion_target_h: 36.0,
        expected_w: 196.0,
        expected_h: 36.0,
        expected_outcome: crate::render::RenderedOutcome {
            body_dip: (20.0, 0.0, 196.0, 36.0),
            ..expected
        },
        submitted_outcome: None,
    }));
}

/// Repeatable high-resolution QPC motion benchmark suite (`--motion-benchmark`)
/// covering all 16 required Sprint R02 scenarios (M01-M16).
pub(super) fn run_motion_benchmark(
    app: &mut App,
    runs: u32,
    warmup_secs: u64,
    out_dir: &Path,
) -> Result<(), String> {
    use std::time::{Duration, Instant};

    use crate::core::model::VisualState;
    use crate::runtime::frame_timing::{
        query_display_timing, query_dwm_cframe_displayed, set_enabled, FrameTimingRecorder,
        FrameTimingSample, TransitionLatencySample,
    };

    fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;
    set_enabled(true);
    metrics::set_enabled(true);
    metrics::reset();

    let display = query_display_timing(&app.monitor.device_name, app.monitor.dpi_scale);
    let step_ms_f = display.period_ms.clamp(4.0, 20.0);
    let step_ms = step_ms_f.round().max(1.0) as u64;
    let long_frame_us = (display.period_ms * 1.5 * 1000.0) as u64;
    let budget_us = (display.period_ms * 1000.0) as u64;

    // Optional warmup to stabilize caches and CPU frequency scaling.
    let warmup_end = Instant::now() + Duration::from_secs(warmup_secs.min(10));
    let pump_msgs = || {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };

    let pacing = std::env::var("GOGO_BENCH_PACING").unwrap_or_default();
    let mut sim_now = now();
    app.sm.handle_event(&SetReducedMotion(false), sim_now);
    app.sm
        .handle_event(&SetScale(PanelScale::Standard), sim_now);
    app.sm.handle_event(&SetLanguage(Language::En), sim_now);
    while Instant::now() < warmup_end {
        app.sm.handle_event(&ToggleSimulatedMedia, sim_now);
        app.sm.handle_event(&PointerHoverChanged(true), sim_now);
        snap_immediate(app);
        app.sm.handle_event(&PointerHoverChanged(false), sim_now);
        app.sm
            .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
        snap_immediate(app);
        sim_now += 250;
    }

    app.overlay.reset_compositor_stats();
    let mut recorder =
        FrameTimingRecorder::with_capacity((runs as usize) * 16 * 32, (runs as usize) * 16);
    let bench_start = Instant::now();

    // Helper that triggers a transition event and steps the motion model at the
    // active monitor's refresh period while timing real geometry + snapshot +
    // backend update. No display cadence is inferred from synthetic steps.
    type BenchHook<'a> = &'a mut dyn FnMut(&mut App, u64);
    let mut stages =
        String::from("scenario,run,starts,creates,shell_us,content_us,anim_us,draw_us,region_us\n");
    let mut run_transition =
        |app: &mut App,
         scenario: &str,
         run_idx: u32,
         sim_now: &mut u64,
         trigger: BenchHook<'_>,
         mid_event: Option<(u32, BenchHook<'_>)>| {
            let id = scenario[1..3].parse::<u8>().unwrap();
            if pacing == "settled" {
                for _ in 0..45 {
                    crate::render::pump_capture();
                    std::thread::sleep(std::time::Duration::from_millis(6));
                }
            }
            if !pacing.is_empty() {
                pump_msgs();
            }
            let t = *sim_now;
            app.sm = fixture(id, t);
            snap_at(app, t);
            let baseline = app.overlay.compositor_stats();
            let start = app.geometry();
            let initial = app.sm.state();
            let ready = start.shape
                == if id == 3 {
                    OverlayShape::Capsule
                } else {
                    OverlayShape::Notch
                }
                && initial.sessions.is_empty()
                && initial.selected_session_id.is_none()
                && initial.media.as_ref().is_none_or(|m| {
                    m.simulated && m.playing && m.position_sec == 72 && m.cover_hash == 0
                })
                && app.motion.is_settled(t)
                && !initial.effective_reduced_motion()
                && !initial.mode_grid_open
                && !initial.panel_pinned
                && initial.config.lyrics_enabled == (id == 6)
                && initial.panel_open == matches!(id, 2 | 5..=9 | 12 | 13)
                && initial.media.is_some() == matches!(id, 2 | 4..=13)
                && initial.active_mode
                    == if id == 13 {
                        PanelMode::Focus
                    } else {
                        PanelMode::Music
                    }
                && initial.timer.running == (id == 14)
                && initial.stopwatch.running == (id == 13);
            let input_t = Instant::now();
            let prev_state = app.sm.state().visual_state;
            let prior = app.sm.state().into();
            trigger(app, *sim_now);
            let mut cue =
                crate::core::motion::Motion::default().select(prior, app.sm.state().into());
            app.motion.set_motion(cue);
            let dispatch_us = input_t.elapsed().as_micros() as u64;

            let g_target = app.geometry();
            let expanded = g_target.state == VisualState::Expanded;
            app.motion.retarget(
                &g_target.metrics,
                g_target.shape,
                g_target.visible,
                expanded && prev_state != g_target.state,
                !expanded && prev_state != g_target.state,
                false,
                app.sm.state().effective_reduced_motion(),
                *sim_now,
            );
            let target_us = input_t.elapsed().as_micros() as u64;

            let mut first_geom_us = 0u64;
            let mut first_submit_us = None;
            let mut moved = false;
            let mut intermediate_submit = false;
            let mut interrupted = false;
            let mut intermediate_event = false;
            let mut frames_submitted = 0u32;
            let mut pre_interrupt_submissions = 0u32;
            let mut post_interrupt_submissions = 0u32;
            let mut overruns = 0u32;
            let mut long_frames = 0u32;
            let mut prev_frame_t: Option<Instant> = None;
            let start_sim = *sim_now;
            let mut mid = mid_event;
            let mut content_dirty = true;

            for frame_idx in 0..(1500 / step_ms + 2) as u32 {
                if matches!(pacing.as_str(), "paced" | "settled") {
                    let deadline = input_t + std::time::Duration::from_millis(*sim_now - start_sim);
                    while Instant::now() < deadline {
                        crate::render::pump_capture();
                    }
                }
                if !pacing.is_empty() {
                    pump_msgs();
                }
                if let Some((at_frame, ref mut cb)) = mid {
                    if frame_idx == at_frame {
                        intermediate_event = match id {
                            9 => app.sm.state().mode_grid_open,
                            10 | 11 => app.sm.state().panel_open,
                            _ => false,
                        };
                        let prev_s = app.sm.state().visual_state;
                        let prior = app.sm.state().into();
                        cb(app, *sim_now);
                        cue = cue.select(prior, app.sm.state().into());
                        app.motion.set_motion(cue);
                        interrupted = true;
                        content_dirty = true;
                        let g2 = app.geometry();
                        let exp2 = g2.state == VisualState::Expanded;
                        app.motion.retarget(
                            &g2.metrics,
                            g2.shape,
                            g2.visible,
                            exp2 && prev_s != g2.state,
                            !exp2 && prev_s != g2.state,
                            false,
                            app.sm.state().effective_reduced_motion(),
                            *sim_now,
                        );
                    }
                }

                let frame_start = Instant::now();
                let frame_interval_us = prev_frame_t
                    .map(|p| frame_start.duration_since(p).as_micros() as u64)
                    .unwrap_or(0);
                prev_frame_t = Some(frame_start);

                let geom_t0 = Instant::now();
                let g = app.geometry();
                let moving = !app.motion.is_settled(*sim_now);
                let live_buf = moving.then(|| app.motion.live_contour_geometry(&g, *sim_now));
                let live = live_buf.as_ref().unwrap_or(&g);
                moved |= moving && live.local_body != start.local_body;
                let geometry_us = geom_t0.elapsed().as_micros() as u64;
                if frame_idx == 0 {
                    first_geom_us = input_t.elapsed().as_micros() as u64;
                }

                let used_fast_morph = false;
                let (snapshot_us, apply_us, r) = if !content_dirty {
                    (0u64, 0u64, crate::render::RenderStepTiming::default())
                } else {
                    let snap_t0 = Instant::now();
                    let ui = widgets::snapshot_with_target(app.sm.state(), &g, &g, *sim_now);
                    let snap_us = snap_t0.elapsed().as_micros() as u64;
                    let apply_t0 = Instant::now();
                    app.overlay.apply(&ui);
                    content_dirty = false;
                    let a_us = apply_t0.elapsed().as_micros() as u64;
                    (snap_us, a_us, app.overlay.render_now_timed())
                };
                if r.presented {
                    intermediate_submit = true;
                    first_submit_us.get_or_insert_with(|| input_t.elapsed().as_micros() as u64);
                    frames_submitted += 1;
                    if interrupted {
                        post_interrupt_submissions += 1;
                    } else {
                        pre_interrupt_submissions += 1;
                    }
                }

                let total_cpu_us =
                    geometry_us + snapshot_us + apply_us + r.raster_us + r.present_us;
                if total_cpu_us > budget_us {
                    overruns += 1;
                }
                if total_cpu_us > long_frame_us {
                    long_frames += 1;
                }

                recorder.push_frame(FrameTimingSample {
                    scenario: scenario.to_string(),
                    run_idx,
                    frame_idx,
                    ts_us: bench_start.elapsed().as_micros() as u64,
                    frame_interval_us,
                    geometry_us,
                    snapshot_us,
                    apply_us,
                    raster_us: r.raster_us,
                    present_us: r.present_us,
                    total_cpu_us,
                    rendered: r.rendered,
                    presented: r.presented,
                    fast_path_morph: used_fast_morph,
                    dwm_cframe_displayed: query_dwm_cframe_displayed(),
                });

                if !moving && frame_idx > 0 && (mid.is_none() || interrupted) {
                    break;
                }
                *sim_now += step_ms;
            }

            let end = app.sm.state();
            let required = id < 14 || id == 15;
            let outcome = match id {
                1 | 3 => end.panel_open && end.media.is_some(),
                11 => {
                    interrupted
                        && end.panel_open
                        && end.media.as_ref().is_some_and(|m| m.position_sec > 72)
                }
                2 => !end.panel_open,
                4 => {
                    end.config.lyrics_enabled && g_target.local_body.width != start.local_body.width
                }
                5 => {
                    end.lyrics_panel_open() && g_target.local_body.height > start.local_body.height
                }
                6 => {
                    !end.config.lyrics_enabled
                        && g_target.local_body.height < start.local_body.height
                }
                7 => end.mode_grid_open,
                8 => end.active_mode == PanelMode::Focus,
                9 => interrupted && !end.mode_grid_open,
                10 => interrupted && !end.panel_open,
                12 => end
                    .media
                    .as_ref()
                    .is_some_and(|m| m.cover_hash == 0x1000_0000 + run_idx as u64),
                13 => end.mode_grid_open && end.stopwatch.running,
                14 => end.timer.finished && !end.timer.running,
                15 => end.hud.is_some(),
                16 => end.visual_state == VisualState::Idle && frames_submitted == 0,
                _ => false,
            };
            let final_g = app.geometry();
            let final_ui =
                widgets::snapshot_with_target(app.sm.state(), &final_g, &final_g, *sim_now);
            let expected_outcome = crate::render::RenderedOutcome {
                body_dip: (
                    final_g.local_body.x,
                    final_g.local_body.y,
                    final_g.local_body.width,
                    final_g.local_body.height,
                ),
                visual_state: final_ui.visual_state,
                active_tab: final_ui.active_tab,
                lyrics_open: final_ui.is_music_lyrics_open(),
                mode_grid_open: final_ui.mode_grid_open,
                position_sec: final_ui.position_sec,
                cover_hash: final_ui
                    .cover
                    .as_ref()
                    .filter(|c| c.is_valid())
                    .map(|c| c.hash)
                    .unwrap_or(0),
                title_hash: crate::render::outcome_hash_str(&final_ui.title),
                layer_count: 1,
            };
            let submitted_outcome = app.overlay.last_rendered_outcome();
            let valid = validate_transition_submission(TransitionCheck {
                ready,
                outcome,
                interrupted,
                intermediate_event,
                settled: app.motion.is_settled(*sim_now),
                required,
                frames_submitted,
                post_interrupt_submissions,
                target_geom_changed: g_target.local_body != start.local_body,
                moved,
                intermediate_submit,
                motion_target_w: app.motion.target_width(),
                motion_target_h: app.motion.target_height(),
                expected_w: final_g.metrics.width,
                expected_h: final_g.metrics.height,
                expected_outcome,
                submitted_outcome,
            });
            if !valid {
                eprintln!(
                    "{scenario} ready={ready} outcome={outcome} moved={moved} pre={pre_interrupt_submissions} post={post_interrupt_submissions} total={frames_submitted} submitted_outcome={submitted_outcome:?} expected_outcome={expected_outcome:?}"
                );
            }
            if let Some((before, after)) = baseline.zip(app.overlay.compositor_stats()) {
                let d = after.delta_since(before);
                stages.push_str(&format!(
                    "{scenario},{run_idx},{},{},{},{},{},{},{}\n",
                    d.animation_starts,
                    d.animation_creations,
                    d.stage_shell_us,
                    d.stage_content_sync_us,
                    d.stage_anim_submit_us,
                    d.stage_d2d_draw_us,
                    d.stage_region_us
                ));
            }
            recorder.push_transition(TransitionLatencySample {
                valid,
                required,
                interrupted,
                scenario: scenario.to_string(),
                run_idx,
                input_to_dispatch_us: dispatch_us,
                input_to_target_us: target_us,
                input_to_first_geometry_us: first_geom_us,
                input_to_first_submit_us: first_submit_us,
                animation_duration_ms: (*sim_now - start_sim) as f64,
                frames_submitted,
                cpu_budget_overruns: overruns,
                long_frames,
                settled: app.motion.is_settled(*sim_now),
            });
        };

    // Execute all 16 scenarios (M01-M16) for `runs` iterations each.
    for run_idx in 0..runs {
        // M01: Idle notch -> Expanded Music
        run_transition(
            app,
            "M01_idle_notch_to_expanded_music",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleSimulatedMedia, t);
                a.sm.handle_event(&PointerHoverChanged(true), t);
            },
            None,
        );

        // M02: Expanded Music -> Compact
        run_transition(
            app,
            "M02_expanded_music_to_compact",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&PointerHoverChanged(false), t);
                a.sm.tick(t + crate::core::state_machine::HOVER_CLOSE_MS);
            },
            None,
        );

        // M03: Idle capsule -> Expanded Music
        run_transition(
            app,
            "M03_idle_capsule_to_expanded_music",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleSimulatedMedia, t);
                a.sm.handle_event(&PointerHoverChanged(true), t);
            },
            None,
        );

        // M04: Compact width adjustment (toggle lyrics in compact mode)
        run_transition(
            app,
            "M04_compact_width_adjustment",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleLyricsClicked, t);
            },
            None,
        );

        // M05: Music -> Lyrics (expanded)
        run_transition(
            app,
            "M05_music_to_lyrics",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleLyricsClicked, t);
            },
            None,
        );

        // M06: Lyrics -> Music
        run_transition(
            app,
            "M06_lyrics_to_music",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleLyricsClicked, t);
            },
            None,
        );

        // M07: Music -> Picker
        run_transition(
            app,
            "M07_music_to_picker",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleModeGrid, t);
            },
            None,
        );

        // M08: Music -> Focus
        run_transition(
            app,
            "M08_music_to_focus",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&SelectMode(PanelMode::Focus), t);
            },
            None,
        );

        // M09: Mode Grid open & close
        run_transition(
            app,
            "M09_mode_grid_open_close",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleModeGrid, t);
            },
            Some((4, &mut |a, t| {
                a.sm.handle_event(&ToggleModeGrid, t);
            })),
        );

        // M10: Rapid hover reversals
        run_transition(
            app,
            "M10_rapid_hover_reversals",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&PointerHoverChanged(true), t);
            },
            Some((3, &mut |a, t| {
                a.sm.handle_event(&PointerHoverChanged(false), t);
                a.sm.tick(t + crate::core::state_machine::HOVER_CLOSE_MS);
            })),
        );

        // M11: Playback update during animation
        run_transition(
            app,
            "M11_playback_update_during_animation",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&PointerHoverChanged(true), t);
            },
            Some((4, &mut |a, t| {
                a.sm.handle_event(&PlaybackTick1s, t + 1000);
            })),
        );

        // M12: Album cover replacement
        let hash_val = 0x1000_0000_u64 + run_idx as u64;
        run_transition(
            app,
            "M12_album_cover_replacement",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                if let Some(mut tr) = a.sm.state().playlist.first().cloned() {
                    let c = ((run_idx * 37) % 255) as u8;
                    tr.cover_w = 64;
                    tr.cover_h = 64;
                    tr.cover_hash = hash_val;
                    tr.cover_rgba = [c, 120, 210, 255].repeat(64 * 64).into();
                    a.sm.handle_event(
                        &RealMediaUpdated {
                            media: Some(tr),
                            sessions: Vec::new(),
                        },
                        t,
                    );
                }
            },
            None,
        );

        // M13: Stopwatch running behind Mode Grid (verify 0 visual redraws once settled)
        run_transition(
            app,
            "M13_stopwatch_behind_mode_grid",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(&ToggleModeGrid, t);
            },
            None,
        );

        // M14: Background timer completion
        run_transition(
            app,
            "M14_background_timer_completion",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.tick(t + 65_000);
            },
            None,
        );

        // M15: Volume HUD interruption
        run_transition(
            app,
            "M15_volume_hud_interruption",
            run_idx,
            &mut sim_now,
            &mut |a, t| {
                a.sm.handle_event(
                    &RealDeviceUpdated {
                        device: DeviceStatus {
                            audio_available: true,
                            volume_pct: ((run_idx * 7 + 30) % 100) as i32,
                            muted: false,
                            output_name: "Speakers (Realtek)".into(),
                            ..DeviceStatus::default()
                        },
                        suppress_hud: false,
                    },
                    t,
                );
            },
            None,
        );

        // M16: Idle after repeated animation cycles
        run_transition(
            app,
            "M16_idle_after_repeated_cycles",
            run_idx,
            &mut sim_now,
            &mut |_a, _t| {},
            None,
        );
    }

    if let Some(cs) = app.overlay.compositor_stats() {
        let cs_json = format!(
            "{{\n  \"app_render_calls\": {},\n  \"d2d_begin_draw_calls\": {},\n  \"d2d_end_draw_calls\": {},\n  \"shell_raster_ops\": {},\n  \"surface_creations\": {},\n  \"surface_reuses\": {},\n  \"surface_uploads\": {},\n  \"geometry_recreations\": {},\n  \"set_window_rgn_calls\": {},\n  \"set_window_pos_calls\": {},\n  \"animation_creations\": {},\n  \"animation_starts\": {},\n  \"property_updates\": {},\n  \"layer_sync_calls\": {},\n  \"rebuilds\": {},\n  \"brush_cache_hits\": {},\n  \"brush_cache_creations\": {},\n  \"surface_cache_hits\": {},\n  \"surface_cache_misses\": {},\n  \"layer_pool_reuses\": {},\n  \"layer_creations\": {},\n  \"deferred_region_shrinks\": {},\n  \"region_clip_prevented\": {},\n  \"reversal_retargets\": {},\n  \"stage_scene_build_us\": {},\n  \"stage_shell_us\": {},\n  \"stage_region_us\": {},\n  \"stage_content_sync_us\": {},\n  \"stage_d2d_draw_us\": {},\n  \"stage_anim_submit_us\": {}\n}}\n",
            cs.app_render_calls,
            cs.d2d_begin_draw_calls,
            cs.d2d_end_draw_calls,
            cs.shell_raster_ops,
            cs.surface_creations,
            cs.surface_reuses,
            cs.surface_uploads,
            cs.geometry_recreations,
            cs.set_window_rgn_calls,
            cs.set_window_pos_calls,
            cs.animation_creations,cs.animation_starts,
            cs.property_updates,
            cs.layer_sync_calls,
            cs.rebuilds,
            cs.brush_cache_hits,
            cs.brush_cache_creations,
            cs.surface_cache_hits,
            cs.surface_cache_misses,
            cs.layer_pool_reuses,
            cs.layer_creations,
            cs.deferred_region_shrinks,
            cs.region_clip_prevented,
            cs.reversal_retargets,
            cs.stage_scene_build_us,
            cs.stage_shell_us,
            cs.stage_region_us,
            cs.stage_content_sync_us,
            cs.stage_d2d_draw_us,
            cs.stage_anim_submit_us,
        );
        fs::write(out_dir.join("compositor_stats.json"), cs_json).map_err(|e| e.to_string())?;
    }
    fs::write(out_dir.join("stages.csv"), stages).map_err(|e| e.to_string())?;
    let report = recorder.build_report(display, runs, warmup_secs);
    recorder.write_reports(&report, out_dir)?;

    // Capture representative intermediate animation frames outside timed runs.
    capture_intermediate_morph_frames(app, &out_dir.join("intermediate"), sim_now)?;

    set_enabled(false);
    if report.invalid > 0 {
        return Err(format!("{} invalid transitions", report.invalid));
    }
    Ok(())
}

fn capture_intermediate_morph_frames(
    app: &mut App,
    dir: &Path,
    mut sim_now: u64,
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create_dir_all intermediate failed: {e}"))?;
    app.sm.handle_event(&SetReducedMotion(false), sim_now);
    app.sm.handle_event(&SetShape(OverlayShape::Notch), sim_now);
    app.sm.handle_event(&ToggleSimulatedMedia, sim_now);
    if app.sm.state().media.is_none() {
        app.sm.handle_event(&ToggleSimulatedMedia, sim_now);
    }
    app.sm.handle_event(&PointerHoverChanged(false), sim_now);
    app.sm
        .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
    sim_now += 250;
    snap_immediate(app);

    let render_at = |app: &mut App, t: u64, name: &str| -> Result<(), String> {
        let g = app.geometry();
        let live = app.motion.live_contour_geometry(&g, t);
        let ui = widgets::snapshot_with_target(app.sm.state(), &g, &live, t);
        app.overlay.apply(&ui);
        let _ = app.overlay.render_now();
        eprintln!(
            "{name} body={}x{} shoulder={} dpi={} center={} play=({}, {})",
            g.metrics.width,
            g.metrics.height,
            g.metrics.shoulder,
            g.dpi_scale,
            g.local_body.center_x(),
            g.play_hit.center_x() - g.local_body.x,
            g.play_hit.center_y() - g.local_body.y
        );
        save_overlay_png(&app.overlay, &live, &dir.join(format!("{name}.png")))
    };

    // Expand Notch -> Expanded Music at ~25%, ~50%, ~75% of ~320ms duration
    app.sm.handle_event(&PointerHoverChanged(true), sim_now);
    let g_exp = app.geometry();
    app.motion.retarget(
        &g_exp.metrics,
        g_exp.shape,
        g_exp.visible,
        true,
        false,
        false,
        false,
        sim_now,
    );
    render_at(app, sim_now + 80, "expand_25")?;
    render_at(app, sim_now + 160, "expand_50")?;
    render_at(app, sim_now + 240, "expand_75")?;
    sim_now += 500;
    snap_immediate(app);

    // Collapse Expanded Music -> Compact Music at ~25%, ~50%, ~75%
    app.sm.handle_event(&PointerHoverChanged(false), sim_now);
    app.sm
        .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
    sim_now += 100;
    let g_col = app.geometry();
    app.motion.retarget(
        &g_col.metrics,
        g_col.shape,
        g_col.visible,
        false,
        true,
        false,
        false,
        sim_now,
    );
    render_at(app, sim_now + 60, "collapse_25")?;
    render_at(app, sim_now + 120, "collapse_50")?;
    render_at(app, sim_now + 180, "collapse_75")?;
    sim_now += 500;
    snap_immediate(app);

    // Mid-flight hover reversal (expand for 80ms, then reverse to collapse)
    app.sm.handle_event(&PointerHoverChanged(true), sim_now);
    let g_rev1 = app.geometry();
    app.motion.retarget(
        &g_rev1.metrics,
        g_rev1.shape,
        g_rev1.visible,
        true,
        false,
        false,
        false,
        sim_now,
    );
    sim_now += 80;
    app.sm.handle_event(&PointerHoverChanged(false), sim_now);
    app.sm
        .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
    let g_rev2 = app.geometry();
    app.motion.retarget(
        &g_rev2.metrics,
        g_rev2.shape,
        g_rev2.visible,
        false,
        true,
        false,
        false,
        sim_now,
    );
    render_at(app, sim_now + 45, "reversal_mid")?;
    for (id, event, name) in [
        (5, ToggleLyricsClicked, "music_lyrics"),
        (7, ToggleModeGrid, "music_picker"),
        (8, SelectMode(PanelMode::Focus), "music_focus"),
        (4, ToggleLyricsClicked, "compact_width"),
    ] {
        sim_now += 1000;
        app.sm = fixture(id, sim_now);
        snap_at(app, sim_now);
        app.sm.handle_event(&event, sim_now);
        let g = app.geometry();
        app.motion.retarget(
            &g.metrics, g.shape, g.visible, false, false, false, false, sim_now,
        );
        render_at(app, sim_now + 60, name)?;
    }

    Ok(())
}

/// Real-time fixture with normal deadlines, no production services or settings writes.
pub(super) fn observe(mut app: App, name: &str) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let id = match name {
        "idle" => 1,
        "compact" => 4,
        "expanded" => 5,
        "lyrics" => 6,
        "grid" => 13,
        "stopwatch" => 13,
        _ => return Err("Unknown dwell scenario".into()),
    };
    let t = now();
    app.sm = fixture(id, t);
    if name == "grid" {
        app.sm.handle_event(&ToggleModeGrid, t);
    }
    if name == "stopwatch" {
        app.sm.handle_event(&PointerHoverChanged(false), t);
        app.sm.tick(t + crate::core::state_machine::HOVER_CLOSE_MS);
    }
    if app.sm.state().panel_open {
        app.sm.handle_event(&TogglePinClicked, t);
    }
    app.disarm_native_timer();
    app.precise_wait = true;
    snap_at(&mut app, t);
    app.overlay.show_overlay();
    app.schedule();
    let timer =
        crate::platform::display::WakeTimer::new().ok_or("High-resolution timer unavailable")?;
    let hwnd = app.hwnd;
    super::APP.with(|a| a.replace(Some(app)));
    metrics::set_enabled(true);
    metrics::reset();
    let mut msg = MSG::default();
    let end = now() + 60000;
    println!("ready_ms={}", now() - t);
    while now() < end {
        // SAFETY: drain thread messages with no active App borrow.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return Err("observation interrupted".into());
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let next = super::APP
            .with(|a| a.borrow().as_ref().unwrap().scheduler.next_deadline_ms())
            .unwrap_or(end)
            .min(end);
        if next <= now() {
            if next < end {
                super::message(
                    hwnd,
                    WM_TIMER,
                    super::WPARAM(super::SCHEDULER_TIMER),
                    super::LPARAM(0),
                );
            }
        } else {
            timer
                .wait(Some(next.saturating_sub(now()).max(1)))
                .map_err(|e| e.to_string())?;
        }
    }
    let m = metrics::snapshot();
    let mem = crate::platform::win_util::query_process_memory_metrics();
    println!("scenario={name} renders={} submissions={} wakes={} workers={} working={} private_ws={} commit={}",m.actual_renders,m.present_calls,m.scheduler_wakeups,m.worker_wakeups,mem.working_set_bytes,mem.private_working_set_bytes,mem.private_commit_bytes);
    Ok(())
}

/// Short wall-clock recording of the native visual tree. No settings, user
/// media, screen capture or frame readbacks in the measured benchmark.
pub(super) fn record(app: &mut App, path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    let t = now();
    app.sm = fixture(4, t);
    snap_at(app, t);
    let recorder = app.overlay.recorder().map_err(|e| e.to_string())?;
    let mut frames = vec![];
    let mut timings = String::from("event,elapsed_us,dispatch_draw_us\n");
    let sweep = std::env::var_os("GOGO_REVERSALS").is_some();
    let mut events = if sweep {
        [24, 60, 120, 180, 216]
            .into_iter()
            .enumerate()
            .flat_map(|(i, ms)| {
                let at = 300 + i as u64 * 580;
                [
                    (at, PointerHoverChanged(true)),
                    (at + ms, PointerHoverChanged(false)),
                ]
            })
            .collect::<Vec<_>>()
    } else {
        vec![
            (250, PointerHoverChanged(true)),
            (750, ToggleLyricsClicked),
            (1200, ToggleLyricsClicked),
            (1550, PointerHoverChanged(false)),
            (1860, TickTimers),
            (1980, PointerHoverChanged(true)),
            (2050, PointerHoverChanged(false)),
            (2360, TickTimers),
        ]
    }
    .into_iter()
    .peekable();
    let clock = std::time::Instant::now();
    let start = now();
    let length = if sweep { 3250 } else { 2600 };
    let mut bytes = 0;
    while now() - start < length {
        crate::render::pump_capture();
        let elapsed = now() - start;
        while events.peek().is_some_and(|(at, _)| *at <= elapsed) {
            let event = events.next().unwrap().1;
            let label = format!("{event:?}");
            let input = clock.elapsed().as_micros();
            if sweep && matches!(event, PointerHoverChanged(false)) {
                // Force a target reversal at the requested fraction independently of hover grace.
                app.sm = fixture(4, now());
                snap_immediate(app);
            } else {
                app.dispatch(event);
            }
            let end = clock.elapsed().as_micros();
            timings.push_str(&format!("{label},{input},{}\n", end - input));
        }
        if let Some((w, h, pixels)) = recorder.next().map_err(|e| e.to_string())? {
            let capacity = (128 * 1024 * 1024 / pixels.len().max(1)) as u64;
            let spacing = length.div_ceil(capacity.saturating_sub(1).max(1)).max(5);
            if frames
                .last()
                .is_none_or(|(t, _, _, _)| elapsed >= t + spacing)
            {
                bytes += pixels.len();
                if bytes > 128 * 1024 * 1024 {
                    return Err("Recording exceeds 128 MiB".into());
                }
                frames.push((clock.elapsed().as_millis() as u64, w, h, pixels));
            }
        }
    }
    drop(recorder);
    app.overlay.hide_overlay();
    if frames.len() < 5 {
        return Err("Insufficient window frames".into());
    }
    fs::write(path.join("events.csv"), timings).map_err(|e| e.to_string())?;
    let mut track = String::from("received_ms,width_px,height_px\n");
    for (ms, w, h, pixels) in frames {
        let mut min = (w, h);
        let mut max = (0, 0);
        for (i, px) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if px[3] >= 128 {
                let x = i as i32 % w;
                let y = i as i32 / w;
                min = (min.0.min(x), min.1.min(y));
                max = (max.0.max(x), max.1.max(y));
            }
        }
        track.push_str(&format!(
            "{ms},{},{}\n",
            (max.0 - min.0 + 1).max(0),
            (max.1 - min.1 + 1).max(0)
        ));
        let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
        for [b, g, r, a] in pixels.as_chunks::<4>().0 {
            let inv = 255 - *a;
            rgb.extend([
                r.saturating_add(inv),
                g.saturating_add(inv),
                b.saturating_add(inv),
            ]);
        }
        let png = crate::ui::snapshot::encode_rgb_png(w as _, h as _, &rgb);
        fs::write(path.join(format!("{ms:04}.png")), png).map_err(|e| e.to_string())?;
    }
    fs::write(path.join("wgc.csv"), track).map_err(|e| e.to_string())?;
    Ok(())
}

/// Sprint R04.1 diagnostic proof (`--compositor-proof`) verifying that the experimental
/// compositor renderer executes shell + shared-element animations independently while
/// application frame scheduling is suspended, with zero per-frame shell rasterization.
pub(super) fn run_compositor_proof(app: &mut App) -> Result<(), String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG,
        PM_REMOVE, QS_ALLINPUT,
    };

    let pump = |ms: u64| {
        let end = now().saturating_add(ms);
        let mut msg = MSG::default();
        loop {
            while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() } {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let cur = now();
            if cur >= end {
                break;
            }
            let wait_ms = (end - cur).min(20) as u32;
            unsafe {
                let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
            }
        }
    };

    let fmt_stats = |label: &str, d: crate::render::CompositorStats| {
        println!(
            "phase={label} app_render_calls={} d2d_begin_draw={} d2d_end_draw={} shell_raster_ops={} surface_creations={} surface_reuses={} surface_uploads={} geometry_recreations={} set_window_rgn={} set_window_pos={} animation_creations={} property_updates={} layer_sync_calls={} rebuilds={} brush_hits={} surf_cache_hits={} surf_cache_misses={} pool_reuses={} deferred_rgn={} clip_prevented={} reversals={}",
            d.app_render_calls,
            d.d2d_begin_draw_calls,
            d.d2d_end_draw_calls,
            d.shell_raster_ops,
            d.surface_creations,
            d.surface_reuses,
            d.surface_uploads,
            d.geometry_recreations,
            d.set_window_rgn_calls,
            d.set_window_pos_calls,
            d.animation_creations,
            d.property_updates,
            d.layer_sync_calls,
            d.rebuilds,
            d.brush_cache_hits,
            d.surface_cache_hits,
            d.surface_cache_misses,
            d.layer_pool_reuses,
            d.deferred_region_shrinks,
            d.region_clip_prevented,
            d.reversal_retargets,
        );
    };

    if let Some(dwm0) = crate::render::query_dwm_timing_info() {
        println!(
            "dwm_timing_start refresh_hz={:.3} period_ms={:.3} c_refresh={} c_frame={} c_frames_missed={} c_frames_dropped={}",
            dwm0.refresh_hz,
            dwm0.period_ms,
            dwm0.c_refresh,
            dwm0.c_frame,
            dwm0.c_frames_missed,
            dwm0.c_frames_dropped,
        );
    }

    // Prepare settled Compact Music state (initial shoulder surfaces rasterized here).
    let t0 = now();
    app.sm = fixture(4, t0);
    app.sm.handle_event(&SetReducedMotion(false), t0);
    snap_at(app, t0);
    let start_pred = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing initial predicted compositor bounds")?;
    let start_sub = app
        .overlay
        .compositor_submitted_bounds_dip()
        .ok_or("Missing initial submitted compositor bounds")?;
    let s_init = app.overlay.compositor_stats().unwrap();
    fmt_stats("init_compact", s_init);

    // Phase 1: Compact -> Expand with app frame scheduling suspended.
    let s0 = app.overlay.compositor_stats().unwrap();
    let dwm_before_exp = crate::render::query_dwm_timing_info();
    app.sm.handle_event(&PointerHoverChanged(true), now());
    let g_exp = app.geometry();
    let ui_exp = widgets::snapshot_with_target(app.sm.state(), &g_exp, &g_exp, now());
    app.overlay.apply(&ui_exp);
    let _ = app.overlay.render_now();
    let exp_sub = app
        .overlay
        .compositor_submitted_bounds_dip()
        .ok_or("Missing expand submitted bounds")?;
    let s_after_submit = app.overlay.compositor_stats().unwrap();
    pump(100);
    let mid_pred = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing mid-expand predicted bounds")?;
    let mid_anim = app.overlay.compositor_is_animating();
    pump(680);
    let final_pred = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing final expand predicted bounds")?;
    let dwm_after_exp = crate::render::query_dwm_timing_info();
    let s1 = app.overlay.compositor_stats().unwrap();
    let d_exp_submit = s_after_submit.delta_since(s0);
    let d_exp_flight = s1.delta_since(s_after_submit);
    fmt_stats("expand_submit", d_exp_submit);
    fmt_stats("expand_in_flight", d_exp_flight);
    println!(
        "expand_geometry predicted_start=({:.1}x{:.1}) submitted_start=({:.1}x{:.1}) submitted_target=({:.1}x{:.1}) predicted_mid=({:.1}x{:.1},anim={}) predicted_final=({:.1}x{:.1}) expected_target=({:.1}x{:.1})",
        start_pred.2,
        start_pred.3,
        start_sub.2,
        start_sub.3,
        exp_sub.2,
        exp_sub.3,
        mid_pred.2,
        mid_pred.3,
        mid_anim,
        final_pred.2,
        final_pred.3,
        g_exp.local_body.width,
        g_exp.local_body.height
    );
    if let (Some(a), Some(b)) = (dwm_before_exp, dwm_after_exp) {
        println!(
            "expand_dwm_delta d_refresh={} d_frame={} d_missed={} d_dropped={}",
            b.c_refresh.saturating_sub(a.c_refresh),
            b.c_frame.saturating_sub(a.c_frame),
            b.c_frames_missed.saturating_sub(a.c_frames_missed),
            b.c_frames_dropped.saturating_sub(a.c_frames_dropped),
        );
    }
    if d_exp_submit.shell_raster_ops != 0
        || d_exp_flight.app_render_calls != 0
        || d_exp_flight.d2d_begin_draw_calls != 0
        || d_exp_flight.set_window_rgn_calls != 0
        || d_exp_submit.set_window_rgn_calls > 1
    {
        return Err("Expand violated zero-per-frame compositor proof invariants".into());
    }
    if (final_pred.2 - g_exp.local_body.width).abs() > 1.0
        || (final_pred.3 - g_exp.local_body.height).abs() > 1.0
    {
        return Err("Expand final bounds did not match target".into());
    }

    // Allow diagnostics on desktops where capture is prohibited.
    if std::env::var_os("GOGO_NO_CAPTURE").is_none() {
        let (cap_w, cap_h, cap_bytes) = app.overlay.copy_bgra_pixels();
        let provenance = app
            .overlay
            .compositor_capture_provenance()
            .map(|p| p.label())
            .unwrap_or_else(|| "none".into());
        let non_zero_alpha = cap_bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();
        println!(
        "visual_capture w={cap_w} h={cap_h} bytes={} non_zero_alpha={non_zero_alpha} provenance={provenance}",
        cap_bytes.len(),
    );
        if cap_w <= 0 || cap_h <= 0 || cap_bytes.is_empty() || non_zero_alpha == 0 {
            return Err("Visual capture returned empty or fully transparent frame".into());
        }
    }
    // Phase 2: Expanded -> Collapse with deferred SetWindowRgn shrink (0 clipping).
    let s2 = app.overlay.compositor_stats().unwrap();
    let t_col = now();
    app.sm.handle_event(&PointerHoverChanged(false), t_col);
    app.sm
        .tick(t_col + crate::core::state_machine::HOVER_CLOSE_MS);
    let g_col = app.geometry();
    let ui_col = widgets::snapshot_with_target(app.sm.state(), &g_col, &g_col, t_col + 100);
    app.overlay.apply(&ui_col);
    let _ = app.overlay.render_now();
    let s_col_submit = app.overlay.compositor_stats().unwrap();
    let pending_settle_ms = app.overlay.compositor_pending_settle_delay_ms();
    pump(80);
    let mid_col = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing mid-collapse bounds")?;
    pump(680);
    let settled_applied = app.overlay.compositor_settle_region();
    let final_col = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing final collapse bounds")?;
    let s3 = app.overlay.compositor_stats().unwrap();
    let d_col_submit = s_col_submit.delta_since(s2);
    let d_col_flight = s3.delta_since(s_col_submit);
    fmt_stats("collapse_submit", d_col_submit);
    fmt_stats("collapse_settle_and_flight", d_col_flight);
    println!(
        "collapse_geometry predicted_mid=({:.1}x{:.1}) predicted_final=({:.1}x{:.1}) target=({:.1}x{:.1}) pending_settle_ms={pending_settle_ms:?} settled_applied={settled_applied}",
        mid_col.2,
        mid_col.3,
        final_col.2,
        final_col.3,
        g_col.local_body.width,
        g_col.local_body.height
    );
    if d_col_submit.shell_raster_ops != 0
        || d_col_submit.set_window_rgn_calls != 0
        || d_col_submit.region_clip_prevented == 0
        || !settled_applied
        || d_col_flight.deferred_region_shrinks == 0
        || d_col_flight.app_render_calls != 0
        || d_col_flight.d2d_begin_draw_calls != 0
    {
        return Err(
            "Collapse violated deferred-region or zero-per-frame compositor invariants".into(),
        );
    }

    // Phase 3: Mid-flight reversal (Expand -> wait 75ms -> Collapse).
    let s4 = app.overlay.compositor_stats().unwrap();
    app.sm.handle_event(&PointerHoverChanged(true), now());
    let g_r1 = app.geometry();
    let ui_r1 = widgets::snapshot_with_target(app.sm.state(), &g_r1, &g_r1, now());
    app.overlay.apply(&ui_r1);
    let _ = app.overlay.render_now();
    pump(75);
    let rev_pivot = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing reversal pivot bounds")?;
    let t_r2 = now();
    app.sm.handle_event(&PointerHoverChanged(false), t_r2);
    app.sm
        .tick(t_r2 + crate::core::state_machine::HOVER_CLOSE_MS);
    let g_r2 = app.geometry();
    let ui_r2 = widgets::snapshot_with_target(app.sm.state(), &g_r2, &g_r2, t_r2 + 100);
    app.overlay.apply(&ui_r2);
    let _ = app.overlay.render_now();
    pump(680);
    let _ = app.overlay.compositor_settle_region();
    let rev_final = app
        .overlay
        .compositor_live_bounds_dip()
        .ok_or("Missing reversal final bounds")?;
    let s5 = app.overlay.compositor_stats().unwrap();
    let d_rev = s5.delta_since(s4);
    fmt_stats("mid_flight_reversal", d_rev);
    println!(
        "reversal_bounds pivot=({:.1}x{:.1}) final=({:.1}x{:.1}) reversal_retargets={}",
        rev_pivot.2, rev_pivot.3, rev_final.2, rev_final.3, d_rev.reversal_retargets
    );
    if d_rev.shell_raster_ops != 0
        || d_rev.geometry_recreations != 0
        || d_rev.reversal_retargets == 0
    {
        return Err("Mid-flight reversal failed continuity or rasterized shell".into());
    }

    // Phase 4: Reduced-motion snap must create zero animations.
    let s6 = app.overlay.compositor_stats().unwrap();
    let t_rm = now();
    app.sm.handle_event(&SetReducedMotion(true), t_rm);
    app.sm.handle_event(&PointerHoverChanged(true), t_rm);
    let g_rm = app.geometry();
    let ui_rm = widgets::snapshot_with_target(app.sm.state(), &g_rm, &g_rm, t_rm);
    app.overlay.apply(&ui_rm);
    let _ = app.overlay.render_now();
    let s7 = app.overlay.compositor_stats().unwrap();
    let d_rm = s7.delta_since(s6);
    fmt_stats("reduced_motion_snap", d_rm);
    if d_rm.animation_starts != 0 || d_rm.animation_creations != 0 || d_rm.shell_raster_ops != 0 {
        return Err("Reduced motion created animations or rasterized shell".into());
    }

    // Phase 5: Device rebuild recovery + balanced BeginDraw/EndDraw invariant.
    let s8 = app.overlay.compositor_stats().unwrap();
    app.overlay.compositor_inject_update_failure()?;
    let s9 = app.overlay.compositor_stats().unwrap();
    let d_rec = s9.delta_since(s8);
    fmt_stats("device_rebuild_recovery", d_rec);
    if d_rec.rebuilds == 0 || s9.d2d_begin_draw_calls != s9.d2d_end_draw_calls {
        return Err(format!(
            "Device rebuild or D2D BeginDraw/EndDraw pairing failed (rebuilds={}, begin={}, end={})",
            d_rec.rebuilds, s9.d2d_begin_draw_calls, s9.d2d_end_draw_calls
        ));
    }
    println!(
        "stage_latency_us scene_build={} shell={} region={} content_sync={} d2d_draw={} anim_submit={}",
        s9.stage_scene_build_us,
        s9.stage_shell_us,
        s9.stage_region_us,
        s9.stage_content_sync_us,
        s9.stage_d2d_draw_us,
        s9.stage_anim_submit_us,
    );

    // Sample the analytical shell track separately from any capture evidence.
    for delay in [24, 60, 120, 180, 216] {
        app.sm = fixture(4, now());
        app.sm.handle_event(&SetReducedMotion(true), now());
        snap_immediate(app);
        app.sm.handle_event(&SetReducedMotion(false), now());
        app.sm.handle_event(&PointerHoverChanged(true), now());
        snap_immediate(app);
        pump(delay);
        let before = app
            .overlay
            .compositor_live_bounds_dip()
            .ok_or("missing predicted bounds")?;
        app.sm = fixture(4, now());
        snap_immediate(app);
        let after = app
            .overlay
            .compositor_live_bounds_dip()
            .ok_or("missing predicted reversal")?;
        println!("predicted_reversal delay_ms={delay} before={before:?} after={after:?}");
        if (before.2 - after.2).abs() > 16. || (before.3 - after.3).abs() > 16. {
            return Err("predicted reversal discontinuity".into());
        }
        app.overlay.compositor_inject_update_failure()?;
    }
    println!("compositor_proof=PASS");
    Ok(())
}

/// Sprint R04.2 long-session resource lifecycle & leak stress harness (`--compositor-stress`).
///
/// Executes 1,000 expand/collapse cycles, 500 rapid mid-flight reversals, and repeated
/// artwork / session / mode switches while logging memory, handles, layer pool, and cache
/// bounds to CSV.
pub(super) fn run_compositor_stress(app: &mut App, out_csv: &Path) -> Result<(), String> {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

    if let Some(parent) = out_csv.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all failed: {e}"))?;
    }

    let query_handles = || -> u32 {
        let mut count = 0u32;
        unsafe {
            let _ = GetProcessHandleCount(GetCurrentProcess(), &mut count);
        }
        count
    };

    let mut csv = String::from(
        "phase,step,working_set_bytes,private_ws_bytes,private_commit_bytes,handles,active_layers,pooled_layers,surface_cache_entries,cover_lru_entries,d2d_begin_draw,d2d_end_draw,surface_creations,surface_cache_hits,layer_pool_reuses,set_window_rgn,rebuilds\n",
    );
    let mut peak_ws = 0u64;
    let mut peak_commit = 0u64;
    let mut peak_handles = 0u32;
    let mut peak_surface_cache = 0usize;
    let mut peak_cover_lru = 0usize;

    let mut record = |phase: &str, step: usize, app: &App| {
        let mem = crate::platform::win_util::query_process_memory_metrics();
        let handles = query_handles();
        let rc = app.overlay.compositor_resource_counts().unwrap_or_default();
        let cs = app.overlay.compositor_stats().unwrap_or_default();
        peak_ws = peak_ws.max(mem.working_set_bytes);
        peak_commit = peak_commit.max(mem.private_commit_bytes);
        peak_handles = peak_handles.max(handles);
        peak_surface_cache = peak_surface_cache.max(rc.surface_cache_entries);
        peak_cover_lru = peak_cover_lru.max(rc.cover_lru_entries);
        csv.push_str(&format!(
            "{phase},{step},{},{},{},{handles},{},{},{},{},{},{},{},{},{},{},{}\n",
            mem.working_set_bytes,
            mem.private_working_set_bytes,
            mem.private_commit_bytes,
            rc.active_layers,
            rc.pooled_layers,
            rc.surface_cache_entries,
            rc.cover_lru_entries,
            cs.d2d_begin_draw_calls,
            cs.d2d_end_draw_calls,
            cs.surface_creations,
            cs.surface_cache_hits,
            cs.layer_pool_reuses,
            cs.set_window_rgn_calls,
            cs.rebuilds,
        ));
    };

    let mut sim_now = now();
    app.sm = fixture(4, sim_now);
    app.sm.handle_event(&SetReducedMotion(false), sim_now);
    snap_at(app, sim_now);
    app.overlay.reset_compositor_stats();
    record("initial", 0, app);

    let pump_msgs = || {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };

    let submit_state = |app: &mut App, t: u64| {
        let g = app.geometry();
        let ui = widgets::snapshot_with_target(app.sm.state(), &g, &g, t);
        app.overlay.apply(&ui);
        let _ = app.overlay.render_now();
    };

    // 1. 1,000 expand/collapse cycles.
    for i in 1..=1000usize {
        sim_now += 50;
        app.sm.handle_event(&PointerHoverChanged(true), sim_now);
        submit_state(app, sim_now);
        sim_now += 50;
        app.sm.handle_event(&PointerHoverChanged(false), sim_now);
        app.sm
            .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
        sim_now += 100;
        submit_state(app, sim_now);
        let _ = app.overlay.compositor_settle_region();
        if i % 10 == 0 {
            pump_msgs();
        }
        if i % 250 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            pump_msgs();
            record("expand_collapse", i, app);
        }
    }

    // 2. 500 rapid mid-flight reversals.
    for i in 1..=500usize {
        sim_now += 20;
        app.sm.handle_event(&PointerHoverChanged(true), sim_now);
        submit_state(app, sim_now);
        sim_now += 20;
        app.sm.handle_event(&PointerHoverChanged(false), sim_now);
        app.sm
            .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
        sim_now += 100;
        submit_state(app, sim_now);
        if i % 10 == 0 {
            pump_msgs();
        }
        if i % 250 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            pump_msgs();
            record("rapid_reversals", i, app);
        }
    }
    let _ = app.overlay.compositor_settle_region();

    // 3. Repeated artwork (20 distinct hashes), mode, lyrics, and session switching.
    app.sm.handle_event(&PointerHoverChanged(true), sim_now);
    for i in 0..20usize {
        sim_now += 100;
        if let Some(mut tr) = app.sm.state().playlist.first().cloned() {
            let c = ((i * 29 + 40) % 255) as u8;
            tr.cover_w = 64;
            tr.cover_h = 64;
            tr.cover_hash = 0x5000_0000 + i as u64;
            tr.cover_rgba = [c, 160u8.wrapping_sub(c), 220, 255].repeat(64 * 64).into();
            tr.source_app = if i % 2 == 0 { "Spotify" } else { "YouTube" }.into();
            app.sm.handle_event(
                &RealMediaUpdated {
                    media: Some(tr),
                    sessions: Vec::new(),
                },
                sim_now,
            );
        }
        let mode = match i % 4 {
            0 => PanelMode::Music,
            1 => PanelMode::Focus,
            2 => PanelMode::Focus,
            _ => PanelMode::Music,
        };
        app.sm.handle_event(&SelectMode(mode), sim_now);
        if i % 4 == 3 {
            app.sm.handle_event(&ToggleLyricsClicked, sim_now);
        }
        submit_state(app, sim_now);
    }
    record("artwork_and_modes", 20, app);

    // Exercise the actual compositor during notice preemption, without device I/O.
    app.sm = fixture(4, sim_now);
    let mut send = |event: AppEvent| {
        sim_now += 24;
        app.sm.handle_event(&event, sim_now);
        submit_state(app, sim_now);
        pump_msgs();
    };
    send(PointerHoverChanged(true));
    send(TogglePinClicked);
    send(TogglePinClicked);
    send(EscapePressed);
    for i in 0..50 {
        send(RealDeviceUpdated {
            device: DeviceStatus {
                mic_muted: Some(i % 2 == 0),
                ..Default::default()
            },
            suppress_hud: i == 0,
        });
    }
    for i in 1..=50 {
        send(RealDeviceUpdated {
            device: DeviceStatus {
                audio_available: true,
                volume_pct: i,
                ..Default::default()
            },
            suppress_hud: false,
        });
    }
    for charging in [false, true] {
        send(RealDeviceUpdated {
            device: DeviceStatus {
                has_battery: true,
                battery_pct: 5,
                charging,
                ..Default::default()
            },
            suppress_hud: false,
        });
    }
    send(IncomingCall("Raka".into()));
    send(SelectMode(PanelMode::Focus));
    send(ResolveCall(true));
    send(EndCall);
    send(SetSystemReducedMotion(true));
    send(SetSystemReducedMotion(false));
    record("notifications", 100, app);
    app.sm = fixture(14, sim_now);
    sim_now = app
        .sm
        .state()
        .timer
        .deadline_ms()
        .ok_or("missing timer deadline")?;
    app.sm.tick(sim_now);
    submit_state(app, sim_now);
    app.sm.handle_event(&PomodoroContinue, sim_now + 1);
    submit_state(app, sim_now + 1);
    if !app.sm.state().timer.running || app.sm.state().timer.mode != PomodoroMode::Break {
        return Err("failed to resume into break".into());
    }
    record("break", 1, app);
    app.sm = fixture(2, sim_now);
    submit_state(app, sim_now);

    // Collapse back to idle and settle.
    sim_now += 100;
    app.sm.handle_event(&PointerHoverChanged(false), sim_now);
    app.sm
        .tick(sim_now + crate::core::state_machine::HOVER_CLOSE_MS);
    submit_state(app, sim_now + 100);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.overlay.compositor_is_animating()
        || app.overlay.compositor_pending_settle_delay_ms().is_some()
    {
        if std::time::Instant::now() >= deadline {
            return Err("compositor failed to settle after stress".into());
        }
        pump_msgs();
        std::thread::sleep(std::time::Duration::from_millis(8));
        if app
            .overlay
            .compositor_pending_settle_delay_ms()
            .is_some_and(|ms| ms <= 16)
            && !app.overlay.compositor_is_animating()
        {
            let _ = app.overlay.compositor_settle_region();
        }
    }
    pump_msgs();
    record("post_settlement", 0, app);

    fs::write(out_csv, &csv).map_err(|e| format!("write stress csv failed: {e}"))?;

    let final_cs = app.overlay.compositor_stats().unwrap_or_default();
    let final_mem = crate::platform::win_util::query_process_memory_metrics();
    let final_rc = app.overlay.compositor_resource_counts().unwrap_or_default();
    println!(
        "compositor_stress=PASS cycles=1000 reversals=500 artwork_switches=20 peak_ws_mib={:.2} peak_commit_mib={:.2} final_ws_mib={:.2} final_commit_mib={:.2} peak_handles={peak_handles} peak_surface_cache={peak_surface_cache} peak_cover_lru={peak_cover_lru} final_active_layers={} final_pooled_layers={} d2d_begin={} d2d_end={} rebuilds={}",
        peak_ws as f64 / (1024.0 * 1024.0),
        peak_commit as f64 / (1024.0 * 1024.0),
        final_mem.working_set_bytes as f64 / (1024.0 * 1024.0),
        final_mem.private_commit_bytes as f64 / (1024.0 * 1024.0),
        final_rc.active_layers,
        final_rc.pooled_layers,
        final_cs.d2d_begin_draw_calls,
        final_cs.d2d_end_draw_calls,
        final_cs.rebuilds,
    );
    if final_cs.d2d_begin_draw_calls != final_cs.d2d_end_draw_calls {
        return Err("Unbalanced Direct2D BeginDraw/EndDraw during stress test".into());
    }
    if peak_surface_cache > 72 || peak_cover_lru > 4 {
        return Err(format!(
            "Resource cache exceeded configured cap (surface_cache={peak_surface_cache}, cover_lru={peak_cover_lru})"
        ));
    }
    Ok(())
}
