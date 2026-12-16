#pragma once

#include "core/model.hpp"

#include <windows.h>
#include <atomic>
#include <condition_variable>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>

namespace gogo::platform {

class LyricsBridge {
public:
    LyricsBridge(HWND hwnd, UINT notify_msg);
    ~LyricsBridge();

    LyricsBridge(const LyricsBridge&) = delete;
    LyricsBridge& operator=(const LyricsBridge&) = delete;

    // Coalesces latest requested track onto a single worker thread.
    void request_lyrics(const core::MediaTrack& track);
    core::LyricsState latest_result() const;

private:
    struct Request {
        std::wstring track_key;
        std::wstring title;
        std::wstring artist;
        uint32_t duration_sec = 0;
        uint64_t gen = 0;
    };

    void worker_loop();

    HWND hwnd_ = nullptr;
    UINT notify_msg_ = 0;

    mutable std::mutex mu_;
    std::condition_variable cv_;
    bool stopping_ = false;
    std::optional<Request> pending_;
    std::atomic<uint64_t> generation_{0};

    core::LyricsState latest_{};
    std::vector<core::LyricsState> lru_cache_;

    std::thread worker_;
};

} // namespace gogo::platform
