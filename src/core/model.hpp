#pragma once

#include <algorithm>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace gogo::core {

enum class OverlayShape {
    Notch = 0,
    Capsule = 1,
};

enum class PanelScale {
    Small = 0,    // 90%
    Standard = 1, // 100%
    Large = 2,    // 115%
};

inline constexpr float scale_factor(PanelScale scale) {
    switch (scale) {
        case PanelScale::Small: return 0.90f;
        case PanelScale::Large: return 1.15f;
        case PanelScale::Standard:
        default: return 1.00f;
    }
}

enum class VisualState {
    Hidden = 0,
    Idle = 1,
    CompactMusic = 2,
    Expanded = 3,
    Hud = 4,
};

enum class PanelTab {
    Music = 0,
    Time = 1,
    Device = 2,
};

enum class Language {
    Id = 0,
    En = 1,
};

struct Rgb {
    uint8_t r = 0;
    uint8_t g = 0;
    uint8_t b = 0;

    bool operator==(const Rgb&) const = default;
};

struct MediaSessionInfo {
    std::wstring id;
    std::wstring app_name;
    std::wstring title;
    std::wstring artist;
    bool playing = false;
};

struct MediaTrack {
    std::wstring title;
    std::wstring artist;
    uint32_t duration_sec = 0;
    uint32_t position_sec = 0;
    Rgb accent{};
    uint32_t cover_seed = 1;
    bool playing = false;
    bool simulated = true;

    std::wstring session_id;
    std::wstring source_app;
    bool can_play_pause = true;
    bool can_next = true;
    bool can_prev = true;
    bool can_seek = true;
    int cover_w = 0;
    int cover_h = 0;
    std::vector<uint8_t> cover_bgra;
    uint64_t cover_hash = 0;
    uint32_t anchor_position_sec = 0;
    uint64_t anchor_mono_ms = 0;
};

inline uint32_t project_position_sec(const MediaTrack& track, uint64_t now_mono_ms) {
    if (!track.playing || track.duration_sec == 0) {
        return (track.duration_sec > 0)
            ? std::min(track.position_sec, track.duration_sec)
            : track.position_sec;
    }
    const uint64_t elapsed_ms = (now_mono_ms > track.anchor_mono_ms) ? (now_mono_ms - track.anchor_mono_ms) : 0ULL;
    const uint64_t proj = static_cast<uint64_t>(track.anchor_position_sec) + (elapsed_ms / 1000ULL);
    return static_cast<uint32_t>(std::min<uint64_t>(proj, track.duration_sec));
}

enum class HudKind {
    Volume = 0,
    Mute = 1,
    Brightness = 2,
};

struct HudState {
    HudKind kind = HudKind::Volume;
    int value_pct = 0;
    bool flag = false;
    uint64_t expires_ms = 0;
};

struct DeviceStatus {
    bool audio_available = false;
    int volume_pct = 0;
    bool muted = false;
    std::wstring output_name;

    bool has_battery = false;
    int battery_pct = 0;
    bool charging = false;

    bool brightness_supported = false;
    int brightness_pct = 0;
};

inline std::vector<MediaTrack> simulated_playlist() {
    return {
        MediaTrack{
            L"Pasang",
            L"Ranu",
            222,
            72,
            Rgb{0x64, 0xD2, 0xFF},
            1,
            true,
            true,
        },
        MediaTrack{
            L"Senja di Pelabuhan",
            L"Nusa",
            255,
            48,
            Rgb{0xFF, 0xB4, 0x5C},
            2,
            true,
            true,
        },
    };
}

struct AppConfig {
    OverlayShape shape = OverlayShape::Notch;
    PanelScale scale = PanelScale::Standard;
    bool hide_when_idle = false;
    Language language = Language::Id;
    bool reduced_motion = false;
    bool slow_motion = false;
    std::wstring monitor_device;
    bool hud_volume_enabled = true;
    bool hud_brightness_enabled = true;
    bool show_battery = true;
    bool show_mascot = true;
    bool hotkey_enabled = false;
    bool first_run_hint_shown = false;
};

struct AppState {
    AppConfig config{};
    VisualState visual_state = VisualState::Idle;
    PanelTab active_tab = PanelTab::Music;
    std::optional<MediaTrack> media;
    std::vector<MediaSessionInfo> sessions;
    std::optional<std::wstring> selected_session_id;
    size_t playlist_index = 0;
    std::vector<MediaTrack> playlist = simulated_playlist();

    std::optional<HudState> hud;
    DeviceStatus device{};

    uint8_t clock_hour = 9;
    uint8_t clock_minute = 41;
    std::wstring clock_text = L"09:41";
    bool high_contrast = false;
    bool tray_paused = false;
    bool fullscreen_suppressed = false;
    bool session_locked = false;
    bool screen_off = false;
    bool system_reduced_motion = false;

    bool hover_inside = false;
    bool panel_open = false;
    bool panel_pinned = false;

    bool effective_reduced_motion() const {
        return config.reduced_motion || system_reduced_motion;
    }
};

enum class EventType {
    SetShape,
    SetScale,
    SetHideWhenIdle,
    SetLanguage,
    SetMonitorDevice,
    SetHudVolumeEnabled,
    SetHudBrightnessEnabled,
    SetShowBattery,
    SetShowMascot,
    SetHotkeyEnabled,
    SetFirstRunHintShown,
    ResetDefaults,
    SetTrayPaused,
    SetHighContrast,
    SetReducedMotion,
    SetSystemReducedMotion,
    SetSlowMotion,
    FullscreenChanged,
    SessionLockChanged,
    ScreenOffChanged,
    ClockUpdated,
    PointerHoverChanged,
    SummonFromKeyboard,
    EscapePressed,
    ClickedOutside,
    SelectTab,
    CycleMediaSession,
    RealMediaUpdated,
    RealDeviceUpdated,
    DeviceMuteToggleClicked,
    DeviceVolumeRatio,
    DeviceVolumeDelta,
    PlayPauseClicked,
    PrevTrackClicked,
    NextTrackClicked,
    SeekRatio,
    ToggleSimulatedMedia,
    ClearMedia,
    PlaybackTick1s,
    TickTimers,
    TrayQuit,
};

struct AppEvent {
    EventType type = EventType::TickTimers;
    OverlayShape shape = OverlayShape::Notch;
    PanelScale scale = PanelScale::Standard;
    PanelTab tab = PanelTab::Music;
    Language language = Language::Id;
    bool flag = false;
    float ratio = 0.0f;
    int delta = 0;
    uint8_t hour = 0;
    uint8_t minute = 0;
    std::wstring text;
    std::optional<MediaTrack> real_media;
    std::vector<MediaSessionInfo> real_sessions;
    DeviceStatus device{};
    bool suppress_hud = false;
};

struct AppEffects {
    bool visual_changed = false;
    bool track_changed = false;
    bool playback_ticked = false;
    bool clock_changed = false;
    bool tab_changed = false;
    bool theme_changed = false;
    bool hud_changed = false;
    bool device_changed = false;
    bool save_config = false;
    bool monitor_changed = false;
    bool hotkey_changed = false;
    bool take_focus = false;
    bool restore_previous_focus = false;
    bool sync_tray = false;
    bool immediate = false;
    bool exit = false;

    enum class RemoteCmd { None, PlayPause, Prev, Next, SeekSec, ToggleMute, SetVolumePct } remote_cmd = RemoteCmd::None;
    std::wstring remote_session_id;
    uint32_t remote_seek_sec = 0;
    int remote_volume_pct = 0;
};

} // namespace gogo::core
