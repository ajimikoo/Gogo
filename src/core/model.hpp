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

struct Rgb {
    uint8_t r = 0;
    uint8_t g = 0;
    uint8_t b = 0;

    bool operator==(const Rgb&) const = default;
};

enum class PanelMode : uint8_t {
    Music = 0,
    Focus = 1,
    Today = 2,
    Shelf = 3,
    Messages = 4,
    Weather = 5,
    Device = 6,
    System = 7,
};

inline constexpr size_t MODE_COUNT = 8;

struct ModeDescriptor {
    PanelMode mode = PanelMode::Music;
    Rgb accent{};
    bool implemented = false;
};

inline constexpr ModeDescriptor kModeCatalog[MODE_COUNT] = {
    {PanelMode::Music, Rgb{0xFF, 0x95, 0x85}, true},
    {PanelMode::Focus, Rgb{0xFF, 0xAC, 0x42}, false},
    {PanelMode::Today, Rgb{0xFF, 0x64, 0x5E}, false},
    {PanelMode::Shelf, Rgb{0x6A, 0xC9, 0xFF}, false},
    {PanelMode::Messages, Rgb{0x54, 0xE4, 0x87}, false},
    {PanelMode::Weather, Rgb{0x73, 0xCA, 0xFF}, false},
    {PanelMode::Device, Rgb{0x5B, 0xEF, 0xB1}, true},
    {PanelMode::System, Rgb{0xBA, 0x9D, 0xFF}, false},
};

inline constexpr bool is_mode_implemented(PanelMode mode) {
    const auto idx = static_cast<size_t>(mode);
    return idx < MODE_COUNT && kModeCatalog[idx].implemented;
}

inline std::vector<PanelMode> available_modes() {
    std::vector<PanelMode> out;
    out.reserve(MODE_COUNT);
    for (const auto& d : kModeCatalog) {
        if (d.implemented) {
            out.push_back(d.mode);
        }
    }
    return out;
}

inline int available_mode_grid_index(PanelMode mode) {
    int idx = 0;
    for (const auto& d : kModeCatalog) {
        if (!d.implemented) continue;
        if (d.mode == mode) return idx;
        ++idx;
    }
    return 0;
}

inline constexpr Rgb mode_accent(PanelMode mode) {
    const auto idx = static_cast<size_t>(mode);
    return (idx < MODE_COUNT) ? kModeCatalog[idx].accent : Rgb{0xFF, 0x95, 0x85};
}

inline constexpr PanelMode mode_from_tab(PanelTab tab) {
    switch (tab) {
        case PanelTab::Device: return PanelMode::Device;
        case PanelTab::Time: return PanelMode::Focus;
        case PanelTab::Music:
        default: return PanelMode::Music;
    }
}

inline constexpr PanelTab tab_from_mode(PanelMode mode) {
    switch (mode) {
        case PanelMode::Device: return PanelTab::Device;
        case PanelMode::Focus: return PanelTab::Time;
        case PanelMode::Music:
        default: return PanelTab::Music;
    }
}

enum class Language {
    Id = 0,
    En = 1,
};

struct MediaSessionInfo {
    std::wstring id;
    std::wstring app_name;
    std::wstring title;
    std::wstring artist;
    bool playing = false;
    bool controllable = true;
};

inline size_t count_controllable_sessions(const std::vector<MediaSessionInfo>& sessions) {
    size_t c = 0;
    for (const auto& s : sessions) {
        if (s.controllable) ++c;
    }
    return c;
}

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

struct LyricLine {
    uint32_t time_ms = 0;
    std::wstring text;
};

enum class LyricsStatus {
    Disabled = 0,
    Loading = 1,
    Synced = 2,
    Unsynced = 3,
    NotFound = 4,
    Simulated = 5,
    LocalOnly = 6,
    Offline = 7,
};

struct LyricsState {
    LyricsStatus status = LyricsStatus::Disabled;
    std::wstring track_key;
    std::vector<LyricLine> lines;
    bool from_online = false;
};

inline std::wstring make_track_key(
    const std::wstring& session_id,
    const std::wstring& title,
    const std::wstring& artist) {
    return std::to_wstring(session_id.size()) + L":" + session_id + L"|" +
           std::to_wstring(title.size()) + L":" + title + L"|" +
           std::to_wstring(artist.size()) + L":" + artist;
}

inline uint64_t project_position_ms(const MediaTrack& track, uint64_t now_mono_ms) {
    if (!track.playing || track.duration_sec == 0) {
        return static_cast<uint64_t>(
            (track.duration_sec > 0) ? std::min(track.position_sec, track.duration_sec) : track.position_sec) * 1000ULL;
    }
    const uint64_t elapsed_ms = (now_mono_ms > track.anchor_mono_ms) ? (now_mono_ms - track.anchor_mono_ms) : 0ULL;
    const uint64_t base_ms = static_cast<uint64_t>(track.anchor_position_sec) * 1000ULL + elapsed_ms;
    const uint64_t dur_ms = static_cast<uint64_t>(track.duration_sec) * 1000ULL;
    return std::min(base_ms, dur_ms);
}

inline uint32_t project_position_sec(const MediaTrack& track, uint64_t now_mono_ms) {
    if (!track.playing || track.duration_sec == 0) {
        return (track.duration_sec > 0)
            ? std::min(track.position_sec, track.duration_sec)
            : track.position_sec;
    }
    return static_cast<uint32_t>(project_position_ms(track, now_mono_ms) / 1000ULL);
}

inline int active_lyric_index(const LyricsState& lyrics, uint64_t pos_ms) {
    if (lyrics.lines.empty()) {
        return -1;
    }
    int idx = -1;
    for (size_t i = 0; i < lyrics.lines.size(); ++i) {
        if (lyrics.lines[i].time_ms <= pos_ms) {
            idx = static_cast<int>(i);
        } else {
            break;
        }
    }
    return idx;
}

inline std::vector<LyricLine> simulated_lyrics_for(const std::wstring& title) {
    if (title == L"Pasang") {
        return {
            {0, L"Ombak tenang menyentuh tepian pagi"},
            {68000, L"Angin membawa nada dari pelabuhan"},
            {75000, L"Menyapa langkah di bawah langit biru"},
            {84000, L"Pasang surut waktu terus berputar"},
            {95000, L"Tetap tenang dalam irama malam"},
        };
    }
    return {
        {0, L"Senja turun di ujung dermaga"},
        {42000, L"Lampu kapal menyala satu per satu"},
        {52000, L"Nada hangat mengalir pelan di udara"},
    };
}

inline std::vector<LyricLine> parse_lrc_text(const std::wstring& raw) {
    std::vector<LyricLine> lines;
    size_t pos = 0;
    while (pos < raw.size()) {
        size_t eol = raw.find(L'\n', pos);
        if (eol == std::wstring::npos) eol = raw.size();
        std::wstring line = raw.substr(pos, eol - pos);
        pos = (eol < raw.size()) ? (eol + 1) : eol;
        while (!line.empty() && (line.back() == L'\r' || line.back() == L' ')) {
            line.pop_back();
        }
        std::vector<uint32_t> stamps;
        size_t cur = 0;
        while (cur < line.size() && line[cur] == L'[') {
            const size_t close = line.find(L']', cur + 1);
            if (close == std::wstring::npos) break;
            const std::wstring tag = line.substr(cur + 1, close - cur - 1);
            const size_t colon = tag.find(L':');
            if (colon != std::wstring::npos && colon > 0 && tag[0] >= L'0' && tag[0] <= L'9') {
                uint32_t min_v = 0;
                bool ok_min = true;
                for (size_t k = 0; k < colon; ++k) {
                    if (tag[k] < L'0' || tag[k] > L'9') { ok_min = false; break; }
                    min_v = min_v * 10u + static_cast<uint32_t>(tag[k] - L'0');
                }
                if (ok_min && colon + 1 < tag.size()) {
                    const std::wstring sec_part = tag.substr(colon + 1);
                    const size_t dot = sec_part.find_first_of(L".:");
                    const std::wstring sec_whole = (dot == std::wstring::npos) ? sec_part : sec_part.substr(0, dot);
                    uint32_t sec_v = 0;
                    bool ok_sec = !sec_whole.empty();
                    for (wchar_t ch : sec_whole) {
                        if (ch < L'0' || ch > L'9') { ok_sec = false; break; }
                        sec_v = sec_v * 10u + static_cast<uint32_t>(ch - L'0');
                    }
                    uint32_t ms_v = 0;
                    if (ok_sec && dot != std::wstring::npos && dot + 1 < sec_part.size()) {
                        const std::wstring frac = sec_part.substr(dot + 1);
                        uint32_t scale = 100u;
                        for (size_t k = 0; k < frac.size() && scale >= 1u; ++k) {
                            if (frac[k] < L'0' || frac[k] > L'9') break;
                            ms_v += static_cast<uint32_t>(frac[k] - L'0') * scale;
                            scale /= 10u;
                        }
                    }
                    if (ok_sec) {
                        stamps.push_back(min_v * 60000u + sec_v * 1000u + ms_v);
                        cur = close + 1;
                        continue;
                    }
                }
            }
            break;
        }
        if (stamps.empty()) continue;
        std::wstring lyric = (cur < line.size()) ? line.substr(cur) : L"";
        size_t start = 0;
        while (start < lyric.size() && lyric[start] == L' ') ++start;
        lyric = lyric.substr(start);
        if (lyric.empty()) lyric = L"\x266A";
        for (uint32_t ts : stamps) {
            lines.push_back(LyricLine{ts, lyric});
        }
    }
    std::stable_sort(lines.begin(), lines.end(), [](const LyricLine& a, const LyricLine& b) {
        return a.time_ms < b.time_ms;
    });
    return lines;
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
    bool lyrics_enabled = false;        // Strict opt-in: off by default (local .lrc)
    bool lyrics_online_enabled = false; // Separate network consent for lrclib.net; never migrated from lyrics_enabled
};

struct AppState {
    std::vector<PanelMode> grid_modes = available_modes();
    AppConfig config{};
    VisualState visual_state = VisualState::Idle;
    PanelTab active_tab = PanelTab::Music;
    PanelMode active_mode = PanelMode::Music;
    bool mode_grid_open = false;
    bool grid_keyboard_focus = false;
    int grid_focus_idx = 0;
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
    bool music_volume_open = false;
    LyricsState lyrics{};
    int active_lyric_idx = -1;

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
    SelectMode,
    ToggleModeGrid,
    GridNavigate,
    GridConfirmFocused,
    CycleModeStep,
    TogglePinClicked,
    SettingsClicked,
    CycleMediaSession,
    SessionPrevClicked,
    SessionNextClicked,
    ToggleLyricsClicked,
    SetLyricsOnlineEnabled,
    ToggleMusicVolumeClicked,
    LyricsUpdated,
    LyricTick,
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
    PanelMode mode = PanelMode::Music;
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
    LyricsState lyrics{};
    bool suppress_hud = false;
};

struct AppEffects {
    bool visual_changed = false;
    bool track_changed = false;
    bool playback_ticked = false;
    bool lyrics_changed = false;
    bool request_lyrics_fetch = false;
    bool cancel_lyrics_fetch = false;
    bool lyrics_allow_online = false;
    bool clock_changed = false;
    bool tab_changed = false;
    bool mode_changed = false;
    bool grid_changed = false;
    bool header_changed = false;
    bool open_settings = false;
    int mode_switch_dir = 0;
    int session_switch_dir = 0;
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
