use crate::{
    animation::{SpringParams, SpringState},
    layout::{
        OverlayGeometry, StateMetricsDip, WorkAreaDip, base_metrics_dip,
        compute_interpolated_geometry,
    },
    model::{
        AppConfig, AppEffects, AppEvent, AppState, HudKind, HudState, OverlayVisualState, PanelTab,
    },
};

pub const HOVER_PEEK_DELAY_MS: u64 = 180;
pub const HUD_HOLD_DURATION_MS: u64 = 1_400;

pub struct StateMachine {
    state: AppState,
    last_tick_ms: u64,
    from_metrics: StateMetricsDip,
    to_metrics: StateMetricsDip,
    morph_spring: SpringState,
    press_spring: SpringState,
    last_playback_tick_ms: u64,
}

impl StateMachine {
    pub fn new(config: AppConfig) -> Self {
        let state = AppState::new(config);
        let target = compute_visual_state(&state);
        let metrics = base_metrics_dip(state.config.shape, target, state.config.scale);
        let mut sm = Self {
            state,
            last_tick_ms: 0,
            from_metrics: metrics,
            to_metrics: metrics,
            morph_spring: SpringState::new(1.0),
            press_spring: SpringState::new(1.0),
            last_playback_tick_ms: 0,
        };
        sm.state.visual_state = target;
        sm
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn morph_progress(&self) -> f32 {
        self.morph_spring.value()
    }

    pub fn button_press_scale(&self) -> f32 {
        self.press_spring.value()
    }

    pub fn needs_animation_frame(&self) -> bool {
        !self.morph_spring.is_settled() || !self.press_spring.is_settled()
    }

    pub fn next_frame_deadline_ms(&self) -> Option<u64> {
        if self.needs_animation_frame() {
            return Some(self.last_tick_ms + 16);
        }
        let mut soonest: Option<u64> = None;
        let mut push_deadline = |deadline: u64| {
            soonest = Some(match soonest {
                Some(prev) => prev.min(deadline),
                None => deadline,
            });
        };

        if let Some(entered) = self.state.hover_entered_at_ms
            && self.state.pointer_hovering
            && !self.state.hover_peek_active
            && !self.state.panel_opened_by_click
            && !self.state.panel_opened_by_keyboard
        {
            push_deadline(entered + HOVER_PEEK_DELAY_MS);
        }

        if let Some(hud) = self.state.hud {
            push_deadline(hud.expires_at_ms);
        }

        // Only advance simulated elapsed second timer on screen when Expanded Music tab is visible and playing.
        if self.state.visual_state == OverlayVisualState::Expanded
            && self.state.active_tab == PanelTab::Music
            && self.state.media.as_ref().is_some_and(|m| m.playing)
        {
            push_deadline(self.last_playback_tick_ms + 1_000);
        }

        soonest
    }

    pub fn current_geometry(
        &self,
        work_area: WorkAreaDip,
        dpi_scale: f32,
        text_scale: f32,
    ) -> OverlayGeometry {
        compute_interpolated_geometry(
            self.state.config.shape,
            self.state.visual_state,
            self.from_metrics,
            self.to_metrics,
            self.morph_spring.value(),
            self.state.config.scale,
            work_area,
            dpi_scale,
            text_scale,
        )
    }

    pub fn handle_event(&mut self, event: AppEvent, now_ms: u64) -> AppEffects {
        self.advance_timers(now_ms);
        let prev_visual = self.state.visual_state;
        let mut effects = AppEffects::default();

        match event {
            AppEvent::SetShape(shape) => {
                if self.state.config.shape != shape {
                    self.state.config.shape = shape;
                    effects.repaint = true;
                    effects.update_region = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::SetHideWhenIdle(hide) => {
                if self.state.config.hide_when_idle != hide {
                    self.state.config.hide_when_idle = hide;
                    effects.repaint = true;
                    effects.update_region = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::SetScale(scale) => {
                if self.state.config.scale != scale {
                    self.state.config.scale = scale;
                    effects.repaint = true;
                    effects.update_region = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::SetResizeStrategy(strategy) => {
                self.state.config.resize_strategy = strategy;
            }
            AppEvent::SetReducedMotion(reduced) => {
                self.state.config.reduced_motion = reduced;
            }
            AppEvent::SetLanguage(lang) => {
                if self.state.config.language != lang {
                    self.state.config.language = lang;
                    effects.repaint = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::SetHighContrast(hc) => {
                if self.state.high_contrast != hc {
                    self.state.high_contrast = hc;
                    effects.repaint = true;
                }
            }
            AppEvent::SetPausedFromTray(paused) => {
                self.state.paused_from_tray = paused;
                if paused {
                    self.state.hud = None;
                    self.state.panel_opened_by_click = false;
                    self.state.panel_opened_by_keyboard = false;
                    self.state.hover_peek_active = false;
                }
                effects.repaint = true;
                effects.update_region = true;
                effects.sync_tray = true;
            }
            AppEvent::FullscreenChanged(active) => {
                self.state.fullscreen_active = active;
                if active {
                    // Discard ephemeral HUD on fullscreen per TECHNICAL_DESIGN §2.
                    self.state.hud = None;
                    self.state.panel_opened_by_click = false;
                    self.state.panel_opened_by_keyboard = false;
                    self.state.hover_peek_active = false;
                }
                effects.repaint = true;
                effects.update_region = true;
            }
            AppEvent::SessionLockedChanged(locked) => {
                self.state.session_locked = locked;
                if locked {
                    self.state.hud = None;
                }
                effects.repaint = true;
                effects.update_region = true;
            }
            AppEvent::DisplayOffChanged(off) => {
                self.state.display_off = off;
                effects.repaint = true;
                effects.update_region = true;
            }
            AppEvent::PointerHoverChanged(hovering) => {
                self.state.pointer_hovering = hovering;
                if hovering {
                    if self.state.hover_entered_at_ms.is_none() {
                        self.state.hover_entered_at_ms = Some(now_ms);
                    }
                } else {
                    self.state.hover_entered_at_ms = None;
                    self.state.hover_peek_active = false;
                    effects.repaint = true;
                }
            }
            AppEvent::BodyClicked => {
                let was_expanded =
                    self.state.panel_opened_by_click || self.state.panel_opened_by_keyboard;
                self.state.panel_opened_by_click = !was_expanded;
                self.state.panel_opened_by_keyboard = false;
                self.state.hover_peek_active = false;
                if self.state.panel_opened_by_click {
                    self.last_playback_tick_ms = now_ms;
                    effects.take_focus = true;
                } else {
                    effects.restore_previous_focus = true;
                }
                effects.repaint = true;
                effects.update_region = true;
            }
            AppEvent::SummonPanelFromKeyboard => {
                if !self.state.paused_from_tray && !self.state.fullscreen_active {
                    self.state.panel_opened_by_keyboard = true;
                    self.state.panel_opened_by_click = false;
                    self.last_playback_tick_ms = now_ms;
                    effects.take_focus = true;
                    effects.repaint = true;
                    effects.update_region = true;
                }
            }
            AppEvent::PlayPauseClicked => {
                self.trigger_press_feedback();
                if let Some(media) = &mut self.state.media {
                    media.playing = !media.playing;
                    self.last_playback_tick_ms = now_ms;
                }
                effects.repaint = true;
                effects.sync_tray = true;
            }
            AppEvent::PrevClicked => {
                self.trigger_press_feedback();
                if let Some(media) = &mut self.state.media {
                    media.position_secs = 0;
                    self.last_playback_tick_ms = now_ms;
                }
                effects.repaint = true;
            }
            AppEvent::NextClicked => {
                self.trigger_press_feedback();
                if let Some(media) = &mut self.state.media {
                    media.position_secs = 0;
                    self.last_playback_tick_ms = now_ms;
                }
                effects.repaint = true;
            }
            AppEvent::SeekRatio(ratio) => {
                if let Some(media) = &mut self.state.media {
                    let r = ratio.clamp(0.0, 1.0);
                    media.position_secs = ((media.duration_secs as f32) * r).round() as u32;
                    self.last_playback_tick_ms = now_ms;
                    effects.repaint = true;
                }
            }
            AppEvent::SelectTab(tab) => {
                if self.state.active_tab != tab {
                    self.state.active_tab = tab;
                    effects.repaint = true;
                }
            }
            AppEvent::EscapePressed => {
                if self.state.panel_opened_by_click || self.state.panel_opened_by_keyboard {
                    self.state.panel_opened_by_click = false;
                    self.state.panel_opened_by_keyboard = false;
                    self.state.hover_peek_active = false;
                    effects.restore_previous_focus = true;
                    effects.repaint = true;
                    effects.update_region = true;
                }
            }
            AppEvent::ClickedOutside => {
                if self.state.panel_opened_by_click || self.state.panel_opened_by_keyboard {
                    self.state.panel_opened_by_click = false;
                    self.state.panel_opened_by_keyboard = false;
                    self.state.hover_peek_active = false;
                    effects.repaint = true;
                    effects.update_region = true;
                }
            }
            AppEvent::MediaUpdated(media) => {
                let ignore_stale = self
                    .state
                    .media
                    .as_ref()
                    .is_some_and(|existing| media.generation < existing.generation);
                if !ignore_stale {
                    self.state.media = Some(media);
                    self.last_playback_tick_ms = now_ms;
                    effects.repaint = true;
                    effects.update_region = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::ClearMedia => {
                if self.state.media.is_some() {
                    self.state.media = None;
                    effects.repaint = true;
                    effects.update_region = true;
                    effects.sync_tray = true;
                }
            }
            AppEvent::ArtworkDecoded {
                generation,
                accent_rgb,
            } => {
                if let Some(media) = &mut self.state.media
                    && media.generation == generation
                    && media.accent_rgb != accent_rgb
                {
                    media.accent_rgb = accent_rgb;
                    effects.repaint = true;
                }
            }
            AppEvent::HudVolume { percent } => {
                if !self.state.paused_from_tray
                    && !self.state.fullscreen_active
                    && !self.state.session_locked
                    && !self.state.display_off
                {
                    let clamped = percent.min(100);
                    self.state.hud = Some(HudState {
                        kind: HudKind::Volume {
                            muted: clamped == 0,
                        },
                        percent: clamped,
                        expires_at_ms: now_ms + HUD_HOLD_DURATION_MS,
                    });
                    effects.repaint = true;
                    effects.update_region = true;
                }
            }
            AppEvent::ClockUpdated { hour, minute } => {
                if self.state.clock_hour != hour || self.state.clock_minute != minute {
                    self.state.clock_hour = hour;
                    self.state.clock_minute = minute;
                    if self.state.visual_state == OverlayVisualState::Idle {
                        effects.repaint = true;
                    }
                }
            }
            AppEvent::ExitRequested => {
                effects.exit = true;
            }
        }

        self.reconcile_visual_state(prev_visual, &mut effects);
        effects
    }

    pub fn tick(&mut self, now_ms: u64) -> AppEffects {
        let prev_visual = self.state.visual_state;
        let mut effects = AppEffects::default();
        self.advance_timers(now_ms);
        self.reconcile_visual_state(prev_visual, &mut effects);
        if self.needs_animation_frame() {
            effects.repaint = true;
            effects.update_region = true;
        }
        effects
    }

    fn trigger_press_feedback(&mut self) {
        if self.state.config.reduced_motion {
            self.press_spring.snap(1.0);
        } else {
            self.press_spring.snap(0.96);
            self.press_spring
                .set_target(1.0, SpringParams::press_90ms());
        }
    }

    fn advance_timers(&mut self, now_ms: u64) {
        let dt_ms = now_ms.saturating_sub(self.last_tick_ms);
        self.last_tick_ms = now_ms;

        if self.state.pointer_hovering
            && !self.state.hover_peek_active
            && !self.state.panel_opened_by_click
            && !self.state.panel_opened_by_keyboard
            && let Some(entered) = self.state.hover_entered_at_ms
            && now_ms >= entered + HOVER_PEEK_DELAY_MS
        {
            self.state.hover_peek_active = true;
        }

        if let Some(hud) = self.state.hud
            && now_ms >= hud.expires_at_ms
        {
            self.state.hud = None;
        }

        if let Some(media) = &mut self.state.media
            && media.playing
            && now_ms >= self.last_playback_tick_ms + 1_000
        {
            let elapsed_secs = ((now_ms - self.last_playback_tick_ms) / 1_000) as u32;
            self.last_playback_tick_ms += u64::from(elapsed_secs) * 1_000;
            if media.duration_secs > 0 {
                media.position_secs = (media.position_secs + elapsed_secs) % media.duration_secs;
            }
        }

        let dt_secs = dt_ms as f32 / 1000.0;
        if dt_secs > 0.0 {
            self.morph_spring.step(dt_secs);
            self.press_spring.step(dt_secs);
        }
    }

    fn reconcile_visual_state(
        &mut self,
        prev_visual: OverlayVisualState,
        effects: &mut AppEffects,
    ) {
        let next_visual = compute_visual_state(&self.state);
        let target_metrics = base_metrics_dip(
            self.state.config.shape,
            next_visual,
            self.state.config.scale,
        );

        if next_visual != prev_visual || self.to_metrics != target_metrics {
            let cur_t = self.morph_spring.value();
            let cur_metrics = StateMetricsDip {
                width: self.from_metrics.width
                    + (self.to_metrics.width - self.from_metrics.width) * cur_t,
                height: self.from_metrics.height
                    + (self.to_metrics.height - self.from_metrics.height) * cur_t,
                corner_radius: self.from_metrics.corner_radius
                    + (self.to_metrics.corner_radius - self.from_metrics.corner_radius) * cur_t,
                shoulder: self.from_metrics.shoulder
                    + (self.to_metrics.shoulder - self.from_metrics.shoulder) * cur_t,
                top_gap: self.from_metrics.top_gap
                    + (self.to_metrics.top_gap - self.from_metrics.top_gap) * cur_t,
            };

            self.state.visual_state = next_visual;
            effects.repaint = true;
            effects.update_region = true;

            if self.state.config.reduced_motion {
                self.from_metrics = target_metrics;
                self.to_metrics = target_metrics;
                self.morph_spring.snap(1.0);
                return;
            }

            let params = match (prev_visual, next_visual) {
                (_, OverlayVisualState::Expanded) => SpringParams::expand_360ms(),
                (OverlayVisualState::Expanded, _) => SpringParams::collapse_260ms(),
                (_, OverlayVisualState::Peek) => SpringParams::peek_140ms(),
                _ => SpringParams::collapse_260ms(),
            };

            // Preserve continuous position and velocity on reversal between endpoints.
            if self.from_metrics == target_metrics && self.morph_spring.target() > 0.5 {
                self.morph_spring.set_target(0.0, params);
            } else if self.to_metrics == target_metrics && self.morph_spring.target() < 0.5 {
                self.morph_spring.set_target(1.0, params);
            } else {
                self.from_metrics = cur_metrics;
                self.to_metrics = target_metrics;
                self.morph_spring = SpringState::new(0.0);
                self.morph_spring.set_target(1.0, params);
            }
        }
    }
}

pub fn compute_visual_state(state: &AppState) -> OverlayVisualState {
    if state.paused_from_tray
        || state.session_locked
        || state.display_off
        || state.fullscreen_active
    {
        return OverlayVisualState::Hidden;
    }
    if state.panel_opened_by_click || state.panel_opened_by_keyboard {
        return OverlayVisualState::Expanded;
    }
    if state.timer_finished_pending {
        return OverlayVisualState::CompactMusic;
    }
    if state.hud.is_some() {
        return OverlayVisualState::Hud;
    }
    let has_activity = state.media.is_some() || state.pointer_hovering;
    if state.config.hide_when_idle && !has_activity {
        return OverlayVisualState::Hidden;
    }
    if state.hover_peek_active {
        return OverlayVisualState::Peek;
    }
    if state.media.is_some() {
        return OverlayVisualState::CompactMusic;
    }
    OverlayVisualState::Idle
}
