//! Windows system bridges, each isolated on worker threads where blocking.

pub mod gsmtc;
pub mod device;
pub mod lyrics_bridge;
pub mod settings_store;
pub mod win_util;
pub mod tray;
pub mod single_instance;
