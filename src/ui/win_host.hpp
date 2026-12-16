#pragma once

#include "core/layout.hpp"
#include "core/model.hpp"

#include <windows.h>
#include <cstdint>
#include <filesystem>

namespace gogo::ui {

struct AppOptions {
    core::AppConfig config{};
    bool simulate_media = false;
    bool simulate_explicit = false;
    bool click_test = false;
    bool benchmark = false;
    uint32_t benchmark_runs = 1;
    uint32_t motion_trials = 0;
    uint32_t static_secs = 10;
    uint32_t warmup_secs = 0;
    uint32_t idle_secs = 0;
    bool reversal_test = false;
    bool rapid_hover_test = false;
    std::filesystem::path snapshot_dir;
    std::filesystem::path report_file;
    std::filesystem::path perf_csv;
};

int run_app(HINSTANCE hinst, const AppOptions& opts);

} // namespace gogo::ui
