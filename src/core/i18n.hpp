#pragma once

#include "model.hpp"

namespace gogo::core {

struct UiStrings {
    const wchar_t* tab_music;
    const wchar_t* tab_time;
    const wchar_t* tab_device;
    const wchar_t* all_modes_title;
    const wchar_t* mode_names[8];
    const wchar_t* mode_no_media_short;
    const wchar_t* mode_audio_short;
    const wchar_t* header_pin;
    const wchar_t* header_unpin;
    const wchar_t* header_settings;
    const wchar_t* no_media_prompt;
    const wchar_t* simulated_badge;
    const wchar_t* time_placeholder_title;
    const wchar_t* time_placeholder_desc;
    const wchar_t* device_placeholder_title;
    const wchar_t* device_placeholder_desc;
    const wchar_t* device_unavailable;
    const wchar_t* device_muted;
    const wchar_t* device_volume;
    const wchar_t* device_brightness;
    const wchar_t* device_charging;
    const wchar_t* device_battery;
    const wchar_t* hud_volume;
    const wchar_t* hud_muted;
    const wchar_t* hud_brightness;
    const wchar_t* tray_tooltip;
    const wchar_t* tray_show_panel;
    const wchar_t* tray_settings;
    const wchar_t* tray_toggle_sim;
    const wchar_t* tray_play_pause;
    const wchar_t* tray_next_track;
    const wchar_t* tray_shape_notch;
    const wchar_t* tray_shape_capsule;
    const wchar_t* tray_hide_when_idle;
    const wchar_t* tray_pause_display;
    const wchar_t* tray_slow_motion;
    const wchar_t* tray_quit;
    const wchar_t* first_run_title;
    const wchar_t* first_run_body;
    const wchar_t* lyrics_loading;
    const wchar_t* lyrics_not_found;
    const wchar_t* lyrics_unsynced;
    const wchar_t* lyrics_local_only;
    const wchar_t* lyrics_offline;
};

inline const UiStrings& ui_strings(Language lang) {
    static constexpr UiStrings kId{
        L"Musik",
        L"Waktu",
        L"Perangkat",
        L"Semua mode",
        {L"Musik", L"Fokus", L"Hari Ini", L"Baki", L"Pesan", L"Cuaca", L"Perangkat", L"Sistem"},
        L"Siap",
        L"Audio",
        L"Sematkan",
        L"Lepas sematan",
        L"Pengaturan",
        L"Putar musik dari aplikasi favoritmu",
        L"Simulasi lokal",
        L"Timer & Stopwatch · M3",
        L"Timer dan stopwatch offline siap pada M3.",
        L"Perangkat",
        L"Audio & baterai langsung dari Windows.",
        L"Tidak tersedia",
        L"Dibisukan",
        L"Volume",
        L"Kecerahan",
        L"Mengisi",
        L"Baterai",
        L"Volume",
        L"Bisu",
        L"Kecerahan",
        L"GogoIsland · Native Windows",
        L"Buka / Tutup Panel",
        L"Pengaturan...",
        L"Simulasi Musik Lokal",
        L"Putar / Jeda Musik",
        L"Lagu Berikutnya",
        L"Bentuk: Notch (Bawaan)",
        L"Bentuk: Capsule",
        L"Sembunyikan saat diam",
        L"Jeda tampilan sementara",
        L"Animasi Lambat (0.35x)",
        L"Keluar",
        L"GogoIsland siap di tepi atas",
        L"Arahkan kursor ke island untuk kontrol musik, atau klik kanan ikon tray untuk Pengaturan.",
        L"Mencari lirik sinkron...",
        L"Lirik tidak tersedia",
        L"Lirik tanpa stempel waktu",
        L"Tidak ada .lrc lokal · Daring mati",
        L"Offline · Lirik tidak tersedia",
    };
    static constexpr UiStrings kEn{
        L"Music",
        L"Time",
        L"Device",
        L"All modes",
        {L"Music", L"Focus", L"Today", L"Shelf", L"Messages", L"Weather", L"Device", L"System"},
        L"Ready",
        L"Audio",
        L"Pin",
        L"Unpin",
        L"Settings",
        L"Play music in your favorite app",
        L"Local simulation",
        L"Timer & Stopwatch · M3",
        L"Offline timer and stopwatch arrive in M3.",
        L"Device",
        L"Live Windows audio & battery.",
        L"Unavailable",
        L"Muted",
        L"Volume",
        L"Brightness",
        L"Charging",
        L"Battery",
        L"Volume",
        L"Muted",
        L"Brightness",
        L"GogoIsland · Native Windows",
        L"Show / Hide Panel",
        L"Settings...",
        L"Simulate Local Music",
        L"Play / Pause Music",
        L"Next Track",
        L"Shape: Notch (Default)",
        L"Shape: Capsule",
        L"Hide when idle",
        L"Pause overlay display",
        L"Slow Motion (0.35x)",
        L"Quit",
        L"GogoIsland is ready at the top",
        L"Hover the island for media controls, or right-click the tray icon for Settings.",
        L"Finding synced lyrics...",
        L"Lyrics unavailable",
        L"Unsynced lyrics",
        L"No local .lrc · Online lookup off",
        L"Offline · Lyrics unavailable",
    };
    return (lang == Language::En) ? kEn : kId;
}

} // namespace gogo::core
