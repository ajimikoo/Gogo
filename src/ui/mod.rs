//! UI view model, snapshot encoding, and native Win32 settings window.

pub(crate) mod control_center;
pub(crate) mod note_layout;
pub mod settings_window;
pub mod snapshot;
pub mod view_model;

pub use settings_window::{
    CalendarFeedback, CalendarSettingsState, SettingsAction, SettingsHost, SettingsLabels,
    SettingsState,
};
pub use view_model::*;
pub(crate) mod today_dialog;
