#pragma once

#include "core/model.hpp"

#include <windows.h>
#include <atomic>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>

namespace gogo::platform {

struct GsmtcSnapshot {
    std::optional<core::MediaTrack> media;
    std::vector<core::MediaSessionInfo> sessions;
};

class GsmtcBridge {
public:
    GsmtcBridge(HWND hwnd, UINT notify_msg);
    ~GsmtcBridge();

    GsmtcBridge(const GsmtcBridge&) = delete;
    GsmtcBridge& operator=(const GsmtcBridge&) = delete;

    void set_preferred_session(const std::optional<std::wstring>& session_id);
    void request_refresh(bool props_dirty = true);
    void send_play_pause(const std::wstring& session_id);
    void send_next(const std::wstring& session_id);
    void send_prev(const std::wstring& session_id);
    void send_seek_sec(const std::wstring& session_id, uint32_t sec);

    GsmtcSnapshot latest_snapshot() const;

private:
    void worker_loop();
    void enqueue(std::function<void()> fn);

    HWND hwnd_ = nullptr;
    UINT notify_msg_ = 0;

    mutable std::mutex mu_;
    std::condition_variable cv_;
    std::deque<std::function<void()>> queue_;
    bool stopping_ = false;
    std::atomic<bool> need_refresh_{false};
    std::atomic<bool> props_dirty_{true};
    std::optional<std::wstring> preferred_session_id_;
    GsmtcSnapshot snapshot_{};
    std::atomic<uint64_t> generation_{0};

    struct Impl;
    std::unique_ptr<Impl> impl_;
    std::thread worker_;
};

} // namespace gogo::platform
