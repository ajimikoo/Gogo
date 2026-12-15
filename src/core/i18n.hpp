#pragma once

#include "model.hpp"

namespace gogo::core {

struct UiStrings {
    const wchar_t* tab_music;
    const wchar_t* tab_time;
    const wchar_t* tab_device;
    const wchar_t* no_media_prompt;
    const wchar_t* simulated_badge;
    const wchar_t* time_placeholder_title;
    const wchar_t* time_placeholder_desc;
    const wchar_t* device_placeholder_title;
    const wchar_t* device_placeholder_desc;
    const wchar_t* tray_tooltip;
    const wchar_t* tray_show_panel;
    const wchar_t* tray_toggle_sim;
    const wchar_t* tray_play_pause;
    const wchar_t* tray_next_track;
    const wchar_t* tray_shape_notch;
    const wchar_t* tray_shape_capsule;
    const wchar_t* tray_hide_when_idle;
    const wchar_t* tray_pause_display;
    const wchar_t* tray_slow_motion;
    const wchar_t* tray_quit;
};

inline const UiStrings& ui_strings(Language lang) {
    static constexpr UiStrings kId{
        L"Musik",
        L"Waktu",
        L"Perangkat",
        L"Putar musik dari aplikasi favoritmu",
        L"Simulasi lokal",
        L"Timer & Stopwatch · M3",
        L"Timer dan stopwatch offline siap pada M3.",
        L"Perangkat · M2",
        L"Audio, baterai & kecerahan nyata siap pada M2.",
        L"GogoIsland · Native Windows",
        L"Buka / Tutup Panel",
        L"Simulasi Musik Lokal",
        L"Putar / Jeda Musik",
        L"Lagu Berikutnya",
        L"Bentuk: Notch (Bawaan)",
        L"Bentuk: Capsule",
        L"Sembunyikan saat diam",
        L"Jeda tampilan sementara",
        L"Animasi Lambat (0.35x)",
        L"Keluar",
    };
    static constexpr UiStrings kEn{
        L"Music",
        L"Time",
        L"Device",
        L"Play music in your favorite app",
        L"Local simulation",
        L"Timer & Stopwatch · M3",
        L"Offline timer and stopwatch arrive in M3.",
        L"Device · M2",
        L"Real audio, battery & brightness arrive in M2.",
        L"GogoIsland · Native Windows",
        L"Show / Hide Panel",
        L"Simulate Local Music",
        L"Play / Pause Music",
        L"Next Track",
        L"Shape: Notch (Default)",
        L"Shape: Capsule",
        L"Hide when idle",
        L"Pause overlay display",
        L"Slow Motion (0.35x)",
        L"Quit",
    };
    return (lang == Language::En) ? kEn : kId;
}

} // namespace gogo::core
