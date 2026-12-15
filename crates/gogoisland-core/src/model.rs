#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayShape {
    #[default]
    Notch,
    Capsule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelScale {
    Small,
    #[default]
    Standard,
    Large,
}

impl PanelScale {
    pub fn factor(self) -> f32 {
        match self {
            Self::Small => 0.90,
            Self::Standard => 1.00,
            Self::Large => 1.15,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayVisualState {
    Hidden,
    #[default]
    Idle,
    CompactMusic,
    Peek,
    Expanded,
    Hud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelTab {
    #[default]
    Music,
    Time,
    Device,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResizeStrategy {
    #[default]
    FixedMaxSurface,
    PerStateResize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppLanguage {
    #[default]
    Indonesian,
    English,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaState {
    pub generation: u64,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_secs: u32,
    pub duration_secs: u32,
    pub accent_rgb: (u8, u8, u8),
    pub simulated: bool,
}

impl MediaState {
    pub fn simulated_pasang(generation: u64, playing: bool) -> Self {
        Self {
            generation,
            title: "Pasang".to_string(),
            artist: "Ranu".to_string(),
            playing,
            position_secs: 84,
            duration_secs: 210,
            accent_rgb: (0xF2, 0xA8, 0x79),
            simulated: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudKind {
    Volume { muted: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HudState {
    pub kind: HudKind,
    pub percent: u8,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppConfig {
    pub shape: OverlayShape,
    pub hide_when_idle: bool,
    pub scale: PanelScale,
    pub resize_strategy: ResizeStrategy,
    pub reduced_motion: bool,
    pub language: AppLanguage,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            shape: OverlayShape::Notch,
            hide_when_idle: false,
            scale: PanelScale::Standard,
            resize_strategy: ResizeStrategy::FixedMaxSurface,
            reduced_motion: false,
            language: AppLanguage::Indonesian,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub visual_state: OverlayVisualState,
    pub active_tab: PanelTab,
    pub media: Option<MediaState>,
    pub hud: Option<HudState>,
    pub paused_from_tray: bool,
    pub fullscreen_active: bool,
    pub session_locked: bool,
    pub display_off: bool,
    pub pointer_hovering: bool,
    pub hover_entered_at_ms: Option<u64>,
    pub hover_peek_active: bool,
    pub panel_opened_by_click: bool,
    pub panel_opened_by_keyboard: bool,
    pub timer_finished_pending: bool,
    pub clock_hour: u8,
    pub clock_minute: u8,
    pub high_contrast: bool,
}

impl AppState {
    pub fn new(config: AppConfig) -> Self {
        Self {
            config,
            visual_state: OverlayVisualState::Idle,
            active_tab: PanelTab::Music,
            media: None,
            hud: None,
            paused_from_tray: false,
            fullscreen_active: false,
            session_locked: false,
            display_off: false,
            pointer_hovering: false,
            hover_entered_at_ms: None,
            hover_peek_active: false,
            panel_opened_by_click: false,
            panel_opened_by_keyboard: false,
            timer_finished_pending: false,
            clock_hour: 9,
            clock_minute: 41,
            high_contrast: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AppEvent {
    SetShape(OverlayShape),
    SetHideWhenIdle(bool),
    SetScale(PanelScale),
    SetResizeStrategy(ResizeStrategy),
    SetReducedMotion(bool),
    SetLanguage(AppLanguage),
    SetHighContrast(bool),
    SetPausedFromTray(bool),
    FullscreenChanged(bool),
    SessionLockedChanged(bool),
    DisplayOffChanged(bool),
    PointerHoverChanged(bool),
    BodyClicked,
    PlayPauseClicked,
    PrevClicked,
    NextClicked,
    SeekRatio(f32),
    SelectTab(PanelTab),
    SummonPanelFromKeyboard,
    EscapePressed,
    ClickedOutside,
    MediaUpdated(MediaState),
    ClearMedia,
    ArtworkDecoded {
        generation: u64,
        accent_rgb: (u8, u8, u8),
    },
    HudVolume {
        percent: u8,
    },
    ClockUpdated {
        hour: u8,
        minute: u8,
    },
    ExitRequested,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppEffects {
    pub repaint: bool,
    pub update_region: bool,
    pub take_focus: bool,
    pub restore_previous_focus: bool,
    pub sync_tray: bool,
    pub exit: bool,
}
