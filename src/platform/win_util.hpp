#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"

#include <windows.h>
#include <cstdint>
#include <filesystem>
#include <utility>

namespace gogo::platform {

struct MonitorInfoDip {
    core::WorkAreaDip work_area{};
    RECT mon_rect{};
    float dpi_scale = 1.0f;
};

MonitorInfoDip query_monitor_info(HWND hwnd);
bool is_high_contrast_active();
core::Language detect_system_language();
std::pair<uint8_t, uint8_t> current_local_hh_mm();
bool is_foreground_fullscreen_on_monitor(HWND self_hwnd, RECT mon_rect);
HRGN build_contour_rgn(const core::OverlayGeometry& g);

double process_private_ws_mb();
uint64_t process_cpu_100ns();
uint32_t display_refresh_hz(HWND hwnd);
bool save_screen_rect_png(const RECT& rc, const std::filesystem::path& out_path);

} // namespace gogo::platform
