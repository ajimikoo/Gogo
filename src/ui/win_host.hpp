#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"
#include "core/state_machine.hpp"
#include "platform/win_util.hpp"
#include "ui/island_compositor.hpp"
#include "ui/tray_icon.hpp"

#include <windows.h>
#include <chrono>
#include <filesystem>
#include <memory>
#include <string>

namespace gogo::ui {

struct AppOptions {
    core::AppConfig config{};
    bool simulate_media = true;
    bool click_test = false;
    bool benchmark = false;
    uint32_t static_secs = 10;
    std::filesystem::path snapshot_dir;
    std::filesystem::path report_file;
};

int run_app(HINSTANCE hinst, const AppOptions& opts);

} // namespace gogo::ui
