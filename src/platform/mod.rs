//! Windows system bridges, each isolated on worker threads where blocking.

pub mod clipboard;
pub mod notes_store;

pub(crate) mod control_center;
pub mod device;
pub mod gsmtc;
pub mod lyrics_bridge;
pub mod settings_store;
pub mod single_instance;
pub mod tasks_store;
pub mod tray;
pub mod updater;
pub mod win_util;

pub mod display;
pub mod today_store;
