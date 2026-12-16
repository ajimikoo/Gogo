#include "state_machine.hpp"

#include <algorithm>
#include <cmath>

namespace gogo::core {

StateMachine::StateMachine(AppState initial) : state_(std::move(initial)) {
    if (!is_mode_implemented(state_.active_mode)) {
        state_.active_mode = PanelMode::Music;
    }
    state_.active_tab = tab_from_mode(state_.active_mode);
    state_.grid_focus_idx = available_mode_grid_index(state_.active_mode);
    if (state_.media.has_value() && state_.media->anchor_mono_ms == 0) {
        state_.media->anchor_position_sec = state_.media->position_sec;
    }
    state_.visual_state = resolve_visual_state();
}

VisualState StateMachine::resolve_visual_state() const {
    if (state_.tray_paused || state_.session_locked || state_.screen_off || state_.fullscreen_suppressed) {
        return VisualState::Hidden;
    }
    if (state_.panel_open) {
        return VisualState::Expanded;
    }
    if (state_.hud.has_value()) {
        return VisualState::Hud;
    }
    if (state_.config.lyrics_enabled && state_.media.has_value()) {
        return VisualState::CompactMusic;
    }
    // PRD.md idle rule: paused media with no active HUD/panel yields Idle/Hidden.
    if (!state_.media.has_value() || !state_.media->playing) {
        return state_.config.hide_when_idle ? VisualState::Hidden : VisualState::Idle;
    }
    return VisualState::CompactMusic;
}

void StateMachine::sync_projected_position(uint64_t now_ms) {
    if (!state_.media.has_value()) {
        return;
    }
    const uint32_t projected = project_position_sec(*state_.media, now_ms);
    if (state_.media->simulated && state_.media->playing && state_.media->duration_sec > 0) {
        const uint64_t elapsed_s = (now_ms > state_.media->anchor_mono_ms)
            ? ((now_ms - state_.media->anchor_mono_ms) / 1000ULL)
            : 0ULL;
        const uint32_t wrapped = static_cast<uint32_t>(
            (static_cast<uint64_t>(state_.media->anchor_position_sec) + elapsed_s) % state_.media->duration_sec);
        state_.media->position_sec = wrapped;
    } else {
        state_.media->position_sec = projected;
    }
    if (state_.config.lyrics_enabled && !state_.lyrics.lines.empty()) {
        const uint64_t pos_ms = state_.media->simulated
            ? static_cast<uint64_t>(state_.media->position_sec) * 1000ULL
            : project_position_ms(*state_.media, now_ms);
        state_.active_lyric_idx = active_lyric_index(state_.lyrics, pos_ms);
    }
}

std::wstring StateMachine::current_track_key() const {
    if (!state_.media.has_value()) {
        return {};
    }
    return make_track_key(state_.media->session_id, state_.media->title, state_.media->artist);
}

void StateMachine::refresh_lyrics_for_track(AppEffects& effects, uint64_t now_ms) {
    if (!state_.config.lyrics_enabled || !state_.media.has_value()) {
        state_.lyrics = LyricsState{};
        state_.active_lyric_idx = -1;
        effects.lyrics_changed = true;
        effects.cancel_lyrics_fetch = true;
        return;
    }
    const std::wstring key = current_track_key();
    if (state_.media->simulated) {
        state_.lyrics.status = LyricsStatus::Simulated;
        state_.lyrics.track_key = key;
        state_.lyrics.lines = simulated_lyrics_for(state_.media->title);
        state_.lyrics.from_online = false;
        const uint64_t pos_ms = static_cast<uint64_t>(state_.media->position_sec) * 1000ULL;
        state_.active_lyric_idx = active_lyric_index(state_.lyrics, pos_ms);
        effects.lyrics_changed = true;
        return;
    }
    if (state_.lyrics.track_key != key || state_.lyrics.status == LyricsStatus::Disabled) {
        state_.lyrics.status = LyricsStatus::Loading;
        state_.lyrics.track_key = key;
        state_.lyrics.lines.clear();
        state_.lyrics.from_online = false;
        state_.active_lyric_idx = -1;
        effects.lyrics_changed = true;
        effects.cancel_lyrics_fetch = true;
        effects.request_lyrics_fetch = true;
        effects.lyrics_allow_online = state_.config.lyrics_online_enabled;
    } else {
        sync_projected_position(now_ms);
        effects.lyrics_changed = true;
    }
}

void StateMachine::apply_mode_selection(PanelMode mode, AppEffects& fx, uint64_t now_ms, bool from_grid) {
    if (!is_mode_implemented(mode)) {
        return;
    }
    const bool was_grid = state_.mode_grid_open;
    state_.mode_grid_open = false;
    state_.grid_keyboard_focus = false;
    state_.music_volume_open = false;
    state_.grid_focus_idx = available_mode_grid_index(mode);

    if (state_.active_mode != mode) {
        fx.mode_switch_dir = from_grid ? 0
            : (static_cast<int>(mode) > static_cast<int>(state_.active_mode) ? 1 : -1);
        state_.active_mode = mode;
        state_.active_tab = tab_from_mode(mode);
        if (mode == PanelMode::Music) {
            sync_projected_position(now_ms);
        }
        fx.mode_changed = true;
        fx.tab_changed = true;
        fx.visual_changed = true;
        fx.header_changed = true;
    } else if (was_grid) {
        fx.grid_changed = true;
        fx.visual_changed = true;
        fx.header_changed = true;
    }
}

void StateMachine::sync_visual_and_effects(VisualState prev, AppEffects& effects, uint64_t) {
    const VisualState next = resolve_visual_state();
    state_.visual_state = next;
    if (next != VisualState::Expanded) {
        state_.music_volume_open = false;
        state_.mode_grid_open = false;
    }
    if (prev != next) {
        effects.visual_changed = true;
    }
}

AppEffects StateMachine::handle_event(const AppEvent& ev, uint64_t now_ms) {
    AppEffects fx{};
    const VisualState prev = state_.visual_state;

    switch (ev.type) {
        case EventType::SetShape:
            if (state_.config.shape != ev.shape) {
                state_.config.shape = ev.shape;
                fx.visual_changed = true;
                fx.save_config = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::SetScale:
            if (state_.config.scale != ev.scale) {
                state_.config.scale = ev.scale;
                fx.visual_changed = true;
                fx.immediate = true;
                fx.save_config = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::SetHideWhenIdle:
            if (state_.config.hide_when_idle != ev.flag) {
                state_.config.hide_when_idle = ev.flag;
                fx.visual_changed = true;
                fx.save_config = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::SetLanguage:
            if (state_.config.language != ev.language) {
                state_.config.language = ev.language;
                fx.theme_changed = true;
                fx.sync_tray = true;
                fx.save_config = true;
            }
            break;

        case EventType::SetMonitorDevice:
            if (state_.config.monitor_device != ev.text) {
                state_.config.monitor_device = ev.text;
                fx.monitor_changed = true;
                fx.visual_changed = true;
                fx.immediate = true;
                fx.save_config = true;
            }
            break;

        case EventType::SetHudVolumeEnabled:
            if (state_.config.hud_volume_enabled != ev.flag) {
                state_.config.hud_volume_enabled = ev.flag;
                if (!ev.flag && state_.hud.has_value() &&
                    (state_.hud->kind == HudKind::Volume || state_.hud->kind == HudKind::Mute)) {
                    state_.hud.reset();
                }
                fx.save_config = true;
            }
            break;

        case EventType::SetHudBrightnessEnabled:
            if (state_.config.hud_brightness_enabled != ev.flag) {
                state_.config.hud_brightness_enabled = ev.flag;
                if (!ev.flag && state_.hud.has_value() && state_.hud->kind == HudKind::Brightness) {
                    state_.hud.reset();
                }
                fx.save_config = true;
            }
            break;

        case EventType::SetShowMascot:
            if (state_.config.show_mascot != ev.flag) {
                state_.config.show_mascot = ev.flag;
                fx.clock_changed = true;
                fx.save_config = true;
            }
            break;

        case EventType::SetShowBattery:
            if (state_.config.show_battery != ev.flag) {
                state_.config.show_battery = ev.flag;
                fx.device_changed = true;
                fx.clock_changed = true;
                fx.save_config = true;
            }
            break;

        case EventType::SetHotkeyEnabled:
            if (state_.config.hotkey_enabled != ev.flag) {
                state_.config.hotkey_enabled = ev.flag;
                fx.hotkey_changed = true;
                fx.save_config = true;
            }
            break;

        case EventType::SetFirstRunHintShown:
            if (state_.config.first_run_hint_shown != ev.flag) {
                state_.config.first_run_hint_shown = ev.flag;
                fx.save_config = true;
            }
            break;

        case EventType::ResetDefaults: {
            const Language cur_lang = ev.language;
            state_.config = AppConfig{};
            state_.config.language = cur_lang;
            state_.hud.reset();
            state_.music_volume_open = false;
            state_.lyrics = LyricsState{};
            state_.active_lyric_idx = -1;
            fx.visual_changed = true;
            fx.theme_changed = true;
            fx.monitor_changed = true;
            fx.hotkey_changed = true;
            fx.device_changed = true;
            fx.lyrics_changed = true;
            fx.cancel_lyrics_fetch = true;
            fx.immediate = true;
            fx.sync_tray = true;
            fx.save_config = true;
            break;
        }

        case EventType::SetTrayPaused:
            if (state_.tray_paused != ev.flag) {
                state_.tray_paused = ev.flag;
                if (state_.tray_paused) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    state_.hud.reset();
                    hover_leave_deadline_ms_.reset();
                }
                fx.sync_tray = true;
            }
            break;

        case EventType::SetHighContrast:
            if (state_.high_contrast != ev.flag) {
                state_.high_contrast = ev.flag;
                fx.theme_changed = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::SetReducedMotion:
            if (state_.config.reduced_motion != ev.flag) {
                state_.config.reduced_motion = ev.flag;
                fx.save_config = true;
                fx.visual_changed = true;
                fx.immediate = true;
            }
            break;

        case EventType::SetSystemReducedMotion:
            if (state_.system_reduced_motion != ev.flag) {
                state_.system_reduced_motion = ev.flag;
                fx.visual_changed = true;
                fx.immediate = true;
            }
            break;

        case EventType::SetSlowMotion:
            if (state_.config.slow_motion != ev.flag) {
                state_.config.slow_motion = ev.flag;
                fx.save_config = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::FullscreenChanged:
            if (state_.fullscreen_suppressed != ev.flag) {
                state_.fullscreen_suppressed = ev.flag;
                if (state_.fullscreen_suppressed) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    state_.hud.reset();
                    hover_leave_deadline_ms_.reset();
                } else {
                    sync_projected_position(now_ms);
                }
            }
            break;

        case EventType::SessionLockChanged:
            if (state_.session_locked != ev.flag) {
                state_.session_locked = ev.flag;
                if (state_.session_locked) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    state_.hud.reset();
                    hover_leave_deadline_ms_.reset();
                } else {
                    sync_projected_position(now_ms);
                }
            }
            break;

        case EventType::ScreenOffChanged:
            if (state_.screen_off != ev.flag) {
                state_.screen_off = ev.flag;
                if (state_.screen_off) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    state_.hud.reset();
                    hover_leave_deadline_ms_.reset();
                } else {
                    sync_projected_position(now_ms);
                }
            }
            break;

        case EventType::ClockUpdated:
            if (state_.clock_hour != ev.hour || state_.clock_minute != ev.minute ||
                (!ev.text.empty() && state_.clock_text != ev.text)) {
                state_.clock_hour = ev.hour;
                state_.clock_minute = ev.minute;
                if (!ev.text.empty()) {
                    state_.clock_text = ev.text;
                }
                fx.clock_changed = true;
            }
            break;

        case EventType::PointerHoverChanged:
            state_.hover_inside = ev.flag;
            if (state_.tray_paused || state_.fullscreen_suppressed || state_.session_locked || state_.screen_off) {
                break;
            }
            if (ev.flag) {
                hover_leave_deadline_ms_.reset();
                if (!state_.panel_open) {
                    state_.panel_open = true;
                    state_.panel_pinned = false;
                    state_.hud.reset();
                    if (state_.media.has_value() && state_.active_mode == PanelMode::Music) {
                        sync_projected_position(now_ms);
                    }
                }
            } else if (state_.panel_open && !state_.panel_pinned) {
                hover_leave_deadline_ms_ = now_ms + HOVER_CLOSE_MS;
            }
            break;

        case EventType::SummonFromKeyboard:
            if (state_.tray_paused || state_.fullscreen_suppressed || state_.session_locked || state_.screen_off) {
                break;
            }
            hover_leave_deadline_ms_.reset();
            state_.hud.reset();
            if (state_.panel_open) {
                state_.panel_open = false;
                state_.panel_pinned = false;
                state_.mode_grid_open = false;
                state_.grid_keyboard_focus = false;
                state_.music_volume_open = false;
                fx.restore_previous_focus = true;
            } else {
                state_.panel_open = true;
                state_.panel_pinned = true;
                if (state_.media.has_value() && state_.active_mode == PanelMode::Music) {
                    sync_projected_position(now_ms);
                }
                fx.take_focus = true;
            }
            break;

        case EventType::EscapePressed:
            hover_leave_deadline_ms_.reset();
            if (state_.panel_open) {
                if (state_.mode_grid_open) {
                    state_.mode_grid_open = false;
                    state_.grid_keyboard_focus = false;
                    fx.grid_changed = true;
                    fx.visual_changed = true;
                    fx.header_changed = true;
                } else if (state_.music_volume_open) {
                    state_.music_volume_open = false;
                    fx.device_changed = true;
                } else {
                    const bool was_pinned = state_.panel_pinned;
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    fx.restore_previous_focus = was_pinned;
                }
            }
            break;

        case EventType::ClickedOutside:
            hover_leave_deadline_ms_.reset();
            if (state_.panel_open) {
                state_.panel_open = false;
                state_.panel_pinned = false;
                state_.mode_grid_open = false;
                state_.grid_keyboard_focus = false;
                state_.music_volume_open = false;
            }
            break;

        case EventType::SelectTab:
            apply_mode_selection(mode_from_tab(ev.tab), fx, now_ms, false);
            break;

        case EventType::SelectMode:
            apply_mode_selection(ev.mode, fx, now_ms, state_.mode_grid_open);
            break;

        case EventType::ToggleModeGrid:
            if (state_.tray_paused || state_.fullscreen_suppressed || state_.session_locked || state_.screen_off) {
                break;
            }
            hover_leave_deadline_ms_.reset();
            if (!state_.panel_open) {
                state_.panel_open = true;
                state_.panel_pinned = true;
                state_.hud.reset();
                fx.take_focus = true;
            }
            state_.mode_grid_open = !state_.mode_grid_open;
            if (state_.mode_grid_open) {
                state_.music_volume_open = false;
                state_.grid_focus_idx = available_mode_grid_index(state_.active_mode);
                state_.grid_keyboard_focus = ev.flag;
            } else {
                state_.grid_keyboard_focus = false;
            }
            fx.grid_changed = true;
            fx.visual_changed = true;
            fx.header_changed = true;
            break;

        case EventType::GridNavigate:
            if (state_.mode_grid_open) {
                const auto& modes = state_.grid_modes;
                const int count = static_cast<int>(modes.size());
                if (count > 0) {
                    const int cur = std::clamp(state_.grid_focus_idx, 0, count - 1);
                    const int step = (ev.delta == 4 || ev.delta == -4)
                        ? ((count <= 4) ? ((ev.delta > 0) ? 1 : -1) : ev.delta)
                        : ((ev.delta >= 0) ? 1 : -1);
                    const int next = ((cur + step) % count + count) % count;
                    if (next != state_.grid_focus_idx || !state_.grid_keyboard_focus) {
                        state_.grid_focus_idx = next;
                        state_.grid_keyboard_focus = true;
                        fx.grid_changed = true;
                    }
                }
            }
            break;

        case EventType::GridConfirmFocused:
            if (state_.mode_grid_open) {
                const auto& modes = state_.grid_modes;
                if (!modes.empty()) {
                    const int idx = std::clamp(state_.grid_focus_idx, 0, static_cast<int>(modes.size()) - 1);
                    apply_mode_selection(modes[static_cast<size_t>(idx)], fx, now_ms, true);
                }
            }
            break;

        case EventType::CycleModeStep:
            if (state_.panel_open && !state_.mode_grid_open) {
                const auto& modes = state_.grid_modes;
                if (modes.size() > 1) {
                    const int count = static_cast<int>(modes.size());
                    const int cur = available_mode_grid_index(state_.active_mode);
                    const int step = (ev.delta >= 0) ? 1 : -1;
                    const int next = ((cur + step) % count + count) % count;
                    apply_mode_selection(modes[static_cast<size_t>(next)], fx, now_ms, false);
                    fx.mode_switch_dir = step;
                }
            }
            break;

        case EventType::TogglePinClicked:
            if (state_.panel_open) {
                state_.panel_pinned = !state_.panel_pinned;
                if (state_.panel_pinned) {
                    hover_leave_deadline_ms_.reset();
                } else if (!state_.hover_inside) {
                    hover_leave_deadline_ms_ = now_ms + HOVER_CLOSE_MS;
                }
                fx.header_changed = true;
            }
            break;

        case EventType::SettingsClicked:
            fx.open_settings = true;
            break;

        case EventType::SessionPrevClicked:
        case EventType::SessionNextClicked:
        case EventType::CycleMediaSession: {
            std::vector<size_t> ctrl_indices;
            ctrl_indices.reserve(state_.sessions.size());
            for (size_t i = 0; i < state_.sessions.size(); ++i) {
                if (state_.sessions[i].controllable) {
                    ctrl_indices.push_back(i);
                }
            }
            if (ctrl_indices.size() > 1) {
                size_t cur_pos = 0;
                for (size_t k = 0; k < ctrl_indices.size(); ++k) {
                    const size_t idx = ctrl_indices[k];
                    if (state_.selected_session_id.has_value() &&
                        state_.sessions[idx].id == *state_.selected_session_id) {
                        cur_pos = k;
                        break;
                    }
                }
                const size_t n = ctrl_indices.size();
                const size_t next_pos = (ev.type == EventType::SessionPrevClicked)
                    ? ((cur_pos + n - 1) % n)
                    : ((cur_pos + 1) % n);
                const size_t target_idx = ctrl_indices[next_pos];
                state_.selected_session_id = state_.sessions[target_idx].id;
                state_.lyrics = LyricsState{};
                state_.active_lyric_idx = -1;
                fx.cancel_lyrics_fetch = true;
                fx.lyrics_changed = true;
                fx.track_changed = true;
                fx.session_switch_dir = (ev.type == EventType::SessionPrevClicked) ? -1 : 1;
            }
            break;
        }

        case EventType::ToggleLyricsClicked:
            state_.config.lyrics_enabled = !state_.config.lyrics_enabled;
            fx.save_config = true;
            fx.lyrics_changed = true;
            fx.header_changed = true;
            if (state_.visual_state == VisualState::Expanded && state_.active_tab == PanelTab::Music) {
                fx.visual_changed = true;
            }
            refresh_lyrics_for_track(fx, now_ms);
            break;

        case EventType::SetLyricsOnlineEnabled:
            if (state_.config.lyrics_online_enabled != ev.flag) {
                state_.config.lyrics_online_enabled = ev.flag;
                fx.save_config = true;
                if (!ev.flag) {
                    fx.cancel_lyrics_fetch = true;
                    if (state_.lyrics.from_online || state_.lyrics.status == LyricsStatus::Loading) {
                        state_.lyrics = LyricsState{};
                        state_.active_lyric_idx = -1;
                        fx.lyrics_changed = true;
                    }
                    if (state_.config.lyrics_enabled && state_.media.has_value() && !state_.media->simulated) {
                        refresh_lyrics_for_track(fx, now_ms);
                    }
                } else if (state_.config.lyrics_enabled && state_.media.has_value() && !state_.media->simulated &&
                           (state_.lyrics.status == LyricsStatus::LocalOnly ||
                            state_.lyrics.status == LyricsStatus::Offline ||
                            state_.lyrics.status == LyricsStatus::NotFound ||
                            state_.lyrics.status == LyricsStatus::Disabled)) {
                    state_.lyrics.status = LyricsStatus::Disabled;
                    refresh_lyrics_for_track(fx, now_ms);
                }
            }
            break;

        case EventType::ToggleMusicVolumeClicked:
            state_.music_volume_open = !state_.music_volume_open;
            fx.device_changed = true;
            break;

        case EventType::LyricsUpdated:
            if (state_.config.lyrics_enabled &&
                ev.lyrics.track_key == current_track_key() &&
                (!ev.lyrics.from_online || state_.config.lyrics_online_enabled)) {
                state_.lyrics = ev.lyrics;
                if (state_.media.has_value()) {
                    const uint64_t pos_ms = project_position_ms(*state_.media, now_ms);
                    state_.active_lyric_idx = active_lyric_index(state_.lyrics, pos_ms);
                }
                fx.lyrics_changed = true;
            }
            break;

        case EventType::LyricTick:
            if (state_.media.has_value() && state_.media->playing) {
                const uint32_t prev_sec = state_.media->position_sec;
                const int prev_idx = state_.active_lyric_idx;
                sync_projected_position(now_ms);
                if (state_.media->position_sec != prev_sec) {
                    fx.playback_ticked = true;
                }
                if (state_.active_lyric_idx != prev_idx) {
                    fx.lyrics_changed = true;
                }
            }
            break;

        case EventType::RealMediaUpdated: {
            const bool prev_multi = (count_controllable_sessions(state_.sessions) > 1);
            state_.sessions = ev.real_sessions;
            const bool next_multi = (count_controllable_sessions(state_.sessions) > 1);
            fx.track_changed = prev_multi != next_multi;
            if (ev.real_media.has_value()) {
                // Guard against stale async GSMTC responses from a previously selected session
                // when the user just switched to another still-present session.
                if (state_.selected_session_id.has_value() &&
                    *state_.selected_session_id != ev.real_media->session_id) {
                    bool selected_still_present = false;
                    for (const auto& s : state_.sessions) {
                        if (s.id == *state_.selected_session_id) {
                            selected_still_present = true;
                            break;
                        }
                    }
                    if (selected_still_present) {
                        break;
                    }
                }

                const bool prev_real = state_.media.has_value();
                const bool session_switched = prev_real &&
                    (state_.media->session_id != ev.real_media->session_id || state_.media->simulated);
                const bool meta_same = prev_real &&
                    !state_.media->simulated &&
                    state_.media->session_id == ev.real_media->session_id &&
                    state_.media->title == ev.real_media->title &&
                    state_.media->artist == ev.real_media->artist;
                const bool same_track = meta_same &&
                    state_.media->cover_hash == ev.real_media->cover_hash &&
                    state_.media->cover_bgra.size() == ev.real_media->cover_bgra.size() &&
                    state_.media->accent == ev.real_media->accent;
                const int prev_lyric_idx = state_.active_lyric_idx;
                state_.media = ev.real_media;
                if (state_.media->anchor_mono_ms == 0 && state_.media->anchor_position_sec == 0) {
                    state_.media->anchor_position_sec = state_.media->position_sec;
                    state_.media->anchor_mono_ms = now_ms;
                }
                sync_projected_position(now_ms);
                state_.selected_session_id = ev.real_media->session_id;
                if (session_switched) {
                    state_.lyrics = LyricsState{};
                    state_.active_lyric_idx = -1;
                    fx.cancel_lyrics_fetch = true;
                }
                if (same_track) {
                    fx.playback_ticked = true;
                    if (state_.config.lyrics_enabled && state_.lyrics.status == LyricsStatus::Disabled) {
                        // A rapid A -> B -> A can return before B's first snapshot.
                        refresh_lyrics_for_track(fx, now_ms);
                    } else if (state_.config.lyrics_enabled && prev_lyric_idx != state_.active_lyric_idx) {
                        fx.lyrics_changed = true;
                    }
                } else {
                    fx.track_changed = true;
                    if (!prev_real) {
                        fx.visual_changed = true;
                    }
                    if (!meta_same && state_.config.lyrics_enabled) {
                        refresh_lyrics_for_track(fx, now_ms);
                    } else if (state_.config.lyrics_enabled && prev_lyric_idx != state_.active_lyric_idx) {
                        fx.lyrics_changed = true;
                    }
                }
                fx.sync_tray = true;
            } else if (state_.media.has_value() && !state_.media->simulated) {
                state_.media.reset();
                state_.selected_session_id.reset();
                state_.lyrics = LyricsState{};
                state_.active_lyric_idx = -1;
                fx.track_changed = true;
                fx.lyrics_changed = true;
                fx.cancel_lyrics_fetch = true;
                fx.grid_changed = true;
                fx.visual_changed = true;
                fx.sync_tray = true;
            }
            break;
        }

        case EventType::RealDeviceUpdated: {
            const auto prev_dev = state_.device;
            state_.device = ev.device;
            const bool audio_changed = (prev_dev.audio_available != ev.device.audio_available)
                || (prev_dev.volume_pct != ev.device.volume_pct)
                || (prev_dev.muted != ev.device.muted);
            const bool bright_changed = (prev_dev.brightness_supported && ev.device.brightness_supported &&
                prev_dev.brightness_pct != ev.device.brightness_pct);
            const bool bat_changed = (prev_dev.has_battery != ev.device.has_battery)
                || (prev_dev.battery_pct != ev.device.battery_pct)
                || (prev_dev.charging != ev.device.charging);

            if (audio_changed || bright_changed || bat_changed || prev_dev.output_name != ev.device.output_name) {
                fx.device_changed = true;
                if (bat_changed) fx.clock_changed = true;
            }

            // Never interrupt active panel input with HUD; discard HUD if fullscreen/paused
            const bool can_hud = !ev.suppress_hud && !state_.panel_open &&
                !state_.tray_paused && !state_.fullscreen_suppressed &&
                !state_.session_locked && !state_.screen_off;
            if (can_hud) {
                if (audio_changed && ev.device.audio_available && state_.config.hud_volume_enabled) {
                    state_.hud = HudState{
                        ev.device.muted ? HudKind::Mute : HudKind::Volume,
                        ev.device.volume_pct,
                        ev.device.muted,
                        now_ms + HUD_HOLD_MS,
                    };
                    fx.hud_changed = true;
                } else if (bright_changed && ev.device.brightness_supported && state_.config.hud_brightness_enabled) {
                    state_.hud = HudState{
                        HudKind::Brightness,
                        ev.device.brightness_pct,
                        false,
                        now_ms + HUD_HOLD_MS,
                    };
                    fx.hud_changed = true;
                }
            }
            break;
        }

        case EventType::DeviceMuteToggleClicked:
            if (state_.device.audio_available) {
                fx.remote_cmd = AppEffects::RemoteCmd::ToggleMute;
            }
            break;

        case EventType::DeviceVolumeRatio:
            if (state_.device.audio_available) {
                const int pct = std::clamp(static_cast<int>(std::lround(ev.ratio * 100.0f)), 0, 100);
                state_.device.volume_pct = pct;
                fx.device_changed = true;
                fx.remote_cmd = AppEffects::RemoteCmd::SetVolumePct;
                fx.remote_volume_pct = pct;
            }
            break;

        case EventType::DeviceVolumeDelta:
            if (state_.device.audio_available) {
                const int pct = std::clamp(state_.device.volume_pct + ev.delta, 0, 100);
                state_.device.volume_pct = pct;
                fx.device_changed = true;
                fx.remote_cmd = AppEffects::RemoteCmd::SetVolumePct;
                fx.remote_volume_pct = pct;
            }
            break;

        case EventType::PlayPauseClicked:
            if (state_.media.has_value()) {
                if (state_.media->simulated) {
                    if (state_.media->playing) {
                        sync_projected_position(now_ms);
                    }
                    state_.media->playing = !state_.media->playing;
                    state_.media->anchor_position_sec = state_.media->position_sec;
                    state_.media->anchor_mono_ms = now_ms;
                    fx.playback_ticked = true;
                } else if (state_.media->can_play_pause) {
                    fx.remote_cmd = AppEffects::RemoteCmd::PlayPause;
                    fx.remote_session_id = state_.media->session_id;
                }
            }
            break;

        case EventType::PrevTrackClicked:
            if (state_.media.has_value()) {
                if (state_.media->simulated && !state_.playlist.empty()) {
                    state_.playlist_index = (state_.playlist_index + state_.playlist.size() - 1) % state_.playlist.size();
                    const bool keep_play = state_.media->playing;
                    state_.media = state_.playlist[state_.playlist_index];
                    state_.media->playing = keep_play;
                    state_.media->anchor_position_sec = state_.media->position_sec;
                    state_.media->anchor_mono_ms = now_ms;
                    fx.track_changed = true;
                    refresh_lyrics_for_track(fx, now_ms);
                } else if (!state_.media->simulated && state_.media->can_prev) {
                    fx.remote_cmd = AppEffects::RemoteCmd::Prev;
                    fx.remote_session_id = state_.media->session_id;
                }
            }
            break;

        case EventType::NextTrackClicked:
            if (state_.media.has_value()) {
                if (state_.media->simulated && !state_.playlist.empty()) {
                    state_.playlist_index = (state_.playlist_index + 1) % state_.playlist.size();
                    const bool keep_play = state_.media->playing;
                    state_.media = state_.playlist[state_.playlist_index];
                    state_.media->playing = keep_play;
                    state_.media->anchor_position_sec = state_.media->position_sec;
                    state_.media->anchor_mono_ms = now_ms;
                    fx.track_changed = true;
                    refresh_lyrics_for_track(fx, now_ms);
                } else if (!state_.media->simulated && state_.media->can_next) {
                    fx.remote_cmd = AppEffects::RemoteCmd::Next;
                    fx.remote_session_id = state_.media->session_id;
                }
            }
            break;

        case EventType::SeekRatio:
            if (state_.media.has_value() && state_.media->can_seek && state_.media->duration_sec > 0) {
                const float r = std::clamp(ev.ratio, 0.0f, 1.0f);
                const uint32_t target = static_cast<uint32_t>(std::lround(r * state_.media->duration_sec));
                state_.media->position_sec = target;
                state_.media->anchor_position_sec = target;
                state_.media->anchor_mono_ms = now_ms;
                sync_projected_position(now_ms);
                fx.playback_ticked = true;
                fx.lyrics_changed = state_.config.lyrics_enabled;
                if (!state_.media->simulated) {
                    fx.remote_cmd = AppEffects::RemoteCmd::SeekSec;
                    fx.remote_session_id = state_.media->session_id;
                    fx.remote_seek_sec = target;
                }
            }
            break;

        case EventType::ToggleSimulatedMedia:
            if (state_.media.has_value() && state_.media->simulated) {
                state_.media.reset();
            } else if (!state_.playlist.empty()) {
                state_.media = state_.playlist[state_.playlist_index % state_.playlist.size()];
                state_.media->anchor_position_sec = state_.media->position_sec;
                state_.media->anchor_mono_ms = now_ms;
            }
            fx.track_changed = true;
            fx.visual_changed = true;
            fx.grid_changed = true;
            fx.sync_tray = true;
            refresh_lyrics_for_track(fx, now_ms);
            break;

        case EventType::ClearMedia:
            if (state_.media.has_value()) {
                state_.media.reset();
                state_.lyrics = LyricsState{};
                state_.active_lyric_idx = -1;
                fx.track_changed = true;
                fx.lyrics_changed = true;
                fx.visual_changed = true;
                fx.grid_changed = true;
                fx.cancel_lyrics_fetch = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::PlaybackTick1s:
            if (state_.media.has_value() && state_.media->playing && state_.media->duration_sec > 0) {
                const uint32_t prev_sec = state_.media->position_sec;
                const int prev_idx = state_.active_lyric_idx;
                sync_projected_position(now_ms);
                if (state_.media->position_sec != prev_sec) {
                    fx.playback_ticked = true;
                }
                if (state_.active_lyric_idx != prev_idx) {
                    fx.lyrics_changed = true;
                }
            }
            break;

        case EventType::TickTimers:
            return tick(now_ms);

        case EventType::TrayQuit:
            fx.exit = true;
            break;
    }

    sync_visual_and_effects(prev, fx, now_ms);
    return fx;
}

AppEffects StateMachine::tick(uint64_t now_ms) {
    AppEffects fx{};
    const VisualState prev = state_.visual_state;
    if (hover_leave_deadline_ms_.has_value() && now_ms >= *hover_leave_deadline_ms_) {
        hover_leave_deadline_ms_.reset();
        if (state_.panel_open && !state_.panel_pinned && !state_.hover_inside) {
            state_.panel_open = false;
        }
    }
    if (state_.hud.has_value() && now_ms >= state_.hud->expires_ms) {
        state_.hud.reset();
        fx.hud_changed = true;
    }
    sync_visual_and_effects(prev, fx, now_ms);
    return fx;
}

std::optional<uint64_t> StateMachine::next_deadline_ms() const {
    if (hover_leave_deadline_ms_.has_value() && state_.hud.has_value()) {
        return std::min(*hover_leave_deadline_ms_, state_.hud->expires_ms);
    }
    if (hover_leave_deadline_ms_.has_value()) {
        return hover_leave_deadline_ms_;
    }
    if (state_.hud.has_value()) {
        return state_.hud->expires_ms;
    }
    return std::nullopt;
}

} // namespace gogo::core
