use gogoisland::core::{
    layout::*,
    model::{AppEvent::*, *},
    motion::ShellMotionModel,
    state_machine::StateMachine,
};
use gogoisland::shell::geometry::{compute_geometry_for_state, estimate_compact_width_dip};

fn screen(width: f32) -> WorkAreaDip {
    WorkAreaDip {
        x: -width,
        y: -60.,
        width,
        height: 768.,
        monitor_x: -width,
        monitor_width: width,
    }
}

fn update(battery_pct: i32, charging: bool) -> AppEvent {
    RealDeviceUpdated {
        device: DeviceStatus {
            has_battery: true,
            battery_pct,
            charging,
            ..Default::default()
        },
        suppress_hud: false,
    }
}
fn kind(sm: &StateMachine) -> Option<HudKind> {
    sm.state().hud.as_ref().map(|h| h.kind)
}

#[test]
fn geometry_and_contour_are_mirrored_at_breakpoints_and_fractional_dpi() {
    for shape in [OverlayShape::Notch, OverlayShape::Capsule] {
        for dpi in [1., 1.25, 1.5, 1.75, 2.] {
            for width in [
                320., 379., 380., 381., 459., 460., 461., 649., 650., 651., 1366., 1920., 2560.,
                3840.,
            ] {
                let wa = screen(width);
                for (state, tab, lyrics, base, h) in [
                    (VisualState::Idle, PanelTab::Music, false, 116_f32, 36.),
                    (VisualState::CompactMusic, PanelTab::Music, false, 190., 36.),
                    (VisualState::Expanded, PanelTab::Music, false, 412., 208.),
                    (
                        VisualState::Expanded,
                        PanelTab::Music,
                        true,
                        if width >= 650. { 624. } else { 412. },
                        if width >= 650. { 214. } else { 302. },
                    ),
                    (VisualState::Expanded, PanelTab::Time, false, 434., 190.),
                ] {
                    let g = compute_geometry(
                        shape,
                        state,
                        PanelScale::Standard,
                        wa,
                        dpi,
                        lyrics,
                        tab,
                        true,
                    );
                    let shoulder = if shape == OverlayShape::Notch {
                        14.
                    } else {
                        0.
                    };
                    let b = g.local_body;
                    assert_eq!(b.width, (base).min(width - 20. - 2. * shoulder));
                    assert_eq!(b.height, h);
                    assert!(
                        (g.body_px.x as f32 + g.body_px.width as f32 / 2. - wa.center_x() * dpi)
                            .abs()
                            <= 0.5
                    );
                    assert!(((b.x - (g.surface_dip.width - b.right())) * dpi).abs() <= 1.);
                    let clock = if state == VisualState::Expanded {
                        g.header_clock_rect.center_x()
                    } else {
                        g.title_x + g.title_w / 2.
                    };
                    assert!(((clock - b.center_x()) * dpi).abs() <= 1.);
                    if state == VisualState::Expanded && tab == PanelTab::Music {
                        assert_eq!(g.play_hit.center_x(), g.wide_music_left_col.center_x());
                        assert!(g.prev_hit.x >= g.lyric_hit.right());
                        assert!(g.next_hit.right() <= g.music_vol_hit.x);
                        assert!(g.lyric_rect.right() <= b.right());
                    }
                    for row in 0..=16 {
                        let y = b.y + b.height * row as f32 / 16.;
                        for col in -14..=42 {
                            let x = col as f32;
                            assert_eq!(
                                point_in_surface_contour(&g, b.x + x, y),
                                point_in_surface_contour(&g, b.right() - x, y)
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn timer_wins_over_charging_and_disconnect_does_not_leave_a_timer_for_the_glyph() {
    let mut sm = StateMachine::default();
    sm.handle_event(&update(84, true), 0);
    assert_eq!(kind(&sm), Some(HudKind::Charging));
    sm.tick(2300);
    assert_eq!(sm.state().signal(), Signal::Power);
    assert_eq!(sm.next_deadline_ms(), Some(4900));
    sm.handle_event(&TimerToggle, 2350);
    for (time, plug) in [(2400, false), (2500, true), (2600, false)] {
        sm.handle_event(&update(84, plug), time);
        assert_eq!(sm.state().signal(), Signal::Timer);
        assert_eq!(kind(&sm), None);
        assert_eq!(sm.next_deadline_ms(), sm.state().timer.deadline_ms());
    }
    sm.handle_event(&PointerHoverChanged(true), 2700);
    assert_eq!(sm.state().active_tab, PanelTab::Time);
    sm.handle_event(&SelectTab(PanelTab::Music), 2800);
    sm.handle_event(&ToggleSimulatedMedia, 2900);
    sm.handle_event(&EscapePressed, 3000);
    assert_eq!(sm.state().signal(), Signal::Timer);
    sm.handle_event(&TimerToggle, 3010);
    assert_eq!(sm.state().signal(), Signal::Wave);
    sm.handle_event(&PlayPauseClicked, 3020);
    assert_eq!(sm.state().signal(), Signal::Pause);
    sm.handle_event(&ClearMedia, 3030);
    assert_eq!(sm.state().signal(), Signal::Idle);
    assert_eq!(sm.next_deadline_ms(), None);
}

#[test]
fn decision_preemption_resumes_exactly_once_and_rejects_stale_actions() {
    let mut sm = StateMachine::default();
    sm.handle_event(&SummonFromKeyboard, 0);
    sm.handle_event(&TimerToggle, 1);
    let t = sm.state().timer.deadline_ms().unwrap();
    assert!(sm.tick(t).timer_finished);
    assert_eq!(kind(&sm), Some(HudKind::PomodoroDone));
    sm.handle_event(&update(5, false), t + 1);
    sm.handle_event(&update(12, false), t + 2);
    assert_eq!(sm.state().hud.as_ref().unwrap().value_pct, 5);
    sm.handle_event(&IncomingCall("Raka".into()), t + 3);
    assert_eq!(kind(&sm), Some(HudKind::IncomingCall));
    assert_eq!(
        sm.handle_event(
            &AppEvent::DeviceAction(gogoisland::core::model::DeviceAction::SavePower),
            t + 4
        )
        .device_action,
        None
    );
    sm.handle_event(&PomodoroContinue, t + 5);
    assert!(sm.state().timer.finished);
    sm.handle_event(&ResolveCall(true), t + 6);
    assert_eq!(kind(&sm), Some(HudKind::ConnectedCall));
    sm.tick(t + 1656);
    assert_eq!(kind(&sm), Some(HudKind::LowBattery));
    sm.handle_event(
        &AppEvent::DeviceAction(gogoisland::core::model::DeviceAction::SavePower),
        t + 1657,
    );
    sm.handle_event(&PowerSaverConfirmed, t + 1658);
    assert_eq!(kind(&sm), Some(HudKind::PowerSaver));
    sm.tick(t + 3008);
    assert_eq!(kind(&sm), Some(HudKind::PomodoroDone));
    sm.handle_event(&PomodoroContinue, t + 3009);
    assert!(sm.state().timer.running);
    assert_eq!(sm.state().timer.mode, PomodoroMode::Break);
    assert_eq!(sm.state().timer.sessions_done, 1);
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
    assert!(sm.state().panel_pinned);
}

#[test]
fn microphone_remeasures_both_directions_and_expanded_keeps_the_header() {
    let mut sm = StateMachine::default();
    sm.handle_event(&SetScale(PanelScale::Standard), 0);
    sm.handle_event(&SetLanguage(Language::Id), 0);
    for n in 0..32 {
        let muted = n % 2 == 0;
        sm.handle_event(
            &RealDeviceUpdated {
                device: DeviceStatus {
                    mic_muted: Some(muted),
                    ..Default::default()
                },
                suppress_hud: n == 0,
            },
            n * 40,
        );
        if n == 0 {
            continue;
        }
        let g = compute_geometry_for_state(sm.state(), screen(1366.), 1.25);
        assert_eq!(
            g.metrics.width + 2. * g.metrics.shoulder,
            if muted { 226. } else { 201. }
        );
        assert_eq!(g.metrics.height, 40.);
        assert_eq!(sm.next_deadline_ms(), Some(n * 40 + 1650));
    }
    sm.handle_event(&SetSurfaceSkin(SurfaceSkin::FrostLight), 1300);
    assert_eq!(kind(&sm), Some(HudKind::MicMute));
    sm.tick(2890);
    assert_eq!(sm.next_deadline_ms(), None);
    sm.handle_event(&PointerHoverChanged(true), 2900);
    sm.handle_event(
        &RealDeviceUpdated {
            device: DeviceStatus {
                mic_muted: Some(true),
                ..Default::default()
            },
            suppress_hud: false,
        },
        2910,
    );
    assert_eq!(kind(&sm), Some(HudKind::MicMute));
    assert_eq!(sm.state().visual_state, VisualState::Expanded);
}

#[test]
fn repeated_reversal_preserves_derivative_and_center_at_every_sample() {
    let mut sm = StateMachine::default();
    sm.handle_event(&SetScale(PanelScale::Standard), 0);
    let mut motion = ShellMotionModel::default();
    let base = compute_geometry_for_state(sm.state(), screen(1366.), 1.);
    motion.snap_to(&base.metrics, base.shape, true, 0);
    for n in 0..120 {
        let now = 100 + n * 40;
        let event = if n < 60 {
            if n % 2 == 0 {
                PointerHoverChanged(true)
            } else {
                EscapePressed
            }
        } else if n % 2 == 0 {
            SelectTab(PanelTab::Music)
        } else {
            SelectTab(PanelTab::Time)
        };
        if n == 60 {
            sm.handle_event(&PointerHoverChanged(true), now);
            sm.handle_event(&ToggleSimulatedMedia, now);
            sm.handle_event(&ToggleLyricsClicked, now);
        }
        sm.handle_event(&event, now);
        let g = compute_geometry_for_state(
            sm.state(),
            screen(if n % 3 == 0 { 649. } else { 1920. }),
            if n % 2 == 0 { 1.75 } else { 1.25 },
        );
        let pose = motion.sample(now);
        let v = (pose.width - motion.sample(now - 1).width) * 1000.;
        motion.retarget(
            &g.metrics,
            g.shape,
            true,
            n < 60 && n % 2 == 0,
            n < 60 && n % 2 == 1,
            false,
            false,
            now,
        );
        assert!((motion.sample(now).width - pose.width).abs() < 0.05);
        if n > 0 {
            assert!((motion.initial_motion().width - v).abs() < 160.);
        }
        for dt in [0, 7, 11, 16, 22, 33, 39] {
            let live = motion.live_contour_geometry(&g, now + dt);
            assert!((live.local_body.center_x() - g.surface_dip.width / 2.).abs() < 0.001);
        }
    }
    assert!(motion.is_settled(6000));
    assert_eq!(motion.sample(6000).width, 434.);
}

#[test]
fn laguna_header_is_centered_in_the_38_dip_row() {
    let g = compute_geometry(
        OverlayShape::Notch,
        VisualState::Expanded,
        PanelScale::Standard,
        screen(1920.),
        1.,
        false,
        PanelTab::Music,
        true,
    );
    for r in [g.header_pin_hit, g.header_mode_hit, g.header_settings_hit] {
        assert_eq!((r.y - g.local_body.y, r.height), (4., 30.));
    }
    assert_eq!(g.header_mode_hit.center_x(), g.local_body.center_x());
}

#[test]
fn laguna_page_switch_restarts_a_single_deadline() {
    let mut sm = StateMachine::default();
    sm.handle_event(&PointerHoverChanged(true), 0);
    sm.handle_event(&PointerZoneChanged(HitZone::HeaderMode), 1);
    assert_eq!(sm.next_deadline_ms(), None);
    sm.handle_event(&CycleModeStep(1), 100);
    assert_eq!(sm.next_deadline_ms(), Some(1750));
    sm.handle_event(&SelectTab(PanelTab::Music), 500);
    assert_eq!(sm.next_deadline_ms(), Some(2150));
    assert!(sm.tick(2150).header_changed);
    assert_eq!(sm.next_deadline_ms(), None);
}

#[test]
fn compact_waveform_keeps_the_second_click_inside_the_island() {
    let mut sm = StateMachine::default();
    sm.handle_event(&ToggleSimulatedMedia, 0);
    let s = sm.state_mut();
    s.config.lyrics_enabled = true;
    s.lyrics.status = LyricsStatus::Synced;
    s.lyrics.lines = vec![LyricLine {
        time_ms: 0,
        text: "Laguna ".repeat(50),
    }];
    s.active_lyric_idx = 0;
    let geom = |s: &AppState| compute_geometry_for_state(s, screen(1920.), 1.25);
    let before = geom(sm.state());
    let x = before.local_body.right() - 26.;
    let y = before.local_body.center_y();
    assert!(before.compact_slot_contains(before.cover_x + 10., y));
    assert!(!before.compact_slot_contains(before.local_body.center_x(), y));
    sm.handle_event(&CompactActionEntered(before.local_body.width), 1);
    sm.handle_event(&PlayPauseClicked, 2);
    assert_eq!(sm.state().signal(), Signal::Pause);
    assert_eq!(
        hit_test_local_dip(&geom(sm.state()), x, y, PanelTab::Music),
        HitZone::PlayPause
    );
    sm.handle_event(&PlayPauseClicked, 3);
    assert_eq!(sm.state().signal(), Signal::Wave);
    assert!(!sm.state().panel_open);
    assert_eq!(before.play_hit.width, 32.);
    sm.handle_event(&PlayPauseClicked, 4);
    sm.handle_event(&PointerHoverChanged(false), 5);
    assert_eq!(geom(sm.state()).local_body.width, 174.);
    assert_eq!(sm.state().config.hover_open_delay_ms, 290);
}

#[test]
fn long_lyric_and_missing_artwork_do_not_destabilize_width() {
    let mut sm = StateMachine::default();
    sm.handle_event(&SetScale(PanelScale::Standard), 0);
    sm.handle_event(&ToggleSimulatedMedia, 0);
    let s = sm.state_mut();
    s.config.lyrics_enabled = true;
    s.lyrics.status = LyricsStatus::Synced;
    s.lyrics.lines = vec![LyricLine {
        time_ms: 0,
        text: "Laguna ".repeat(200),
    }];
    s.active_lyric_idx = 0;
    assert_eq!(estimate_compact_width_dip(s), 390.);
    s.media.as_mut().unwrap().cover_w = 0;
    assert_eq!(estimate_compact_width_dip(s), 390.);
    sm.handle_event(&ClearMedia, 40);
    assert_eq!(estimate_compact_width_dip(sm.state()), 0.);
}
