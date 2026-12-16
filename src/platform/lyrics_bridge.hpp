#pragma once

#include "core/model.hpp"

#include <windows.h>
#include <atomic>
#include <condition_variable>
#include <filesystem>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include <vector>

namespace gogo::platform {

struct LyricsHttpResponse {
    bool ok = false;
    bool network_error = false;
    bool cancelled = false;
    std::string body;
};

class ILyricsTransport {
public:
    virtual ~ILyricsTransport() = default;
    virtual LyricsHttpResponse get(
        const std::wstring& path_and_query,
        const std::atomic<bool>& cancel_flag) = 0;
    virtual void abort() = 0;
};

class LyricsBridge {
public:
    LyricsBridge(
        HWND hwnd,
        UINT notify_msg,
        std::shared_ptr<ILyricsTransport> transport = nullptr,
        std::filesystem::path local_music_dir = {});
    ~LyricsBridge();

    LyricsBridge(const LyricsBridge&) = delete;
    LyricsBridge& operator=(const LyricsBridge&) = delete;

    // Coalesces latest requested track onto a single worker thread.
    void request_lyrics(const core::MediaTrack& track, bool allow_online);
    void cancel_all(bool clear_online_cache = false);
    core::LyricsState latest_result() const;

private:
    struct Request {
        std::wstring track_key;
        std::wstring title;
        std::wstring artist;
        uint32_t duration_sec = 0;
        bool allow_online = false;
        uint64_t gen = 0;
        std::shared_ptr<std::atomic<bool>> cancel_flag;
    };

    void worker_loop();

    HWND hwnd_ = nullptr;
    UINT notify_msg_ = 0;
    std::shared_ptr<ILyricsTransport> transport_;
    std::filesystem::path local_music_dir_;

    mutable std::mutex mu_;
    std::condition_variable cv_;
    bool stopping_ = false;
    std::optional<Request> pending_;
    std::shared_ptr<std::atomic<bool>> active_cancel_flag_;
    std::atomic<uint64_t> generation_{0};
    std::atomic<bool> online_allowed_{false};

    core::LyricsState latest_{};
    std::vector<core::LyricsState> lru_cache_;

    std::thread worker_;
};

} // namespace gogo::platform
