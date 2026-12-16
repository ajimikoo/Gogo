#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"

#include <windows.h>
#include <cstdint>
#include <filesystem>
#include <string>
#include <utility>
#include <vector>

namespace gogo::platform {

struct MonitorInfoDip {
    core::WorkAreaDip work_area{};
    RECT mon_rect{};
    float dpi_scale = 1.0f;
    std::wstring device_name;
    HMONITOR hmon = nullptr;
};

struct DisplayMonitorEntry {
    std::wstring device_name;
    std::wstring friendly_label;
    MonitorInfoDip info{};
    bool is_primary = false;
};

std::vector<DisplayMonitorEntry> enumerate_monitors();
MonitorInfoDip query_monitor_info(HWND hwnd);
MonitorInfoDip query_monitor_info_by_device(HWND hwnd, const std::wstring& monitor_device);
bool is_high_contrast_active();
bool is_system_reduced_motion_active();
core::Language detect_system_language();
std::pair<uint8_t, uint8_t> current_local_hh_mm();
std::wstring current_local_clock_text();
bool is_foreground_fullscreen_on_monitor(HWND self_hwnd, RECT mon_rect);
HRGN build_contour_rgn(const core::OverlayGeometry& g);

double process_private_ws_mb();
uint64_t process_cpu_100ns();
uint32_t display_refresh_hz(HWND hwnd);
bool save_screen_rect_png(const RECT& rc, const std::filesystem::path& out_path);

} // namespace gogo::platform
