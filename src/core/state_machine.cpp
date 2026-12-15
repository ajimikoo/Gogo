#include "state_machine.hpp"

#include <algorithm>
#include <cmath>

namespace gogo::core {

StateMachine::StateMachine(AppState initial) : state_(std::move(initial)) {
    state_.visual_state = resolve_visual_state();
}

VisualState StateMachine::resolve_visual_state() const {
    if (state_.tray_paused || state_.session_locked || state_.screen_off || state_.fullscreen_suppressed) {
        return VisualState::Hidden;
    }
    if (state_.panel_open) {
        return VisualState::Expanded;
    }
    if (!state_.media.has_value()) {
        return state_.config.hide_when_idle ? VisualState::Hidden : VisualState::Idle;
    }
    return VisualState::CompactMusic;
}

void StateMachine::sync_visual_and_effects(VisualState prev, AppEffects& effects, uint64_t) {
    const VisualState next = resolve_visual_state();
    state_.visual_state = next;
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
            }
            break;

        case EventType::SetScale:
            if (state_.config.scale != ev.scale) {
                state_.config.scale = ev.scale;
                fx.visual_changed = true;
                fx.immediate = true;
            }
            break;

        case EventType::SetHideWhenIdle:
            if (state_.config.hide_when_idle != ev.flag) {
                state_.config.hide_when_idle = ev.flag;
                fx.visual_changed = true;
            }
            break;

        case EventType::SetLanguage:
            if (state_.config.language != ev.language) {
                state_.config.language = ev.language;
                fx.theme_changed = true;
                fx.sync_tray = true;
            }
            break;

        case EventType::SetTrayPaused:
            if (state_.tray_paused != ev.flag) {
                state_.tray_paused = ev.flag;
                if (state_.tray_paused) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    hover_leave_deadline_ms_.reset();
                }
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
            state_.config.reduced_motion = ev.flag;
            break;

        case EventType::SetSlowMotion:
            state_.config.slow_motion = ev.flag;
            break;

        case EventType::FullscreenChanged:
            if (state_.fullscreen_suppressed != ev.flag) {
                state_.fullscreen_suppressed = ev.flag;
                if (state_.fullscreen_suppressed) {
                    state_.panel_open = false;
                    state_.panel_pinned = false;
                    state_.hover_inside = false;
                    hover_leave_deadline_ms_.reset();
                }
            }
            break;

        case EventType::ClockUpdated:
            if (state_.clock_hour != ev.hour || state_.clock_minute != ev.minute) {
                state_.clock_hour = ev.hour;
                state_.clock_minute = ev.minute;
                fx.clock_changed = true;
            }
            break;

        case EventType::PointerHoverChanged:
            state_.hover_inside = ev.flag;
            if (state_.tray_paused || state_.fullscreen_suppressed) {
                break;
            }
            if (ev.flag) {
                hover_leave_deadline_ms_.reset();
                if (!state_.panel_open) {
                    state_.panel_open = true;
                    state_.panel_pinned = false;
                    if (state_.media.has_value()) {
                        state_.active_tab = PanelTab::Music;
                    }
                }
            } else if (state_.panel_open && !state_.panel_pinned) {
                hover_leave_deadline_ms_ = now_ms + HOVER_CLOSE_MS;
            }
            break;

        case EventType::SummonFromKeyboard:
            if (state_.tray_paused || state_.fullscreen_suppressed) {
                break;
            }
            hover_leave_deadline_ms_.reset();
            if (state_.panel_open) {
                state_.panel_open = false;
                state_.panel_pinned = false;
                fx.restore_previous_focus = true;
            } else {
                state_.panel_open = true;
                state_.panel_pinned = true;
                if (state_.media.has_value()) {
                    state_.active_tab = PanelTab::Music;
                }
                fx.take_focus = true;
            }
            break;

        case EventType::EscapePressed:
            hover_leave_deadline_ms_.reset();
            if (state_.panel_open) {
                const bool was_pinned = state_.panel_pinned;
                state_.panel_open = false;
                state_.panel_pinned = false;
                fx.restore_previous_focus = was_pinned;
            }
            break;

        case EventType::ClickedOutside:
            hover_leave_deadline_ms_.reset();
            if (state_.panel_open) {
                state_.panel_open = false;
                state_.panel_pinned = false;
            }
            break;

        case EventType::SelectTab:
            if (state_.active_tab != ev.tab) {
                state_.active_tab = ev.tab;
                fx.tab_changed = true;
            }
            break;

        case EventType::PlayPauseClicked:
            if (state_.media.has_value()) {
                state_.media->playing = !state_.media->playing;
                fx.playback_ticked = true;
            }
            break;

        case EventType::PrevTrackClicked:
            if (state_.media.has_value() && !state_.playlist.empty()) {
                state_.playlist_index = (state_.playlist_index + state_.playlist.size() - 1) % state_.playlist.size();
                const bool keep_play = state_.media->playing;
                state_.media = state_.playlist[state_.playlist_index];
                state_.media->playing = keep_play;
                fx.track_changed = true;
            }
            break;

        case EventType::NextTrackClicked:
            if (state_.media.has_value() && !state_.playlist.empty()) {
                state_.playlist_index = (state_.playlist_index + 1) % state_.playlist.size();
                const bool keep_play = state_.media->playing;
                state_.media = state_.playlist[state_.playlist_index];
                state_.media->playing = keep_play;
                fx.track_changed = true;
            }
            break;

        case EventType::SeekRatio:
            if (state_.media.has_value() && state_.media->duration_sec > 0) {
                const float r = std::clamp(ev.ratio, 0.0f, 1.0f);
                state_.media->position_sec = static_cast<uint32_t>(std::lround(r * state_.media->duration_sec));
                fx.playback_ticked = true;
            }
            break;

        case EventType::ToggleSimulatedMedia:
            if (state_.media.has_value()) {
                state_.media.reset();
            } else if (!state_.playlist.empty()) {
                state_.media = state_.playlist[state_.playlist_index % state_.playlist.size()];
            }
            fx.track_changed = true;
            break;

        case EventType::ClearMedia:
            if (state_.media.has_value()) {
                state_.media.reset();
                fx.track_changed = true;
            }
            break;

        case EventType::PlaybackTick1s:
            if (state_.media.has_value() && state_.media->playing && state_.media->duration_sec > 0) {
                state_.media->position_sec = (state_.media->position_sec + 1) % state_.media->duration_sec;
                fx.playback_ticked = true;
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
    sync_visual_and_effects(prev, fx, now_ms);
    return fx;
}

std::optional<uint64_t> StateMachine::next_deadline_ms() const {
    return hover_leave_deadline_ms_;
}

} // namespace gogo::core
