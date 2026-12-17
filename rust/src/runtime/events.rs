//! Domain event & task classification types for the modular runtime.

pub use crate::core::model::{AppEffects, AppEvent, RemoteCmd};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WidgetTaskKind {
    Frame = 1,
    Deadline = 2,
    HoverGuard = 3,
    Clock = 4,
    Playback = 5,
    Lyric = 6,
    Stopwatch = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetTickResult {
    pub dispatch: Option<AppEventKind>,
    pub request_redraw: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppEventKind {
    TickTimers,
    PlaybackTick1s,
    LyricTick,
}
