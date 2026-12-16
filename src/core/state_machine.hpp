#pragma once

#include "model.hpp"
#include <optional>

namespace gogo::core {

inline constexpr uint64_t HOVER_CLOSE_MS = 80;
inline constexpr uint64_t HUD_HOLD_MS = 1400;

class StateMachine {
public:
    explicit StateMachine(AppState initial = AppState{});

    const AppState& state() const { return state_; }
    AppEffects handle_event(const AppEvent& ev, uint64_t now_ms);
    AppEffects tick(uint64_t now_ms);
    std::optional<uint64_t> next_deadline_ms() const;

private:
    VisualState resolve_visual_state() const;
    void apply_mode_selection(PanelMode mode, AppEffects& fx, uint64_t now_ms, bool from_grid);
    void sync_visual_and_effects(VisualState prev, AppEffects& effects, uint64_t now_ms);
    void sync_projected_position(uint64_t now_ms);
    void refresh_lyrics_for_track(AppEffects& effects, uint64_t now_ms);
    std::wstring current_track_key() const;

    AppState state_{};
    std::optional<uint64_t> hover_leave_deadline_ms_;
};

} // namespace gogo::core
