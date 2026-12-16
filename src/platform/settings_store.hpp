#pragma once

#include "core/model.hpp"
#include <chrono>
#include <condition_variable>
#include <filesystem>
#include <mutex>
#include <optional>
#include <thread>

namespace gogo::platform {

std::filesystem::path default_settings_path();
core::AppConfig load_config_from_path(const std::filesystem::path& path, const core::AppConfig& fallback);
bool save_config_to_path(const std::filesystem::path& path, const core::AppConfig& cfg);

// Non-blocking debounced async settings persistence for the UI thread.
// Coalesces rapid consecutive edits onto a single background worker and flushes
// atomically before shutdown.
class AsyncSettingsWriter {
public:
    explicit AsyncSettingsWriter(
        std::filesystem::path path,
        std::chrono::milliseconds debounce = std::chrono::milliseconds(250));
    ~AsyncSettingsWriter();

    AsyncSettingsWriter(const AsyncSettingsWriter&) = delete;
    AsyncSettingsWriter& operator=(const AsyncSettingsWriter&) = delete;

    void request_save(const core::AppConfig& cfg);
    void flush_and_stop();

private:
    void worker_loop();

    std::filesystem::path path_;
    std::chrono::milliseconds debounce_;
    std::mutex mu_;
    std::condition_variable cv_;
    std::optional<core::AppConfig> pending_;
    std::chrono::steady_clock::time_point flush_at_{};
    bool stopping_ = false;
    bool stopped_ = false;
    std::thread worker_;
};

} // namespace gogo::platform
