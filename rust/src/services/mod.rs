//! Service layer with explicit ownership, startup, shutdown, and cancellation (R01-A / R01-B / R01-G).

pub mod audio_power;
pub mod lyrics;
pub mod media;
pub mod storage;

use crate::platform::tray::TrayManager;

/// Unified service bundle owned by the application controller.
/// Dropping `ServiceBundle` (or calling `shutdown`) stops and joins all background workers cleanly.
pub struct ServiceBundle {
    pub media: media::MediaService,
    pub device: audio_power::AudioPowerService,
    pub lyrics: lyrics::LyricsService,
    pub writer: storage::SettingsWriterService,
    pub tray: TrayManager,
}

impl ServiceBundle {
    pub fn shutdown(&mut self) {
        self.lyrics.cancel_all();
        self.media.stop();
        self.device.stop();
        self.writer.flush_and_stop();
        self.tray.shutdown();
    }
}

impl Drop for ServiceBundle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use windows::Win32::Foundation::HWND;

    #[test]
    fn service_bundle_shutdown_and_drop_join_workers_cleanly() {
        let dir = std::env::temp_dir().join(format!("gogoisland-svc-{}", std::process::id()));
        let mut bundle = ServiceBundle {
            media: media::MediaService::new(|| {}),
            device: audio_power::AudioPowerService::new(|| {}),
            lyrics: lyrics::LyricsService::new_with_dir(|| {}, Some(dir.clone())),
            writer: storage::SettingsWriterService::new_with_write_permission(
                PathBuf::from(dir.join("settings.json")),
                50,
                false,
            ),
            tray: TrayManager::new(HWND::default(), 0),
        };
        bundle.shutdown();
        drop(bundle);
    }
}
