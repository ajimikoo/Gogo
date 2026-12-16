#pragma once

#include "ui/app_controller.hpp"
#include "ui/win_host.hpp"

#include <string>

namespace gogo::ui {

void pump_messages_briefly();
std::string run_click_probe(AppController& ctrl);
std::string run_snapshot_suite(AppController& ctrl, const std::filesystem::path& dir);
std::string run_benchmark_suite(AppController& ctrl, const AppOptions& opts);

} // namespace gogo::ui
