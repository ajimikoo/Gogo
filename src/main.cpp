#include "ui/win_host.hpp"

#include <shellapi.h>
#include <algorithm>
#include <string>

namespace {

gogo::ui::AppOptions parse_cli() {
    gogo::ui::AppOptions opts{};
    int argc = 0;
    LPWSTR* argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    if (!argv) return opts;

    for (int i = 1; i < argc; ++i) {
        std::wstring a = argv[i];
        if (a == L"--capsule") {
            opts.config.shape = gogo::core::OverlayShape::Capsule;
        } else if (a == L"--hide-when-idle") {
            opts.config.hide_when_idle = true;
        } else if (a == L"--simulate") {
            opts.simulate_media = true;
            opts.simulate_explicit = true;
        } else if (a == L"--no-sim") {
            opts.simulate_media = false;
            opts.simulate_explicit = true;
        } else if (a == L"--reduced-motion") {
            opts.config.reduced_motion = true;
        } else if (a == L"--slow-motion") {
            opts.config.slow_motion = true;
        } else if (a == L"--click-test") {
            opts.click_test = true;
        } else if (a == L"--benchmark") {
            opts.benchmark = true;
        } else if (a == L"--runs" && i + 1 < argc) {
            opts.benchmark_runs = static_cast<uint32_t>(std::max(1, _wtoi(argv[++i])));
        } else if (a == L"--motion-trials" && i + 1 < argc) {
            opts.motion_trials = static_cast<uint32_t>(std::max(1, _wtoi(argv[++i])));
        } else if (a == L"--static-secs" && i + 1 < argc) {
            opts.static_secs = static_cast<uint32_t>(std::max(1, _wtoi(argv[++i])));
        } else if (a == L"--warmup-secs" && i + 1 < argc) {
            opts.warmup_secs = static_cast<uint32_t>(std::max(0, _wtoi(argv[++i])));
        } else if (a == L"--idle-secs" && i + 1 < argc) {
            opts.idle_secs = static_cast<uint32_t>(std::max(0, _wtoi(argv[++i])));
        } else if (a == L"--reversal-test") {
            opts.reversal_test = true;
        } else if (a == L"--rapid-hover-test") {
            opts.rapid_hover_test = true;
        } else if (a == L"--snapshot-dir" && i + 1 < argc) {
            opts.snapshot_dir = argv[++i];
        } else if (a == L"--report-file" && i + 1 < argc) {
            opts.report_file = argv[++i];
        } else if (a == L"--perf-csv" && i + 1 < argc) {
            opts.perf_csv = argv[++i];
        }
    }

    LocalFree(argv);
    return opts;
}

} // namespace

int WINAPI wWinMain(HINSTANCE hInstance, HINSTANCE, PWSTR, int) {
    return gogo::ui::run_app(hInstance, parse_cli());
}
