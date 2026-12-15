#pragma once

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

struct MediaTrack {
    std::wstring title;
    std::wstring artist;
    uint32_t duration_sec = 0;
    uint32_t position_sec = 0;
    Rgb accent{};
    uint32_t cover_seed = 1;
    bool playing = false;
    bool simulated = true;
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
};

struct AppState {
    AppConfig config{};
    VisualState visual_state = VisualState::Idle;
    PanelTab active_tab = PanelTab::Music;
    std::optional<MediaTrack> media;
    size_t playlist_index = 0;
    std::vector<MediaTrack> playlist = simulated_playlist();

    uint8_t clock_hour = 9;
    uint8_t clock_minute = 41;
    bool high_contrast = false;
    bool tray_paused = false;
    bool fullscreen_suppressed = false;
    bool session_locked = false;
    bool screen_off = false;

    bool hover_inside = false;
    bool panel_open = false;
    bool panel_pinned = false;
};

enum class EventType {
    SetShape,
    SetScale,
    SetHideWhenIdle,
    SetLanguage,
    SetTrayPaused,
    SetHighContrast,
    SetReducedMotion,
    SetSlowMotion,
    FullscreenChanged,
    ClockUpdated,
    PointerHoverChanged,
    SummonFromKeyboard,
    EscapePressed,
    ClickedOutside,
    SelectTab,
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
    uint8_t hour = 0;
    uint8_t minute = 0;
};

struct AppEffects {
    bool visual_changed = false;
    bool track_changed = false;
    bool playback_ticked = false;
    bool clock_changed = false;
    bool tab_changed = false;
    bool theme_changed = false;
    bool take_focus = false;
    bool restore_previous_focus = false;
    bool sync_tray = false;
    bool immediate = false;
    bool exit = false;
};

} // namespace gogo::core
