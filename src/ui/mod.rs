//! Slint software-rendered overlay host and settings window.

pub mod overlay;
pub mod settings_window;
mod slint_platform;
pub mod snapshot;
pub mod view_model;

pub mod island_ui {
    include!(env!("GOGO_ISLAND_SLINT_RS"));
}

pub mod settings_ui {
    include!(env!("GOGO_SETTINGS_SLINT_RS"));
}

pub use overlay::OverlayHost;
pub use settings_window::{SettingsAction, SettingsHost, SettingsLabels, SettingsState};
pub use view_model::*;
