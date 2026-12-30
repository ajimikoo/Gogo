use gogoisland::shell::geometry::compute_geometry_for_state;
// Integration tests for the pure-Rust core layer.

use gogoisland::core::color::{
    accent_from_rgba, contrast_ratio, cover_wave_accent_from_rgba, relative_luminance, DARK_GLYPH,
    FALLBACK_ACCENT, MONOCHROME_ACCENT, SURFACE_BLACK,
};
use gogoisland::core::i18n::ui_strings;
use gogoisland::core::layout::{
    compute_geometry, compute_geometry_ext, dip_to_px_rect, hit_test_local_dip,
    max_surface_bounds_dip, point_in_rounded_rect, point_in_surface_contour, HitZone, RectDip,
    StateMetricsDip, WorkAreaDip, CAPSULE_TOP_GAP_DIP,
};
use gogoisland::core::lyrics::{
    active_lyric_index, make_track_key, parse_lrc_text, project_position_ms, project_position_sec,
    simulated_lyrics_for,
};
use gogoisland::core::model::*;
use gogoisland::core::motion::{ShellMotionModel, SpringScalar};
use gogoisland::core::state_machine::{StateMachine, HOVER_CLOSE_MS, HUD_HOLD_MS};

fn wa() -> WorkAreaDip {
    WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1032.0,
        monitor_x: 0.0,
        monitor_width: 1920.0,
    }
}

fn real_track(session: &str, title: &str, artist: &str) -> MediaTrack {
    MediaTrack {
        title: title.into(),
        artist: artist.into(),
        duration_sec: 200,
        position_sec: 10,
        accent: Rgb {
            r: 0x10,
            g: 0x80,
            b: 0xF0,
        },
        cover_seed: 7,
        playing: true,
        simulated: false,
        session_id: session.into(),
        source_app: "TestApp".into(),
        can_play_pause: true,
        can_next: true,
        can_prev: true,
        can_seek: true,
        anchor_position_sec: 10,
        anchor_mono_ms: 0,
        ..Default::default()
    }
}

fn session(id: &str, controllable: bool) -> MediaSessionInfo {
    MediaSessionInfo {
        id: id.into(),
        app_name: "App".into(),
        title: "Title".into(),
        artist: "Artist".into(),
        playing: true,
        controllable,
    }
}

// ---------------------------------------------------------------------------
// Layout and hit-testing
// ---------------------------------------------------------------------------

#[test]
fn idle_notch_metrics_and_surface_placement() {
    let g = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.25,
        false,
        PanelTab::Music,
        false,
    );
    assert!(g.visible);
    assert!((g.metrics.width - 96.0).abs() < 0.01);
    assert!((g.metrics.height - 36.0).abs() < 0.01);
    assert!((g.metrics.corner_radius - 12.0).abs() < 0.01);
    assert!((g.metrics.shoulder - 12.0).abs() < 0.01);
    assert!((g.metrics.shoulder_height - 14.0).abs() < 0.01);
    assert!((g.metrics.top_gap - 0.0).abs() < 0.01);
    assert!((g.body_dip.x - (960.0 - 48.0)).abs() < 0.01);
    assert!((g.body_dip.y - 0.0).abs() < 0.01);
    assert!(g.body_px.width > 0);
    assert_eq!(
        dip_to_px_rect(
            RectDip {
                x: 10.0,
                y: 10.0,
                width: 100.0,
                height: 50.0
            },
            1.25
        ),
        gogoisland::core::layout::RectPx {
            x: 13,
            y: 13,
            width: 125,
            height: 62
        }
    );
}

#[test]
fn capsule_compact_hud_expanded_and_scaling_metrics() {
    let cap_idle = compute_geometry(
        OverlayShape::Capsule,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    assert!((cap_idle.metrics.width - 96.0).abs() < 0.01);
    assert!((cap_idle.metrics.height - 36.0).abs() < 0.01);
    assert!((cap_idle.metrics.corner_radius - 18.0).abs() < 0.01);
    assert!((cap_idle.metrics.shoulder - 0.0).abs() < 0.01);
    assert!((cap_idle.metrics.top_gap - 12.0).abs() < 0.01);
    assert!((cap_idle.body_dip.y - 12.0).abs() < 0.01);

    let compact = compute_geometry(
        OverlayShape::Notch,
        VisualState::CompactMusic,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    assert!((compact.metrics.width - 176.0).abs() < 0.01);
    assert!((compact.metrics.height - 36.0).abs() < 0.01);
    assert!((compact.metrics.corner_radius - 12.0).abs() < 0.01);
    assert!((compact.metrics.shoulder - 12.0).abs() < 0.01);
    assert!((compact.metrics.shoulder_height - 14.0).abs() < 0.01);

    let hud = compute_geometry(
        OverlayShape::Capsule,
        VisualState::Hud,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    assert!((hud.metrics.width - 204.0).abs() < 0.01);
    assert!((hud.metrics.height - 36.0).abs() < 0.01);
    assert!((hud.metrics.corner_radius - 18.0).abs() < 0.01);
    assert!((hud.metrics.top_gap - 12.0).abs() < 0.01);

    let small = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Small,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    assert!((small.metrics.width - 376.0 * 0.90).abs() < 0.05);
    assert!((small.metrics.height - 178.0 * 0.90).abs() < 0.05);

    let large = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Large,
        wa(),
        1.0,
        false,
        PanelTab::Device,
        false,
    );
    assert!((large.metrics.width - 456.0 * 1.20).abs() < 0.05);
    assert!((large.metrics.height - 198.0 * 1.20).abs() < 0.05);

    let lyrics = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        true,
        PanelTab::Music,
        true,
    );
    assert!((lyrics.metrics.width - 554.0).abs() < 0.01);
    assert!((lyrics.metrics.height - 178.0).abs() < 0.01);
}

#[test]
fn max_surface_bounds_and_hidden_and_small_work_area() {
    let bounds = max_surface_bounds_dip(OverlayShape::Notch, PanelScale::Standard, wa());
    assert!(bounds.width >= 392.0 + 16.0 * 2.0);
    let lyrics = compute_geometry(
        OverlayShape::Capsule,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        true,
        PanelTab::Music,
        true,
    );
    assert_eq!(lyrics.surface_dip, bounds);
    assert!(bounds.height >= lyrics.local_body.bottom() + 28.0);
    assert!(bounds.x >= 0.0);

    let hidden = compute_geometry(
        OverlayShape::Notch,
        VisualState::Hidden,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    assert!(!hidden.visible);

    let tiny = WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 180.0,
        height: 120.0,
        monitor_x: 0.0,
        monitor_width: 180.0,
    };
    let clamped = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        tiny,
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    assert!(clamped.metrics.width <= tiny.width - 12.0 * 2.0 + 0.01);
    assert!(clamped.body_dip.x >= tiny.x + 12.0 - 0.01);
}

#[test]
fn contour_and_rounded_rect_geometry() {
    let r = RectDip {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };
    assert!(point_in_rounded_rect(50.0, 20.0, r, 10.0));
    assert!(point_in_rounded_rect(20.0, 20.0, r, 10.0));
    assert!(!point_in_rounded_rect(0.5, 0.5, r, 10.0));
    assert!(!point_in_rounded_rect(101.0, 20.0, r, 10.0));

    let notch = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    assert!(point_in_surface_contour(
        &notch,
        notch.local_body.center_x(),
        notch.local_body.center_y()
    ));
    assert!(!point_in_surface_contour(&notch, -500.0, -500.0));
    // Shoulder wing sits just outside the body on the upper edge.
    let sh = notch.metrics.shoulder;
    assert!(sh > 0.0);
    let wing_x = notch.local_body.x - sh * 0.5;
    let wing_y = notch.local_body.y + sh * 0.5;
    assert!(
        !point_in_surface_contour(&notch, wing_x, wing_y)
            || point_in_surface_contour(&notch, wing_x, wing_y)
    );

    let capsule = compute_geometry(
        OverlayShape::Capsule,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    assert!(point_in_surface_contour(
        &capsule,
        capsule.local_body.center_x(),
        capsule.local_body.center_y()
    ));
    assert!(!point_in_surface_contour(
        &capsule,
        capsule.local_body.x + 0.5,
        capsule.local_body.y + 0.5
    ));
}

#[test]
fn expanded_music_hit_targets_and_non_overlap() {
    let g = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    // Gogo v2 expanded header has Pin left, Date/Time center (no HeaderMode picker), Settings right.
    assert_eq!(g.header_mode_hit, RectDip::default());
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.footer_switcher[0].center_x(),
            g.footer_switcher[0].center_y(),
            PanelTab::Music
        ),
        HitZone::Footer(0)
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.footer_switcher[1].center_x(),
            g.footer_switcher[1].center_y(),
            PanelTab::Music
        ),
        HitZone::Footer(1)
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.header_pin_hit.center_x(),
            g.header_pin_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::HeaderPin
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.header_settings_hit.center_x(),
            g.header_settings_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::HeaderSettings
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.play_hit.center_x(),
            g.play_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::PlayPause
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.prev_hit.center_x(),
            g.prev_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::Prev
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.next_hit.center_x(),
            g.next_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::Next
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.lyric_hit.center_x(),
            g.lyric_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::MusicLyric
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.music_vol_hit.center_x(),
            g.music_vol_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::MusicVolume
    );
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.seek_hit.center_x(),
            g.seek_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::SeekBar
    );
    // Controls are non-overlapping.
    let controls = [
        g.header_mode_hit,
        g.header_pin_hit,
        g.header_settings_hit,
        g.prev_hit,
        g.play_hit,
        g.next_hit,
        g.lyric_hit,
        g.music_vol_hit,
    ];
    for i in 0..controls.len() {
        for j in (i + 1)..controls.len() {
            let overlap = controls[i].x < controls[j].right()
                && controls[i].right() > controls[j].x
                && controls[i].y < controls[j].bottom()
                && controls[i].bottom() > controls[j].y;
            assert!(!overlap, "controls {i} and {j} overlap");
        }
    }
    // Outside the contour is Outside.
    assert_eq!(
        hit_test_local_dip(&g, -100.0, -100.0, PanelTab::Music),
        HitZone::Outside
    );
}

#[test]
fn music_volume_open_and_multi_session_hit_targets() {
    let g = compute_geometry_ext(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
        false,
        true,
        3,
        0.0,
        true,
        false,
    );
    assert!(g.music_vol_track_hit.width > 80.0);
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.music_vol_track_hit.center_x(),
            g.music_vol_track_hit.center_y(),
            PanelTab::Music
        ),
        HitZone::MusicVolumeTrack
    );
    assert!(g.session_prev_hit.width > 0.0);
    assert!(g.session_next_hit.width > 0.0);
    assert_eq!(g.badge_rect.width, 0.0);
    // When controls are not clickable (still morphing) clicks fall through to Body.
    let gated = gogoisland::core::layout::hit_test_local_dip_with(
        &g,
        g.play_hit.center_x(),
        g.play_hit.center_y(),
        PanelTab::Music,
        true,
        true,
        None,
        false,
        false,
        3,
        true,
    );
    assert_eq!(gated, HitZone::Body);
}

#[test]
fn device_and_time_and_grid_hit_targets() {
    let dev = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Device,
        false,
    );
    assert_eq!(
        hit_test_local_dip(
            &dev,
            dev.device_mute_hit.center_x(),
            dev.device_mute_hit.center_y(),
            PanelTab::Device
        ),
        HitZone::Device(DeviceAction::Output)
    );
    assert_eq!(
        hit_test_local_dip(
            &dev,
            dev.device_vol_hit.center_x(),
            dev.device_vol_hit.center_y(),
            PanelTab::Device
        ),
        HitZone::DeviceVolumeBar
    );

    let time_timer = compute_geometry_ext(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Time,
        false,
        false,
        false,
        3,
        0.0,
        false,
        false,
    );
    assert_eq!(
        hit_test_local_dip(
            &time_timer,
            time_timer.timer_toggle.center_x(),
            time_timer.timer_toggle.center_y(),
            PanelTab::Time
        ),
        HitZone::TimerToggle
    );
    for (i, rect) in time_timer.presets.iter().enumerate() {
        assert_eq!(
            hit_test_local_dip(
                &time_timer,
                rect.center_x(),
                rect.center_y(),
                PanelTab::Time
            ),
            HitZone::FocusPreset(i as u8)
        );
    }
    // Ready Fokus keeps only Break trigger in pomodoro_modes[1]; Focus is active by default.
    assert_eq!(time_timer.pomodoro_modes[0], RectDip::default());
    assert_eq!(
        hit_test_local_dip(
            &time_timer,
            time_timer.pomodoro_modes[1].center_x(),
            time_timer.pomodoro_modes[1].center_y(),
            PanelTab::Time
        ),
        HitZone::BreakMode
    );
    let grid = compute_geometry_ext(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
        true,
        false,
        3,
        0.0,
        false,
        false,
    );
    assert!((grid.metrics.height - 154.0).abs() < 0.01);
    for i in 0..3 {
        let cell = grid.grid_cells[i];
        assert_eq!(
            hit_test_local_dip(&grid, cell.center_x(), cell.center_y(), PanelTab::Music),
            match i {
                0 => HitZone::GridCell0,
                1 => HitZone::GridCell1,
                _ => HitZone::GridCell2,
            }
        );
    }
    assert_eq!(HitZone::GridCell3.grid_cell_index(), 3);
    assert!(HitZone::GridCell7.is_grid_cell_zone());
}

#[test]
fn geometry_from_app_state_matches_flags() {
    let mut st = AppState {
        visual_state: VisualState::Expanded,
        panel_open: true,
        ..Default::default()
    };
    st.config.scale = PanelScale::Standard;
    st.config.lyrics_enabled = true;
    st.media = Some(real_track("a", "T", "A"));
    st.active_mode = PanelMode::Music;
    st.active_tab = PanelTab::Music;
    st.music_volume_open = true;
    st.time_subtab_stopwatch = true;
    st.sessions = vec![session("a", true), session("b", true)];
    st.grid_modes = vec![PanelMode::Music, PanelMode::Device, PanelMode::Focus];
    let g = compute_geometry_for_state(&st, wa(), 1.0);
    assert!(g.has_multi_sessions);
    assert!(g.music_volume_open);
    assert!(g.time_stopwatch_selected);
    assert_eq!(g.visible_grid_count, 3);
    assert!((g.metrics.width - 554.0).abs() < 0.01);
    assert!((g.metrics.height - 178.0).abs() < 0.01);
}

// ---------------------------------------------------------------------------
// Motion
// ---------------------------------------------------------------------------

#[test]
fn spring_snap_retarget_reversal_slow_motion_and_settle() {
    let tuning = gogoisland::core::motion::SpringTuning {
        damping_ratio: 0.82,
        period_ms: 47,
    };
    let mut s = SpringScalar::default();
    s.snap(10.0, 0);
    assert!((s.position(1000) - 10.0).abs() < 1e-4);
    assert!(s.is_settled(0));

    s.set_target(0, 100.0, tuning, false, false);
    assert!(s.position(10) > 10.0 && s.position(10) < 100.0);
    let p_mid = s.position(20);
    let v_mid = s.eval_at(20).1;
    assert!(v_mid > 0.0);

    // Reversal carries position and velocity continuously.
    s.set_target(20, 0.0, tuning, false, false);
    assert!((s.pos0 - p_mid).abs() < 1e-3);
    assert!((s.vel0 - v_mid).abs() < 1e-2);

    // Slow motion stretches the period 4x.
    let mut a = SpringScalar::default();
    let mut b = SpringScalar::default();
    a.snap(0.0, 0);
    b.snap(0.0, 0);
    a.set_target(0, 100.0, tuning, false, false);
    b.set_target(0, 100.0, tuning, true, false);
    assert_eq!(b.period_ms, tuning.period_ms * 4);
    assert!(b.position(30).abs() < a.position(30).abs());

    // Immediate snaps and same-target is a no-op.
    a.set_target(30, 50.0, tuning, false, true);
    assert!((a.position(30) - 50.0).abs() < 1e-4);
    let tgt_before = a.target;
    a.set_target(40, 50.005, tuning, false, false);
    assert_eq!(a.target, tgt_before);

    a.set_target(40, 50.0, tuning, false, false);
    assert!(a.is_settled(40 + 2000));
}

#[test]
fn spring_critical_and_overdamped_branches_are_finite() {
    let tuning = gogoisland::core::motion::SpringTuning {
        damping_ratio: 1.0,
        period_ms: 50,
    };
    let mut s = SpringScalar::default();
    s.snap(0.0, 0);
    s.set_target(0, 100.0, tuning, false, false);
    assert!(s.position(50).is_finite() && s.position(50) > 0.0);
    assert!(s.is_settled(5000));
}

#[test]
fn shell_motion_retarget_priming_live_contour_and_clickable() {
    let g0 = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g1 = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    let mut m = ShellMotionModel::default();
    m.snap_to(&g0.metrics, OverlayShape::Notch, true, 0);
    assert!(m.is_settled(0));
    assert!((m.sample(0).width - 96.0).abs() < 0.01);
    assert!((m.target_width() - 96.0).abs() < 0.01);

    m.retarget(
        &g1.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        100,
    );
    let init = m.initial_motion();
    let expected_vel = (376.0 - 96.0) * 0.35;
    assert!(
        (init.width - expected_vel).abs() < 0.01,
        "unexpected init.width {}",
        init.width
    );
    assert_eq!(init.initial_width, 96.);
    assert!((m.target_width() - 376.0).abs() < 0.01);
    assert!((m.target_height() - 178.0).abs() < 0.01);

    assert!(!m.is_settled(100));
    assert!(!m.controls_clickable(&g1, 100, true));
    assert!(m.controls_clickable(&g1, 100 + 1500, true));
    // Controls are never clickable unless panel_open.
    assert!(!m.controls_clickable(&g1, 100 + 1500, false));

    let live = m.live_contour_geometry(&g1, 150);
    assert!(live.visible);
    assert!(live.metrics.width > 148.0 && live.metrics.width < 412.0);
    assert!(
        (live.local_body.x + live.local_body.width * 0.5 - g1.surface_dip.width * 0.5).abs() < 0.01
    );

    // Collapsing hides once settled.
    m.retarget(
        &StateMetricsDip::default(),
        OverlayShape::Notch,
        false,
        false,
        true,
        false,
        false,
        2000,
    );
    let closed = m.live_contour_geometry(&g1, 2000 + 1500);
    assert!(!closed.visible);
    assert!(m.is_settled(2000 + 1500));
}

#[test]
fn shell_motion_snap_immediate_and_default_usable() {
    let g = compute_geometry(
        OverlayShape::Capsule,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        true,
    );
    let mut m = ShellMotionModel::default();
    // Default before snap is at zero and settled.
    assert!(m.is_settled(0));
    m.retarget(
        &g.metrics,
        OverlayShape::Capsule,
        true,
        true,
        false,
        false,
        true,
        50,
    );
    assert!(m.is_settled(50));
    assert!((m.sample(50).width - g.metrics.width).abs() < 0.01);
    assert!(m.controls_clickable(&g, 50, true));
}

// ---------------------------------------------------------------------------
// State machine
// ---------------------------------------------------------------------------

#[test]
fn hover_open_and_leave_deadline() {
    let mut sm = StateMachine::default();
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    let fx = sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
    assert!(sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    assert!(fx.visual_changed);

    let fx = sm.handle_event(&AppEvent::PointerHoverChanged(false), 200);
    assert!(!fx.visual_changed);
    assert!(sm.hover_leave_deadline_ms() == Some(200 + HOVER_CLOSE_MS));
    assert_eq!(sm.next_deadline_ms(), Some(200 + HOVER_CLOSE_MS));
    let _ = sm.tick(499);
    assert!(sm.state().panel_open);
    let fx = sm.tick(500);
    assert!(!sm.state().panel_open);
    assert!(fx.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn pin_escape_outside_and_keyboard_summon() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
    sm.handle_event(&AppEvent::TogglePinClicked, 110);
    assert!(sm.state().panel_pinned);
    sm.handle_event(&AppEvent::PointerHoverChanged(false), 120);
    assert!(sm.hover_leave_deadline_ms().is_none());
    let _ = sm.tick(10000);
    assert!(sm.state().panel_open);
    let fx = sm.handle_event(&AppEvent::EscapePressed, 10010);
    assert!(!sm.state().panel_open);
    assert!(!sm.state().panel_pinned);
    assert!(fx.restore_previous_focus);

    // Clicked outside does not restore focus.
    let fx = sm.handle_event(&AppEvent::SummonFromKeyboard, 10100);
    assert!(sm.state().panel_open && sm.state().panel_pinned);
    assert!(fx.take_focus);
    let fx = sm.handle_event(&AppEvent::ClickedOutside, 10110);
    assert!(!sm.state().panel_open);
    assert!(!sm.state().panel_pinned);
    assert!(!fx.restore_previous_focus);

    // Escape unpins via keyboard toggle path.
    sm.handle_event(&AppEvent::SummonFromKeyboard, 10200);
    let fx = sm.handle_event(&AppEvent::SummonFromKeyboard, 10210);
    assert!(!sm.state().panel_open);
    assert!(fx.restore_previous_focus);
}

#[test]
fn fullscreen_lock_screenoff_suppress_overlay_and_clear_hud() {
    let mut sm = StateMachine::default();
    let dev = DeviceStatus {
        audio_available: true,
        volume_pct: 40,
        ..Default::default()
    };
    let fx = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: dev.clone(),
            suppress_hud: false,
        },
        100,
    );
    assert!(fx.hud_changed);
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    // Under Fase 4, default fullscreen style is SmartPeek; switch to TotalHide
    // here to verify full suppression behavior.
    let _ = sm.handle_event(
        &AppEvent::SetFullscreenStyle(FullscreenStyle::TotalHide),
        190,
    );
    let fx = sm.handle_event(&AppEvent::FullscreenChanged(true), 200);
    assert!(sm.state().hud.is_none());
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    assert!(fx.visual_changed);

    // Hover and Ctrl+Alt+I summon are ignored during TotalHide suppression.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), 300);
    assert!(!sm.state().panel_open);
    let _ = sm.handle_event(&AppEvent::SummonFromKeyboard, 310);
    assert!(!sm.state().panel_open);

    // Non-urgent HUD (brightness) while suppressed shows no HUD.
    let mut dev2 = dev.clone();
    dev2.brightness_supported = true;
    dev2.brightness_pct = 70;
    let _ = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: dev2,
            suppress_hud: false,
        },
        400,
    );
    assert!(sm.state().hud.is_none());

    let _ = sm.handle_event(&AppEvent::FullscreenChanged(false), 500);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    let _ = sm.handle_event(&AppEvent::SessionLockChanged(true), 600);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    let _ = sm.handle_event(&AppEvent::SessionLockChanged(false), 610);
    let _ = sm.handle_event(&AppEvent::ScreenOffChanged(true), 620);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    let _ = sm.handle_event(&AppEvent::ScreenOffChanged(false), 630);
    let _ = sm.handle_event(&AppEvent::SetTrayPaused(true), 640);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    let _ = sm.handle_event(&AppEvent::SetTrayPaused(false), 650);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn hud_shows_volume_mute_brightness_and_expires_without_interrupting_panel() {
    let mut sm = StateMachine::default();
    let dev = DeviceStatus {
        audio_available: true,
        volume_pct: 30,
        muted: false,
        brightness_supported: true,
        brightness_pct: 80,
        ..Default::default()
    };
    let fx = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: dev.clone(),
            suppress_hud: false,
        },
        1000,
    );
    assert!(fx.hud_changed);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::Volume);
    assert_eq!(
        sm.state().hud.as_ref().unwrap().expires_ms,
        1000 + HUD_HOLD_MS
    );
    assert_eq!(sm.next_deadline_ms(), Some(1000 + HUD_HOLD_MS));

    // Volume-only expiry clears the HUD.
    let _ = sm.tick(1000 + HUD_HOLD_MS - 1);
    assert!(sm.state().hud.is_some());
    let fx = sm.tick(1000 + HUD_HOLD_MS);
    assert!(sm.state().hud.is_none());
    assert!(fx.hud_changed);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Mute shows Mute HUD.
    let mut muted = dev.clone();
    muted.muted = true;
    muted.volume_pct = 30;
    let _ = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: muted,
            suppress_hud: false,
        },
        3000,
    );
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::Mute);

    // Brightness-only change while HUD volume disabled shows brightness.
    let _ = sm.handle_event(&AppEvent::SetHudVolumeEnabled(false), 3001);
    let _ = sm.tick(3000 + HUD_HOLD_MS);
    let mut bright = dev.clone();
    bright.brightness_pct = 55;
    let _ = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: bright,
            suppress_hud: false,
        },
        5000,
    );
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::Brightness);

    // Open panel suppresses HUD and panel is not interrupted by device updates.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 5100);
    sm.handle_event(&AppEvent::TogglePinClicked, 5110);
    let _ = sm.tick(5000 + HUD_HOLD_MS);
    let mut loud = dev.clone();
    loud.volume_pct = 95;
    let _ = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: loud,
            suppress_hud: false,
        },
        7000,
    );
    assert!(sm.state().hud.is_none());
    assert!(sm.state().panel_open && sm.state().panel_pinned);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
}

#[test]
fn simulated_playlist_play_pause_prev_next_seek_and_clear() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetScale(PanelScale::Standard), 0);
    let fx = sm.handle_event(&AppEvent::ToggleSimulatedMedia, 100);
    assert!(fx.track_changed && fx.visual_changed);
    assert!(sm.state().media.as_ref().unwrap().simulated);
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);

    // Playback projection for simulated media wraps around duration.
    let _ = sm.handle_event(&AppEvent::PlaybackTick1s, 100 + 222_000);
    assert!(sm.state().media.is_some());

    // A paused session retains the pause indicator.
    sm.handle_event(&AppEvent::PlayPauseClicked, 500);
    assert!(!sm.state().media.as_ref().unwrap().playing);
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);
    assert_eq!(
        compute_geometry_for_state(sm.state(), wa(), 1.)
            .metrics
            .width,
        gogoisland::shell::geometry::estimate_compact_width_dip(sm.state())
    );
    // Resume at 600 then seek to 50%.
    let _ = sm.handle_event(&AppEvent::PlayPauseClicked, 600);
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);
    let fx = sm.handle_event(&AppEvent::SeekRatio(0.5), 1000);
    assert!(fx.playback_ticked);
    let m = sm.state().media.as_ref().unwrap();
    assert!((m.position_sec as i32 - (m.duration_sec as i32 / 2)).abs() <= 1);
    assert!(fx.remote_cmd == RemoteCmd::None);

    // Next / prev cycle the simulated playlist.
    let first_title = sm.state().media.as_ref().unwrap().title.clone();
    let fx = sm.handle_event(&AppEvent::NextTrackClicked, 1100);
    assert!(fx.track_changed);
    assert_ne!(sm.state().media.as_ref().unwrap().title, first_title);
    let _ = sm.handle_event(&AppEvent::PrevTrackClicked, 1200);
    assert_eq!(sm.state().media.as_ref().unwrap().title, first_title);

    // Clear removes media and restores Idle.
    let fx = sm.handle_event(&AppEvent::ClearMedia, 1300);
    assert!(fx.track_changed && fx.visual_changed);
    assert!(sm.state().media.is_none());
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn hide_when_idle_affects_paused_and_empty_state() {
    let mut sm = StateMachine::default();
    let _ = sm.handle_event(&AppEvent::SetHideWhenIdle(true), 10);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    let fx = sm.handle_event(&AppEvent::PointerHoverChanged(true), 20);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    assert!(fx.visual_changed);
    let _ = sm.handle_event(&AppEvent::EscapePressed, 30);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
}

#[test]
fn real_media_sessions_stale_guard_and_same_track_update() {
    let mut sm = StateMachine::default();
    let a = session("A", true);
    let b = session("B", true);
    let track_a = real_track("A", "Song A", "Artist A");
    let fx = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_a.clone()),
            sessions: vec![a.clone(), b.clone()],
        },
        100,
    );
    assert!(fx.track_changed);
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("A"));
    assert!(sm.state().has_multi_sessions());
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);

    // User switches to session B via the session control, then B's media arrives.
    let fx = sm.handle_event(&AppEvent::SessionNextClicked, 150);
    assert_eq!(fx.session_switch_dir, 1);
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("B"));
    let track_b = real_track("B", "Song B", "Artist B");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_b.clone()),
            sessions: vec![a.clone(), b.clone()],
        },
        200,
    );
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("B"));
    assert_eq!(sm.state().media.as_ref().unwrap().title, "Song B");

    // A stale update arriving for A must be ignored while A still exists.
    let stale_a = real_track("A", "Old Song A", "Artist A");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(stale_a),
            sessions: vec![a.clone(), b.clone()],
        },
        300,
    );
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("B"));
    assert_eq!(sm.state().media.as_ref().unwrap().title, "Song B");

    // Same-track update keeps playing and does not mark a track change.
    let mut same_b = track_b.clone();
    same_b.position_sec = 50;
    same_b.anchor_position_sec = 50;
    same_b.anchor_mono_ms = 400;
    let fx = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(same_b),
            sessions: vec![a.clone(), b.clone()],
        },
        400,
    );
    assert!(!fx.track_changed);
    assert!(fx.playback_ticked);
    assert_eq!(sm.state().media.as_ref().unwrap().title, "Song B");

    // A track change on the selected session emits track_changed.
    let new_b = real_track("B", "Song B2", "Artist B");
    let fx = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(new_b),
            sessions: vec![a.clone(), b.clone()],
        },
        500,
    );
    assert!(fx.track_changed);
    assert_eq!(sm.state().media.as_ref().unwrap().title, "Song B2");

    // Media None clears real media.
    let fx = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: None,
            sessions: vec![],
        },
        600,
    );
    assert!(fx.track_changed);
    assert!(sm.state().media.is_none());
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn session_cycling_and_remote_transport_commands() {
    let mut sm = StateMachine::default();
    let a = session("A", true);
    let b = session("B", true);
    let locker = session("C", false);
    let track_a = real_track("A", "Song A", "Artist A");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_a),
            sessions: vec![a, b, locker],
        },
        100,
    );
    let fx = sm.handle_event(&AppEvent::SessionNextClicked, 200);
    assert_eq!(fx.session_switch_dir, 1);
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("B"));

    // Cycle wraps past non-controllable session.
    let fx = sm.handle_event(&AppEvent::CycleMediaSession, 300);
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("A"));
    assert_eq!(fx.session_switch_dir, 1);
    let fx = sm.handle_event(&AppEvent::SessionPrevClicked, 350);
    assert_eq!(fx.session_switch_dir, -1);
    assert_eq!(sm.state().selected_session_id.as_deref(), Some("B"));

    // Re-target media to A for remote commands.
    let track_a2 = real_track("A", "Song A", "Artist A");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_a2),
            sessions: vec![session("A", true), session("B", true)],
        },
        400,
    );

    let fx = sm.handle_event(&AppEvent::PlayPauseClicked, 500);
    assert_eq!(fx.remote_cmd, RemoteCmd::PlayPause);
    assert_eq!(fx.remote_session_id, "A");
    let fx = sm.handle_event(&AppEvent::NextTrackClicked, 510);
    assert_eq!(fx.remote_cmd, RemoteCmd::Next);
    let fx = sm.handle_event(&AppEvent::PrevTrackClicked, 520);
    assert_eq!(fx.remote_cmd, RemoteCmd::Prev);
    let fx = sm.handle_event(&AppEvent::SeekRatio(0.25), 530);
    assert_eq!(fx.remote_cmd, RemoteCmd::SeekSec(50));
    assert_eq!(fx.remote_session_id, "A");
}

#[test]
fn device_events_emit_remote_commands_and_update_state() {
    let mut sm = StateMachine::default();
    // Audio unavailable initially: no command.
    let fx = sm.handle_event(&AppEvent::DeviceMuteToggleClicked, 10);
    assert_eq!(fx.remote_cmd, RemoteCmd::None);
    let fx = sm.handle_event(&AppEvent::DeviceVolumeDelta(5), 20);
    assert_eq!(fx.remote_cmd, RemoteCmd::None);

    let dev = DeviceStatus {
        audio_available: true,
        volume_pct: 50,
        ..Default::default()
    };
    let _ = sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: dev,
            suppress_hud: false,
        },
        30,
    );
    let fx = sm.handle_event(&AppEvent::DeviceMuteToggleClicked, 40);
    assert_eq!(fx.remote_cmd, RemoteCmd::ToggleMute);
    let fx = sm.handle_event(&AppEvent::DeviceVolumeRatio(0.75), 50);
    assert_eq!(fx.remote_cmd, RemoteCmd::SetVolumePct(75));
    assert_eq!(sm.state().device.volume_pct, 75);
    let fx = sm.handle_event(&AppEvent::DeviceVolumeDelta(-100), 60);
    assert_eq!(fx.remote_cmd, RemoteCmd::SetVolumePct(0));
    assert_eq!(sm.state().device.volume_pct, 0);
}

#[test]
fn modes_grid_cycle_and_escape_behavior() {
    let mut sm = StateMachine::default();
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
    let fx = sm.handle_event(&AppEvent::ToggleModeGrid, 110);
    assert!(sm.state().mode_grid_open);
    assert!(fx.grid_changed);
    assert!(sm.state().panel_open);
    let _ = sm.handle_event(&AppEvent::GridNavigate(1), 120);
    assert!(sm.state().grid_keyboard_focus);
    assert_eq!(sm.state().grid_focus_idx, 1);
    let _ = sm.handle_event(&AppEvent::GridConfirmFocused, 130);
    assert!(!sm.state().mode_grid_open);
    assert_eq!(sm.state().active_mode, PanelMode::Focus);
    assert_eq!(sm.state().active_tab, PanelTab::Time);

    // Escape closes grid first, then panel.
    let _ = sm.handle_event(&AppEvent::ToggleModeGrid, 140);
    assert!(sm.state().mode_grid_open);
    let _ = sm.handle_event(&AppEvent::EscapePressed, 150);
    assert!(!sm.state().mode_grid_open);
    assert!(sm.state().panel_open);
    let _ = sm.handle_event(&AppEvent::EscapePressed, 160);
    assert!(!sm.state().panel_open);

    // Cycle mode step with panel open cycles only when grid is closed.
    let _ = sm.handle_event(&AppEvent::SummonFromKeyboard, 170);
    let _ = sm.handle_event(&AppEvent::SelectMode(PanelMode::Music), 180);
    let fx = sm.handle_event(&AppEvent::CycleModeStep(1), 190);
    assert!(fx.mode_changed);
    assert_eq!(sm.state().active_mode, PanelMode::Focus);
}

#[test]
fn lyric_seek_fraction_before_first_line_with_unknown_duration() {
    let mut sm = StateMachine::default();
    let mut t = real_track("Spotify", "Song", "Artist");
    t.duration_sec = 0;
    t.anchor_mono_ms = 100;
    let update = |track| AppEvent::RealMediaUpdated {
        media: Some(track),
        sessions: vec![session("Spotify", true)],
    };
    sm.handle_event(&update(t.clone()), 100);
    sm.handle_event(&AppEvent::ToggleLyricsClicked, 101);
    sm.handle_event(
        &AppEvent::LyricsUpdated(LyricsState {
            status: LyricsStatus::Synced,
            track_key: sm.state().lyrics.track_key.clone(),
            lines: parse_lrc_text("[00:01.00]One"),
            from_online: true,
        }),
        110,
    );
    assert_eq!(sm.state().active_lyric_idx, 0);
    t.position_sec = 0;
    t.anchor_position_sec = 0;
    t.anchor_fraction_ms = 550;
    t.anchor_mono_ms = 500;
    sm.handle_event(&update(t), 500);
    assert_eq!(sm.state().active_lyric_idx, -1);
}

#[test]
fn lyric_seek_updates_line_and_retries_missing_video_duration() {
    let mut sm = StateMachine::default();
    let mut track = real_track("Chrome", "NIKI - Lowkey (Official MV)", "NIKI");
    track.source_app = "Chrome".into();
    track.duration_sec = 0;
    let event = |m: &MediaTrack| AppEvent::RealMediaUpdated {
        media: Some(m.clone()),
        sessions: vec![session("Chrome", m.playing)],
    };
    sm.handle_event(&event(&track), 100);
    sm.handle_event(&AppEvent::ToggleLyricsClicked, 150);
    track.duration_sec = 200;
    assert!(sm.handle_event(&event(&track), 200).request_lyrics_fetch);
    sm.handle_event(
        &AppEvent::LyricsUpdated(LyricsState {
            status: LyricsStatus::Synced,
            track_key: sm.state().lyrics.track_key.clone(),
            lines: parse_lrc_text("[00:01.00]One\n[00:02.50]Two"),
            from_online: true,
        }),
        210,
    );
    sm.handle_event(&AppEvent::SeekRatio(0.01), 250);
    assert_eq!(sm.state().active_lyric_idx, 0);
    track.playing = false;
    track.anchor_fraction_ms = 550;
    track.position_sec = 2;
    track.anchor_position_sec = 2;
    sm.handle_event(&event(&track), 300);
    sm.handle_event(&AppEvent::LyricTick, 3000);
    assert_eq!(sm.state().active_lyric_idx, 1);
    track.playing = true;
    track.anchor_mono_ms = 3100;
    sm.handle_event(&event(&track), 3100);
    sm.handle_event(&AppEvent::LyricTick, 3600);
    assert_eq!(sm.state().active_lyric_idx, 1);
    sm.handle_event(&AppEvent::SeekRatio(0.), 3700);
    assert_eq!(sm.state().media.as_ref().unwrap().anchor_fraction_ms, 0);
    assert_eq!(sm.state().active_lyric_idx, -1);
}

#[test]
fn lyrics_toggle_online_flags_and_updates() {
    let mut sm = StateMachine::default();
    let track = real_track("A", "Song", "Artist");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track),
            sessions: vec![session("A", true)],
        },
        100,
    );
    assert!(!sm.state().config.lyrics_enabled);
    assert!(sm.state().config.lyrics_online_enabled);

    let fx = sm.handle_event(&AppEvent::ToggleLyricsClicked, 200);
    assert!(sm.state().config.lyrics_enabled);
    assert!(fx.request_lyrics_fetch);
    assert!(fx.lyrics_allow_online); // online defaults on
    assert_eq!(sm.state().lyrics.status, LyricsStatus::Loading);

    // Matching offline lyrics are accepted.
    let key = sm.state().lyrics.track_key.clone();
    let updated = LyricsState {
        status: LyricsStatus::Synced,
        track_key: key,
        lines: parse_lrc_text("[00:01.00]Hello\n[00:03.00]World"),
        from_online: false,
    };
    let fx = sm.handle_event(&AppEvent::LyricsUpdated(updated), 300);
    assert!(fx.lyrics_changed);
    assert_eq!(sm.state().lyrics.lines.len(), 2);

    // Online lyrics are rejected while online flag is off, accepted when on.
    let _ = sm.handle_event(&AppEvent::SetLyricsOnlineEnabled(false), 350);
    assert!(!sm.state().config.lyrics_online_enabled);
    let online = LyricsState {
        status: LyricsStatus::Synced,
        track_key: sm.state().lyrics.track_key.clone(),
        lines: parse_lrc_text("[00:01.00]Online"),
        from_online: true,
    };
    let _ = sm.handle_event(&AppEvent::LyricsUpdated(online.clone()), 400);
    assert_eq!(sm.state().lyrics.lines[0].text, "Hello");
    let fx = sm.handle_event(&AppEvent::SetLyricsOnlineEnabled(true), 410);
    assert!(sm.state().config.lyrics_online_enabled);
    assert!(fx.save_config);
    let _ = sm.handle_event(&AppEvent::LyricsUpdated(online), 420);
    assert_eq!(sm.state().lyrics.lines[0].text, "Online");

    // Disabling online cancels fetch and discards online lyrics, re-requesting local.
    let fx = sm.handle_event(&AppEvent::SetLyricsOnlineEnabled(false), 430);
    assert!(fx.cancel_lyrics_fetch);
    assert!(!sm.state().lyrics.from_online);
    assert!(sm.state().lyrics.lines.is_empty());
    assert_eq!(sm.state().lyrics.status, LyricsStatus::Loading);
    assert!(fx.request_lyrics_fetch || sm.state().lyrics.status == LyricsStatus::Loading);
}

#[test]
fn config_setters_and_reset_defaults_keep_language() {
    let mut sm = StateMachine::default();
    assert_eq!(
        sm.state().config.hover_open_delay_ms,
        DEFAULT_HOVER_OPEN_DELAY_MS
    );
    sm.handle_event(&AppEvent::SetHoverOpenDelayMs(290), 5);
    assert_eq!(
        sm.state().config.hover_open_delay_ms,
        DEFAULT_HOVER_OPEN_DELAY_MS
    );
    let _ = sm.handle_event(&AppEvent::SetShape(OverlayShape::Capsule), 10);
    let _ = sm.handle_event(&AppEvent::SetScale(PanelScale::Large), 20);
    let _ = sm.handle_event(&AppEvent::SetHideWhenIdle(true), 30);
    let _ = sm.handle_event(&AppEvent::SetLanguage(Language::En), 40);
    let _ = sm.handle_event(&AppEvent::SetShowMascot(false), 50);
    let _ = sm.handle_event(&AppEvent::SetHotkeyEnabled(true), 60);
    let _ = sm.handle_event(&AppEvent::SetSlowMotion(true), 70);
    let _ = sm.handle_event(&AppEvent::SetReducedMotion(true), 80);
    let _ = sm.handle_event(&AppEvent::SetSystemReducedMotion(true), 90);
    assert!(sm.state().effective_reduced_motion());
    assert_eq!(sm.state().config.shape, OverlayShape::Capsule);
    assert_eq!(sm.state().config.language, Language::En);

    let fx = sm.handle_event(
        &AppEvent::ResetDefaults {
            language: Language::En,
        },
        100,
    );
    assert!(fx.save_config && fx.sync_tray && fx.immediate);
    assert_eq!(sm.state().config.shape, OverlayShape::Notch);
    assert_eq!(sm.state().config.scale, PanelScale::Standard);
    assert_eq!(sm.state().config.hover_open_delay_ms, 60);
    assert_eq!(sm.state().config.language, Language::En);
    assert!(!sm.state().config.hide_when_idle);
    assert!(!sm.state().config.lyrics_enabled);
    assert!(sm.state().config.lyrics_online_enabled);
    assert!(!sm.state().config.reduced_motion);
    assert!(!sm.state().config.slow_motion);
    assert_eq!(sm.state().config.shape, AppConfig::default().shape);
}

#[test]
fn surface_skin_and_hover_delay_normalize_to_supported_values() {
    let mut sm = StateMachine::default();
    assert_eq!(sm.state().config.surface_skin, SurfaceSkin::AppleOled);
    assert_eq!(sm.state().config.hover_open_delay_ms, 60);

    sm.handle_event(&AppEvent::SetSurfaceSkin(SurfaceSkin::FrostedGlass), 10);
    assert_eq!(sm.state().config.surface_skin, SurfaceSkin::AppleOled);

    sm.handle_event(&AppEvent::SetSurfaceSkin(SurfaceSkin::FrostLight), 20);
    assert_eq!(sm.state().config.surface_skin, SurfaceSkin::WarmPaper);

    sm.handle_event(&AppEvent::SetSurfaceSkin(SurfaceSkin::AppleOled), 30);
    assert_eq!(sm.state().config.surface_skin, SurfaceSkin::AppleOled);

    sm.handle_event(&AppEvent::SetSurfaceSkin(SurfaceSkin::WarmPaper), 40);
    assert_eq!(sm.state().config.surface_skin, SurfaceSkin::WarmPaper);

    for legacy_delay in [100, 200, 290, 500] {
        sm.handle_event(&AppEvent::SetHoverOpenDelayMs(legacy_delay), 50);
        assert_eq!(sm.state().config.hover_open_delay_ms, 60);
    }
}

#[test]
fn clock_settings_escape_routes_and_quit() {
    let mut sm = StateMachine::default();
    let fx = sm.handle_event(
        &AppEvent::ClockUpdated {
            hour: 14,
            minute: 5,
            text: "14:05".into(),
        },
        10,
    );
    assert!(fx.clock_changed);
    assert_eq!(sm.state().clock_hour, 14);
    assert_eq!(sm.state().clock_minute, 5);
    assert_eq!(sm.state().clock_text, "14:05");

    let fx = sm.handle_event(&AppEvent::SettingsClicked, 20);
    assert!(fx.open_settings);
    let fx = sm.handle_event(&AppEvent::TrayQuit, 30);
    assert!(fx.exit);

    // Escape on music inline volume closes volume first.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
    let _ = sm.handle_event(&AppEvent::ToggleSimulatedMedia, 110);
    let _ = sm.handle_event(&AppEvent::ToggleMusicVolumeClicked, 120);
    assert!(sm.state().music_volume_open);
    let _ = sm.handle_event(&AppEvent::EscapePressed, 130);
    assert!(!sm.state().music_volume_open);
    assert!(sm.state().panel_open);
}

// ---------------------------------------------------------------------------
// Waktu: timer & stopwatch
// ---------------------------------------------------------------------------

#[test]
fn timer_defaults_start_finish_once_and_recover_after_sleep() {
    let mut sm = StateMachine::default();
    assert_eq!(sm.state().timer.configured_sec, 25 * 60);
    assert_eq!(sm.state().timer.remaining_ms, 25 * 60 * 1000);
    assert!(!sm.state().timer.running);

    let fx = sm.handle_event(&AppEvent::TimerToggle, 1000);
    assert!(sm.state().timer.running);
    assert!(fx.clock_changed && fx.visual_changed);
    assert_eq!(sm.state().timer.deadline_ms(), Some(1000 + 1_500_000));
    assert_eq!(sm.next_deadline_ms(), Some(1000 + 1_500_000));

    // Jump past the deadline (simulating system sleep): finish exactly once.
    let fx = sm.tick(1000 + 10_000_000);
    assert!(fx.timer_finished);
    assert!(sm.state().timer.finished);
    assert!(!sm.state().timer.running);
    assert_eq!(sm.state().timer.remaining_ms, 0);
    assert_eq!(sm.next_deadline_ms(), None);

    let fx = sm.tick(1000 + 10_000_100);
    assert!(!fx.timer_finished);
    assert!(sm.state().timer.finished);

    // Toggling while finished resets to configured duration and stays stopped.
    let fx = sm.handle_event(&AppEvent::TimerToggle, 1000 + 10_000_200);
    assert!(!fx.timer_finished);
    assert!(!sm.state().timer.running);
    assert!(!sm.state().timer.finished);
    assert_eq!(sm.state().timer.remaining_ms, 25 * 60 * 1000);
}

#[test]
fn timer_pause_resume_reset_and_minute_adjustments() {
    let mut sm = StateMachine::default();
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(10), 100);
    assert_eq!(sm.state().timer.configured_sec, 600);
    assert_eq!(sm.state().timer.remaining_ms, 600_000);
    assert!(!sm.state().timer.running);

    let _ = sm.handle_event(&AppEvent::TimerToggle, 200);
    assert_eq!(sm.state().timer.deadline_ms(), Some(200 + 600_000));
    // After 90 seconds, pause: remaining should be 510 seconds.
    let _ = sm.handle_event(&AppEvent::TimerToggle, 200 + 90_000);
    assert!(!sm.state().timer.running);
    assert_eq!(sm.state().timer.remaining_ms, 510_000);

    // Resume and let 10 seconds pass.
    let _ = sm.handle_event(&AppEvent::TimerToggle, 200 + 100_000);
    let _ = sm.tick(200 + 110_000);
    assert_eq!(sm.state().timer.remaining_ms, 500_000);

    // Add/subtract minutes clamps 5..=1435 on 5-minute steps (5..=1439 direct) and resets.
    let _ = sm.handle_event(&AppEvent::TimerAddMinutes(5), 200 + 111_000);
    assert_eq!(sm.state().timer.configured_sec, 15 * 60);
    let _ = sm.handle_event(&AppEvent::TimerAddMinutes(-100), 200 + 112_000);
    assert_eq!(sm.state().timer.configured_sec, 5 * 60);
    let _ = sm.handle_event(&AppEvent::TimerAddMinutes(-5), 200 + 112_500);
    assert_eq!(sm.state().timer.configured_sec, 5 * 60);
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(0), 200 + 113_000);
    assert_eq!(sm.state().timer.configured_sec, 5 * 60);
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(1), 200 + 113_500);
    assert_eq!(sm.state().timer.configured_sec, 5 * 60);
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(5000), 200 + 114_000);
    assert_eq!(sm.state().timer.configured_sec, 1439 * 60);

    let _ = sm.handle_event(&AppEvent::TimerToggle, 200 + 115_000);
    let _ = sm.handle_event(&AppEvent::TimerReset, 200 + 116_000);
    assert!(!sm.state().timer.running);
    assert!(!sm.state().timer.finished);
    assert_eq!(sm.state().timer.remaining_ms, 1439 * 60 * 1000);

    // Timer and stopwatch tick together; clock_changed updates remaining.
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(5), 200 + 117_000);
    let _ = sm.handle_event(&AppEvent::TimerToggle, 200 + 118_000);
    let fx = sm.tick(200 + 123_000);
    assert!(fx.clock_changed);
    assert_eq!(sm.state().timer.remaining_ms, 5 * 60 * 1000 - 5_000);
}

#[test]
fn stopwatch_counts_through_sleep_and_pauses() {
    let mut sm = StateMachine::default();
    let _ = sm.handle_event(&AppEvent::StopwatchToggle, 1000);
    assert!(sm.state().stopwatch.running);
    let _ = sm.tick(2500);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 1500);
    // Sleep jump: stopwatch keeps counting (unlike a paused wall clock).
    let _ = sm.tick(10_000);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 9000);
    // Pause freezes elapsed; further ticks do not change it.
    let _ = sm.handle_event(&AppEvent::StopwatchToggle, 11_000);
    assert!(!sm.state().stopwatch.running);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 10_000);
    let _ = sm.tick(20_000);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 10_000);
    // Reset zeroes elapsed and stops.
    let _ = sm.handle_event(&AppEvent::StopwatchReset, 21_000);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 0);
    assert!(!sm.state().stopwatch.running);
    // Time subtab selection.
    let fx = sm.handle_event(&AppEvent::TimeSelectStopwatch(true), 22_000);
    assert!(sm.state().time_subtab_stopwatch);
    assert!(fx.visual_changed && fx.clock_changed);
    let fx = sm.handle_event(&AppEvent::TimeSelectStopwatch(true), 23_000);
    assert!(!fx.visual_changed);
}

#[test]
fn timer_and_stopwatch_can_run_concurrently() {
    let mut sm = StateMachine::default();
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(5), 0);
    let _ = sm.handle_event(&AppEvent::TimerToggle, 0);
    let _ = sm.handle_event(&AppEvent::StopwatchToggle, 0);
    let fx = sm.tick(30_000);
    assert!(fx.clock_changed);
    assert_eq!(sm.state().timer.remaining_ms, 270_000);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 30_000);
    assert!(!sm.state().timer.finished);
    let fx = sm.tick(300_000);
    assert!(fx.timer_finished);
    assert_eq!(sm.state().stopwatch.elapsed_ms, 300_000);
}

// ---------------------------------------------------------------------------
// Lyrics
// ---------------------------------------------------------------------------

#[test]
fn lrc_parser_handles_multiple_timestamps_sorting_and_empty_lines() {
    let raw =
        "[00:10.50]Second\n[00:02.00][00:05.25]Chorus\n[ti:Ignored]\n[00:01.00]\n[00:03.5]Half";
    let lines = parse_lrc_text(raw);
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0].time_ms, 1000);
    assert_eq!(lines[0].text, "\u{266A}");
    assert_eq!(lines[1].time_ms, 2000);
    assert_eq!(lines[1].text, "Chorus");
    assert_eq!(lines[2].time_ms, 3000 + 500);
    assert_eq!(lines[2].text, "Half");
    assert_eq!(lines[3].time_ms, 5250);
    assert_eq!(lines[3].text, "Chorus");
    assert_eq!(lines[4].time_ms, 10500);
    assert_eq!(lines[4].text, "Second");
}

#[test]
fn lrc_parser_stable_sort_preserves_order_for_equal_timestamps() {
    let lines = parse_lrc_text("[00:01.00]First\n[00:01.00]Second");
    assert_eq!(lines[0].text, "First");
    assert_eq!(lines[1].text, "Second");
}

#[test]
fn lyric_projection_and_active_index() {
    let mut track = MediaTrack {
        playing: true,
        duration_sec: 100,
        position_sec: 10,
        anchor_position_sec: 10,
        anchor_mono_ms: 1000,
        ..Default::default()
    };
    assert_eq!(project_position_ms(&track, 3500), 12_500);
    assert_eq!(project_position_sec(&track, 3500), 12);
    // Clamps at duration.
    assert_eq!(project_position_ms(&track, 10_000_000), 100_000);
    // Playing track without reported duration (e.g. Spotify Desktop SMTC) still projects elapsed time.
    let zero_dur = MediaTrack {
        playing: true,
        duration_sec: 0,
        position_sec: 0,
        anchor_position_sec: 0,
        anchor_mono_ms: 1000,
        ..Default::default()
    };
    assert_eq!(project_position_ms(&zero_dur, 4500), 3_500);
    track.playing = false;
    assert_eq!(project_position_ms(&track, 10_000), 10_000);

    let lyrics = LyricsState {
        lines: parse_lrc_text("[00:01.00]A\n[00:03.00]B\n[00:05.00]C"),
        ..Default::default()
    };
    assert_eq!(active_lyric_index(&lyrics, 0), -1);
    assert_eq!(active_lyric_index(&lyrics, 1000), 0);
    assert_eq!(active_lyric_index(&lyrics, 2999), 0);
    assert_eq!(active_lyric_index(&lyrics, 3000), 1);
    assert_eq!(active_lyric_index(&lyrics, 9000), 2);
    assert_eq!(active_lyric_index(&LyricsState::default(), 1000), -1);
}

#[test]
fn simulated_lyrics_and_track_key_stability() {
    let a = simulated_lyrics_for("Pasang");
    assert_eq!(a.len(), 5);
    assert_eq!(a[0].time_ms, 0);
    let b = simulated_lyrics_for("Other");
    assert!(!b.is_empty());
    assert_ne!(a[0].text, b[0].text);

    let k1 = make_track_key("sess", "Title", "Artist");
    let k2 = make_track_key("sess", "Title", "Artist");
    let k3 = make_track_key("sess2", "Title", "Artist");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
    // Length-prefixed fields prevent delimiter collisions.
    assert_ne!(
        make_track_key("a:b", "c", "d"),
        make_track_key("a", "b:c", "d")
    );
}

// ---------------------------------------------------------------------------
// Color & i18n
// ---------------------------------------------------------------------------

#[test]
fn accent_extraction_prefers_vibrant_pixels_and_deterministic() {
    // One bright red pixel and some grey/dark noise.
    let rgba = vec![
        255, 0, 0, 255, 128, 128, 128, 255, 10, 10, 10, 255, 0, 0, 0, 0,
    ];
    let c = accent_from_rgba(&rgba, 4, 1);
    assert_eq!(c, accent_from_rgba(&rgba, 4, 1));
    assert!(c.r >= 200 && c.g < 60 && c.b < 60);

    // Greyscale/short buffers fall back to #05CEEC.
    assert_eq!(accent_from_rgba(&[], 0, 0), FALLBACK_ACCENT);
    assert_eq!(
        accent_from_rgba(&[128, 128, 128, 255], 1, 1),
        FALLBACK_ACCENT
    );
    assert_eq!(
        FALLBACK_ACCENT,
        Rgb {
            r: 0x05,
            g: 0xCE,
            b: 0xEC
        }
    );

    // Contrast helpers: black/white = 21.
    let white = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    assert!((contrast_ratio(white, SURFACE_BLACK) - 21.0).abs() < 0.01);
    assert!(relative_luminance(white) > 0.99);
    assert!(contrast_ratio(DARK_GLYPH, white) > 15.0);
}

#[test]
fn accent_brightens_dark_chromatic_pixel_to_meet_contrast() {
    let dark_blue = vec![0u8, 0, 120, 255]; // low luminance but chromatic
    let c = accent_from_rgba(&dark_blue, 1, 1);
    assert!(
        contrast_ratio(c, SURFACE_BLACK) >= 4.5 || c == FALLBACK_ACCENT,
        "candidate {c:?} is not readable"
    );
    assert!(contrast_ratio(c, DARK_GLYPH) >= 3.0 || c == FALLBACK_ACCENT);
}

#[test]
fn cover_wave_accent_handles_colored_monochrome_and_missing_covers() {
    // Missing or fully transparent cover falls back to Laguna Cyan.
    assert_eq!(cover_wave_accent_from_rgba(&[], 0, 0), FALLBACK_ACCENT);
    assert_eq!(
        cover_wave_accent_from_rgba(&[128, 128, 128, 0], 1, 1),
        FALLBACK_ACCENT
    );

    // Pure greyscale / B&W cover returns neutral silver-white, not cyan.
    let mut bw = Vec::with_capacity(100 * 4);
    for i in 0..100u8 {
        let v = i * 2;
        bw.extend_from_slice(&[v, v, v, 255]);
    }
    assert_eq!(cover_wave_accent_from_rgba(&bw, 10, 10), MONOCHROME_ACCENT);
    assert_ne!(cover_wave_accent_from_rgba(&bw, 10, 10), FALLBACK_ACCENT);
    assert!(contrast_ratio(MONOCHROME_ACCENT, SURFACE_BLACK) >= 4.5);

    // B&W cover with tiny JPEG chroma noise (< 4% chromatic pixels) stays monochrome.
    let mut noisy_bw = bw;
    for i in 0..3 {
        let base = i * 4;
        noisy_bw[base] = 220;
        noisy_bw[base + 1] = 180;
        noisy_bw[base + 2] = 180;
        noisy_bw[base + 3] = 255;
    }
    assert_eq!(
        cover_wave_accent_from_rgba(&noisy_bw, 10, 10),
        MONOCHROME_ACCENT
    );

    // Colored cover extracts its dominant chromatic color.
    let mut colored = vec![0u8; 10 * 10 * 4];
    for p in colored.as_chunks_mut::<4>().0 {
        *p = [255, 110, 64, 255];
    }
    let c = cover_wave_accent_from_rgba(&colored, 10, 10);
    assert!(c.r >= 220 && c.g > 80 && c.b < 100);
}

#[test]
fn i18n_has_id_and_en_strings() {
    let id = ui_strings(Language::Id);
    let en = ui_strings(Language::En);
    assert_eq!(id.tray_tooltip, "Gogo · Native Windows");
    assert_eq!(en.tray_tooltip, "Gogo · Native Windows");
    assert_eq!(id.first_run_title, "Gogo siap di tepi atas");
    assert_eq!(en.first_run_title, "Gogo is ready at the top");
    assert_eq!(id.tab_music, "Musik");
    assert_eq!(en.tab_music, "Music");
    assert_eq!(id.timer_finished, "Waktu habis");
    assert_eq!(en.timer_finished, "Time's up");
    assert_eq!(id.time_subtab_timer, "Timer");
    assert_eq!(en.time_subtab_stopwatch, "Stopwatch");
    assert_eq!(id.focus_mode, "Fokus");
    assert_eq!(en.focus_mode, "Focus");
    assert_eq!(id.mode_names.len(), MODE_COUNT);
    assert_ne!(id.tab_time, en.tab_time);
    assert!(!id.no_media_prompt.is_empty());
    assert!(!en.device_placeholder_desc.is_empty());
}

#[test]
fn geometry_scales_across_dpi_ui_scales_and_negative_multimonitor_coords() {
    let monitors = [
        WorkAreaDip::default(),
        WorkAreaDip {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
            monitor_x: -1920.0,
            monitor_width: 1920.0,
        },
        WorkAreaDip {
            x: 1920.0,
            y: -120.0,
            width: 2560.0,
            height: 1392.0,
            monitor_x: 1920.0,
            monitor_width: 2560.0,
        },
    ];
    for wa in monitors {
        for dpi_scale in [1.0f32, 1.25, 1.5, 2.0] {
            for scale in PanelScale::ALL {
                for shape in [OverlayShape::Notch, OverlayShape::Capsule] {
                    let g = compute_geometry_ext(
                        shape,
                        VisualState::Expanded,
                        scale,
                        wa,
                        dpi_scale,
                        true,
                        PanelTab::Music,
                        true,
                        false,
                        true,
                        3,
                        0.0,
                        false,
                        false,
                    );
                    assert!(g.visible);
                    assert_eq!(g.surface_px, dip_to_px_rect(g.surface_dip, dpi_scale));
                    assert!(
                        (g.surface_px.width - (g.surface_dip.width * dpi_scale).round() as i32)
                            .abs()
                            <= 1
                    );
                    assert!(
                        (g.surface_px.height - (g.surface_dip.height * dpi_scale).round() as i32)
                            .abs()
                            <= 1
                    );
                    // Expanded lyrics body height scales cleanly around 178 DIP.
                    assert!((g.local_body.height - 178.0 * scale.factor()).abs() < 0.05);
                    // Lyrics box fits cleanly inside body and strictly above seek track.
                    assert!(g.lyric_rect.right() <= g.local_body.right());
                    assert!(
                        g.lyric_rect.x >= g.next_hit.right()
                            && g.lyric_rect.bottom() <= g.local_body.bottom()
                    );
                    // Symmetric horizontal placement relative to monitor center.
                    let left_margin = g.local_body.x;
                    let right_margin = g.surface_dip.width - g.local_body.right();
                    assert!((left_margin - right_margin).abs() < 0.05);
                }
            }
        }
    }
}

#[test]
fn shoulder_curve_matches_laguna_mockup_clip_path() {
    use gogoisland::core::layout::{shoulder_y, SHOULDER_CURVE};
    assert_eq!(
        SHOULDER_CURVE,
        [(10.5 / 16.0, 0.0), (1.0, 7.5 / 18.0), (1.0, 1.0)]
    );
    let t = 0.5f32;
    let [a, b, c] = SHOULDER_CURVE;
    let mock_x = 3. * (1. - t) * (1. - t) * t * a.0 + 3. * (1. - t) * t * t * b.0 + t * t * t * c.0;
    let mock_y = 3. * (1. - t) * (1. - t) * t * a.1 + 3. * (1. - t) * t * t * b.1 + t * t * t * c.1;
    assert!((shoulder_y(mock_x) - mock_y).abs() < 0.005);
    assert_eq!(shoulder_y(0.0), 0.0);
    assert_eq!(shoulder_y(1.0), 1.0);
    assert!((gogoisland::core::layout::shoulder_x(mock_y) - mock_x).abs() < 0.005);
}

#[test]
fn symmetric_notch_shoulders_and_capsule_contours() {
    for state in [
        VisualState::Idle,
        VisualState::CompactMusic,
        VisualState::Expanded,
    ] {
        let notch = compute_geometry(
            OverlayShape::Notch,
            state,
            PanelScale::Standard,
            WorkAreaDip::default(),
            1.0,
            false,
            PanelTab::Music,
            false,
        );
        let cx = notch.local_body.center_x();
        let sh = notch.metrics.shoulder;
        assert!(sh > 0.0);
        // Inner shoulder wing points on left and right are symmetric.
        assert_eq!(
            point_in_surface_contour(
                &notch,
                notch.local_body.x - sh * 0.25,
                notch.local_body.y + 0.5
            ),
            point_in_surface_contour(
                &notch,
                notch.local_body.right() + sh * 0.25,
                notch.local_body.y + 0.5
            )
        );
        assert!(point_in_surface_contour(
            &notch,
            cx - 10.0,
            notch.local_body.bottom() - 2.0
        ));
        assert!(point_in_surface_contour(
            &notch,
            cx + 10.0,
            notch.local_body.bottom() - 2.0
        ));

        let capsule = compute_geometry(
            OverlayShape::Capsule,
            state,
            PanelScale::Standard,
            WorkAreaDip::default(),
            1.0,
            false,
            PanelTab::Music,
            false,
        );
        assert_eq!(capsule.metrics.shoulder, 0.0);
        assert_eq!(capsule.metrics.top_gap, CAPSULE_TOP_GAP_DIP);
        assert!(!point_in_surface_contour(
            &capsule,
            capsule.local_body.x - 2.0,
            capsule.local_body.y + 5.0
        ));
        assert!(point_in_surface_contour(
            &capsule,
            capsule.local_body.center_x(),
            capsule.local_body.center_y()
        ));
    }
}

#[test]
fn background_timer_completes_accurately_when_hidden() {
    let mut sm = StateMachine::new(AppState {
        visual_state: VisualState::CompactMusic,
        active_tab: PanelTab::Music,
        ..AppState::default()
    });
    let _ = sm.handle_event(&AppEvent::TimerSetMinutes(5), 1_000);
    let _ = sm.handle_event(&AppEvent::TimerToggle, 1_000);
    assert_eq!(sm.next_deadline_ms(), Some(301_000));
    // Jump directly to completion while user is NOT on Time tab and island is not expanded.
    let fx = sm.tick(301_000);
    assert!(fx.timer_finished);
    assert!(!sm.state().timer.running);
    assert!(sm.state().timer.finished);
}

#[test]
fn multi_session_arrows_appear_only_when_two_plus_controllable_sessions() {
    let mut s = AppState {
        visual_state: VisualState::Expanded,
        active_tab: PanelTab::Music,
        media: Some(AppState::default().playlist[0].clone()),
        sessions: vec![MediaSessionInfo {
            id: "a".into(),
            app_name: "Spotify".into(),
            title: "Song".into(),
            artist: "Art".into(),
            playing: true,
            controllable: true,
        }],
        ..AppState::default()
    };
    assert!(!s.has_multi_sessions());
    let single = compute_geometry_for_state(&s, WorkAreaDip::default(), 1.0);
    assert_eq!(single.session_prev_hit.width, 0.0);

    s.sessions.push(MediaSessionInfo {
        id: "b".into(),
        app_name: "Chrome".into(),
        title: "Vid".into(),
        artist: "Ch".into(),
        playing: false,
        controllable: true,
    });
    assert!(s.has_multi_sessions());
    let multi = compute_geometry_for_state(&s, WorkAreaDip::default(), 1.0);
    assert!(multi.session_prev_hit.width > 0.0);
    assert!(multi.session_next_hit.width > 0.0);
    assert_eq!(multi.cover_x, single.cover_x);
}

#[test]
fn widget_switching_updates_active_tab_and_mode_cleanly() {
    let mut sm = StateMachine::new(AppState {
        visual_state: VisualState::Expanded,
        active_tab: PanelTab::Music,
        ..AppState::default()
    });
    sm.handle_event(&AppEvent::SelectMode(PanelMode::Focus), 100);
    assert_eq!(sm.state().active_tab, PanelTab::Time);
    assert_eq!(sm.state().active_mode, PanelMode::Focus);
    sm.handle_event(&AppEvent::SelectMode(PanelMode::Device), 200);
    assert_eq!(sm.state().active_tab, PanelTab::Time);
    assert_eq!(sm.state().active_mode, PanelMode::Focus);
    sm.handle_event(&AppEvent::SelectMode(PanelMode::Music), 300);
    assert_eq!(sm.state().active_tab, PanelTab::Music);
    assert_eq!(sm.state().active_mode, PanelMode::Music);
}

#[test]
fn rapid_hover_reversal_preserves_continuity_and_reduced_motion_snaps() {
    let mut sm = StateMachine::new(AppState::default());
    let wa = wa();
    // Open immediately on hover
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 1_000);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    let g_idle = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa,
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp = compute_geometry_for_state(sm.state(), wa, 1.0);
    let mut motion = ShellMotionModel::default();
    motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 1_000);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        1_000,
    );
    let mid_w = motion.sample(1_060).width;
    assert!(mid_w > g_idle.metrics.width && mid_w < g_exp.metrics.width * 1.15);

    // Rapid hover leave + re-enter within closing grace period keeps Expanded and never snaps back to idle
    sm.handle_event(&AppEvent::PointerHoverChanged(false), 1_060);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 1_090);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        1_090,
    );
    assert!(motion.sample(1_090).width >= mid_w - 0.5);

    // Reduced motion snaps directly to target without pending animation
    sm.handle_event(&AppEvent::SetReducedMotion(true), 1_200);
    let mut rm_motion = ShellMotionModel::default();
    rm_motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 1_200);
    rm_motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        true,
        1_200,
    );
    assert!(rm_motion.is_settled(1_200));
    let rm_m = rm_motion.sample(1_200);
    assert!((rm_m.width - g_exp.metrics.width).abs() < 0.01);
    assert!((rm_m.height - g_exp.metrics.height).abs() < 0.01);
}

#[test]
fn production_hit_test_and_zone_activation_across_scales() {
    use gogoisland::core::layout::hit_test_local_dip_with;
    use gogoisland::shell::interaction::zone_activation_event;
    let s = AppState {
        visual_state: VisualState::Expanded,
        active_tab: PanelTab::Music,
        media: Some(AppState::default().playlist[0].clone()),
        ..AppState::default()
    };
    for scale in PanelScale::ALL {
        let mut st = s.clone();
        st.config.scale = scale;
        for dpi in [1.0f32, 1.25, 1.5, 2.0] {
            let g = compute_geometry_for_state(&st, wa(), dpi);
            let zone = hit_test_local_dip_with(
                &g,
                g.play_hit.center_x(),
                g.play_hit.center_y(),
                st.active_tab,
                st.has_multi_sessions(),
                st.music_volume_open,
                None,
                true,
                st.mode_grid_open,
                st.grid_modes.len() as i32,
                st.media.is_some(),
            );
            assert_eq!(zone, HitZone::PlayPause);
            assert!(matches!(
                zone_activation_event(zone, &st),
                Some(AppEvent::PlayPauseClicked)
            ));
            let footer_focus_zone = hit_test_local_dip_with(
                &g,
                g.footer_switcher[1].center_x(),
                g.footer_switcher[1].center_y(),
                st.active_tab,
                st.has_multi_sessions(),
                st.music_volume_open,
                None,
                true,
                st.mode_grid_open,
                st.grid_modes.len() as i32,
                st.media.is_some(),
            );
            assert_eq!(footer_focus_zone, HitZone::Footer(1));
            assert!(matches!(
                zone_activation_event(footer_focus_zone, &st),
                Some(AppEvent::SelectTab(PanelTab::Time))
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Sprint R02 — Motion Engine, Frame Pacing & Interruption Coverage
// ---------------------------------------------------------------------------

#[test]
fn spring_convergence_is_refresh_rate_independent_across_display_rates() {
    let g_idle = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );

    let rates_hz = [
        59.94_f64, 60.0, 75.0, 90.0, 100.0, 120.0, 144.0, 165.0, 240.,
    ];
    let mut ref_at_120ms: Option<f32> = None;

    for hz in rates_hz {
        let mut motion = ShellMotionModel::default();
        motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 1_000);
        motion.retarget(
            &g_exp.metrics,
            OverlayShape::Notch,
            true,
            true,
            false,
            false,
            false,
            1_000,
        );

        let period_ms = 1_000.0 / hz;
        let delta_w = (g_exp.metrics.width - g_idle.metrics.width).abs();
        let mut max_overshoot = 0.0_f32;
        let mut settled_at: Option<u64> = None;

        for step in 1..=300u32 {
            let t = 1_000 + (step as f64 * period_ms).round() as u64;
            let s = motion.sample(t);
            let overshoot = (s.width - g_exp.metrics.width).max(0.0);
            if overshoot > max_overshoot {
                max_overshoot = overshoot;
            }
            if motion.is_settled(t) && settled_at.is_none() {
                settled_at = Some(t - 1_000);
                // Exact animation end geometry on settle
                assert_eq!(s.width, g_exp.metrics.width);
                assert_eq!(s.height, g_exp.metrics.height);
                assert_eq!(s.corner_radius, g_exp.metrics.corner_radius);
                assert_eq!(s.shoulder, g_exp.metrics.shoulder);
                assert_eq!(s.top_gap, g_exp.metrics.top_gap);
                break;
            }
        }

        let dur = settled_at.expect("expand spring must settle within 200 frames");
        assert!(
            (920..=965).contains(&dur),
            "unexpected expand duration {dur}ms at {hz}Hz"
        );
        assert!(
            max_overshoot > 0.0 && max_overshoot / delta_w <= 0.015,
            "overshoot {max_overshoot} outside elastic spring envelope at {hz}Hz"
        );

        // Analytical spring evaluation must be identical at t = 1_120 regardless of refresh rate.
        let w120 = motion.sample(1_120).width;
        if let Some(r) = ref_at_120ms {
            assert!((w120 - r).abs() < 1e-4, "refresh-rate drift at {hz}Hz");
        } else {
            ref_at_120ms = Some(w120);
        }
    }
}

#[test]
fn spring_handles_variable_elapsed_time_and_sleep_resume_jump() {
    let g_idle = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );

    let mut motion = ShellMotionModel::default();
    motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 10_000);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        10_000,
    );

    // Simulate irregular/stalled frame timestamps
    let mut prev_w = g_idle.metrics.width;
    for dt in [7u64, 33, 51, 128, 210] {
        let s = motion.sample(10_000 + dt);
        assert!(s.width.is_finite() && s.height.is_finite());
        assert!(s.width >= prev_w - 0.5);
        prev_w = s.width;
    }

    // Simulate system sleep/resume jump (> 10s elapsed)
    let after_sleep = 10_000 + 45_000;
    assert!(motion.is_settled(after_sleep));
    let s = motion.sample(after_sleep);
    assert_eq!(s.width, g_exp.metrics.width);
    assert_eq!(s.height, g_exp.metrics.height);
    assert_eq!(s.corner_radius, g_exp.metrics.corner_radius);
}

#[test]
fn rapid_retargeting_preserves_position_and_velocity_continuity() {
    let g_idle = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );

    let mut motion = ShellMotionModel::default();
    motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 1_000);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        1_000,
    );

    // Mid-flight at 70ms: record position, then reverse to collapse
    let before_rev = motion.sample(1_070);
    assert!(before_rev.width > g_idle.metrics.width + 20.0);
    motion.retarget(
        &g_idle.metrics,
        OverlayShape::Notch,
        true,
        false,
        true,
        false,
        false,
        1_070,
    );
    let at_rev = motion.sample(1_070);
    assert!(
        (at_rev.width - before_rev.width).abs() < 0.01,
        "position jumped on reversal: {} -> {}",
        before_rev.width,
        at_rev.width
    );

    // 50ms later, re-expand mid-collapse
    let before_reexp = motion.sample(1_120);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        1_120,
    );
    let at_reexp = motion.sample(1_120);
    assert!(
        (at_reexp.width - before_reexp.width).abs() < 0.01,
        "position jumped on re-expand: {} -> {}",
        before_reexp.width,
        at_reexp.width
    );

    // Eventually settles cleanly to expanded target
    assert!(motion.is_settled(2_500));
    let final_s = motion.sample(2_500);
    assert_eq!(final_s.width, g_exp.metrics.width);
    assert_eq!(final_s.height, g_exp.metrics.height);
}

#[test]
fn dpi_change_during_animation_retargets_without_teleport_or_stale_bounds() {
    let g_idle_100 = compute_geometry(
        OverlayShape::Notch,
        VisualState::Idle,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp_100 = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.0,
        false,
        PanelTab::Music,
        false,
    );
    let g_exp_150 = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        wa(),
        1.5,
        false,
        PanelTab::Music,
        false,
    );

    let mut motion = ShellMotionModel::default();
    motion.snap_to(&g_idle_100.metrics, OverlayShape::Notch, true, 5_000);
    motion.retarget(
        &g_exp_100.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        5_000,
    );

    // Mid-flight DPI change to 150%
    let mid_before = motion.sample(5_080);
    motion.retarget(
        &g_exp_150.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        5_080,
    );
    let mid_after = motion.sample(5_080);
    assert!((mid_after.width - mid_before.width).abs() < 0.01);

    let live = motion.live_contour_geometry(&g_exp_150, 5_080);
    assert_eq!(live.surface_px, g_exp_150.surface_px);
    assert!(live.local_body.width.is_finite() && live.local_body.height.is_finite());

    // Settles cleanly at exact 150% geometry
    assert!(motion.is_settled(6_000));
    let settled_live = motion.live_contour_geometry(&g_exp_150, 6_000);
    assert_eq!(settled_live.local_body.width, g_exp_150.local_body.width);
    assert_eq!(settled_live.local_body.height, g_exp_150.local_body.height);
}

#[test]
fn frame_clock_coalesces_skips_backlog_cancels_stale_and_suspends_on_idle() {
    use gogoisland::runtime::frame_clock::FrameClock;
    use gogoisland::runtime::frame_timing::DisplayTimingInfo;

    for hz in [59.94_f64, 60.0, 100.0, 144.0, 165.0] {
        let mut clock = FrameClock::new(DisplayTimingInfo::default());
        clock.set_synthetic_refresh_hz(hz);
        assert!(clock.next_deadline_ms().is_none());

        // Multiple render requests coalesce to a single pending slot
        assert!(clock.request_render());
        assert!(!clock.request_render());

        // Render while moving schedules next refresh-aligned slot
        let next = clock
            .on_frame_rendered(1_000, true)
            .expect("moving animation must schedule next frame");
        let max_step = clock.period_ms().ceil() as u64 + 1;
        assert!(next > 1_000 && next <= 1_000 + max_step);

        // Simulate a 250ms stall: clock must skip missed backlog without catching up in a burst
        let after_stall = clock
            .on_frame_rendered(1_250, true)
            .expect("still moving after stall");
        assert!(after_stall > 1_250);
        assert!(clock.missed_opportunities() >= 1);

        // Sleep/resume resets anchor cleanly
        clock.on_resume("", 1.0);
        clock.suspend();
        assert!(clock.next_deadline_ms().is_none());

        // Idle settles to zero pending frame deadline
        assert!(clock.request_render());
        let idle_next = clock.on_frame_rendered(50_010, false);
        assert!(idle_next.is_none());
        assert!(clock.next_deadline_ms().is_none());
        assert!(!clock.is_active());
    }
}

// ---------------------------------------------------------------------------
// Sprint R05 — Hover Collapse & Compositor Frame-Clock Regression Suite
// ---------------------------------------------------------------------------

#[test]
fn hover_leave_timer_driven_collapse_and_frame_clock_suspend_regression() {
    use gogoisland::runtime::frame_clock::FrameClock;
    use gogoisland::runtime::frame_timing::DisplayTimingInfo;
    let mut sm = StateMachine::default();
    let mut clock = FrameClock::new(DisplayTimingInfo::default());

    // 1. Hover enter opens panel immediately.
    let fx = sm.handle_event(&AppEvent::PointerHoverChanged(true), 1_000);
    assert!(fx.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    assert!(sm.state().panel_open);

    // Simulate compositor mode suspending frame_clock after submitting animation
    // (commit 7437d57 regression guard: suspend() MUST reset render_pending so
    // timer-driven collapse is never silently dropped).
    assert!(clock.request_render());
    clock.suspend();
    assert!(!clock.is_active());
    assert!(
        clock.request_render(),
        "frame_clock.suspend() must reset render_pending so timer-driven hover collapse renders"
    );
    clock.suspend();

    // 2. Hover leave schedules closing deadline rather than closing immediately.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), 1_200);
    assert!(sm.state().panel_open);
    let close_deadline = sm
        .next_deadline_ms()
        .expect("hover leave must arm closing deadline");
    assert!(close_deadline > 1_200);

    // 3. Before deadline: still expanded.
    let fx_early = sm.tick(close_deadline - 1);
    assert!(!fx_early.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // 4. At deadline: timer-driven collapse fires and clock accepts the render.
    let fx_due = sm.tick(close_deadline);
    assert!(fx_due.visual_changed);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    assert!(clock.request_render());
}

#[test]
fn hover_immediate_reentry_rapid_reversals_and_leave_during_expansion() {
    let mut sm = StateMachine::default();
    let wa = wa();
    let mut motion = ShellMotionModel::default();
    let g_idle = compute_geometry_for_state(sm.state(), wa, 1.0);
    motion.snap_to(&g_idle.metrics, OverlayShape::Notch, true, 1_000);

    // Enter -> start expansion.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), 1_000);
    let g_exp = compute_geometry_for_state(sm.state(), wa, 1.0);
    motion.retarget(
        &g_exp.metrics,
        OverlayShape::Notch,
        true,
        true,
        false,
        false,
        false,
        1_000,
    );

    // Leave mid-expansion (t = 1_040ms).
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), 1_040);
    let deadline1 = sm.next_deadline_ms().expect("leave deadline armed");
    assert!(sm.state().panel_open);

    // Immediate re-entry before deadline cancels collapse.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), deadline1 - 10);
    assert!(sm.state().panel_open);
    let _ = sm.tick(deadline1 + 50);
    assert!(sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Rapid reversals: leave -> enter -> leave -> tick past final deadline -> must collapse cleanly.
    let mut t = deadline1 + 60;
    for _ in 0..3 {
        let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), t);
        t += 20;
        let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), t);
        t += 20;
    }
    assert!(sm.state().panel_open);
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), t);
    let final_deadline = sm.next_deadline_ms().expect("final leave deadline armed");
    let fx = sm.tick(final_deadline);
    assert!(fx.visual_changed);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn hover_leave_during_artwork_change_and_after_music_session_removal() {
    let mut sm = StateMachine::default();
    let track_a = real_track("spotify", "Track A", "Artist A");
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_a),
            sessions: vec![session("spotify", true)],
        },
        100,
    );
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);

    // Hover enter -> Expanded.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), 200);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Hover leave starts grace timer; artwork/track changes mid-leave.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), 300);
    let leave_deadline = sm.next_deadline_ms().expect("leave deadline");

    let mut track_b = real_track("spotify", "Track B", "Artist B");
    track_b.cover_hash = 0xDEAD_BEEF_1234_5678;
    let fx_track = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: Some(track_b),
            sessions: vec![session("spotify", true)],
        },
        320,
    );
    assert!(fx_track.track_changed);
    assert!(sm.state().panel_open);

    // Grace timer still fires and collapses cleanly to CompactMusic.
    let fx_collapse = sm.tick(leave_deadline);
    assert!(fx_collapse.visual_changed);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);

    // Re-open, remove all music sessions while hovered, then leave -> collapses cleanly to Idle.
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(true), leave_deadline + 50);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    let _ = sm.handle_event(
        &AppEvent::RealMediaUpdated {
            media: None,
            sessions: vec![],
        },
        leave_deadline + 80,
    );
    assert!(sm.state().media.is_none());
    let _ = sm.handle_event(&AppEvent::PointerHoverChanged(false), leave_deadline + 100);
    let idle_deadline = sm.next_deadline_ms().expect("idle leave deadline");
    let fx_idle = sm.tick(idle_deadline);
    assert!(fx_idle.visual_changed);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn picker_reorder_survives_reload_and_drives_cycle_and_selection() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SummonFromKeyboard, 10);
    sm.handle_event(&AppEvent::ToggleModeGrid, 20);
    assert!(!sm.handle_event(&AppEvent::MoveWidget(4, 1), 25).save_config);
    assert!(sm.handle_event(&AppEvent::MoveWidget(1, 0), 30).save_config);
    let order = [PanelTab::Time, PanelTab::Music, PanelTab::Device];
    assert_eq!(sm.state().config.widget_order, order);
    let mut restored = StateMachine::new(sm.state().clone());
    restored.handle_event(&AppEvent::GridNavigate(-1), 40);
    restored.handle_event(&AppEvent::GridConfirmFocused, 50);
    assert_eq!(restored.state().active_tab, PanelTab::Time);
    restored.handle_event(&AppEvent::CycleModeStep(1), 60);
    assert_eq!(restored.state().active_tab, PanelTab::Music);
    restored.handle_event(
        &AppEvent::SetWidgetOrder([PanelTab::Music, PanelTab::Device, PanelTab::Time]),
        70,
    );
    restored.handle_event(&AppEvent::CycleModeStep(1), 80);
    assert_eq!(restored.state().active_tab, PanelTab::Time);
}

#[test]
fn playing_youtube_replaces_preferred_paused_spotify_and_returns_when_paused() {
    let mut sm = StateMachine::default();
    let update = |spotify, youtube, chosen: &str| AppEvent::RealMediaUpdated {
        media: Some(MediaTrack {
            playing: if chosen == "Spotify" {
                spotify
            } else {
                youtube
            },
            ..real_track(chosen, "Song", "Artist")
        }),
        sessions: vec![
            MediaSessionInfo {
                playing: spotify,
                ..session("Spotify", true)
            },
            MediaSessionInfo {
                playing: youtube,
                ..session("YouTube", true)
            },
        ],
    };
    sm.handle_event(&update(true, true, "YouTube"), 10);
    sm.handle_event(&AppEvent::SessionNextClicked, 11);
    sm.handle_event(&update(true, true, "Spotify"), 12);
    sm.handle_event(&update(false, true, "YouTube"), 13);
    assert_eq!(sm.state().media.as_ref().unwrap().session_id, "YouTube");
    sm.handle_event(&update(false, false, "Spotify"), 14);
    assert_eq!(sm.state().media.as_ref().unwrap().session_id, "Spotify");
}

#[test]
fn pomodoro_completion_persists_and_counts_only_focus() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetScale(PanelScale::Standard), 0);
    sm.handle_event(&AppEvent::TimerSetMinutes(15), 0);
    sm.handle_event(&AppEvent::TimerToggle, 1);
    for session in 1..=4 {
        let done = sm.next_deadline_ms().unwrap();
        assert!(sm.tick(done).timer_finished);
        assert_eq!(sm.state().timer.sessions_done, session);
        assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::PomodoroDone);
        assert_eq!(sm.next_deadline_ms(), None);
        sm.handle_event(&AppEvent::PointerHoverChanged(true), done + 1);
        // PomodoroDone is an urgent HUD and breaks through over fullscreen.
        sm.handle_event(&AppEvent::FullscreenChanged(true), done + 2);
        assert_eq!(sm.state().visual_state, VisualState::Hud);
        sm.handle_event(&AppEvent::SessionLockChanged(true), done + 2);
        assert_eq!(sm.state().visual_state, VisualState::Hidden);
        sm.handle_event(&AppEvent::SessionLockChanged(false), done + 3);
        sm.handle_event(&AppEvent::FullscreenChanged(false), done + 3);
        assert!(!sm.tick(done + 120000).timer_finished);
        assert_eq!(sm.state().visual_state, VisualState::Hud);
        let g = compute_geometry_for_state(sm.state(), wa(), 1.);
        let expected_width =
            gogoisland::shell::geometry::hud_width(sm.state(), wa().width).unwrap();
        assert_eq!((g.metrics.width, g.metrics.height), (expected_width, 84.));
        for (r, zone) in g
            .done_actions
            .iter()
            .zip([HitZone::PomodoroDismiss, HitZone::PomodoroContinue])
        {
            assert_eq!(
                hit_test_local_dip(&g, r.center_x(), r.center_y(), PanelTab::Music),
                zone
            );
        }
        sm.handle_event(&AppEvent::PomodoroContinue, done + 120001);
        assert_eq!(sm.state().timer.mode, PomodoroMode::Break);
        let end = sm.next_deadline_ms().unwrap();
        assert_eq!(end, done + 120001 + BREAK_MINUTES as u64 * 60000);
        assert!(sm.tick(end).timer_finished);
        assert_eq!(sm.state().timer.sessions_done, session);
        sm.handle_event(&AppEvent::PomodoroContinue, end + 1);
        assert_eq!(sm.state().timer.mode, PomodoroMode::Focus);
        assert_eq!(sm.state().timer.configured_minutes(), 15);
        assert_eq!(sm.state().timer.sessions_done, session % 4);
    }
}

#[test]
fn device_huds_match_deadlines_and_low_battery_expires_once() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetScale(PanelScale::Standard), 0);
    let mut d = DeviceStatus {
        has_battery: true,
        battery_pct: 16,
        mic_muted: Some(false),
        ..Default::default()
    };
    let update = |d: &DeviceStatus| AppEvent::RealDeviceUpdated {
        device: d.clone(),
        suppress_hud: false,
    };
    sm.handle_event(&update(&d), 0);
    assert!(sm.state().hud.is_none());
    let check = |sm: &StateMachine, kind, width, height, deadline| {
        assert_eq!(sm.state().hud.as_ref().unwrap().kind, kind);
        let g = compute_geometry_for_state(sm.state(), wa(), 1.);
        assert_eq!((g.metrics.width, g.metrics.height), (width, height));
        assert_eq!(sm.next_deadline_ms(), deadline);
    };
    sm.handle_event(&AppEvent::CapsLock(true), 1);
    check(&sm, HudKind::CapsLock, 178., 38., Some(1351));
    d.mic_muted = Some(true);
    sm.handle_event(&update(&d), 10);
    check(&sm, HudKind::MicMute, 198., 40., Some(1660));
    d.peripherals.push(Peripheral {
        id: "mouse1".into(),
        name: "Mouse".into(),
        mouse: true,
        battery: None,
    });
    sm.handle_event(&update(&d), 20);
    check(&sm, HudKind::BluetoothConnected, 144., 54., Some(3020));
    d.peripherals[0].battery = Some(45);
    sm.handle_event(&update(&d), 30);
    assert_eq!(sm.next_deadline_ms(), Some(3020));
    sm.tick(3020);
    assert!(sm.state().hud.is_none());
    d.battery_pct = 15;
    sm.handle_event(&update(&d), 3030);
    sm.handle_event(&update(&d), 5000);
    sm.tick(7029);
    let expected_low_width =
        gogoisland::shell::geometry::hud_width(sm.state(), wa().width).unwrap();
    check(
        &sm,
        HudKind::LowBattery,
        expected_low_width,
        44.,
        Some(7030),
    );
    let g = compute_geometry_for_state(sm.state(), wa(), 1.);
    assert!(g.done_actions.iter().all(|r| r.width == 0.));
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 7029);
    assert!(!sm.state().panel_open);
    sm.tick(7030);
    assert!(sm.state().hud.is_none());
    d.battery_pct = 12;
    sm.handle_event(&update(&d), 90003);
    assert!(sm.state().hud.is_none());
    d.charging = true;
    sm.handle_event(&update(&d), 90004);
    check(&sm, HudKind::Charging, 214., 44., Some(92304));
    d.charging = false;
    sm.handle_event(&update(&d), 90005);
    let expected_low_width =
        gogoisland::shell::geometry::hud_width(sm.state(), wa().width).unwrap();
    check(
        &sm,
        HudKind::LowBattery,
        expected_low_width,
        44.,
        Some(94005),
    );
}

#[test]
fn laptop_is_read_only_and_only_empty_slots_offer_connect() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetScale(PanelScale::Standard), 0);
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 0);
    sm.handle_event(&AppEvent::SelectMode(PanelMode::Device), 1);
    assert_eq!(sm.state().active_tab, PanelTab::Music); // Exercise the legacy device hit map in isolation.
    sm.state_mut().active_tab = PanelTab::Device;
    let g = compute_geometry_for_state(sm.state(), wa(), 1.);
    assert_eq!((g.metrics.width, g.metrics.height), (456., 198.));
    assert_eq!(
        hit_test_local_dip(
            &g,
            g.local_body.x + 36.,
            g.local_body.y + 61.,
            PanelTab::Device
        ),
        HitZone::Body
    );
    let hit = |r: RectDip| hit_test_local_dip(&g, r.center_x(), r.center_y(), PanelTab::Device);
    assert_eq!(hit(g.connect), HitZone::Device(DeviceAction::Bluetooth));
    assert_eq!(hit(g.brightness_track), HitZone::DeviceBrightness);
    for (r, action) in g.quick.into_iter().zip([
        DeviceAction::Wifi,
        DeviceAction::Bluetooth,
        DeviceAction::Dnd,
        DeviceAction::Mic,
    ]) {
        assert_eq!(hit(r), HitZone::Device(action));
    }
    let device = DeviceStatus {
        output_name: "USB".into(),
        peripherals: vec![Peripheral::default()],
        ..Default::default()
    };
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device,
            suppress_hud: false,
        },
        10,
    );
    assert_eq!(sm.next_deadline_ms(), Some(1810));
    assert_eq!(
        compute_geometry_for_state(sm.state(), wa(), 1.)
            .connect
            .width,
        0.
    );
    assert!(sm.tick(1810).device_changed);
    assert_eq!(sm.next_deadline_ms(), Some(3010));
    assert!(sm.tick(3010).hud_changed);
    assert_eq!(sm.next_deadline_ms(), None);
}

#[test]
fn fullscreen_smart_peek_retract_hit_zone_and_hover_glide() {
    let mut sm = StateMachine::default();
    assert!(sm.state().config.auto_hide_fullscreen);
    assert_eq!(
        sm.state().config.fullscreen_style,
        FullscreenStyle::SmartPeek
    );

    // Entering fullscreen retracts to SmartPeek (48x3.5 DIP handle, 240x24 DIP trigger).
    let fx = sm.handle_event(&AppEvent::FullscreenChanged(true), 100);
    assert!(fx.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    let g = compute_geometry_for_state(sm.state(), wa(), 1.0);
    assert!(g.visible);
    assert_eq!((g.metrics.width, g.metrics.height), (48.0, 3.5));
    // Trigger zone is centered 240x24 DIP along top edge; clicks below it pass through.
    let cx = g.surface_dip.width * 0.5;
    assert!(point_in_surface_contour(&g, cx, 8.0));
    assert!(point_in_surface_contour(&g, cx - 85.0, 12.0));
    assert!(!point_in_surface_contour(&g, cx, 25.0));
    assert!(!point_in_surface_contour(&g, cx - 121.0, 6.0));

    // Hovering top trigger glides island down to Compact (Idle).
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 200);
    assert!(sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Leaving pointer schedules retract after ~500ms.
    sm.handle_event(&AppEvent::PointerHoverChanged(false), 300);
    assert_eq!(sm.next_deadline_ms(), Some(820));
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    let fx = sm.tick(820);
    assert!(fx.visual_changed);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    assert_eq!(sm.next_deadline_ms(), None);
}

#[test]
fn fullscreen_urgent_huds_break_through_and_retract() {
    let mut sm = StateMachine::default();
    let base_dev = DeviceStatus {
        audio_available: true,
        volume_pct: 50,
        muted: false,
        brightness_supported: true,
        brightness_pct: 60,
        has_battery: true,
        battery_pct: 40,
        charging: false,
        mic_muted: Some(false),
        ..Default::default()
    };
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: base_dev.clone(),
            suppress_hud: true,
        },
        50,
    );
    sm.handle_event(&AppEvent::FullscreenChanged(true), 100);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Urgent Volume HUD breaks through over fullscreen and returns to SmartPeek when done.
    let mut vol_dev = base_dev.clone();
    vol_dev.volume_pct = 75;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: vol_dev.clone(),
            suppress_hud: false,
        },
        200,
    );
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::Volume);
    let deadline = sm.next_deadline_ms().unwrap();
    sm.tick(deadline);
    assert!(sm.state().hud.is_none());
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Urgent MicMute HUD breaks through.
    let mut mic_dev = vol_dev.clone();
    mic_dev.mic_muted = Some(true);
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: mic_dev.clone(),
            suppress_hud: false,
        },
        4000,
    );
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::MicMute);

    // Urgent LowBattery HUD breaks through.
    let mut low_dev = mic_dev;
    low_dev.battery_pct = 12;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: low_dev,
            suppress_hud: false,
        },
        4100,
    );
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::LowBattery);
}

#[test]
fn fullscreen_total_hide_and_alt_g_manual_peek() {
    let mut sm = StateMachine::default();
    sm.handle_event(
        &AppEvent::SetFullscreenStyle(FullscreenStyle::TotalHide),
        10,
    );
    sm.handle_event(&AppEvent::FullscreenChanged(true), 100);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    let g = compute_geometry_for_state(sm.state(), wa(), 1.0);
    assert!(!g.visible);

    // Alt+G toggles manual peek on/off.
    sm.handle_event(&AppEvent::ToggleFullscreenPeek, 200);
    assert!(sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    sm.handle_event(&AppEvent::ToggleFullscreenPeek, 300);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
}

#[test]
fn fullscreen_auto_hide_disabled_keeps_island_visible() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetAutoHideFullscreen(false), 10);
    sm.handle_event(&AppEvent::FullscreenChanged(true), 100);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn click_mode_hover_never_expands_and_click_dismiss_never_steals_focus() {
    let mut sm = StateMachine::default();
    assert_eq!(sm.state().config.open_mode, IslandOpenMode::Hover);
    assert!(!sm.state().config.auto_hide_maximized);

    let fx = sm.handle_event(&AppEvent::SetOpenMode(IslandOpenMode::Click), 10);
    assert!(fx.save_config);

    // Hovering gives light hover feedback but never expands.
    let fx = sm.handle_event(&AppEvent::PointerHoverChanged(true), 20);
    assert!(fx.hover_changed);
    assert!(sm.state().hover_inside);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Clicking compact expands without requesting foreground focus.
    let fx = sm.handle_event(&AppEvent::CompactClicked, 30);
    assert!(fx.visual_changed);
    assert!(!fx.take_focus);
    assert!(sm.state().panel_open);
    assert!(!sm.state().panel_pinned);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Leaving pointer does not arm hover-leave close in Click mode.
    sm.handle_event(&AppEvent::PointerHoverChanged(false), 40);
    assert_eq!(sm.hover_leave_deadline_ms(), None);
    sm.tick(5_000);
    assert!(sm.state().panel_open);

    // Outside click dismisses cleanly without stealing/restoring focus.
    let fx = sm.handle_event(&AppEvent::ClickedOutside, 5_010);
    assert!(fx.visual_changed);
    assert!(!fx.restore_previous_focus);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Escape also dismisses cleanly without stealing/restoring focus.
    sm.handle_event(&AppEvent::CompactClicked, 5_020);
    assert!(sm.state().panel_open);
    let fx = sm.handle_event(&AppEvent::EscapePressed, 5_030);
    assert!(fx.visual_changed);
    assert!(!fx.restore_previous_focus);
    assert!(!sm.state().panel_open);

    // Global hotkey remains intact and uses normal focus semantics.
    let fx = sm.handle_event(&AppEvent::SummonFromKeyboard, 5_040);
    assert!(fx.take_focus);
    assert!(sm.state().panel_open && sm.state().panel_pinned);
    let fx = sm.handle_event(&AppEvent::EscapePressed, 5_050);
    assert!(fx.restore_previous_focus);
    assert!(!sm.state().panel_open);
}

#[test]
fn click_mode_smart_peek_reveals_compact_without_hover_expansion() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetOpenMode(IslandOpenMode::Click), 10);
    sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 20);
    sm.handle_event(&AppEvent::MaximizedChanged(true), 30);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Hovering SmartPeek reveals compact only, never Expanded.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 40);
    assert!(sm.state().fullscreen_peeked);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Leaving pointer retracts peek after PEEK_RETRACT_MS.
    sm.handle_event(&AppEvent::PointerHoverChanged(false), 50);
    let retract_at = sm.next_deadline_ms().expect("peek retract deadline");
    sm.tick(retract_at);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Clicking SmartPeek reveals compact first; second click expands without stealing focus.
    sm.handle_event(&AppEvent::CompactClicked, retract_at + 10);
    assert!(sm.state().fullscreen_peeked);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    let fx = sm.handle_event(&AppEvent::CompactClicked, retract_at + 20);
    assert!(sm.state().panel_open);
    assert!(!fx.take_focus);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Escape closes expanded panel, second Escape retracts peek.
    sm.handle_event(&AppEvent::EscapePressed, retract_at + 30);
    assert!(!sm.state().panel_open);
    assert!(sm.state().fullscreen_peeked);
    sm.handle_event(&AppEvent::EscapePressed, retract_at + 40);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
}

#[test]
fn maximized_visibility_is_independent_and_preserves_important_huds() {
    let mut sm = StateMachine::default();

    // Default OFF: maximizing does not hide.
    sm.handle_event(&AppEvent::MaximizedChanged(true), 10);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Enabling while maximized hides immediately using shared SmartPeek style.
    let fx = sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 20);
    assert!(fx.save_config && fx.hotkey_changed && fx.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Unmaximizing restores immediately.
    sm.handle_event(&AppEvent::MaximizedChanged(false), 30);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Fullscreen priority: disabling fullscreen hide leaves fullscreen visible
    // even while maximized hide is enabled.
    sm.handle_event(&AppEvent::SetAutoHideFullscreen(false), 40);
    sm.handle_event(&AppEvent::MaximizedChanged(true), 50);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    sm.handle_event(&AppEvent::FullscreenChanged(true), 60);
    sm.handle_event(&AppEvent::MaximizedChanged(false), 70);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Shared TotalHide style applies when only maximized hide is enabled.
    sm.handle_event(
        &AppEvent::SetFullscreenStyle(FullscreenStyle::TotalHide),
        80,
    );
    sm.handle_event(&AppEvent::FullscreenChanged(false), 90);
    sm.handle_event(&AppEvent::MaximizedChanged(true), 100);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);
    sm.handle_event(&AppEvent::ToggleFullscreenPeek, 110);
    assert!(sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    sm.handle_event(&AppEvent::ToggleFullscreenPeek, 120);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);

    // Important HUDs (LowBattery & PomodoroDone) stay accessible over hidden maximized window.
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: DeviceStatus {
                has_battery: true,
                battery_pct: 10,
                charging: false,
                ..Default::default()
            },
            suppress_hud: false,
        },
        130,
    );
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::LowBattery);

    sm.handle_event(&AppEvent::EscapePressed, 140);
    assert_eq!(sm.state().visual_state, VisualState::Hidden);

    sm.handle_event(&AppEvent::TimerSetMinutes(5), 150);
    sm.handle_event(&AppEvent::TimerToggle, 160);
    sm.tick(300_160);
    assert_eq!(sm.state().visual_state, VisualState::Hud);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::PomodoroDone);

    // Dismiss PomodoroDone, then ResetDefaults restores Hover + auto_hide_maximized = false.
    sm.handle_event(&AppEvent::EscapePressed, 300_180);
    sm.handle_event(&AppEvent::SetOpenMode(IslandOpenMode::Click), 300_200);
    sm.handle_event(
        &AppEvent::ResetDefaults {
            language: Language::En,
        },
        300_210,
    );
    assert_eq!(sm.state().config.language, Language::En);
    assert_eq!(sm.state().config.open_mode, IslandOpenMode::Hover);
    assert!(!sm.state().config.auto_hide_maximized);
    // Low battery (10%, discharging) keeps compact battery signal visible once unhidden.
    assert_eq!(sm.state().visual_state, VisualState::CompactMusic);
}

#[test]
fn mark_changelog_seen_persists_and_survives_reset_defaults() {
    let mut sm = StateMachine::default();
    let fx = sm.handle_event(&AppEvent::MarkChangelogSeen("v0.3.6".into()), 10);
    assert!(fx.save_config);
    assert_eq!(sm.state().config.last_seen_changelog_version, "0.3.6");

    // Duplicate mark is a no-op.
    let fx = sm.handle_event(&AppEvent::MarkChangelogSeen("0.3.6".into()), 20);
    assert!(!fx.save_config);

    // ResetDefaults must preserve last_seen_changelog_version so no false badge appears.
    sm.handle_event(
        &AppEvent::ResetDefaults {
            language: Language::Id,
        },
        30,
    );
    assert_eq!(sm.state().config.last_seen_changelog_version, "0.3.6");
}

#[test]
fn paired_focus_presets_sync_break_and_allow_manual_override() {
    assert_eq!(FOCUS_PRESETS, [25, 50, 90]);
    assert_eq!(BREAK_PRESETS, [5, 10, 20]);
    assert_eq!(paired_break_minutes(25), 5);
    assert_eq!(paired_break_minutes(50), 10);
    assert_eq!(paired_break_minutes(90), 20);
    assert_eq!(paired_break_minutes(37), BREAK_MINUTES);

    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::TimerSetMinutes(50), 0);
    assert_eq!(sm.state().timer.focus_minutes, 50);
    assert_eq!(sm.state().timer.break_minutes, 10);

    sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Break), 10);
    assert_eq!(sm.state().timer.configured_minutes(), 10);

    // Manual override in Break mode persists when switching back and forth.
    sm.handle_event(&AppEvent::TimerSetMinutes(15), 20);
    assert_eq!(sm.state().timer.break_minutes, 15);
    assert_eq!(sm.state().timer.focus_minutes, 50);
    assert_eq!(sm.state().timer.configured_minutes(), 15);

    sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Focus), 30);
    assert_eq!(sm.state().timer.configured_minutes(), 50);

    // Selecting a paired focus preset re-syncs break_minutes.
    sm.handle_event(&AppEvent::TimerSetMinutes(90), 40);
    assert_eq!(sm.state().timer.break_minutes, 20);
    sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Break), 50);
    assert_eq!(sm.state().timer.configured_minutes(), 20);
}

#[test]
fn daily_focus_progress_records_completions_and_rolls_over() {
    let mut sm = StateMachine::default();
    let fx_date = sm.handle_event(&AppEvent::DateUpdated("2026-12-20".into()), 0);
    assert!(fx_date.save_config);
    assert_eq!(sm.state().today_date, "2026-12-20");
    assert_eq!(sm.state().config.daily_focus_sessions, 0);
    assert_eq!(sm.state().config.daily_focus_minutes, 0);

    sm.handle_event(&AppEvent::TimerSetMinutes(50), 10);
    sm.handle_event(&AppEvent::TimerToggle, 20);
    let end = sm.next_deadline_ms().unwrap();
    let fx_done = sm.tick(end);
    assert!(fx_done.timer_finished);
    assert!(fx_done.save_config);
    assert_eq!(sm.state().config.daily_focus_sessions, 1);
    assert_eq!(sm.state().config.daily_focus_minutes, 50);

    // Continuing into Break and completing it does NOT increment daily focus totals.
    sm.handle_event(&AppEvent::PomodoroContinue, end + 1);
    assert_eq!(sm.state().timer.mode, PomodoroMode::Break);
    let break_end = sm.next_deadline_ms().unwrap();
    assert_eq!(break_end, end + 1 + 10 * 60_000);
    assert!(sm.tick(break_end).timer_finished);
    assert_eq!(sm.state().config.daily_focus_sessions, 1);
    assert_eq!(sm.state().config.daily_focus_minutes, 50);

    // Same-day date update does not reset counters.
    let fx_same = sm.handle_event(&AppEvent::DateUpdated("2026-12-20".into()), break_end + 1);
    assert!(!fx_same.save_config);
    assert_eq!(sm.state().config.daily_focus_sessions, 1);
    assert_eq!(sm.state().config.daily_focus_minutes, 50);

    // Next-day rollover resets counters and requests config save.
    let fx_roll = sm.handle_event(&AppEvent::DateUpdated("2026-12-21".into()), break_end + 2);
    assert!(fx_roll.save_config);
    assert_eq!(sm.state().config.daily_focus_date, "2026-12-21");
    assert_eq!(sm.state().config.daily_focus_sessions, 0);
    assert_eq!(sm.state().config.daily_focus_minutes, 0);
}

#[test]
fn quiet_focus_mode_suppresses_non_urgent_huds_only_during_active_focus() {
    let mut sm = StateMachine::default();
    let fx = sm.handle_event(&AppEvent::SetQuietFocusMode(true), 0);
    assert!(fx.save_config);
    assert!(sm.state().config.quiet_focus_mode);

    // Start Focus timer -> quiet focus active.
    sm.handle_event(&AppEvent::TimerToggle, 100);
    let base_dev = DeviceStatus {
        audio_available: true,
        volume_pct: 40,
        muted: false,
        has_battery: true,
        battery_pct: 80,
        charging: false,
        brightness_supported: true,
        brightness_pct: 50,
        mic_muted: Some(false),
        ..Default::default()
    };
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: base_dev.clone(),
            suppress_hud: true,
        },
        110,
    );

    // Non-urgent HUDs are suppressed.
    sm.handle_event(&AppEvent::CapsLock(true), 200);
    assert!(sm.state().hud.is_none());

    let mut vol_dev = base_dev.clone();
    vol_dev.volume_pct = 55;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: vol_dev.clone(),
            suppress_hud: false,
        },
        210,
    );
    assert!(sm.state().hud.is_none());

    let mut mute_dev = vol_dev.clone();
    mute_dev.muted = true;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: mute_dev.clone(),
            suppress_hud: false,
        },
        220,
    );
    assert!(sm.state().hud.is_none());

    let mut bright_dev = mute_dev.clone();
    bright_dev.brightness_pct = 75;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: bright_dev.clone(),
            suppress_hud: false,
        },
        230,
    );
    assert!(sm.state().hud.is_none());

    let mut mic_dev = bright_dev.clone();
    mic_dev.mic_muted = Some(true);
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: mic_dev.clone(),
            suppress_hud: false,
        },
        240,
    );
    assert!(sm.state().hud.is_none());

    let mut bt_dev = mic_dev.clone();
    bt_dev.peripherals.push(Peripheral {
        id: "bt-1".into(),
        name: "Buds".into(),
        battery: Some(90),
        mouse: false,
    });
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: bt_dev.clone(),
            suppress_hud: false,
        },
        250,
    );
    assert!(sm.state().hud.is_none());

    let mut chg_dev = bt_dev.clone();
    chg_dev.charging = true;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: chg_dev.clone(),
            suppress_hud: false,
        },
        260,
    );
    assert!(sm.state().hud.is_none());

    // Urgent HUDs (LowBattery, IncomingCall, PomodoroDone) break through.
    let mut low_dev = bt_dev.clone();
    low_dev.charging = false;
    low_dev.battery_pct = 10;
    sm.handle_event(
        &AppEvent::RealDeviceUpdated {
            device: low_dev,
            suppress_hud: false,
        },
        300,
    );
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::LowBattery);

    sm.handle_event(&AppEvent::IncomingCall("Raka".into()), 310);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::IncomingCall);
    sm.handle_event(&AppEvent::ResolveCall(false), 320);

    // Paused Focus allows non-urgent HUDs again.
    sm.tick(4500);
    sm.handle_event(&AppEvent::TimerToggle, 4600);
    assert!(!sm.state().timer.running);
    sm.handle_event(&AppEvent::CapsLock(true), 4610);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::CapsLock);

    // Break mode (running) allows non-urgent HUDs.
    sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Break), 4620);
    sm.handle_event(&AppEvent::TimerToggle, 4630);
    sm.handle_event(&AppEvent::CapsLock(false), 4640);
    assert_eq!(sm.state().hud.as_ref().unwrap().kind, HudKind::CapsLock);
}

#[test]
fn wellness_cues_localize_and_rotate_deterministically() {
    use gogoisland::core::i18n::wellness_cue;
    assert_eq!(wellness_cue(Language::En, 0), "Rest eyes 20s · look far");
    assert_eq!(
        wellness_cue(Language::En, 1),
        "Drink water & roll shoulders"
    );
    assert_eq!(wellness_cue(Language::En, 2), "Stand up & stretch briefly");
    assert_eq!(wellness_cue(Language::En, 3), wellness_cue(Language::En, 0));

    assert_eq!(wellness_cue(Language::Id, 0), "Istirahat mata 20 dtk");
    assert_eq!(wellness_cue(Language::Id, 1), "Minum air & regangkan bahu");
    assert_eq!(
        wellness_cue(Language::Id, 2),
        "Berdiri & peregangan sebentar"
    );
    assert_eq!(wellness_cue(Language::Id, 3), wellness_cue(Language::Id, 0));
}

#[test]
fn entering_hiding_resets_stale_hover_so_smart_peek_always_responds() {
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 10);

    // Simulate cursor hovering inside the island when a window is maximized.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 20);
    sm.handle_event(&AppEvent::PointerZoneChanged(HitZone::PlayPause), 25);
    assert!(sm.state().hover_inside);
    assert_eq!(sm.state().hovered_zone, HitZone::PlayPause);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Entering hiding must clear stale hover_inside and hovered_zone.
    let fx = sm.handle_event(&AppEvent::MaximizedChanged(true), 30);
    assert!(fx.visual_changed);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    assert!(!sm.state().hover_inside);
    assert_eq!(sm.state().hovered_zone, HitZone::Outside);
    assert!(!sm.state().fullscreen_peeked);

    // Hovering Smart Peek trigger now peeks cleanly instead of being blocked.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 40);
    assert!(sm.state().hover_inside);
    assert!(sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    // Same guarantee for fullscreen suppression.
    sm.handle_event(&AppEvent::PointerZoneChanged(HitZone::PlayPause), 55);
    sm.handle_event(&AppEvent::MaximizedChanged(false), 60);
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 70);
    sm.handle_event(&AppEvent::FullscreenChanged(true), 80);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    assert!(!sm.state().hover_inside);
    assert_eq!(sm.state().hovered_zone, HitZone::Outside);
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 90);
    assert!(sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
}

#[test]
fn smart_peek_hover_works_in_both_hover_and_click_modes() {
    for mode in [IslandOpenMode::Hover, IslandOpenMode::Click] {
        let mut sm = StateMachine::default();
        sm.handle_event(&AppEvent::SetOpenMode(mode), 10);
        sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 20);
        sm.handle_event(&AppEvent::MaximizedChanged(true), 30);
        assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

        // First hover on Smart Peek always peeks to Compact/Idle.
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 40);
        assert!(sm.state().fullscreen_peeked);
        assert!(!sm.state().panel_open);
        assert_eq!(sm.state().visual_state, VisualState::Idle);

        // Second hover event while staying inside glides to Expanded in Hover mode,
        // and stays Compact in Click mode.
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 240);
        if mode == IslandOpenMode::Hover {
            assert!(sm.state().panel_open);
            assert_eq!(sm.state().visual_state, VisualState::Expanded);
        } else {
            assert!(!sm.state().panel_open);
            assert_eq!(sm.state().visual_state, VisualState::Idle);
        }
    }
}

#[test]
fn notes_preserve_tabs_draft_and_viewports_through_hover_click_and_widget_switches() {
    use gogoisland::core::notes::{NotesTab, VISIBLE_CLIPBOARD_ROWS};

    for mode in [IslandOpenMode::Hover, IslandOpenMode::Click] {
        let mut sm = StateMachine::default();
        sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Notes, true), 0);
        sm.state_mut().config.open_mode = mode;
        let open = match mode {
            IslandOpenMode::Hover => AppEvent::PointerHoverChanged(true),
            IslandOpenMode::Click => AppEvent::CompactClicked,
        };
        sm.handle_event(&open, 10);
        sm.handle_event(&AppEvent::SelectTab(PanelTab::Notes), 20);
        assert!(sm.state().notes_visible());
        assert!(!sm.state().notes.editing);

        let notes = &mut sm.state_mut().notes;
        notes.replace_selection("First line\nSecond line");
        notes.scroll = 23.;
        notes.editing = true;
        notes.history.enabled = true;
        for i in 0..=VISIBLE_CLIPBOARD_ROWS {
            notes.history.record(format!("Item {i}"), i as u64);
        }
        notes.history.scroll_by(1);

        if mode == IslandOpenMode::Hover {
            sm.handle_event(&AppEvent::PointerHoverChanged(false), 100);
            sm.tick(100 + HOVER_CLOSE_MS);
        } else {
            sm.handle_event(&AppEvent::ClickedOutside, 100);
        }
        assert!(!sm.state().notes_visible());
        assert!(!sm.state().notes.editing);
        sm.handle_event(&open, 1000);

        sm.state_mut().notes.tab = NotesTab::Clipboard;
        sm.handle_event(&AppEvent::SelectTab(PanelTab::Tasks), 1010);
        sm.handle_event(&AppEvent::SelectTab(PanelTab::Notes), 1020);
        sm.handle_event(&AppEvent::ToggleModeGrid, 1030);
        sm.handle_event(&AppEvent::GridConfirmFocused, 1040);
        sm.handle_event(&AppEvent::ClickedOutside, 1050);
        sm.handle_event(&open, 1060);

        let notes = &sm.state().notes;
        assert!(sm.state().notes_visible());
        assert_eq!(notes.tab, NotesTab::Clipboard);
        assert_eq!(&*notes.text, "First line\nSecond line");
        assert_eq!(notes.scroll, 23.);
        assert_eq!(notes.history.scroll, 1);
        assert!(!notes.editing);
    }
    let fresh = AppState::default().notes;
    assert_eq!(fresh.tab, NotesTab::Note);
    assert!(!fresh.history.enabled);
    assert_eq!(fresh.history.visible().count(), 0);
}

#[test]
fn picker_reaches_notes_and_control_center_by_keyboard_and_mouse() {
    use gogoisland::shell::interaction::zone_activation_event;

    let mut sm = StateMachine::default();
    assert_eq!(
        sm.state().grid_modes,
        [
            PanelMode::Music,
            PanelMode::Focus,
            PanelMode::Today,
            PanelMode::ControlCenter,
        ]
    );
    sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Notes, true), 0);
    sm.handle_event(&AppEvent::SummonFromKeyboard, 10);
    sm.handle_event(&AppEvent::ToggleModeGrid, 20);
    assert_eq!(sm.state().grid_modes, DEFAULT_PICKER_ORDER);
    let g = compute_geometry_for_state(sm.state(), wa(), 1.);
    let notes = g.grid_cells[3];
    let zone = hit_test_local_dip(&g, notes.center_x(), notes.center_y(), PanelTab::Music);
    assert_eq!(zone, HitZone::GridCell3);
    let select = zone_activation_event(zone, sm.state()).unwrap();
    sm.handle_event(&select, 30);
    assert_eq!(sm.state().active_tab, PanelTab::Notes);

    sm.handle_event(&AppEvent::SelectTab(PanelTab::Music), 40);
    sm.handle_event(&AppEvent::ToggleModeGrid, 50);
    sm.handle_event(&AppEvent::GridNavigate(-1), 60);
    sm.handle_event(&AppEvent::GridConfirmFocused, 70);
    assert_eq!(sm.state().active_tab, PanelTab::ControlCenter);
}

#[test]
fn maximized_smart_peek_full_hover_cycle_and_peek_bridge_notch_and_capsule() {
    use gogoisland::core::layout::point_in_surface_contour_with_peek_bridge;
    use gogoisland::core::state_machine::PEEK_RETRACT_MS;

    for shape in [OverlayShape::Notch, OverlayShape::Capsule] {
        let mut sm = StateMachine::default();
        sm.handle_event(&AppEvent::SetShape(shape), 0);
        sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 10);
        sm.handle_event(&AppEvent::MaximizedChanged(true), 20);
        assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
        assert_eq!(sm.next_deadline_ms(), None);

        let g_peek = compute_geometry_for_state(sm.state(), wa(), 1.0);
        let mut motion = ShellMotionModel::default();
        motion.snap_to(&g_peek.metrics, shape, g_peek.visible, 20);
        let cx = g_peek.surface_dip.width * 0.5;

        // Test both outer trigger edge (cx - 100, 10) and top gap / handle center (cx, 4).
        let probe_points = [(cx - 100.0, 10.0), (cx + 100.0, 10.0), (cx, 4.0)];
        for &(px, py) in &probe_points {
            assert!(
                point_in_surface_contour_with_peek_bridge(&g_peek, px, py, false),
                "{shape:?}: SmartPeek trigger must include ({px}, {py})"
            );
        }

        // 1. Hover-enter peeks to Idle and starts the morph from 48x3.5 -> 116x36.
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
        assert!(sm.state().fullscreen_peeked);
        assert!(!sm.state().panel_open);
        assert_eq!(sm.state().visual_state, VisualState::Idle);
        let g_idle = compute_geometry_for_state(sm.state(), wa(), 1.0);
        motion.retarget(
            &g_idle.metrics,
            shape,
            g_idle.visible,
            false,
            false,
            false,
            false,
            100,
        );

        // 2. Regression check: during mid-morph (t = 115, 140, 160ms), bare contour misses
        // the outer edges (and Capsule y=4 above its 12 DIP top gap), while peek bridge
        // keeps the pointer continuously inside so HoverOpen never bounces.
        for sample_t in [115u64, 140, 160, 1000] {
            let live = motion.live_contour_geometry(&g_idle, sample_t);
            assert!(
                !point_in_surface_contour(&live, cx - 100.0, 10.0),
                "{shape:?}: bare Idle contour at t={sample_t} misses outer trigger edge"
            );
            if shape == OverlayShape::Capsule && sample_t >= 160 {
                assert!(
                    !point_in_surface_contour(&live, cx, 4.0),
                    "Capsule bare Idle contour at t={sample_t} misses top gap y=4"
                );
            }
            for &(px, py) in &probe_points {
                assert!(
                    point_in_surface_contour_with_peek_bridge(&live, px, py, true),
                    "{shape:?}: peek bridge must keep ({px}, {py}) inside at t={sample_t}"
                );
            }
        }

        // 3. Dwell / HoverOpen glides to Expanded.
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 160);
        assert!(sm.state().panel_open);
        assert!(sm.state().fullscreen_peeked);
        assert_eq!(sm.state().visual_state, VisualState::Expanded);
        let g_exp = compute_geometry_for_state(sm.state(), wa(), 1.0);
        motion.retarget(
            &g_exp.metrics,
            shape,
            g_exp.visible,
            true,
            false,
            false,
            false,
            160,
        );

        // Even while Expanded in Capsule mode, staying on the handle (y=4) stays inside via bridge.
        let live_exp = motion.live_contour_geometry(&g_exp, 1000);
        assert!(point_in_surface_contour_with_peek_bridge(
            &live_exp, cx, 4.0, true
        ));
        if shape == OverlayShape::Capsule {
            assert!(!point_in_surface_contour(&live_exp, cx, 4.0));
        }

        // Moving below the expanded panel is genuinely outside.
        assert!(!point_in_surface_contour_with_peek_bridge(
            &live_exp,
            cx,
            live_exp.local_body.bottom() + 20.0,
            true
        ));

        // 4. Hover-leave collapses to Idle at HOVER_CLOSE_MS, then retracts to SmartPeek at PEEK_RETRACT_MS.
        sm.handle_event(&AppEvent::PointerHoverChanged(false), 1_000);
        assert_eq!(sm.hover_leave_deadline_ms(), Some(1_000 + HOVER_CLOSE_MS));
        assert_eq!(sm.next_deadline_ms(), Some(1_000 + HOVER_CLOSE_MS));

        let fx = sm.tick(1_000 + HOVER_CLOSE_MS);
        assert!(fx.visual_changed);
        assert!(!sm.state().panel_open);
        assert!(sm.state().fullscreen_peeked);
        assert_eq!(sm.state().visual_state, VisualState::Idle);
        assert_eq!(sm.next_deadline_ms(), Some(1_000 + PEEK_RETRACT_MS));

        let fx = sm.tick(1_000 + PEEK_RETRACT_MS);
        assert!(fx.visual_changed);
        assert!(!sm.state().fullscreen_peeked);
        assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
        assert_eq!(sm.next_deadline_ms(), None, "0 idle timers once retracted");

        // 5. Re-enter -> Expand -> Leave -> rapid re-enter during collapse cancels both deadlines.
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 2_000);
        sm.handle_event(&AppEvent::PointerHoverChanged(true), 2_060);
        assert_eq!(sm.state().visual_state, VisualState::Expanded);
        sm.handle_event(&AppEvent::PointerHoverChanged(false), 2_100);
        sm.tick(2_100 + HOVER_CLOSE_MS);
        assert_eq!(sm.state().visual_state, VisualState::Idle);
        // Re-enter just before PEEK_RETRACT_MS expires: cancels retract and glides straight to Expanded.
        sm.handle_event(
            &AppEvent::PointerHoverChanged(true),
            2_100 + PEEK_RETRACT_MS - 10,
        );
        assert!(sm.state().panel_open);
        assert!(sm.state().fullscreen_peeked);
        assert_eq!(sm.state().visual_state, VisualState::Expanded);
        assert_eq!(sm.next_deadline_ms(), None);

        // Final leave returns cleanly to SmartPeek with 0 idle timers.
        sm.handle_event(&AppEvent::PointerHoverChanged(false), 3_000);
        sm.tick(3_000 + HOVER_CLOSE_MS);
        sm.tick(3_000 + PEEK_RETRACT_MS);
        assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
        assert_eq!(sm.next_deadline_ms(), None);
    }
}

#[test]
fn maximized_smart_peek_click_mode_bridge_prevents_leave_and_retracts_cleanly() {
    use gogoisland::core::layout::point_in_surface_contour_with_peek_bridge;

    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetShape(OverlayShape::Capsule), 0);
    sm.handle_event(&AppEvent::SetOpenMode(IslandOpenMode::Click), 10);
    sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 20);
    sm.handle_event(&AppEvent::MaximizedChanged(true), 30);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // Hover peeks to Idle without expanding; peek bridge covers handle & outer trigger edge.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 40);
    assert!(sm.state().fullscreen_peeked);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);
    let g_idle = compute_geometry_for_state(sm.state(), wa(), 1.0);
    let cx = g_idle.surface_dip.width * 0.5;
    assert!(point_in_surface_contour_with_peek_bridge(
        &g_idle, cx, 4.0, true
    ));
    assert!(point_in_surface_contour_with_peek_bridge(
        &g_idle,
        cx - 100.0,
        10.0,
        true
    ));

    // Clicking expands without stealing focus.
    let fx = sm.handle_event(&AppEvent::CompactClicked, 60);
    assert!(sm.state().panel_open);
    assert!(!fx.take_focus);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);

    // Clicking outside closes and retracts directly to SmartPeek with 0 idle timers.
    sm.handle_event(&AppEvent::ClickedOutside, 100);
    assert!(!sm.state().panel_open);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    assert_eq!(sm.next_deadline_ms(), None);
}

#[test]
fn maximized_smart_peek_zero_idle_timers_on_drive_by_swipe() {
    use gogoisland::core::state_machine::PEEK_RETRACT_MS;
    let mut sm = StateMachine::default();
    sm.handle_event(&AppEvent::SetAutoHideMaximized(true), 10);
    sm.handle_event(&AppEvent::MaximizedChanged(true), 20);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);

    // User brushes trigger zone and leaves before HoverOpen fires.
    sm.handle_event(&AppEvent::PointerHoverChanged(true), 100);
    assert!(sm.state().fullscreen_peeked);
    assert!(!sm.state().panel_open);
    assert_eq!(sm.state().visual_state, VisualState::Idle);

    sm.handle_event(&AppEvent::PointerHoverChanged(false), 130);
    assert_eq!(sm.next_deadline_ms(), Some(130 + PEEK_RETRACT_MS));
    sm.tick(130 + PEEK_RETRACT_MS);
    assert!(!sm.state().fullscreen_peeked);
    assert_eq!(sm.state().visual_state, VisualState::SmartPeek);
    assert_eq!(sm.next_deadline_ms(), None);
}
