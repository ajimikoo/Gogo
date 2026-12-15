use gogoisland_core::{
    animation::{SpringParams, SpringState},
    color::{FALLBACK_ACCENT, contrast_ratio, extract_adaptive_accent},
    hit_test::{HitZone, hit_test_overlay},
    layout::{WorkAreaDip, compute_overlay_geometry},
    model::{
        AppConfig, AppEvent, MediaState, OverlayShape, OverlayVisualState, PanelScale, PanelTab,
        ResizeStrategy,
    },
    state_machine::StateMachine,
};

#[test]
fn default_config_uses_notch_and_hide_when_idle_disabled() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.shape, OverlayShape::Notch);
    assert!(!cfg.hide_when_idle);
    assert_eq!(cfg.scale, PanelScale::Standard);
    assert_eq!(cfg.resize_strategy, ResizeStrategy::FixedMaxSurface);
}

#[test]
fn shape_switch_is_independent_of_hide_when_idle() {
    let mut sm = StateMachine::new(AppConfig::default());
    sm.handle_event(AppEvent::SetHideWhenIdle(true), 0);
    assert_eq!(sm.state().config.shape, OverlayShape::Notch);
    assert!(sm.state().config.hide_when_idle);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Hidden);

    sm.handle_event(AppEvent::SetShape(OverlayShape::Capsule), 10);
    assert_eq!(sm.state().config.shape, OverlayShape::Capsule);
    assert!(sm.state().config.hide_when_idle);

    sm.handle_event(AppEvent::SetHideWhenIdle(false), 20);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Idle);
    assert_eq!(sm.state().config.shape, OverlayShape::Capsule);
}

#[test]
fn dpi_layout_preserves_top_center_and_respects_work_area_and_scales() {
    let work_area = WorkAreaDip {
        x: 0.0,
        y: 48.0, // simulated top taskbar of 48 DIP
        width: 1536.0,
        height: 816.0,
    };

    for &dpi_scale in &[1.0_f32, 1.25, 1.5, 2.0] {
        let notch_idle = compute_overlay_geometry(
            OverlayShape::Notch,
            OverlayVisualState::Idle,
            PanelScale::Standard,
            work_area,
            dpi_scale,
            1.0,
        );
        assert_eq!(notch_idle.body_dip.width, 148.0);
        assert_eq!(notch_idle.body_dip.height, 44.0);
        assert_eq!(notch_idle.body_dip.y, 48.0);
        assert!((notch_idle.body_dip.center_x() - 768.0).abs() < 0.01);
        assert_eq!(notch_idle.shoulder_dip, 10.0);

        let capsule_idle = compute_overlay_geometry(
            OverlayShape::Capsule,
            OverlayVisualState::Idle,
            PanelScale::Standard,
            work_area,
            dpi_scale,
            1.0,
        );
        assert_eq!(capsule_idle.body_dip.width, 132.0);
        assert_eq!(capsule_idle.body_dip.height, 38.0);
        assert_eq!(capsule_idle.body_dip.y, 56.0); // 8 DIP gap below top work area
        assert!((capsule_idle.body_dip.center_x() - 768.0).abs() < 0.01);

        let notch_expanded = compute_overlay_geometry(
            OverlayShape::Notch,
            OverlayVisualState::Expanded,
            PanelScale::Standard,
            work_area,
            dpi_scale,
            1.0,
        );
        assert_eq!(notch_expanded.body_dip.width, 380.0);
        assert_eq!(notch_expanded.body_dip.height, 228.0);
        assert_eq!(notch_expanded.text_scale_x, 1.0);
        assert_eq!(notch_expanded.text_scale_y, 1.0);

        // Large (115%) scale + 200% DPI physical conversion check
        let notch_large = compute_overlay_geometry(
            OverlayShape::Notch,
            OverlayVisualState::CompactMusic,
            PanelScale::Large,
            work_area,
            dpi_scale,
            1.0,
        );
        assert!((notch_large.body_dip.width - 224.0 * 1.15).abs() < 0.1);
        assert!(
            (notch_large.body_px.width as f32 - notch_large.body_dip.width * dpi_scale).abs()
                <= 2.0
        );
    }
}

#[test]
fn layout_clamps_to_screen_margin_and_keeps_min_button_target() {
    let narrow = WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 390.0,
        height: 600.0,
    };
    let geom = compute_overlay_geometry(
        OverlayShape::Notch,
        OverlayVisualState::Expanded,
        PanelScale::Large,
        narrow,
        1.25,
        1.5, // enlarged Windows text scale
    );
    assert!(geom.body_dip.x >= 12.0);
    assert!(geom.body_dip.right() <= 390.0 - 12.0);
    assert!(geom.play_pause_rect_dip.width >= 32.0);
    assert!(geom.play_pause_rect_dip.height >= 32.0);
}

#[test]
fn hit_testing_passes_through_transparent_shoulders_and_outside_margins() {
    let work_area = WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 1536.0,
        height: 864.0,
    };
    let geom = compute_overlay_geometry(
        OverlayShape::Notch,
        OverlayVisualState::CompactMusic,
        PanelScale::Standard,
        work_area,
        1.25,
        1.0,
    );

    // Outer bottom corner of concave shoulder wing must be transparent (Outside)
    let shoulder_outer_x = geom.body_dip.x - 7.0;
    let shoulder_outer_y = geom.body_dip.bottom() - 4.0;
    assert_eq!(
        hit_test_overlay(&geom, shoulder_outer_x, shoulder_outer_y),
        HitZone::Outside
    );

    // Margin below bottom shadow must be Outside
    assert_eq!(
        hit_test_overlay(
            &geom,
            geom.body_dip.center_x(),
            geom.body_dip.bottom() + 4.0
        ),
        HitZone::Outside
    );

    // Center of play/pause button must hit PlayPause
    let pp = geom.play_pause_rect_dip;
    assert_eq!(
        hit_test_overlay(&geom, pp.center_x(), pp.center_y()),
        HitZone::PlayPause
    );

    // Center of body (outside button) must hit Body
    assert_eq!(
        hit_test_overlay(&geom, geom.body_dip.x + 28.0, geom.body_dip.center_y()),
        HitZone::Body
    );

    // Hidden state has empty input region
    let hidden = compute_overlay_geometry(
        OverlayShape::Notch,
        OverlayVisualState::Hidden,
        PanelScale::Standard,
        work_area,
        1.25,
        1.0,
    );
    assert_eq!(hit_test_overlay(&hidden, 768.0, 20.0), HitZone::Outside);
}

#[test]
fn state_machine_resolves_deterministic_hud_and_fullscreen_conflict() {
    let mut sm = StateMachine::new(AppConfig::default());
    sm.handle_event(
        AppEvent::MediaUpdated(MediaState::simulated_pasang(1, true)),
        0,
    );
    assert_eq!(sm.state().visual_state, OverlayVisualState::CompactMusic);

    sm.handle_event(AppEvent::HudVolume { percent: 42 }, 100);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Hud);

    sm.handle_event(AppEvent::HudVolume { percent: 48 }, 400);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Hud);

    // Track B starts at 700ms; HUD keeps priority until 1800ms
    sm.handle_event(
        AppEvent::MediaUpdated(MediaState {
            generation: 2,
            title: "Gelombang".to_string(),
            artist: "Ranu".to_string(),
            ..MediaState::simulated_pasang(2, true)
        }),
        700,
    );
    assert_eq!(sm.state().visual_state, OverlayVisualState::Hud);

    // Late decode from Track A (generation 1) must be ignored
    sm.handle_event(
        AppEvent::ArtworkDecoded {
            generation: 1,
            accent_rgb: (255, 0, 0),
        },
        750,
    );
    assert_ne!(sm.state().media.as_ref().unwrap().accent_rgb, (255, 0, 0));

    // At 1800ms HUD expires and Track B displays
    sm.tick(1800);
    assert_eq!(sm.state().visual_state, OverlayVisualState::CompactMusic);
    assert_eq!(sm.state().media.as_ref().unwrap().title, "Gelombang");

    // Fullscreen discards pending HUD and stops visual display
    sm.handle_event(AppEvent::HudVolume { percent: 60 }, 1900);
    sm.handle_event(AppEvent::FullscreenChanged(true), 2000);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Hidden);
    sm.handle_event(AppEvent::FullscreenChanged(false), 2100);
    assert_eq!(sm.state().visual_state, OverlayVisualState::CompactMusic);
}

#[test]
fn hover_peek_expand_escape_and_midflight_animation_reversal() {
    let mut sm = StateMachine::new(AppConfig::default());
    sm.handle_event(
        AppEvent::MediaUpdated(MediaState::simulated_pasang(1, true)),
        0,
    );

    // Hover takes 180ms before opening Peek
    sm.handle_event(AppEvent::PointerHoverChanged(true), 100);
    sm.tick(200);
    assert_eq!(sm.state().visual_state, OverlayVisualState::CompactMusic);
    sm.tick(280);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Peek);

    // Click body opens Expanded; pointer leaving does not close click-opened panel
    sm.handle_event(AppEvent::BodyClicked, 300);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Expanded);
    assert_eq!(sm.state().active_tab, PanelTab::Music);

    sm.handle_event(AppEvent::PointerHoverChanged(false), 350);
    assert_eq!(sm.state().visual_state, OverlayVisualState::Expanded);

    // Mid-flight animation reversal preserves position & velocity without snapping
    let mut spring = SpringState::new(0.0);
    spring.set_target(1.0, SpringParams::expand_360ms());
    for _ in 0..10 {
        spring.step(0.016);
    }
    let pos_mid = spring.value();
    let vel_mid = spring.velocity();
    assert!(pos_mid > 0.1 && pos_mid < 0.99);
    assert!(vel_mid > 0.0);

    spring.set_target(0.0, SpringParams::collapse_260ms());
    assert!((spring.value() - pos_mid).abs() < 1e-6);
    assert!((spring.velocity() - vel_mid).abs() < 1e-6);

    // Escape closes Expanded and requests focus return
    let effects = sm.handle_event(AppEvent::EscapePressed, 500);
    assert_eq!(sm.state().visual_state, OverlayVisualState::CompactMusic);
    assert!(effects.restore_previous_focus);
}

#[test]
fn state_machine_midflight_reversal_and_overshoot_limits() {
    // 1. Check 360ms expand spring overshoot <= 3% (1.03)
    let mut s = SpringState::new(0.0);
    s.set_target(1.0, SpringParams::expand_360ms());
    let mut peak = 0.0_f32;
    for _ in 0..100 {
        s.step(0.008);
        peak = peak.max(s.value());
    }
    assert!(peak <= 1.03, "expand overshoot {peak} exceeded 3%");

    // 2. Check StateMachine mid-flight reversal preserves width continuity without jumping to base
    let work_area = WorkAreaDip {
        x: 0.0,
        y: 0.0,
        width: 1536.0,
        height: 864.0,
    };
    let mut sm = StateMachine::new(AppConfig::default());
    sm.handle_event(
        AppEvent::MediaUpdated(MediaState::simulated_pasang(1, true)),
        0,
    );
    for t in (16..=400).step_by(16) {
        sm.tick(t);
    }
    // Start expanding to Expanded (380 DIP) from Compact (224 DIP)
    sm.handle_event(AppEvent::BodyClicked, 500);
    for i in 1..=6 {
        sm.tick(500 + i * 16);
    }
    let width_mid = sm.current_geometry(work_area, 1.0, 1.0).body_dip.width;
    assert!(
        width_mid > 240.0 && width_mid < 375.0,
        "unexpected mid width {width_mid}"
    );

    // Reverse with Escape mid-flight: immediate geometry must match width_mid (no snap!)
    sm.handle_event(AppEvent::EscapePressed, 600);
    let width_after_reverse = sm.current_geometry(work_area, 1.0, 1.0).body_dip.width;
    assert!(
        (width_after_reverse - width_mid).abs() < 5.0,
        "reversal snapped from {width_mid} to {width_after_reverse}"
    );
}

#[test]
fn frame_requests_drop_to_zero_when_static() {
    let mut sm = StateMachine::new(AppConfig::default());
    // Settle any initial state
    for ms in (0..=500).step_by(16) {
        sm.tick(ms);
    }
    assert!(!sm.needs_animation_frame());

    // Over 30 seconds of static Idle, 0 animation frames are requested
    let mut frames_in_30s = 0u32;
    for sec in 1..=30 {
        let now = 500 + sec * 1000;
        if sm.next_frame_deadline_ms().is_some() {
            frames_in_30s += 1;
        }
        sm.tick(now);
    }
    assert_eq!(frames_in_30s, 0);

    // Trigger Peek->Expanded transition: requests frames until settled, then stops
    sm.handle_event(AppEvent::BodyClicked, 31_000);
    assert!(sm.needs_animation_frame());
    for step in 1..=80 {
        sm.tick(31_000 + step * 16);
    }
    assert!(!sm.needs_animation_frame());
}

#[test]
fn adaptive_accent_falls_back_when_contrast_is_insufficient() {
    // Pure black cover fails contrast on #000000 surface -> fallback #80C7FF
    let black_cover = vec![0u8; 8 * 8 * 4];
    let accent_black = extract_adaptive_accent(&black_cover);
    assert_eq!(accent_black, FALLBACK_ACCENT);

    // Pure white cover fails dark glyph or contrast rules if outside range -> verify >= 4.5 on black AND >= 3.0 against dark glyph
    let white_cover = vec![255u8; 8 * 8 * 4];
    let accent_white = extract_adaptive_accent(&white_cover);
    assert!(contrast_ratio(accent_white, (0, 0, 0)) >= 4.5);
    assert!(contrast_ratio(accent_white, (11, 13, 18)) >= 3.0);
}
