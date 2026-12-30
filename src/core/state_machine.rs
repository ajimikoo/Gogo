//! Central priority state machine.
//!
//! Ported from `src/core/state_machine.cpp` with the Waktu (Timer /
//! Stopwatch) widget logic and all `AppEvent` variants in `model.rs`.

use super::lyrics::{
    active_lyric_index, project_position_ms, project_position_sec, simulated_lyrics_for,
};
use super::model::{
    count_controllable_sessions, AppConfig, AppEffects, AppEvent, AppState, DeviceStatus,
    FullscreenStyle, HudKind, HudState, IslandOpenMode, LyricsState, LyricsStatus, PanelMode,
    PanelTab, RemoteCmd, VisualState,
};
use super::model::{
    PomodoroMode, DEFAULT_HOVER_OPEN_DELAY_MS, DEFAULT_WIDGET_ORDER, WIDGET_ORDERS,
};

pub const HOVER_CLOSE_MS: u64 = 300;
pub const PEEK_RETRACT_MS: u64 = 520;
pub const HUD_HOLD_MS: u64 = 1500;
pub const TIMER_MIN_MINUTES: u32 = 5;
pub const TIMER_MAX_MINUTES: u32 = 1439; // 23h 59m

pub struct StateMachine {
    state: AppState,
    hover_leave_deadline_ms: Option<u64>,
    peek_retract_deadline_ms: Option<u64>,
    control_center_return: Option<PanelMode>,
}

fn grid_index_for_mode(grid_modes: &[PanelMode], mode: PanelMode) -> i32 {
    if let Some(pos) = grid_modes.iter().position(|m| *m == mode) {
        return pos as i32;
    }
    let mut idx = 0i32;
    for m in PanelMode::ALL {
        if m.implemented() {
            if m == mode {
                return idx;
            }
            idx += 1;
        }
    }
    0
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new(AppState::default())
    }
}

impl StateMachine {
    pub fn new(mut initial: AppState) -> Self {
        if !initial.active_mode.implemented() {
            initial.active_mode = PanelMode::Music;
        }
        if !WIDGET_ORDERS.contains(&initial.config.widget_order) {
            initial.config.widget_order = DEFAULT_WIDGET_ORDER;
        }
        initial.config.widget_order = super::model::visible_order(initial.config.widget_order);
        initial.config.disabled_widgets = AppConfig::sanitize_disabled_widgets(
            &initial.config.disabled_widgets,
            &initial.config.picker_modes(),
        );
        initial.grid_modes = initial.config.enabled_picker_modes();
        if !initial.grid_modes.contains(&initial.active_mode) {
            initial.active_mode = initial.grid_modes[0];
        }
        initial.active_tab = initial.active_mode.tab();
        initial.grid_focus_idx = grid_index_for_mode(&initial.grid_modes, initial.active_mode);
        if let Some(media) = initial.media.as_mut() {
            if media.anchor_mono_ms == 0 {
                media.anchor_position_sec = media.position_sec;
            }
        }
        let mut sm = Self {
            state: initial,
            hover_leave_deadline_ms: None,
            peek_retract_deadline_ms: None,
            control_center_return: None,
        };
        sm.state.visual_state = sm.resolve_visual_state();
        sm
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    /// Deadline of the pending hover-leave close, if any.
    pub fn hover_leave_deadline_ms(&self) -> Option<u64> {
        self.hover_leave_deadline_ms
    }

    fn is_fullscreen_hiding(&self) -> bool {
        self.state.fullscreen_suppressed && self.state.config.auto_hide_fullscreen
    }

    fn is_maximized_hiding(&self) -> bool {
        self.state.maximized_suppressed && self.state.config.auto_hide_maximized
    }

    fn is_window_hiding(&self) -> bool {
        self.is_fullscreen_hiding() || self.is_maximized_hiding()
    }

    fn is_quiet_focus_active(&self) -> bool {
        self.state.config.quiet_focus_mode
            && self.state.timer.running
            && self.state.timer.mode == PomodoroMode::Focus
    }

    fn is_urgent_hud(kind: HudKind) -> bool {
        matches!(
            kind,
            HudKind::Volume
                | HudKind::Mute
                | HudKind::MicMute
                | HudKind::LowBattery
                | HudKind::PomodoroDone
        )
    }

    pub fn resolve_visual_state(&self) -> VisualState {
        if self.state.tray_paused || self.state.session_locked || self.state.screen_off {
            return VisualState::Hidden;
        }
        if self.state.hud.as_ref().is_some_and(|h| {
            !matches!(
                h.kind,
                HudKind::MicMute
                    | HudKind::CapsLock
                    | HudKind::Volume
                    | HudKind::Mute
                    | HudKind::Brightness
            )
        }) {
            return VisualState::Hud;
        }
        if self.is_window_hiding() {
            if self.state.panel_open {
                return VisualState::Expanded;
            }
            if self
                .state
                .hud
                .as_ref()
                .is_some_and(|h| Self::is_urgent_hud(h.kind))
            {
                return VisualState::Hud;
            }
            if self.state.fullscreen_peeked {
                if self.state.timer.running
                    || self.state.power_visible()
                    || (self.state.config.lyrics_enabled && self.state.media.is_some())
                    || self.state.media.as_ref().is_some_and(|m| m.playing)
                    || self.state.compact_today().is_some_and(|activity| {
                        !self.state.config.hide_when_idle
                            || matches!(
                                activity,
                                super::today::CompactToday::Join
                                    | super::today::CompactToday::Agenda
                            )
                    })
                {
                    return VisualState::CompactMusic;
                }
                return VisualState::Idle;
            }
            return match self.state.config.fullscreen_style {
                FullscreenStyle::SmartPeek => VisualState::SmartPeek,
                FullscreenStyle::TotalHide => VisualState::Hidden,
            };
        }
        if self.state.panel_open {
            return VisualState::Expanded;
        }
        if self.state.hud.is_some() {
            return VisualState::Hud;
        }
        if self.state.timer.running
            || self.state.power_visible()
            || self.state.media.is_some()
            || self.state.compact_today().is_some_and(|activity| {
                !self.state.config.hide_when_idle
                    || matches!(
                        activity,
                        super::today::CompactToday::Join | super::today::CompactToday::Agenda
                    )
            })
        {
            return VisualState::CompactMusic;
        }
        // PRD idle rule: paused media with no active HUD/panel yields Idle/Hidden.
        if self.state.media.is_none() || !self.state.media.as_ref().is_some_and(|m| m.playing) {
            return if self.state.config.hide_when_idle {
                VisualState::Hidden
            } else {
                VisualState::Idle
            };
        }
        VisualState::CompactMusic
    }

    fn sync_projected_position(&mut self, now_ms: u64) {
        let lyrics_enabled = self.state.config.lyrics_enabled;
        let Some(media) = self.state.media.as_mut() else {
            return;
        };
        if media.simulated && media.playing && media.duration_sec > 0 {
            let elapsed_s = now_ms.saturating_sub(media.anchor_mono_ms) / 1000;
            let wrapped =
                ((media.anchor_position_sec as u64 + elapsed_s) % media.duration_sec as u64) as u32;
            media.position_sec = wrapped;
        } else {
            media.position_sec = project_position_sec(media, now_ms);
        }
        let pos_ms = if media.simulated {
            media.position_sec as u64 * 1000
        } else {
            project_position_ms(media, now_ms)
        };
        if lyrics_enabled && !self.state.lyrics.lines.is_empty() {
            self.state.active_lyric_idx = active_lyric_index(&self.state.lyrics, pos_ms);
        }
    }

    fn current_track_key(&self) -> String {
        match self.state.media.as_ref() {
            Some(media) => media.lyric_key(),
            None => String::new(),
        }
    }

    fn refresh_lyrics_for_track(&mut self, fx: &mut AppEffects, now_ms: u64) {
        if !self.state.config.lyrics_enabled || self.state.media.is_none() {
            self.state.lyrics = LyricsState::default();
            self.state.active_lyric_idx = -1;
            fx.lyrics_changed = true;
            fx.cancel_lyrics_fetch = true;
            return;
        }
        let key = self.current_track_key();
        let simulated = self.state.media.as_ref().is_some_and(|m| m.simulated);
        if simulated {
            let title = self
                .state
                .media
                .as_ref()
                .map(|m| m.title.clone())
                .unwrap_or_default();
            let pos_sec = self
                .state
                .media
                .as_ref()
                .map(|m| m.position_sec)
                .unwrap_or(0);
            let lines = simulated_lyrics_for(&title);
            self.state.lyrics.status = LyricsStatus::Simulated;
            self.state.lyrics.track_key = key;
            self.state.lyrics.lines = lines;
            self.state.lyrics.from_online = false;
            let pos_ms = pos_sec as u64 * 1000;
            self.state.active_lyric_idx = active_lyric_index(&self.state.lyrics, pos_ms);
            fx.lyrics_changed = true;
            return;
        }
        if self.state.lyrics.track_key != key || self.state.lyrics.status == LyricsStatus::Disabled
        {
            self.state.lyrics.status = LyricsStatus::Loading;
            self.state.lyrics.track_key = key;
            self.state.lyrics.lines.clear();
            self.state.lyrics.from_online = false;
            self.state.active_lyric_idx = -1;
            fx.lyrics_changed = true;
            fx.cancel_lyrics_fetch = true;
            fx.request_lyrics_fetch = true;
            fx.lyrics_allow_online = self.state.config.lyrics_online_enabled;
        } else {
            self.sync_projected_position(now_ms);
            fx.lyrics_changed = true;
        }
    }

    fn sync_legacy_widget_order_from_picker(&mut self, order: &[PanelMode]) {
        let legacy: Vec<PanelTab> = order
            .iter()
            .copied()
            .map(PanelMode::tab)
            .filter(|t| matches!(t, PanelTab::Music | PanelTab::Time))
            .collect();
        if legacy.len() == 2 {
            self.state.config.widget_order = [legacy[0], legacy[1], PanelTab::Device];
        }
    }

    fn sync_grid_modes(&mut self, fx: &mut AppEffects) {
        let order = self.state.config.picker_modes();
        self.state.config.disabled_widgets =
            AppConfig::sanitize_disabled_widgets(&self.state.config.disabled_widgets, &order);
        self.state.grid_modes = self.state.config.enabled_picker_modes();
        if !self.state.grid_modes.contains(&self.state.active_mode) {
            let fallback = self.state.grid_modes[0];
            if self.state.active_mode == PanelMode::Today {
                self.state.tasks.input_focused = false;
                self.state.today_composer = super::today::TodayComposer::None;
            }
            if self.state.active_mode == PanelMode::Music {
                self.state.music_volume_open = false;
            }
            self.state.active_mode = fallback;
            self.state.active_tab = fallback.tab();
            fx.mode_changed = true;
            fx.tab_changed = true;
            fx.visual_changed = true;
            fx.header_changed = true;
        }
        self.state.grid_focus_idx =
            grid_index_for_mode(&self.state.grid_modes, self.state.active_mode);
    }

    fn apply_mode_selection(
        &mut self,
        mode: PanelMode,
        fx: &mut AppEffects,
        now_ms: u64,
        from_grid: bool,
    ) {
        if !mode.implemented() || !self.state.grid_modes.contains(&mode) {
            return;
        }
        let was_grid = self.state.mode_grid_open;
        self.state.mode_grid_open = false;
        self.state.grid_keyboard_focus = false;
        self.state.music_volume_open = false;
        self.state.grid_focus_idx = grid_index_for_mode(&self.state.grid_modes, mode);

        if self.state.active_mode != mode {
            self.control_center_return =
                (mode == PanelMode::ControlCenter).then_some(self.state.active_mode);
            if mode != PanelMode::Today {
                self.state.tasks.input_focused = false;
                self.state.today_composer = super::today::TodayComposer::None;
            }
            fx.mode_switch_dir = if from_grid {
                0
            } else if self.state.grid_focus_idx
                > grid_index_for_mode(&self.state.grid_modes, self.state.active_mode)
            {
                1
            } else {
                -1
            };
            self.state.active_mode = mode;
            self.state.active_tab = mode.tab();
            if mode == PanelMode::Music {
                self.sync_projected_position(now_ms);
            }
            fx.mode_changed = true;
            fx.tab_changed = true;
            fx.visual_changed = true;
            fx.header_changed = true;
        } else if was_grid {
            fx.grid_changed = true;
            fx.visual_changed = true;
            fx.header_changed = true;
        }
    }

    fn sync_visual_and_effects(
        &mut self,
        prev: VisualState,
        effects: &mut AppEffects,
        now_ms: u64,
    ) {
        if !self.state.panel_open && self.state.active_mode == PanelMode::ControlCenter {
            let fallback = self
                .control_center_return
                .take()
                .filter(|mode| self.state.grid_modes.contains(mode))
                .or_else(|| {
                    self.state
                        .grid_modes
                        .iter()
                        .copied()
                        .find(|mode| *mode != PanelMode::ControlCenter)
                });
            if let Some(mode) = fallback {
                self.apply_mode_selection(mode, effects, now_ms, false);
            }
        }
        // Independent pending decisions survive preemption, preserving the underlying view.
        let confirming = self.state.hud.as_ref().is_some_and(|h| {
            matches!(
                h.kind,
                HudKind::ConnectedCall | HudKind::CallEnded | HudKind::PowerSaver
            )
        });
        let decision = if self.state.incoming.is_some() {
            Some((HudKind::IncomingCall, 0, false))
        } else if confirming {
            None
        } else if self.state.low_pending {
            Some((
                HudKind::LowBattery,
                self.state
                    .pending_level
                    .unwrap_or(self.state.device.battery_pct),
                false,
            ))
        } else if self.state.timer.finished {
            Some((
                HudKind::PomodoroDone,
                0,
                self.state.timer.mode == PomodoroMode::Break,
            ))
        } else {
            None
        };
        if let Some((kind, value_pct, flag)) = decision {
            let next = HudState {
                kind,
                value_pct,
                flag,
                expires_ms: if kind == HudKind::LowBattery {
                    self.state
                        .hud
                        .as_ref()
                        .filter(|h| h.kind == kind)
                        .map_or_else(|| now_ms.saturating_add(4000), |h| h.expires_ms)
                } else {
                    u64::MAX
                },
            };
            effects.hud_changed |= self.state.hud.as_ref() != Some(&next);
            self.state.hud = Some(next);
            self.hover_leave_deadline_ms = None;
        } else if self.state.hud.as_ref().is_some_and(|h| {
            matches!(
                h.kind,
                HudKind::IncomingCall
                    | HudKind::LowBattery
                    | HudKind::PomodoroDone
                    | HudKind::Charging
            ) && (h.kind != HudKind::Charging || self.state.timer.running && !self.state.panel_open)
        }) {
            self.state.hud = None;
            effects.hud_changed = true;
        }
        let next = self.resolve_visual_state();
        self.state.visual_state = next;
        if !self.state.notes_visible() {
            self.state.notes.editing = false;
        }
        if next != VisualState::Expanded || self.state.mode_grid_open {
            self.state.pages_until = None;
        }
        if !self.state.panel_open {
            self.state.music_volume_open = false;
            self.state.mode_grid_open = false;
            self.state.tasks.input_focused = false;
            self.state.today_composer = super::today::TodayComposer::None;
        }
        if prev != next {
            effects.visual_changed = true;
        }
    }

    fn apply_suppression_change(&mut self, active: bool, prev_active: bool, now_ms: u64) -> bool {
        if prev_active == active {
            return false;
        }
        if active {
            self.state.panel_open = false;
            self.state.panel_pinned = false;
            self.state.tasks.input_focused = false;
            self.state.today_composer = super::today::TodayComposer::None;
            self.state.hover_inside = false;
            self.state.hovered_zone = crate::core::layout::HitZone::Outside;
            self.state.fullscreen_peeked = false;
            if !self.state.hud.as_ref().is_some_and(|h| {
                matches!(
                    h.kind,
                    HudKind::IncomingCall | HudKind::LowBattery | HudKind::PomodoroDone
                )
            }) {
                self.state.hud = None;
            }
            self.hover_leave_deadline_ms = None;
            self.peek_retract_deadline_ms = None;
        } else {
            self.state.fullscreen_peeked = false;
            self.peek_retract_deadline_ms = None;
            self.sync_projected_position(now_ms);
        }
        true
    }

    pub fn handle_event(&mut self, ev: &AppEvent, now_ms: u64) -> AppEffects {
        if matches!(
            ev,
            AppEvent::TimerToggle
                | AppEvent::TimerSetMinutes(_)
                | AppEvent::TimerExtendMinutes(_)
                | AppEvent::SelectPomodoroMode(_)
        ) && self
            .state
            .timer
            .deadline_ms()
            .is_some_and(|deadline| now_ms >= deadline)
        {
            return self.tick(now_ms);
        }
        if matches!(ev, AppEvent::TickTimers) {
            return self.tick(now_ms);
        }
        let mut fx = AppEffects::default();
        let prev = self.state.visual_state;
        let was_open = self.state.panel_open;
        let previous_mode = self.state.active_mode;
        self.apply_event(ev, now_ms, &mut fx);
        if !was_open
            && self.state.panel_open
            && self.state.timer.running
            && matches!(
                ev,
                AppEvent::PointerHoverChanged(true)
                    | AppEvent::SummonFromKeyboard
                    | AppEvent::CompactClicked
            )
        {
            self.apply_mode_selection(PanelMode::Focus, &mut fx, now_ms, false);
        }
        if !self.state.panel_open
            || self.state.mode_grid_open
            || self.state.active_tab != PanelTab::Time
            || matches!(
                ev,
                AppEvent::TimerToggle
                    | AppEvent::TimerSetMinutes(_)
                    | AppEvent::TimerReset
                    | AppEvent::SelectPomodoroMode(_)
            )
        {
            self.state.presets_open = false;
        }

        self.sync_visual_and_effects(prev, &mut fx, now_ms);
        if self.state.visual_state == VisualState::Expanded
            && !self.state.mode_grid_open
            && previous_mode != self.state.active_mode
            && (was_open
                || matches!(
                    ev,
                    AppEvent::CycleModeStep(_) | AppEvent::SelectTab(_) | AppEvent::SelectMode(_)
                ))
        {
            self.state.pages_until = Some(now_ms.saturating_add(1650));
            fx.header_changed = true;
        }
        fx
    }

    fn apply_event(&mut self, ev: &AppEvent, now_ms: u64, fx: &mut AppEffects) {
        match ev {
            AppEvent::SetShape(shape) => {
                if self.state.config.shape != *shape {
                    self.state.config.shape = *shape;
                    fx.visual_changed = true;
                    fx.save_config = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetScale(scale) => {
                if self.state.config.scale != *scale {
                    self.state.config.scale = *scale;
                    fx.visual_changed = true;
                    fx.immediate = true;
                    fx.save_config = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetHideWhenIdle(flag) => {
                if self.state.config.hide_when_idle != *flag {
                    self.state.config.hide_when_idle = *flag;
                    fx.visual_changed = true;
                    fx.save_config = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetLanguage(lang) => {
                if self.state.config.language != *lang {
                    self.state.config.language = *lang;
                    fx.theme_changed = true;
                    fx.sync_tray = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetMonitorDevice(device) => {
                if self.state.config.monitor_device != *device {
                    self.state.config.monitor_device = device.clone();
                    fx.monitor_changed = true;
                    fx.visual_changed = true;
                    fx.immediate = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetHudVolumeEnabled(flag) => {
                if self.state.config.hud_volume_enabled != *flag {
                    self.state.config.hud_volume_enabled = *flag;
                    if !*flag
                        && self
                            .state
                            .hud
                            .as_ref()
                            .is_some_and(|h| h.kind == HudKind::Volume || h.kind == HudKind::Mute)
                    {
                        self.state.hud = None;
                    }
                    fx.save_config = true;
                }
            }
            AppEvent::SetHudBrightnessEnabled(flag) => {
                if self.state.config.hud_brightness_enabled != *flag {
                    self.state.config.hud_brightness_enabled = *flag;
                    if !*flag
                        && self
                            .state
                            .hud
                            .as_ref()
                            .is_some_and(|h| h.kind == HudKind::Brightness)
                    {
                        self.state.hud = None;
                    }
                    fx.save_config = true;
                }
            }
            AppEvent::SetShowMascot(flag) => {
                if self.state.config.show_mascot != *flag {
                    self.state.config.show_mascot = *flag;
                    fx.clock_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetShowBattery(flag) => {
                if self.state.config.show_battery != *flag {
                    self.state.config.show_battery = *flag;
                    fx.device_changed = true;
                    fx.clock_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetHotkeyEnabled(flag) => {
                if self.state.config.hotkey_enabled != *flag {
                    self.state.config.hotkey_enabled = *flag;
                    fx.hotkey_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetFirstRunHintShown(flag) => {
                if self.state.config.first_run_hint_shown != *flag {
                    self.state.config.first_run_hint_shown = *flag;
                    fx.save_config = true;
                }
            }
            AppEvent::ResetDefaults { language } => {
                let was_hiding = self.is_window_hiding();
                let seen_changelog = self.state.config.last_seen_changelog_version.clone();
                self.state.config = AppConfig::default();
                self.state.config.last_seen_changelog_version = seen_changelog;
                self.sync_grid_modes(fx);
                self.state.config.language = *language;
                self.state.hud = None;
                self.state.music_volume_open = false;
                self.state.tasks.input_focused = false;
                self.state.today_composer = super::today::TodayComposer::None;
                self.state.lyrics = LyricsState::default();
                self.state.active_lyric_idx = -1;
                self.hover_leave_deadline_ms = None;
                let now_hiding = self.is_window_hiding();
                self.apply_suppression_change(now_hiding, was_hiding, now_ms);
                fx.visual_changed = true;
                fx.theme_changed = true;
                fx.monitor_changed = true;
                fx.hotkey_changed = true;
                fx.device_changed = true;
                fx.lyrics_changed = true;
                fx.cancel_lyrics_fetch = true;
                fx.immediate = true;
                fx.sync_tray = true;
                fx.save_config = true;
            }
            AppEvent::SetTrayPaused(flag) => {
                if self.state.tray_paused != *flag {
                    self.state.tray_paused = *flag;
                    if self.state.tray_paused {
                        self.state.panel_open = false;
                        self.state.panel_pinned = false;
                        self.state.tasks.input_focused = false;
                        self.state.today_composer = super::today::TodayComposer::None;
                        self.state.hover_inside = false;
                        self.state.hud = None;
                        self.hover_leave_deadline_ms = None;
                    }
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetHighContrast(flag) => {
                if self.state.high_contrast != *flag {
                    self.state.high_contrast = *flag;
                    fx.theme_changed = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetReducedMotion(flag) => {
                if self.state.config.reduced_motion != *flag {
                    self.state.config.reduced_motion = *flag;
                    fx.save_config = true;
                    fx.visual_changed = true;
                    fx.immediate = true;
                }
            }
            AppEvent::SetSystemReducedMotion(flag) => {
                if self.state.system_reduced_motion != *flag {
                    self.state.system_reduced_motion = *flag;
                    fx.visual_changed = true;
                    fx.immediate = true;
                }
            }
            AppEvent::SetSlowMotion(flag) => {
                if self.state.config.slow_motion != *flag {
                    self.state.config.slow_motion = *flag;
                    fx.save_config = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::SetAutoHideFullscreen(flag) => {
                if self.state.config.auto_hide_fullscreen != *flag {
                    let was_hiding = self.is_window_hiding();
                    self.state.config.auto_hide_fullscreen = *flag;
                    let now_hiding = self.is_window_hiding();
                    self.apply_suppression_change(now_hiding, was_hiding, now_ms);
                    fx.visual_changed = true;
                    fx.hotkey_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetAutoHideMaximized(flag) => {
                if self.state.config.auto_hide_maximized != *flag {
                    let was_hiding = self.is_window_hiding();
                    self.state.config.auto_hide_maximized = *flag;
                    let now_hiding = self.is_window_hiding();
                    self.apply_suppression_change(now_hiding, was_hiding, now_ms);
                    fx.visual_changed = true;
                    fx.hotkey_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetFullscreenStyle(style) => {
                if self.state.config.fullscreen_style != *style {
                    self.state.config.fullscreen_style = *style;
                    if *style == FullscreenStyle::TotalHide && self.is_window_hiding() {
                        self.state.fullscreen_peeked = false;
                        self.peek_retract_deadline_ms = None;
                    }
                    fx.visual_changed = true;
                    fx.hotkey_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetOpenMode(mode) => {
                if self.state.config.open_mode != *mode {
                    self.state.config.open_mode = *mode;
                    if *mode == IslandOpenMode::Click {
                        self.hover_leave_deadline_ms = None;
                    }
                    fx.hover_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetHoverOpenDelayMs(_) => {
                let normalized = DEFAULT_HOVER_OPEN_DELAY_MS;
                if self.state.config.hover_open_delay_ms != normalized {
                    self.state.config.hover_open_delay_ms = normalized;
                    fx.save_config = true;
                }
            }
            AppEvent::ToggleFullscreenPeek => {
                if self.state.tray_paused || self.state.session_locked || self.state.screen_off {
                    return;
                }
                if self.is_window_hiding() {
                    self.hover_leave_deadline_ms = None;
                    self.peek_retract_deadline_ms = None;
                    if self.state.fullscreen_peeked || self.state.panel_open {
                        self.state.fullscreen_peeked = false;
                        self.state.panel_open = false;
                        self.state.panel_pinned = false;
                        self.state.mode_grid_open = false;
                        self.state.grid_keyboard_focus = false;
                        self.state.music_volume_open = false;
                        self.state.tasks.input_focused = false;
                        self.state.today_composer = super::today::TodayComposer::None;
                    } else {
                        self.state.fullscreen_peeked = true;
                        self.sync_projected_position(now_ms);
                    }
                    fx.visual_changed = true;
                }
            }
            AppEvent::FullscreenChanged(flag) => {
                let was_hiding = self.is_window_hiding();
                self.state.fullscreen_suppressed = *flag;
                let now_hiding = self.is_window_hiding();
                self.apply_suppression_change(now_hiding, was_hiding, now_ms);
            }
            AppEvent::MaximizedChanged(flag) => {
                let was_hiding = self.is_window_hiding();
                self.state.maximized_suppressed = *flag;
                let now_hiding = self.is_window_hiding();
                self.apply_suppression_change(now_hiding, was_hiding, now_ms);
            }
            AppEvent::SessionLockChanged(flag) => {
                let prev = self.state.session_locked;
                self.state.session_locked = *flag;
                self.apply_suppression_change(*flag, prev, now_ms);
            }
            AppEvent::ScreenOffChanged(flag) => {
                let prev = self.state.screen_off;
                self.state.screen_off = *flag;
                self.apply_suppression_change(*flag, prev, now_ms);
            }
            AppEvent::ClockUpdated { hour, minute, text } => {
                let text_changed = !text.is_empty() && self.state.clock_text != *text;
                if self.state.clock_hour != *hour
                    || self.state.clock_minute != *minute
                    || text_changed
                {
                    self.state.clock_hour = *hour;
                    self.state.clock_minute = *minute;
                    if !text.is_empty() {
                        self.state.clock_text = text.clone();
                    }
                    fx.clock_changed = true;
                }
            }
            AppEvent::DateUpdated(date) => {
                if self.state.today_date != *date {
                    self.state.today_date = date.clone();
                }
                if self.state.config.sync_daily_focus_date(date) {
                    fx.save_config = true;
                    fx.clock_changed = true;
                }
            }
            AppEvent::SetQuietFocusMode(flag) => {
                if self.state.config.quiet_focus_mode != *flag {
                    self.state.config.quiet_focus_mode = *flag;
                    fx.save_config = true;
                }
            }
            AppEvent::PointerZoneChanged(zone) => {
                if self.state.hovered_zone != *zone {
                    self.state.hovered_zone = *zone;
                    fx.hover_changed = true;
                }
            }
            AppEvent::PointerHoverChanged(flag) => {
                if !*flag && self.state.hovered_zone != crate::core::layout::HitZone::Outside {
                    self.state.hovered_zone = crate::core::layout::HitZone::Outside;
                    fx.hover_changed = true;
                }
                if self.state.visual_state == VisualState::Hud
                    && (self.state.timer.finished
                        || self.state.low_pending
                        || self.state.incoming.is_some())
                {
                    if self.state.hover_inside != *flag {
                        self.state.hover_inside = *flag;
                        fx.hover_changed = true;
                    }
                    return;
                }
                let hover_changed = self.state.hover_inside != *flag;
                self.state.hover_inside = *flag;
                if self.state.tray_paused || self.state.session_locked || self.state.screen_off {
                    return;
                }
                if self.state.config.open_mode == IslandOpenMode::Click {
                    if hover_changed {
                        fx.hover_changed = true;
                    }
                    self.hover_leave_deadline_ms = None;
                    if self.is_window_hiding() {
                        if *flag {
                            self.peek_retract_deadline_ms = None;
                            if !self.state.fullscreen_peeked
                                && self.state.config.fullscreen_style == FullscreenStyle::SmartPeek
                            {
                                self.state.fullscreen_peeked = true;
                                self.sync_projected_position(now_ms);
                            }
                        } else if self.state.fullscreen_peeked
                            && !self.state.panel_open
                            && !self.state.panel_pinned
                            && !self.state.today_composer.is_open()
                        {
                            self.peek_retract_deadline_ms =
                                Some(now_ms.saturating_add(PEEK_RETRACT_MS));
                        }
                    }
                    return;
                }
                if self.is_window_hiding() {
                    if *flag {
                        self.hover_leave_deadline_ms = None;
                        self.peek_retract_deadline_ms = None;
                        if !self.state.fullscreen_peeked {
                            if self.state.config.fullscreen_style == FullscreenStyle::SmartPeek {
                                self.state.fullscreen_peeked = true;
                                self.sync_projected_position(now_ms);
                            }
                        } else if !self.state.panel_open {
                            self.state.panel_open = true;
                            self.state.panel_pinned = false;
                            self.state.hud = None;
                            if self.state.media.is_some()
                                && self.state.active_mode == PanelMode::Music
                            {
                                self.sync_projected_position(now_ms);
                            }
                        }
                    } else if !self.state.today_composer.is_open() {
                        if self.state.panel_open && !self.state.panel_pinned {
                            self.hover_leave_deadline_ms =
                                Some(now_ms.saturating_add(HOVER_CLOSE_MS));
                        }
                        if self.state.fullscreen_peeked && !self.state.panel_pinned {
                            self.peek_retract_deadline_ms =
                                Some(now_ms.saturating_add(PEEK_RETRACT_MS));
                        }
                    }
                    return;
                }
                if *flag {
                    self.hover_leave_deadline_ms = None;
                    if !self.state.panel_open {
                        self.state.panel_open = true;
                        self.state.panel_pinned = false;
                        self.state.hud = None;
                        if self.state.media.is_some() && self.state.active_mode == PanelMode::Music
                        {
                            self.sync_projected_position(now_ms);
                        }
                    }
                } else if self.state.panel_open
                    && !self.state.panel_pinned
                    && !self.state.today_composer.is_open()
                {
                    self.hover_leave_deadline_ms = Some(now_ms.saturating_add(HOVER_CLOSE_MS));
                }
            }
            AppEvent::CompactClicked => {
                if self.state.tray_paused || self.state.session_locked || self.state.screen_off {
                    return;
                }
                if self.state.visual_state == VisualState::Hud
                    && (self.state.timer.finished
                        || self.state.low_pending
                        || self.state.incoming.is_some())
                {
                    return;
                }
                if self.is_window_hiding() && !self.state.fullscreen_peeked {
                    self.hover_leave_deadline_ms = None;
                    self.peek_retract_deadline_ms = None;
                    self.state.fullscreen_peeked = true;
                    self.sync_projected_position(now_ms);
                    fx.visual_changed = true;
                } else if !self.state.panel_open {
                    self.hover_leave_deadline_ms = None;
                    self.peek_retract_deadline_ms = None;
                    self.state.panel_open = true;
                    self.state.panel_pinned = false;
                    if !self.state.low_pending
                        && !self.state.timer.finished
                        && self.state.incoming.is_none()
                    {
                        self.state.hud = None;
                    }
                    if self.state.media.is_some() && self.state.active_mode == PanelMode::Music {
                        self.sync_projected_position(now_ms);
                    }
                    fx.visual_changed = true;
                }
            }
            AppEvent::SummonFromKeyboard => {
                if self.state.tray_paused
                    || self.is_window_hiding()
                    || self.state.session_locked
                    || self.state.screen_off
                {
                    return;
                }
                self.hover_leave_deadline_ms = None;
                if !self.state.low_pending {
                    self.state.hud = None;
                }
                if self.state.panel_open {
                    self.state.panel_open = false;
                    self.state.panel_pinned = false;
                    self.state.mode_grid_open = false;
                    self.state.grid_keyboard_focus = false;
                    self.state.music_volume_open = false;
                    self.state.tasks.input_focused = false;
                    self.state.today_composer = super::today::TodayComposer::None;
                    fx.restore_previous_focus = true;
                } else {
                    self.state.panel_open = true;
                    self.state.panel_pinned = true;
                    if self.state.media.is_some() && self.state.active_mode == PanelMode::Music {
                        self.sync_projected_position(now_ms);
                    }
                    fx.take_focus = true;
                }
            }
            AppEvent::EscapePressed => {
                if let Some(h) = self.state.hud.take() {
                    if h.kind == HudKind::IncomingCall {
                        self.state.incoming = None;
                    } else if h.kind == HudKind::LowBattery {
                        self.state.low_pending = false;
                        self.state.pending_level = None;
                    } else if h.kind == HudKind::PomodoroDone {
                        self.state.timer.reset_to_configured(now_ms);
                    }
                    fx.hud_changed = true;
                    return;
                }
                if self.state.notes.editing {
                    self.state.notes.editing = false;
                    fx.needs_redraw = true;
                    return;
                }
                if self.state.today_composer.is_open() {
                    self.state.today_composer = super::today::TodayComposer::None;
                    fx.visual_changed = true;
                    fx.needs_redraw = true;
                    return;
                }
                if self.state.tasks.input_focused {
                    self.state.tasks.input_focused = false;
                    fx.needs_redraw = true;
                    return;
                }
                if self.state.presets_open {
                    self.state.presets_open = false;
                    fx.visual_changed = true;
                    return;
                }

                if !self.state.panel_open && !self.state.timer.finished {
                    self.state.low_pending = false;
                }
                self.hover_leave_deadline_ms = None;
                if self.state.panel_open {
                    if self.state.mode_grid_open {
                        self.state.mode_grid_open = false;
                        self.state.grid_keyboard_focus = false;
                        fx.grid_changed = true;
                        fx.visual_changed = true;
                        fx.header_changed = true;
                    } else if self.state.music_volume_open {
                        self.state.music_volume_open = false;
                        fx.device_changed = true;
                    } else {
                        let was_pinned = self.state.panel_pinned;
                        self.state.panel_open = false;
                        self.state.panel_pinned = false;
                        fx.restore_previous_focus = was_pinned;
                    }
                } else if self.is_window_hiding() && self.state.fullscreen_peeked {
                    self.state.fullscreen_peeked = false;
                    self.peek_retract_deadline_ms = None;
                    fx.visual_changed = true;
                }
            }
            AppEvent::ClickedOutside => {
                self.hover_leave_deadline_ms = None;
                if self.state.panel_open {
                    self.state.panel_open = false;
                    self.state.panel_pinned = false;
                    self.state.mode_grid_open = false;
                    self.state.grid_keyboard_focus = false;
                    self.state.music_volume_open = false;
                    self.state.tasks.input_focused = false;
                    self.state.today_composer = super::today::TodayComposer::None;
                }
                if self.is_window_hiding() && self.state.fullscreen_peeked {
                    self.state.fullscreen_peeked = false;
                    self.peek_retract_deadline_ms = None;
                }
            }
            AppEvent::SetSurfaceSkin(skin) => {
                let normalized = skin.normalize_supported();
                if self.state.config.surface_skin != normalized {
                    self.state.config.surface_skin = normalized;
                    fx.theme_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetWidgetOrder(order) => {
                if WIDGET_ORDERS.contains(order) {
                    let order = super::model::visible_order(*order);
                    self.state.config.widget_order = order;
                    let mut picker = self.state.config.picker_modes();
                    let mut legacy = order[..2].iter().copied().map(PanelMode::from_tab);
                    for mode in &mut picker {
                        if matches!(mode, PanelMode::Music | PanelMode::Focus) {
                            *mode = legacy.next().unwrap_or(*mode);
                        }
                    }
                    self.state.config.picker_order = Some(picker);
                    self.sync_grid_modes(fx);
                    fx.grid_changed = true;
                    fx.header_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::MoveWidget(from, to) => {
                let len = self.state.grid_modes.len();
                if self.state.mode_grid_open && *from < len && *to < len && from != to {
                    let mode = self.state.grid_modes.remove(*from);
                    self.state.grid_modes.insert(*to, mode);
                    let mut full = self.state.config.picker_modes();
                    let mut enabled_iter = self.state.grid_modes.iter().copied();
                    for slot in &mut full {
                        if !self.state.config.disabled_widgets.contains(slot) {
                            if let Some(next_mode) = enabled_iter.next() {
                                *slot = next_mode;
                            }
                        }
                    }
                    self.sync_legacy_widget_order_from_picker(&full);
                    self.state.config.picker_order = Some(full);
                    fx.header_changed = true;
                    self.state.grid_focus_idx = *to as i32;
                    fx.save_config = true;
                }
            }
            AppEvent::MoveWidgetOrder(from, to) => {
                let mut order = self.state.config.picker_modes();
                if *from < order.len() && *to < order.len() && from != to {
                    let mode = order.remove(*from);
                    order.insert(*to, mode);
                    self.sync_legacy_widget_order_from_picker(&order);
                    self.state.config.picker_order = Some(order);
                    self.sync_grid_modes(fx);
                    fx.grid_changed = true;
                    fx.header_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SetWidgetEnabled(mode, enabled) => {
                if !mode.implemented() {
                    return;
                }
                let order = self.state.config.picker_modes();
                let mut disabled = AppConfig::sanitize_disabled_widgets(
                    &self.state.config.disabled_widgets,
                    &order,
                );
                if *enabled {
                    let before = disabled.len();
                    disabled.retain(|m| m != mode);
                    if disabled.len() != before {
                        self.state.config.disabled_widgets = disabled;
                        self.sync_grid_modes(fx);
                        fx.grid_changed = true;
                        fx.header_changed = true;
                        fx.save_config = true;
                    }
                } else {
                    let enabled_count = self.state.config.enabled_picker_modes().len();
                    if enabled_count <= 1 || disabled.contains(mode) {
                        return;
                    }
                    disabled.push(*mode);
                    self.state.config.disabled_widgets =
                        AppConfig::sanitize_disabled_widgets(&disabled, &order);
                    self.sync_grid_modes(fx);
                    fx.grid_changed = true;
                    fx.header_changed = true;
                    fx.save_config = true;
                }
            }
            AppEvent::SelectTab(tab) => {
                let mode = PanelMode::from_tab(*tab);
                self.apply_mode_selection(mode, fx, now_ms, false);
            }
            AppEvent::SelectMode(mode) => {
                let from_grid = self.state.mode_grid_open;
                self.apply_mode_selection(*mode, fx, now_ms, from_grid);
            }
            AppEvent::ToggleModeGrid => {
                if self.state.tray_paused
                    || (self.is_window_hiding() && !self.state.panel_open)
                    || self.state.session_locked
                    || self.state.screen_off
                {
                    return;
                }
                self.hover_leave_deadline_ms = None;
                if !self.state.panel_open {
                    self.state.panel_open = true;
                    self.state.panel_pinned = true;
                    if !self.state.low_pending {
                        self.state.hud = None;
                    }
                    fx.take_focus = true;
                }
                self.state.mode_grid_open = !self.state.mode_grid_open;
                if self.state.mode_grid_open {
                    self.state.music_volume_open = false;
                    self.state.tasks.input_focused = false;
                    self.state.today_composer = super::today::TodayComposer::None;
                    self.state.grid_focus_idx =
                        grid_index_for_mode(&self.state.grid_modes, self.state.active_mode);
                    self.state.grid_keyboard_focus = false;
                } else {
                    self.state.grid_keyboard_focus = false;
                }
                fx.grid_changed = true;
                fx.visual_changed = true;
                fx.header_changed = true;
            }
            AppEvent::GridNavigate(delta) => {
                if self.state.mode_grid_open {
                    let count = self.state.grid_modes.len() as i32;
                    if count > 0 {
                        let cur = self.state.grid_focus_idx.clamp(0, count - 1);
                        let step = if *delta == 4 || *delta == -4 {
                            if count <= 4 {
                                if *delta > 0 {
                                    1
                                } else {
                                    -1
                                }
                            } else {
                                *delta
                            }
                        } else if *delta >= 0 {
                            1
                        } else {
                            -1
                        };
                        let next = ((cur + step) % count + count) % count;
                        if next != self.state.grid_focus_idx || !self.state.grid_keyboard_focus {
                            self.state.grid_focus_idx = next;
                            self.state.grid_keyboard_focus = true;
                            fx.grid_changed = true;
                        }
                    }
                }
            }
            AppEvent::GridConfirmFocused => {
                if self.state.mode_grid_open && !self.state.grid_modes.is_empty() {
                    let count = self.state.grid_modes.len() as i32;
                    let idx = self.state.grid_focus_idx.clamp(0, count - 1) as usize;
                    let mode = self.state.grid_modes[idx];
                    self.apply_mode_selection(mode, fx, now_ms, true);
                }
            }
            AppEvent::CycleModeStep(delta) => {
                if self.state.panel_open && !self.state.mode_grid_open {
                    let count = self.state.grid_modes.len();
                    if count > 1 {
                        let count_i = count as i32;
                        let cur =
                            grid_index_for_mode(&self.state.grid_modes, self.state.active_mode);
                        let step = if *delta >= 0 { 1 } else { -1 };
                        let next = (1..count_i)
                            .map(|offset| {
                                let index = (cur + step * offset).rem_euclid(count_i) as usize;
                                self.state.grid_modes[index]
                            })
                            .find(|mode| *mode != PanelMode::ControlCenter);
                        if let Some(mode) = next {
                            self.apply_mode_selection(mode, fx, now_ms, false);
                            fx.mode_switch_dir = step;
                        }
                    }
                }
            }
            AppEvent::TogglePinClicked => {
                if self.state.panel_open {
                    self.state.panel_pinned = !self.state.panel_pinned;
                    if self.state.panel_pinned {
                        self.hover_leave_deadline_ms = None;
                        self.peek_retract_deadline_ms = None;
                    } else if !self.state.hover_inside
                        && self.state.config.open_mode == IslandOpenMode::Hover
                        && !self.state.today_composer.is_open()
                    {
                        self.hover_leave_deadline_ms = Some(now_ms.saturating_add(HOVER_CLOSE_MS));
                        if self.is_window_hiding() && self.state.fullscreen_peeked {
                            self.peek_retract_deadline_ms =
                                Some(now_ms.saturating_add(PEEK_RETRACT_MS));
                        }
                    }
                    fx.header_changed = true;
                }
            }
            AppEvent::SettingsClicked => {
                fx.open_settings = true;
            }
            AppEvent::SessionPrevClicked
            | AppEvent::SessionNextClicked
            | AppEvent::CycleMediaSession => {
                let mut ctrl_indices: Vec<usize> = Vec::new();
                for (i, s) in self.state.sessions.iter().enumerate() {
                    if s.controllable {
                        ctrl_indices.push(i);
                    }
                }
                if ctrl_indices.len() > 1 {
                    let mut cur_pos = 0usize;
                    for (k, &idx) in ctrl_indices.iter().enumerate() {
                        if self.state.selected_session_id.as_deref()
                            == Some(self.state.sessions[idx].id.as_str())
                        {
                            cur_pos = k;
                            break;
                        }
                    }
                    let n = ctrl_indices.len();
                    let is_prev = matches!(ev, AppEvent::SessionPrevClicked);
                    let next_pos = if is_prev {
                        (cur_pos + n - 1) % n
                    } else {
                        (cur_pos + 1) % n
                    };
                    let target_idx = ctrl_indices[next_pos];
                    let target = &self.state.sessions[target_idx];
                    self.state.preferred_session_id = Some(target.id.clone());
                    if !target.playing && self.state.sessions.iter().any(|s| s.playing) {
                        return;
                    }
                    self.state.selected_session_id = Some(target.id.clone());
                    self.state.lyrics = LyricsState::default();
                    self.state.active_lyric_idx = -1;
                    fx.cancel_lyrics_fetch = true;
                    fx.lyrics_changed = true;
                    fx.track_changed = true;
                    fx.session_switch_dir = if is_prev { -1 } else { 1 };
                }
            }
            AppEvent::ToggleLyricsClicked => {
                self.state.config.lyrics_enabled = !self.state.config.lyrics_enabled;
                fx.save_config = true;
                fx.lyrics_changed = true;
                fx.header_changed = true;
                if self.state.visual_state == VisualState::Expanded
                    && self.state.active_tab == PanelTab::Music
                {
                    fx.visual_changed = true;
                }
                self.refresh_lyrics_for_track(fx, now_ms);
            }
            AppEvent::SetLyricsOnlineEnabled(flag) => {
                if self.state.config.lyrics_online_enabled != *flag {
                    self.state.config.lyrics_online_enabled = *flag;
                    fx.save_config = true;
                    if !*flag {
                        fx.cancel_lyrics_fetch = true;
                        if self.state.lyrics.from_online
                            || self.state.lyrics.status == LyricsStatus::Loading
                        {
                            self.state.lyrics = LyricsState::default();
                            self.state.active_lyric_idx = -1;
                            fx.lyrics_changed = true;
                        }
                        let should_refresh = self.state.config.lyrics_enabled
                            && self.state.media.as_ref().is_some_and(|m| !m.simulated);
                        if should_refresh {
                            self.refresh_lyrics_for_track(fx, now_ms);
                        }
                    } else {
                        let should_refresh = self.state.config.lyrics_enabled
                            && self.state.media.as_ref().is_some_and(|m| !m.simulated)
                            && matches!(
                                self.state.lyrics.status,
                                LyricsStatus::LocalOnly
                                    | LyricsStatus::Offline
                                    | LyricsStatus::NotFound
                                    | LyricsStatus::Disabled
                            );
                        if should_refresh {
                            self.state.lyrics.status = LyricsStatus::Disabled;
                            self.refresh_lyrics_for_track(fx, now_ms);
                        }
                    }
                }
            }
            AppEvent::SetAutoCheckUpdates(flag) => {
                if self.state.config.auto_check_updates != *flag {
                    self.state.config.auto_check_updates = *flag;
                    fx.save_config = true;
                }
            }
            AppEvent::RecordUpdateCheck(ts_sec) => {
                if self.state.config.last_update_check_sec != *ts_sec {
                    self.state.config.last_update_check_sec = *ts_sec;
                    fx.save_config = true;
                }
            }
            AppEvent::MarkChangelogSeen(ver) => {
                let normalized = ver.trim().trim_start_matches(['v', 'V']);
                if !normalized.is_empty()
                    && self.state.config.last_seen_changelog_version != normalized
                {
                    self.state.config.last_seen_changelog_version = normalized.to_string();
                    fx.save_config = true;
                }
            }
            AppEvent::ToggleMusicVolumeClicked => {
                self.state.music_volume_open = !self.state.music_volume_open;
                fx.device_changed = true;
            }
            AppEvent::LyricsUpdated(lyrics) => {
                if self.state.config.lyrics_enabled
                    && lyrics.track_key == self.current_track_key()
                    && (!lyrics.from_online || self.state.config.lyrics_online_enabled)
                {
                    self.state.lyrics = lyrics.clone();
                    if let Some(media) = self.state.media.as_ref() {
                        let pos_ms = project_position_ms(media, now_ms);
                        self.state.active_lyric_idx =
                            active_lyric_index(&self.state.lyrics, pos_ms);
                    }
                    fx.lyrics_changed = true;
                }
            }
            AppEvent::LyricTick => {
                if self.state.media.as_ref().is_some_and(|m| m.playing) {
                    let prev_sec = self
                        .state
                        .media
                        .as_ref()
                        .map(|m| m.position_sec)
                        .unwrap_or(0);
                    let prev_idx = self.state.active_lyric_idx;
                    self.sync_projected_position(now_ms);
                    let next_sec = self
                        .state
                        .media
                        .as_ref()
                        .map(|m| m.position_sec)
                        .unwrap_or(0);
                    if next_sec != prev_sec {
                        fx.playback_ticked = true;
                    }
                    if self.state.active_lyric_idx != prev_idx {
                        fx.lyrics_changed = true;
                    }
                }
            }
            AppEvent::RealMediaUpdated { media, sessions } => {
                let prev_multi = count_controllable_sessions(&self.state.sessions) > 1;
                self.state.sessions = sessions.clone();
                let next_multi = count_controllable_sessions(&self.state.sessions) > 1;
                fx.track_changed = prev_multi != next_multi;
                let preferred = self
                    .state
                    .sessions
                    .iter()
                    .find(|s| Some(&s.id) == self.state.preferred_session_id.as_ref());
                if preferred.is_none() {
                    self.state.preferred_session_id = None;
                }
                if let Some(new_media) = media {
                    // Only reject a stale response if the explicit preference still wins.
                    if preferred.is_some_and(|p| {
                        p.id != new_media.session_id && (p.playing || !new_media.playing)
                    }) {
                        return;
                    }
                    let prev_any = self.state.media.is_some();
                    let session_switched =
                        prev_any
                            && self.state.media.as_ref().is_some_and(|m| {
                                m.session_id != new_media.session_id || m.simulated
                            });
                    let meta_same = prev_any
                        && self.state.media.as_ref().is_some_and(|m| {
                            !m.simulated
                                && m.session_id == new_media.session_id
                                && m.title == new_media.title
                                && m.artist == new_media.artist
                        });
                    let same_track = meta_same
                        && self.state.media.as_ref().is_some_and(|m| {
                            m.cover_hash == new_media.cover_hash
                                && m.cover_rgba.len() == new_media.cover_rgba.len()
                                && m.accent == new_media.accent
                        });
                    let prev_lyric_idx = self.state.active_lyric_idx;
                    let video_changed = meta_same
                        && new_media.needs_video_match()
                        && self
                            .state
                            .media
                            .as_ref()
                            .is_some_and(|m| m.duration_sec != new_media.duration_sec);

                    let mut stored = new_media.clone();
                    if stored.anchor_mono_ms == 0 && stored.anchor_position_sec == 0 {
                        stored.anchor_position_sec = stored.position_sec;
                        stored.anchor_mono_ms = now_ms;
                    }
                    // When a player (notably Spotify Desktop SMTC) omits timeline duration/position
                    // on periodic polls, keep the existing monotonic anchor so synced lyrics do not
                    // reset back to 0:00 every poll cycle.
                    if meta_same
                        && stored.playing
                        && stored.duration_sec == 0
                        && stored.position_sec == 0
                        && stored.anchor_fraction_ms == 0
                    {
                        if let Some(prev_media) = self.state.media.as_ref() {
                            if prev_media.playing && prev_media.anchor_mono_ms > 0 {
                                stored.anchor_mono_ms = prev_media.anchor_mono_ms;
                                stored.anchor_position_sec = prev_media.anchor_position_sec;
                                stored.anchor_fraction_ms = prev_media.anchor_fraction_ms;
                                stored.position_sec = project_position_sec(prev_media, now_ms);
                            }
                        }
                    }
                    self.state.media = Some(stored);
                    self.sync_projected_position(now_ms);
                    self.state.selected_session_id =
                        Some(self.state.media.as_ref().unwrap().session_id.clone());
                    if session_switched {
                        self.state.lyrics = LyricsState::default();
                        self.state.active_lyric_idx = -1;
                        fx.cancel_lyrics_fetch = true;
                    }
                    if video_changed && self.state.config.lyrics_enabled {
                        fx.track_changed = !same_track;
                        fx.playback_ticked = true;
                        self.refresh_lyrics_for_track(fx, now_ms);
                    } else if same_track {
                        fx.playback_ticked = true;
                        if self.state.config.lyrics_enabled
                            && self.state.lyrics.status == LyricsStatus::Disabled
                        {
                            // A rapid A -> B -> A can return before B's first snapshot.
                            self.refresh_lyrics_for_track(fx, now_ms);
                        } else if self.state.config.lyrics_enabled
                            && prev_lyric_idx != self.state.active_lyric_idx
                        {
                            fx.lyrics_changed = true;
                        }
                    } else {
                        fx.track_changed = true;
                        if !prev_any {
                            fx.visual_changed = true;
                        }
                        if self.state.config.lyrics_enabled
                            && (!meta_same || self.state.lyrics.status == LyricsStatus::Disabled)
                        {
                            self.refresh_lyrics_for_track(fx, now_ms);
                        } else if self.state.config.lyrics_enabled
                            && prev_lyric_idx != self.state.active_lyric_idx
                        {
                            fx.lyrics_changed = true;
                        }
                    }
                    fx.sync_tray = true;
                } else {
                    let clear_real = self.state.media.as_ref().is_some_and(|m| !m.simulated);
                    if clear_real {
                        self.state.media = None;
                        self.state.selected_session_id = None;
                        self.state.lyrics = LyricsState::default();
                        self.state.active_lyric_idx = -1;
                        fx.track_changed = true;
                        fx.lyrics_changed = true;
                        fx.cancel_lyrics_fetch = true;
                        fx.grid_changed = true;
                        fx.visual_changed = true;
                        fx.sync_tray = true;
                    }
                }
            }
            AppEvent::RealDeviceUpdated {
                device,
                suppress_hud,
            } => {
                self.apply_device_update(device, fx, now_ms, *suppress_hud);
            }
            AppEvent::CapsLock(on) => {
                if self.can_show_device_hud_kind(HudKind::CapsLock) {
                    self.state.hud = Some(HudState {
                        kind: HudKind::CapsLock,
                        value_pct: 0,
                        flag: *on,
                        expires_ms: now_ms.saturating_add(1350),
                    });
                    fx.hud_changed = true;
                }
            }
            AppEvent::DeviceAction(action) => {
                fx.device_action = Some(*action);
            }
            AppEvent::DeviceMuteToggleClicked => {
                if self.state.device.audio_available {
                    fx.remote_cmd = RemoteCmd::ToggleMute;
                }
            }
            AppEvent::DeviceVolumeRatio(ratio) => {
                if self.state.device.audio_available {
                    let pct = ((ratio * 100.0).round() as i32).clamp(0, 100);
                    self.state.device.volume_pct = pct;
                    fx.device_changed = true;
                    fx.remote_cmd = RemoteCmd::SetVolumePct(pct);
                }
            }
            AppEvent::DeviceVolumeDelta(delta) => {
                // `delta` is a percentage-point delta (e.g. ±2 per wheel notch).
                if self.state.device.audio_available {
                    let pct = (self.state.device.volume_pct + *delta).clamp(0, 100);
                    self.state.device.volume_pct = pct;
                    fx.device_changed = true;
                    fx.remote_cmd = RemoteCmd::SetVolumePct(pct);
                }
            }
            AppEvent::PlayPauseClicked => {
                let Some(media) = self.state.media.as_mut() else {
                    return;
                };
                if media.simulated {
                    if media.playing {
                        // Capture the exact sub-second projected position before pausing.
                        let elapsed_ms = now_ms.saturating_sub(media.anchor_mono_ms);
                        let raw_ms = media.anchor_position_sec as u64 * 1000
                            + media.anchor_fraction_ms as u64
                            + elapsed_ms;
                        let wrapped_ms = if media.duration_sec > 0 {
                            raw_ms % (media.duration_sec as u64 * 1000)
                        } else {
                            raw_ms
                        };
                        media.position_sec = (wrapped_ms / 1000) as u32;
                        media.anchor_fraction_ms = (wrapped_ms % 1000) as u16;
                    }
                    media.playing = !media.playing;
                    media.anchor_position_sec = media.position_sec;
                    media.anchor_mono_ms = now_ms;
                    fx.playback_ticked = true;
                } else if media.can_play_pause {
                    fx.remote_cmd = RemoteCmd::PlayPause;
                    fx.remote_session_id = media.session_id.clone();
                }
            }
            AppEvent::PrevTrackClicked => {
                let Some(media) = self.state.media.as_ref() else {
                    return;
                };
                if media.simulated && !self.state.playlist.is_empty() {
                    let len = self.state.playlist.len();
                    self.state.playlist_index = (self.state.playlist_index + len - 1) % len;
                    let keep_play = media.playing;
                    let idx = self.state.playlist_index;
                    let mut next = self.state.playlist[idx].clone();
                    next.playing = keep_play;
                    next.anchor_position_sec = next.position_sec;
                    next.anchor_fraction_ms = 0;
                    next.anchor_mono_ms = now_ms;
                    self.state.media = Some(next);
                    fx.track_changed = true;
                    self.refresh_lyrics_for_track(fx, now_ms);
                } else if !media.simulated && media.can_prev {
                    fx.remote_cmd = RemoteCmd::Prev;
                    fx.remote_session_id = media.session_id.clone();
                }
            }
            AppEvent::NextTrackClicked => {
                let Some(media) = self.state.media.as_ref() else {
                    return;
                };
                if media.simulated && !self.state.playlist.is_empty() {
                    let len = self.state.playlist.len();
                    self.state.playlist_index = (self.state.playlist_index + 1) % len;
                    let keep_play = media.playing;
                    let idx = self.state.playlist_index;
                    let mut next = self.state.playlist[idx].clone();
                    next.playing = keep_play;
                    next.anchor_position_sec = next.position_sec;
                    next.anchor_fraction_ms = 0;
                    next.anchor_mono_ms = now_ms;
                    self.state.media = Some(next);
                    fx.track_changed = true;
                    self.refresh_lyrics_for_track(fx, now_ms);
                } else if !media.simulated && media.can_next {
                    fx.remote_cmd = RemoteCmd::Next;
                    fx.remote_session_id = media.session_id.clone();
                }
            }
            AppEvent::SeekRatio(ratio) => {
                let lyrics_enabled = self.state.config.lyrics_enabled;
                let Some(media) = self.state.media.as_mut() else {
                    return;
                };
                if !(media.can_seek && media.duration_sec > 0) {
                    return;
                }
                let r = ratio.clamp(0.0, 1.0);
                let target = (r * media.duration_sec as f32).round() as u32;
                media.position_sec = target;
                media.anchor_position_sec = target;
                media.anchor_fraction_ms = 0;
                media.anchor_mono_ms = now_ms;
                let simulated = media.simulated;
                let session_id = media.session_id.clone();
                self.sync_projected_position(now_ms);
                fx.playback_ticked = true;
                fx.lyrics_changed = lyrics_enabled;
                if !simulated {
                    fx.remote_cmd = RemoteCmd::SeekSec(target);
                    fx.remote_session_id = session_id;
                }
            }
            AppEvent::ToggleSimulatedMedia => {
                let is_sim_active = self.state.media.as_ref().is_some_and(|m| m.simulated);
                if is_sim_active {
                    self.state.media = None;
                } else if !self.state.playlist.is_empty() {
                    let idx = self.state.playlist_index % self.state.playlist.len();
                    let mut track = self.state.playlist[idx].clone();
                    track.anchor_position_sec = track.position_sec;
                    track.anchor_fraction_ms = 0;
                    track.anchor_mono_ms = now_ms;
                    self.state.media = Some(track);
                }
                fx.track_changed = true;
                fx.visual_changed = true;
                fx.grid_changed = true;
                fx.sync_tray = true;
                self.refresh_lyrics_for_track(fx, now_ms);
            }
            AppEvent::ClearMedia => {
                if self.state.media.is_some() {
                    self.state.media = None;
                    self.state.lyrics = LyricsState::default();
                    self.state.active_lyric_idx = -1;
                    fx.track_changed = true;
                    fx.lyrics_changed = true;
                    fx.visual_changed = true;
                    fx.grid_changed = true;
                    fx.cancel_lyrics_fetch = true;
                    fx.sync_tray = true;
                }
            }
            AppEvent::PlaybackTick1s => {
                if self
                    .state
                    .media
                    .as_ref()
                    .is_some_and(|m| m.playing && m.duration_sec > 0)
                {
                    let prev_sec = self
                        .state
                        .media
                        .as_ref()
                        .map(|m| m.position_sec)
                        .unwrap_or(0);
                    let prev_idx = self.state.active_lyric_idx;
                    self.sync_projected_position(now_ms);
                    let next_sec = self
                        .state
                        .media
                        .as_ref()
                        .map(|m| m.position_sec)
                        .unwrap_or(0);
                    if next_sec != prev_sec {
                        fx.playback_ticked = true;
                    }
                    if self.state.active_lyric_idx != prev_idx {
                        fx.lyrics_changed = true;
                    }
                }
            }
            AppEvent::TickTimers => {
                // Handled in `handle_event` before `apply_event`.
            }
            AppEvent::TrayQuit => {
                fx.exit = true;
            }
            // ---- Waktu (Timer / Stopwatch) ----
            AppEvent::SelectPomodoroMode(mode) => {
                if self.state.timer.mode != *mode {
                    self.state.timer.select_mode(*mode, now_ms);
                    fx.visual_changed = true;
                    fx.clock_changed = true;
                }
            }
            AppEvent::PomodoroDismiss | AppEvent::PomodoroContinue => {
                if self
                    .state
                    .hud
                    .as_ref()
                    .is_some_and(|h| h.kind == HudKind::PomodoroDone)
                    && self.state.timer.finished
                    && !self.state.low_pending
                {
                    let start = matches!(ev, AppEvent::PomodoroContinue);
                    let mode = if !start {
                        self.state.timer.mode
                    } else if self.state.timer.mode == PomodoroMode::Focus {
                        PomodoroMode::Break
                    } else {
                        PomodoroMode::Focus
                    };
                    self.state.timer.select_mode(mode, now_ms);
                    if start {
                        self.state.timer.start(now_ms);
                    }
                    fx.clock_changed = true;
                    fx.hud_changed = true;
                }
            }
            AppEvent::IncomingCall(name) => {
                if !name.trim().is_empty() {
                    self.state.call_source = None;
                    self.state.incoming = Some(name.clone());
                    fx.hud_changed = true;
                }
            }
            AppEvent::ResolveCall(accept) => {
                if let Some(name) = self.state.incoming.take() {
                    if *accept {
                        self.state.caller = Some(name);
                        self.state.hud = Some(HudState {
                            kind: HudKind::ConnectedCall,
                            expires_ms: now_ms + 1650,
                            value_pct: 0,
                            flag: true,
                        });
                    }
                    fx.hud_changed = true;
                }
            }
            AppEvent::EndCall => {
                if self.state.caller.take().is_some() {
                    self.state.hud = Some(HudState {
                        kind: HudKind::CallEnded,
                        expires_ms: now_ms + 1500,
                        value_pct: 0,
                        flag: false,
                    });
                    fx.hud_changed = true;
                }
            }
            AppEvent::PowerSaverConfirmed => {
                self.state.hud = Some(HudState {
                    kind: HudKind::PowerSaver,
                    expires_ms: now_ms + 1350,
                    value_pct: 0,
                    flag: true,
                });
                fx.hud_changed = true;
            }
            AppEvent::TogglePresets => {
                if !self.state.timer.running && self.state.timer.mode == PomodoroMode::Focus {
                    self.state.presets_open = !self.state.presets_open;
                    fx.visual_changed = true;
                }
            }
            AppEvent::TimerToggle => {
                let timer = &mut self.state.timer;
                if timer.finished {
                    timer.reset_to_configured(now_ms);
                } else if timer.running {
                    timer.remaining_ms = timer.remaining_at(now_ms);
                    timer.running = false;
                    timer.anchor_mono_ms = now_ms;
                } else {
                    timer.start(now_ms);
                }
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::TimerReset => {
                self.state.timer.reset_to_configured(now_ms);
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::TimerSetMinutes(minutes) => {
                self.state.timer.set_minutes(*minutes, now_ms);
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::TimerAddMinutes(delta) => {
                let cur = (self.state.timer.configured_sec / 60) as i32;
                let raw = cur + *delta;
                let stepped = if *delta != 0 && *delta % 5 == 0 {
                    if *delta < 0 {
                        (raw + 4) / 5 * 5
                    } else {
                        raw / 5 * 5
                    }
                } else {
                    raw
                };
                let max_step = if *delta != 0 && *delta % 5 == 0 {
                    TIMER_MAX_MINUTES / 5 * 5
                } else {
                    TIMER_MAX_MINUTES
                };
                let next = stepped.clamp(TIMER_MIN_MINUTES as i32, max_step as i32) as u32;
                self.state.timer.set_minutes(next, now_ms);
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::TimerExtendMinutes(delta) => {
                let timer = &mut self.state.timer;
                if timer.finished {
                    return;
                }
                let rem = timer.remaining_at(now_ms);
                let delta_ms = (*delta as i64) * 60_000;
                let max_ms = (TIMER_MAX_MINUTES as u64) * 60_000;
                let new_rem = ((rem as i64) + delta_ms).clamp(60_000, max_ms as i64) as u64;
                let add_sec = (new_rem.saturating_sub(rem) / 1000) as u32;
                timer.remaining_ms = new_rem;
                timer.configured_sec = timer
                    .configured_sec
                    .saturating_add(add_sec)
                    .min(TIMER_MAX_MINUTES * 60);
                timer.anchor_mono_ms = now_ms;
                // Keep running state unchanged when extending active timer.
                fx.clock_changed = true;
            }
            AppEvent::StopwatchToggle => {
                let now = now_ms;
                if self.state.stopwatch.running {
                    let elapsed = self.state.stopwatch.elapsed_at(now);
                    self.state.stopwatch.elapsed_ms = elapsed;
                    self.state.stopwatch.anchor_mono_ms = now;
                    self.state.stopwatch.running = false;
                } else {
                    self.state.stopwatch.anchor_mono_ms = now;
                    self.state.stopwatch.running = true;
                }
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::StopwatchReset => {
                self.state.stopwatch.elapsed_ms = 0;
                self.state.stopwatch.running = false;
                self.state.stopwatch.anchor_mono_ms = now_ms;
                fx.visual_changed = true;
                fx.clock_changed = true;
            }
            AppEvent::TimeSelectStopwatch(stopwatch) => {
                if self.state.time_subtab_stopwatch != *stopwatch {
                    self.state.time_subtab_stopwatch = *stopwatch;
                    fx.visual_changed = true;
                    fx.clock_changed = true;
                    fx.header_changed = true;
                }
            }
            // ---- Quick Tasks / Mini Checklist ----
            AppEvent::TaskSave(id, title, due) => {
                if self.state.tasks.save_task(*id, title, *due) {
                    fx.visual_changed = true;
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                }
            }
            AppEvent::TaskAdd(title) => {
                let before = (
                    self.state
                        .tasks
                        .total_count()
                        .min(super::tasks::VISIBLE_TASK_ROWS),
                    self.state.tasks.all_done(),
                );
                if self.state.tasks.add_task(title) {
                    let after = (
                        self.state
                            .tasks
                            .total_count()
                            .min(super::tasks::VISIBLE_TASK_ROWS),
                        self.state.tasks.all_done(),
                    );
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                    if before != after {
                        fx.visual_changed = true;
                    }
                }
            }
            AppEvent::TaskToggle(id) => {
                let before = (
                    self.state
                        .tasks
                        .total_count()
                        .min(super::tasks::VISIBLE_TASK_ROWS),
                    self.state.tasks.all_done(),
                );
                if self.state.tasks.toggle_task(*id) {
                    if self.state.tasks.all_done() {
                        self.state.tasks.input_focused = false;
                    }
                    let after = (
                        self.state
                            .tasks
                            .total_count()
                            .min(super::tasks::VISIBLE_TASK_ROWS),
                        self.state.tasks.all_done(),
                    );
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                    if before != after {
                        fx.visual_changed = true;
                    }
                }
            }
            AppEvent::TaskDelete(id) => {
                let before = (
                    self.state
                        .tasks
                        .total_count()
                        .min(super::tasks::VISIBLE_TASK_ROWS),
                    self.state.tasks.all_done(),
                );
                if self.state.tasks.delete_task(*id) {
                    if self.state.tasks.all_done() {
                        self.state.tasks.input_focused = false;
                    }
                    let after = (
                        self.state
                            .tasks
                            .total_count()
                            .min(super::tasks::VISIBLE_TASK_ROWS),
                        self.state.tasks.all_done(),
                    );
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                    if before != after {
                        fx.visual_changed = true;
                    }
                }
            }
            AppEvent::TaskClearCompleted => {
                let before = (
                    self.state
                        .tasks
                        .total_count()
                        .min(super::tasks::VISIBLE_TASK_ROWS),
                    self.state.tasks.all_done(),
                );
                if self.state.tasks.clear_completed() {
                    let after = (
                        self.state
                            .tasks
                            .total_count()
                            .min(super::tasks::VISIBLE_TASK_ROWS),
                        self.state.tasks.all_done(),
                    );
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                    if before != after {
                        fx.visual_changed = true;
                    }
                }
            }
            AppEvent::TaskDraftChar(ch) => {
                if self.state.tasks.push_draft_char(*ch) {
                    fx.needs_redraw = true;
                }
            }
            AppEvent::TaskDraftBackspace => {
                if self.state.tasks.pop_draft_char() {
                    fx.needs_redraw = true;
                }
            }
            AppEvent::TaskDraftSubmit => {
                let before = (
                    self.state
                        .tasks
                        .total_count()
                        .min(super::tasks::VISIBLE_TASK_ROWS),
                    self.state.tasks.all_done(),
                );
                if self.state.tasks.commit_draft() {
                    let after = (
                        self.state
                            .tasks
                            .total_count()
                            .min(super::tasks::VISIBLE_TASK_ROWS),
                        self.state.tasks.all_done(),
                    );
                    fx.tasks_dirty = true;
                    fx.needs_redraw = true;
                    if before != after {
                        fx.visual_changed = true;
                    }
                }
            }
            AppEvent::TaskDraftSet(s) => {
                let prev_draft = self.state.tasks.draft.clone();
                self.state.tasks.set_draft(s.clone());
                if self.state.tasks.draft != prev_draft {
                    fx.needs_redraw = true;
                }
            }
            AppEvent::TaskInputFocus(focused) => {
                if self.state.tasks.input_focused != *focused {
                    self.state.tasks.input_focused = *focused;
                    fx.needs_redraw = true;
                }
            }
            AppEvent::TaskScrollDelta(delta) => {
                if self.state.tasks.scroll_by(*delta) {
                    fx.needs_redraw = true;
                }
            }
        }
    }

    fn can_show_device_hud_kind(&self, kind: HudKind) -> bool {
        if self.state.incoming.is_some()
            || self.state.hud.as_ref().is_some_and(|h| {
                matches!(h.kind, HudKind::ConnectedCall | HudKind::PowerSaver)
                    && !matches!(kind, HudKind::BatteryWarning | HudKind::Charging)
            })
            || self.state.timer.finished
            || self.state.low_pending
            || (self.state.panel_open && kind == HudKind::Brightness)
            || (matches!(kind, HudKind::Volume | HudKind::Mute | HudKind::CapsLock)
                && self.state.hud.as_ref().is_some_and(|h| {
                    matches!(h.kind, HudKind::Charging | HudKind::BluetoothConnected)
                }))
            || self.state.tray_paused
            || self.state.session_locked
            || self.state.screen_off
            || (self.is_quiet_focus_active()
                && matches!(
                    kind,
                    HudKind::CapsLock
                        | HudKind::Volume
                        | HudKind::Mute
                        | HudKind::Brightness
                        | HudKind::BluetoothConnected
                        | HudKind::Charging
                        | HudKind::MicMute
                ))
        {
            return false;
        }
        if self.is_window_hiding() && !self.state.fullscreen_peeked {
            return Self::is_urgent_hud(kind);
        }
        true
    }
    fn apply_device_update(
        &mut self,
        device: &DeviceStatus,
        fx: &mut AppEffects,
        now_ms: u64,
        suppress_hud: bool,
    ) {
        let prev_dev = self.state.device.clone();
        self.state.device = device.clone();
        if let Some(p) = self.state.connected.as_ref() {
            self.state.connected = device
                .peripherals
                .iter()
                .find(|other| other.id == p.id)
                .cloned();
            if self.state.connected.is_none()
                && self
                    .state
                    .hud
                    .as_ref()
                    .is_some_and(|h| h.kind == HudKind::BluetoothConnected)
            {
                self.state.hud = None;
                fx.hud_changed = true;
            }
        }
        let audio_changed = prev_dev.audio_available != device.audio_available
            || prev_dev.volume_pct != device.volume_pct
            || prev_dev.muted != device.muted;
        let bright_changed = prev_dev.brightness_supported
            && device.brightness_supported
            && prev_dev.brightness_pct != device.brightness_pct;
        let bat_changed = prev_dev.has_battery != device.has_battery
            || prev_dev.battery_pct != device.battery_pct
            || prev_dev.charging != device.charging;

        fx.device_changed |= prev_dev != *device;
        fx.clock_changed |= bat_changed;
        let low =
            |d: &DeviceStatus| d.has_battery && !d.charging && (0..=15).contains(&d.battery_pct);
        if !low(device) {
            self.state.low_pending = false;
            self.state.pending_level = None;
        } else if !low(&prev_dev) || self.state.low_pending {
            self.state.low_pending = true;
            self.state.pending_level = Some(
                self.state
                    .pending_level
                    .map_or(device.battery_pct, |p| p.min(device.battery_pct)),
            );
        }
        if device.charging
            && self
                .state
                .hud
                .as_ref()
                .is_some_and(|h| h.kind == HudKind::BatteryWarning)
        {
            self.state.hud = None;
            fx.hud_changed = true;
        }

        if self.state.panel_open
            && self.state.active_tab == PanelTab::Device
            && prev_dev.output_name != device.output_name
            && !device.output_name.is_empty()
        {
            self.state.flash_until = Some(now_ms.saturating_add(1800));
        }
        if !device.charging || !device.has_battery {
            self.state.charge_until = None;
            if self
                .state
                .hud
                .as_ref()
                .is_some_and(|h| h.kind == HudKind::Charging)
            {
                self.state.hud = None;
                fx.hud_changed = true;
            }
        }
        if !suppress_hud {
            if device.has_battery
                && device.charging
                && !prev_dev.charging
                && (!self.state.timer.running || self.state.panel_open)
            {
                self.state.charge_until = Some(now_ms.saturating_add(4900));
            }

            let new_bt = device
                .peripherals
                .iter()
                .find(|p| !prev_dev.peripherals.iter().any(|old| old.id == p.id));
            let transient = if device.has_battery
                && !device.charging
                && (16..=20).contains(&device.battery_pct)
                && prev_dev.battery_pct > 20
                && self.can_show_device_hud_kind(HudKind::BatteryWarning)
            {
                Some((HudKind::BatteryWarning, 2500, device.battery_pct, false))
            } else if let Some(p) = new_bt {
                if self.can_show_device_hud_kind(HudKind::BluetoothConnected) {
                    self.state.connected = Some(p.clone());
                    Some((HudKind::BluetoothConnected, 3000, 0, false))
                } else {
                    None
                }
            } else if self.state.charge_until.is_some() && !prev_dev.charging {
                self.can_show_device_hud_kind(HudKind::Charging).then_some((
                    HudKind::Charging,
                    2300,
                    device.battery_pct,
                    true,
                ))
            } else if prev_dev.mic_muted.is_some()
                && device.mic_muted.is_some()
                && prev_dev.mic_muted != device.mic_muted
            {
                self.can_show_device_hud_kind(HudKind::MicMute).then_some((
                    HudKind::MicMute,
                    1650,
                    0,
                    device.mic_muted == Some(true),
                ))
            } else {
                None
            };
            if let Some((kind, duration, value_pct, flag)) = transient {
                self.state.hud = Some(HudState {
                    kind,
                    value_pct,
                    flag,
                    expires_ms: now_ms.saturating_add(duration),
                });
                fx.hud_changed = true;
            } else if audio_changed
                && device.audio_available
                && self.state.config.hud_volume_enabled
            {
                let kind = if device.muted {
                    HudKind::Mute
                } else {
                    HudKind::Volume
                };
                if self.can_show_device_hud_kind(kind) {
                    self.state.hud = Some(HudState {
                        kind,
                        value_pct: device.volume_pct,
                        flag: device.muted,
                        expires_ms: now_ms.saturating_add(HUD_HOLD_MS),
                    });
                    fx.hud_changed = true;
                }
            } else if bright_changed
                && device.brightness_supported
                && self.state.config.hud_brightness_enabled
                && self.can_show_device_hud_kind(HudKind::Brightness)
            {
                self.state.hud = Some(HudState {
                    kind: HudKind::Brightness,
                    value_pct: device.brightness_pct,
                    flag: false,
                    expires_ms: now_ms.saturating_add(HUD_HOLD_MS),
                });
                fx.hud_changed = true;
            }
        }
    }

    pub fn tick(&mut self, now_ms: u64) -> AppEffects {
        let mut fx = AppEffects::default();
        let prev = self.state.visual_state;

        if self.state.charge_until.is_some_and(|d| now_ms >= d) {
            self.state.charge_until = None;
            fx.visual_changed = true;
        }
        if self.state.pages_until.is_some_and(|d| now_ms >= d) {
            self.state.pages_until = None;
            fx.header_changed = true;
        }
        if self.state.flash_until.is_some_and(|d| now_ms >= d) {
            self.state.flash_until = None;
            fx.device_changed = true;
        }
        if let Some(deadline) = self.hover_leave_deadline_ms {
            if self.state.today_composer.is_open() {
                self.hover_leave_deadline_ms = None;
            } else if now_ms >= deadline {
                self.hover_leave_deadline_ms = None;
                if self.state.config.open_mode == IslandOpenMode::Hover
                    && self.state.panel_open
                    && !self.state.panel_pinned
                    && !self.state.hover_inside
                {
                    self.state.panel_open = false;
                    self.state.tasks.input_focused = false;
                    self.state.today_composer = super::today::TodayComposer::None;
                }
            }
        }
        if let Some(deadline) = self.peek_retract_deadline_ms {
            if self.state.today_composer.is_open() {
                self.peek_retract_deadline_ms = None;
            } else if now_ms >= deadline {
                self.peek_retract_deadline_ms = None;
                if !self.state.hover_inside
                    && !self.state.panel_pinned
                    && !(self.state.config.open_mode == IslandOpenMode::Click
                        && self.state.panel_open)
                {
                    self.state.fullscreen_peeked = false;
                    self.state.panel_open = false;
                    self.state.tasks.input_focused = false;
                    self.state.today_composer = super::today::TodayComposer::None;
                }
            }
        }
        if self
            .state
            .hud
            .as_ref()
            .is_some_and(|h| now_ms >= h.expires_ms)
        {
            if self
                .state
                .hud
                .as_ref()
                .is_some_and(|h| h.kind == HudKind::LowBattery)
            {
                self.state.low_pending = false;
                self.state.pending_level = None;
            }
            self.state.hud = None;
            fx.hud_changed = true;
        }

        // Timer: re-anchor and finish exactly once when the deadline is reached.
        if self.state.timer.running && !self.state.timer.finished {
            let prev_remaining = self.state.timer.remaining_ms;
            let rem = self.state.timer.remaining_at(now_ms);
            self.state.timer.remaining_ms = rem;
            self.state.timer.anchor_mono_ms = now_ms;
            if rem == 0 {
                self.state.timer.running = false;
                self.state.timer.finished = true;
                self.state.timer.remaining_ms = 0;
                if self.state.timer.mode == PomodoroMode::Focus {
                    self.state.timer.sessions_done = (self.state.timer.sessions_done + 1).min(4);
                    self.state.config.record_focus_completion(
                        &self.state.today_date,
                        self.state.timer.configured_minutes(),
                    );
                    fx.save_config = true;
                }
                fx.hud_changed = true;
                fx.timer_finished = true;
                fx.visual_changed = true;
                fx.clock_changed = true;
            } else if rem != prev_remaining {
                fx.clock_changed = true;
            }
        }

        // Stopwatch keeps counting through ticks (including wall-clock sleep jumps).
        if self.state.stopwatch.running {
            let prev_elapsed = self.state.stopwatch.elapsed_ms;
            let elapsed = self.state.stopwatch.elapsed_at(now_ms);
            self.state.stopwatch.elapsed_ms = elapsed;
            self.state.stopwatch.anchor_mono_ms = now_ms;
            if elapsed != prev_elapsed {
                fx.clock_changed = true;
            }
        }

        self.sync_visual_and_effects(prev, &mut fx, now_ms);
        fx
    }

    pub fn next_deadline_ms(&self) -> Option<u64> {
        let mut best: Option<u64> = None;
        let mut consider = |t: u64| {
            best = Some(match best {
                Some(b) => b.min(t),
                None => t,
            });
        };
        if let Some(d) = self.state.charge_until {
            consider(d);
        }
        if let Some(d) = self.state.pages_until {
            consider(d);
        }
        if let Some(d) = self.state.flash_until {
            consider(d);
        }
        if !self.state.today_composer.is_open() {
            if let Some(d) = self.hover_leave_deadline_ms {
                consider(d);
            }
            if let Some(d) = self.peek_retract_deadline_ms {
                consider(d);
            }
        }
        if let Some(h) = self.state.hud.as_ref().filter(|h| h.expires_ms != u64::MAX) {
            consider(h.expires_ms);
        }
        if let Some(d) = self.state.timer.deadline_ms() {
            consider(d);
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn today_composer_closes_on_escape_without_closing_island_and_clears_on_outside_or_switch() {
        let mut sm = StateMachine::new(AppState::default());
        sm.handle_event(&AppEvent::SummonFromKeyboard, 0);
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Today), 10);
        assert!(sm.state().panel_open);
        assert_eq!(sm.state().active_mode, PanelMode::Today);

        // Escape closes composer first while keeping the Today island open.
        sm.state_mut().today_composer =
            super::super::today::TodayComposer::open_task(None, "Draft".into(), None);
        sm.handle_event(&AppEvent::EscapePressed, 20);
        assert!(!sm.state().today_composer.is_open());
        assert!(sm.state().panel_open);

        // Second Escape closes the island.
        sm.handle_event(&AppEvent::EscapePressed, 30);
        assert!(!sm.state().panel_open);

        // ClickedOutside clears open composer and closes island.
        sm.handle_event(&AppEvent::SummonFromKeyboard, 40);
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Today), 50);
        sm.state_mut().today_composer =
            super::super::today::TodayComposer::open_event("manual:9".into(), None);
        sm.handle_event(&AppEvent::ClickedOutside, 60);
        assert!(!sm.state().today_composer.is_open());
        assert!(!sm.state().panel_open);

        // Switching mode clears open composer.
        sm.handle_event(&AppEvent::SummonFromKeyboard, 70);
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Today), 80);
        sm.state_mut().today_composer =
            super::super::today::TodayComposer::open_task(None, "Switch".into(), None);
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Focus), 90);
        assert!(!sm.state().today_composer.is_open());
    }

    #[test]
    fn disabling_active_widget_switches_cleanly_and_blocks_disabling_last_widget() {
        let mut sm = StateMachine::new(AppState::default());
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Today), 10);
        assert_eq!(sm.state().active_mode, PanelMode::Today);

        // Disable active Today -> switches to first enabled (Music).
        let fx = sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Today, false), 20);
        assert!(fx.save_config);
        assert!(fx.mode_changed);
        assert_eq!(sm.state().active_mode, PanelMode::Music);
        assert_eq!(
            sm.state().grid_modes,
            vec![PanelMode::Music, PanelMode::Focus, PanelMode::ControlCenter]
        );

        // Attempting to re-select disabled Today is ignored.
        sm.handle_event(&AppEvent::SelectMode(PanelMode::Today), 30);
        assert_eq!(sm.state().active_mode, PanelMode::Music);

        // Notes starts disabled. Disable Focus and Control Center, leaving only Music.
        sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Focus, false), 40);
        sm.handle_event(
            &AppEvent::SetWidgetEnabled(PanelMode::ControlCenter, false),
            50,
        );
        assert_eq!(sm.state().grid_modes, vec![PanelMode::Music]);

        // Cannot disable the last remaining widget (Music).
        let fx_last = sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Music, false), 60);
        assert!(!fx_last.save_config);
        assert_eq!(sm.state().grid_modes, vec![PanelMode::Music]);
        assert_eq!(sm.state().active_mode, PanelMode::Music);

        // Re-enabling Today restores it in its picker_order slot.
        let fx_re = sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Today, true), 70);
        assert!(fx_re.save_config);
        assert_eq!(
            sm.state().grid_modes,
            vec![PanelMode::Music, PanelMode::Today]
        );
    }

    #[test]
    fn control_center_moves_in_settings_and_picker_and_reset_restores_defaults() {
        let mut sm = StateMachine::new(AppState::default());
        sm.handle_event(&AppEvent::SetWidgetEnabled(PanelMode::Today, false), 10);
        let fx = sm.handle_event(&AppEvent::MoveWidgetOrder(4, 0), 20);
        assert!(fx.save_config);
        assert_eq!(
            sm.state().config.picker_modes(),
            [
                PanelMode::ControlCenter,
                PanelMode::Music,
                PanelMode::Focus,
                PanelMode::Today,
                PanelMode::Notes
            ]
        );
        // grid_modes reflects new order minus disabled Today.
        assert_eq!(
            sm.state().grid_modes,
            vec![PanelMode::ControlCenter, PanelMode::Music, PanelMode::Focus]
        );

        // Drag inside the picker moves Control Center while disabled widgets keep their slots.
        sm.handle_event(&AppEvent::ToggleModeGrid, 30);
        sm.handle_event(&AppEvent::MoveWidget(0, 2), 40);
        sm.handle_event(&AppEvent::MoveWidget(1, 0), 45);
        assert_eq!(
            sm.state().config.picker_modes(),
            [
                PanelMode::Focus,
                PanelMode::Music,
                PanelMode::ControlCenter,
                PanelMode::Today,
                PanelMode::Notes
            ]
        );
        // Legacy widget_order stays synced when Focus precedes Music.
        assert_eq!(
            sm.state().config.widget_order,
            [PanelTab::Time, PanelTab::Music, PanelTab::Device]
        );
        sm.handle_event(
            &AppEvent::ResetDefaults {
                language: super::super::model::Language::En,
            },
            50,
        );
        assert_eq!(
            sm.state().config.picker_modes(),
            super::super::model::DEFAULT_PICKER_ORDER
        );
        assert_eq!(
            sm.state().grid_modes,
            [
                PanelMode::Music,
                PanelMode::Focus,
                PanelMode::Today,
                PanelMode::ControlCenter,
            ]
        );
    }

    #[test]
    fn control_center_picker_selection_closes_to_previous_mode() {
        let mut sm = StateMachine::default();
        sm.handle_event(&AppEvent::ToggleModeGrid, 10);
        sm.handle_event(&AppEvent::GridNavigate(-1), 20);
        sm.handle_event(&AppEvent::GridConfirmFocused, 30);
        assert_eq!(sm.state().active_tab, PanelTab::ControlCenter);
        assert!(!sm.state().mode_grid_open);
        sm.handle_event(&AppEvent::EscapePressed, 40);
        assert!(!sm.state().panel_open);
        assert_eq!(sm.state().active_mode, PanelMode::Music);
    }

    #[test]
    fn timer_extend_adds_five_minutes_without_stopping_and_break_skip_returns_to_ready() {
        let mut sm = StateMachine::new(AppState::default());
        sm.handle_event(&AppEvent::TimerToggle, 0);
        assert!(sm.state().timer.running);
        let before_ms = sm.state().timer.remaining_at(10_000);
        sm.handle_event(&AppEvent::TimerExtendMinutes(5), 10_000);
        assert!(sm.state().timer.running);
        assert_eq!(
            sm.state().timer.remaining_at(10_000),
            before_ms + 5 * 60_000
        );
        assert_eq!(sm.state().timer.configured_sec, 30 * 60);

        // Enter Break mode and skip back to Focus Ready.
        sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Break), 20_000);
        assert_eq!(sm.state().timer.mode, PomodoroMode::Break);
        sm.handle_event(&AppEvent::SelectPomodoroMode(PomodoroMode::Focus), 25_000);
        assert_eq!(sm.state().timer.mode, PomodoroMode::Focus);
        assert!(!sm.state().timer.running);
        assert!(!sm.state().timer.finished);
    }
}
