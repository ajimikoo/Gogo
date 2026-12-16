#include "gsmtc_bridge.hpp"

#include "core/color.hpp"
#include "platform/perf_metrics.hpp"

#include <wincodec.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Media.Control.h>
#include <winrt/Windows.Storage.Streams.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>
#include <unordered_map>
#include <vector>

namespace gogo::platform {

using namespace winrt::Windows::Foundation;
using namespace winrt::Windows::Media::Control;
using namespace winrt::Windows::Storage::Streams;

namespace {

std::wstring friendly_app_name(const std::wstring& aumid) {
    if (aumid.empty()) return L"Media";
    std::wstring s = aumid;
    const size_t bang = s.rfind(L'!');
    if (bang != std::wstring::npos && bang + 1 < s.size()) {
        s = s.substr(bang + 1);
    }
    const size_t slash = s.find_last_of(L"\\/");
    if (slash != std::wstring::npos && slash + 1 < s.size()) {
        s = s.substr(slash + 1);
    }
    const size_t dot_exe = s.rfind(L".exe");
    if (dot_exe != std::wstring::npos && dot_exe + 4 == s.size()) {
        s.resize(dot_exe);
    }
    const size_t dot = s.rfind(L'.');
    if (dot != std::wstring::npos && dot + 1 < s.size()) {
        const std::wstring tail = s.substr(dot + 1);
        if (tail.size() >= 3) s = tail;
    }
    if (!s.empty()) {
        s[0] = static_cast<wchar_t>(towupper(s[0]));
    }
    return s;
}

uint64_t fnv1a_64(const uint8_t* data, size_t len) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; ++i) {
        h ^= static_cast<uint64_t>(data[i]);
        h *= 1099511628211ULL;
    }
    return h;
}

bool read_thumbnail_bytes(
    const IRandomAccessStreamReference& thumb_ref,
    std::vector<uint8_t>& out_bytes,
    uint64_t& out_hash) {
    out_bytes.clear();
    out_hash = 0;
    if (!thumb_ref) return false;

    try {
        auto stream = thumb_ref.OpenReadAsync().get();
        if (!stream) return false;
        try { stream.Seek(0); } catch (...) {}
        constexpr uint64_t kMaxBytes = 6ULL * 1024ULL * 1024ULL;
        const uint64_t raw_size = stream.Size();
        if (raw_size > kMaxBytes) return false;

        const uint32_t chunk_sz = (raw_size > 0)
            ? static_cast<uint32_t>(std::min<uint64_t>(raw_size, 262144ULL))
            : 65536u;
        Buffer buf(chunk_sz);
        while (out_bytes.size() < kMaxBytes) {
            buf.Length(0);
            auto read_res = stream.ReadAsync(buf, chunk_sz, InputStreamOptions::ReadAhead).get();
            const uint32_t got = read_res ? read_res.Length() : 0u;
            if (got == 0) break;
            const size_t prev = out_bytes.size();
            out_bytes.resize(prev + got);
            std::memcpy(out_bytes.data() + prev, read_res.data(), got);
            if (raw_size > 0 && out_bytes.size() >= raw_size) break;
        }
        if (out_bytes.empty()) return false;
        out_hash = fnv1a_64(out_bytes.data(), out_bytes.size());
        return true;
    } catch (...) {
        out_bytes.clear();
        out_hash = 0;
        return false;
    }
}

bool decode_thumbnail_bytes(
    const std::vector<uint8_t>& raw_bytes,
    int& out_w,
    int& out_h,
    std::vector<uint8_t>& out_bgra) {
    out_w = 0;
    out_h = 0;
    out_bgra.clear();
    if (raw_bytes.empty() || raw_bytes.size() > (6ULL * 1024ULL * 1024ULL)) return false;

    try {
        winrt::com_ptr<IWICImagingFactory> wic;
        if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(wic.put())))) {
            return false;
        }
        winrt::com_ptr<IWICStream> wic_stream;
        if (FAILED(wic->CreateStream(wic_stream.put())) ||
            FAILED(wic_stream->InitializeFromMemory(
                const_cast<BYTE*>(raw_bytes.data()), static_cast<DWORD>(raw_bytes.size())))) {
            return false;
        }
        winrt::com_ptr<IWICBitmapDecoder> decoder;
        if (FAILED(wic->CreateDecoderFromStream(wic_stream.get(), nullptr, WICDecodeMetadataCacheOnLoad, decoder.put()))) {
            return false;
        }
        winrt::com_ptr<IWICBitmapFrameDecode> frame;
        if (FAILED(decoder->GetFrame(0, frame.put()))) {
            return false;
        }
        UINT src_w = 0, src_h = 0;
        if (FAILED(frame->GetSize(&src_w, &src_h)) || src_w == 0 || src_h == 0) {
            return false;
        }

        constexpr UINT kTargetPx = 96;
        winrt::com_ptr<IWICBitmapSource> src = frame;
        if (src_w > kTargetPx || src_h > kTargetPx) {
            const UINT side = std::min(src_w, src_h);
            const double scale = static_cast<double>(kTargetPx) / static_cast<double>(side);
            const UINT dst_w = std::max(1u, static_cast<UINT>(std::lround(src_w * scale)));
            const UINT dst_h = std::max(1u, static_cast<UINT>(std::lround(src_h * scale)));
            winrt::com_ptr<IWICBitmapScaler> scaler;
            if (SUCCEEDED(wic->CreateBitmapScaler(scaler.put())) &&
                SUCCEEDED(scaler->Initialize(frame.get(), dst_w, dst_h, WICBitmapInterpolationModeFant))) {
                src = scaler;
                src_w = dst_w;
                src_h = dst_h;
            }
        }

        winrt::com_ptr<IWICFormatConverter> conv;
        if (FAILED(wic->CreateFormatConverter(conv.put())) ||
            FAILED(conv->Initialize(src.get(), GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, nullptr, 0.0, WICBitmapPaletteTypeCustom))) {
            return false;
        }

        const UINT stride = src_w * 4;
        std::vector<uint8_t> pixels(static_cast<size_t>(stride) * src_h);
        if (FAILED(conv->CopyPixels(nullptr, stride, static_cast<UINT>(pixels.size()), pixels.data()))) {
            return false;
        }

        out_w = static_cast<int>(src_w);
        out_h = static_cast<int>(src_h);
        out_bgra = std::move(pixels);
        return true;
    } catch (...) {
        return false;
    }
}

} // namespace

struct GsmtcBridge::Impl {
    GlobalSystemMediaTransportControlsSessionManager manager{nullptr};
    winrt::event_token sessions_changed_tok{};
    winrt::event_token current_changed_tok{};

    GlobalSystemMediaTransportControlsSession active_session{nullptr};
    std::wstring active_session_id;
    winrt::event_token props_tok{};
    winrt::event_token playback_tok{};
    winrt::event_token timeline_tok{};

    std::wstring cached_key;
    int cached_w = 0;
    int cached_h = 0;
    std::vector<uint8_t> cached_bgra;
    uint64_t cached_thumb_hash = 0;
    uint64_t prev_track_thumb_hash = 0;
    int lazy_thumb_retries_left = 0;
    core::Rgb cached_accent = core::FALLBACK_ACCENT;

    struct CoverCacheEntry {
        uint64_t thumb_hash = 0;
        int w = 0;
        int h = 0;
        std::vector<uint8_t> bgra;
        core::Rgb accent{};
    };
    std::vector<CoverCacheEntry> cover_lru; // Bounded <= 3 small RAM covers (GI-02 / Technical Design)

    bool lookup_or_decode(const std::vector<uint8_t>& raw_bytes, uint64_t raw_hash) {
        for (size_t i = 0; i < cover_lru.size(); ++i) {
            if (cover_lru[i].thumb_hash == raw_hash) {
                CoverCacheEntry hit = cover_lru[i];
                cover_lru.erase(cover_lru.begin() + static_cast<ptrdiff_t>(i));
                cover_lru.push_back(hit);
                cached_w = hit.w;
                cached_h = hit.h;
                cached_bgra = hit.bgra;
                cached_thumb_hash = raw_hash;
                cached_accent = hit.accent;
                return true;
            }
        }
        int dw = 0, dh = 0;
        std::vector<uint8_t> bgra;
        if (!decode_thumbnail_bytes(raw_bytes, dw, dh, bgra)) {
            return false;
        }
        const core::Rgb acc = core::extract_adaptive_accent(bgra);
        if (cover_lru.size() >= 3) {
            cover_lru.erase(cover_lru.begin());
        }
        cover_lru.push_back(CoverCacheEntry{raw_hash, dw, dh, bgra, acc});
        cached_w = dw;
        cached_h = dh;
        cached_bgra = std::move(bgra);
        cached_thumb_hash = raw_hash;
        cached_accent = acc;
        return true;
    }

    struct SessionEntry {
        std::wstring id;
        std::wstring aumid;
        GlobalSystemMediaTransportControlsSession session{nullptr};
    };
    std::vector<SessionEntry> session_entries;
    std::unordered_map<std::wstring, int> aumid_seq_;

    void unhook_active_session() {
        if (active_session) {
            try { active_session.MediaPropertiesChanged(props_tok); } catch (...) {}
            try { active_session.PlaybackInfoChanged(playback_tok); } catch (...) {}
            try { active_session.TimelinePropertiesChanged(timeline_tok); } catch (...) {}
            active_session = nullptr;
            active_session_id.clear();
        }
    }

    void unhook_manager() {
        unhook_active_session();
        if (manager) {
            try { manager.SessionsChanged(sessions_changed_tok); } catch (...) {}
            try { manager.CurrentSessionChanged(current_changed_tok); } catch (...) {}
            manager = nullptr;
        }
    }
};

GsmtcBridge::GsmtcBridge(HWND hwnd, UINT notify_msg)
    : hwnd_(hwnd), notify_msg_(notify_msg), impl_(std::make_unique<Impl>()) {
    worker_ = std::thread([this]() { worker_loop(); });
}

GsmtcBridge::~GsmtcBridge() {
    {
        std::lock_guard<std::mutex> lk(mu_);
        stopping_ = true;
        queue_.clear();
    }
    cv_.notify_all();
    if (worker_.joinable()) {
        worker_.join();
    }
}

void GsmtcBridge::enqueue(std::function<void()> fn) {
    {
        std::lock_guard<std::mutex> lk(mu_);
        if (stopping_) return;
        queue_.push_back(std::move(fn));
    }
    cv_.notify_one();
}

void GsmtcBridge::set_preferred_session(const std::optional<std::wstring>& session_id) {
    {
        std::lock_guard<std::mutex> lk(mu_);
        preferred_session_id_ = session_id;
    }
    props_dirty_.store(true);
    need_refresh_.store(true);
    cv_.notify_one();
}

void GsmtcBridge::request_refresh(bool props_dirty) {
    if (props_dirty) {
        props_dirty_.store(true);
    }
    need_refresh_.store(true);
    cv_.notify_one();
}

void GsmtcBridge::send_play_pause(const std::wstring& session_id) {
    enqueue([this, session_id]() {
        for (const auto& e : impl_->session_entries) {
            if (e.id == session_id && e.session) {
                try { e.session.TryTogglePlayPauseAsync().get(); } catch (...) {}
                need_refresh_.store(true);
                break;
            }
        }
    });
}

void GsmtcBridge::send_next(const std::wstring& session_id) {
    enqueue([this, session_id]() {
        for (const auto& e : impl_->session_entries) {
            if (e.id == session_id && e.session) {
                try { e.session.TrySkipNextAsync().get(); } catch (...) {}
                props_dirty_.store(true);
                need_refresh_.store(true);
                break;
            }
        }
    });
}

void GsmtcBridge::send_prev(const std::wstring& session_id) {
    enqueue([this, session_id]() {
        for (const auto& e : impl_->session_entries) {
            if (e.id == session_id && e.session) {
                try { e.session.TrySkipPreviousAsync().get(); } catch (...) {}
                props_dirty_.store(true);
                need_refresh_.store(true);
                break;
            }
        }
    });
}

void GsmtcBridge::send_seek_sec(const std::wstring& session_id, uint32_t sec) {
    enqueue([this, session_id, sec]() {
        for (const auto& e : impl_->session_entries) {
            if (e.id == session_id && e.session) {
                try {
                    const auto tl = e.session.GetTimelineProperties();
                    const int64_t start_ticks = tl.StartTime().count();
                    const int64_t target_ticks = start_ticks + static_cast<int64_t>(sec) * 10'000'000LL;
                    e.session.TryChangePlaybackPositionAsync(target_ticks).get();
                } catch (...) {}
                need_refresh_.store(true);
                break;
            }
        }
    });
}

GsmtcSnapshot GsmtcBridge::latest_snapshot() const {
    std::lock_guard<std::mutex> lk(mu_);
    return snapshot_;
}

void GsmtcBridge::worker_loop() {
    winrt::init_apartment(winrt::apartment_type::multi_threaded);

    auto schedule_refresh = [this](bool dirty_props) {
        if (dirty_props) {
            props_dirty_.store(true);
        }
        need_refresh_.store(true);
        cv_.notify_one();
    };

    auto rebind_active = [this, &schedule_refresh](const std::wstring& new_id, GlobalSystemMediaTransportControlsSession new_sess) {
        if (impl_->active_session_id == new_id && impl_->active_session == new_sess) return;
        impl_->unhook_active_session();
        impl_->active_session = new_sess;
        impl_->active_session_id = new_id;
        props_dirty_.store(true);
        if (new_sess) {
            impl_->props_tok = new_sess.MediaPropertiesChanged([schedule_refresh](auto&&, auto&&) { schedule_refresh(true); });
            impl_->playback_tok = new_sess.PlaybackInfoChanged([schedule_refresh](auto&&, auto&&) { schedule_refresh(false); });
            impl_->timeline_tok = new_sess.TimelinePropertiesChanged([schedule_refresh](auto&&, auto&&) { schedule_refresh(false); });
        }
    };

    auto refresh = [this, &rebind_active]() {
        const uint64_t gen = ++generation_;
        if (!impl_->manager) return;

        try {
            auto sessions_view = impl_->manager.GetSessions();
            const auto prev_entries = std::move(impl_->session_entries);
            impl_->session_entries.clear();
            std::vector<core::MediaSessionInfo> info_list;

            auto uid_in_use = [&](const std::wstring& candidate) {
                for (const auto& e : impl_->session_entries) {
                    if (e.id == candidate) return true;
                }
                return false;
            };

            const uint32_t count = sessions_view.Size();
            for (uint32_t i = 0; i < count; ++i) {
                auto s = sessions_view.GetAt(i);
                std::wstring aumid{s.SourceAppUserModelId()};
                auto pb = s.GetPlaybackInfo();
                const auto status = pb.PlaybackStatus();
                if (status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed) {
                    continue;
                }
                const auto ctrls = pb.Controls();
                const bool controllable = ctrls.IsPlayPauseToggleEnabled() ||
                    ctrls.IsPlayEnabled() || ctrls.IsPauseEnabled() ||
                    ctrls.IsNextEnabled() || ctrls.IsPreviousEnabled() ||
                    ctrls.IsPlaybackPositionEnabled();
                if (!controllable) {
                    continue;
                }

                // Preserve stable session ID across refreshes for the same COM session object
                // so closing session #1 from the same app does not rename session #2.
                std::wstring uid;
                for (const auto& prev : prev_entries) {
                    if (prev.session == s && prev.aumid == aumid && !uid_in_use(prev.id)) {
                        uid = prev.id;
                        break;
                    }
                }
                if (uid.empty()) {
                    int& seq = impl_->aumid_seq_[aumid];
                    do {
                        ++seq;
                        uid = (seq == 1) ? aumid : (aumid + L"#" + std::to_wstring(seq));
                    } while (uid_in_use(uid));
                }

                impl_->session_entries.push_back(Impl::SessionEntry{uid, aumid, s});

                core::MediaSessionInfo mi{};
                mi.id = uid;
                mi.app_name = friendly_app_name(aumid);
                mi.playing = (status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
                mi.controllable = controllable;
                info_list.push_back(std::move(mi));
            }

            std::optional<std::wstring> pref;
            {
                std::lock_guard<std::mutex> lk(mu_);
                pref = preferred_session_id_;
            }

            GlobalSystemMediaTransportControlsSession chosen{nullptr};
            std::wstring chosen_id;

            if (pref.has_value()) {
                for (const auto& e : impl_->session_entries) {
                    if (e.id == *pref) {
                        chosen = e.session;
                        chosen_id = e.id;
                        break;
                    }
                }
            }

            if (!chosen && pref.has_value()) {
                // Preferred session disappeared: clear stale preferred_session_id_ and cached artwork
                std::lock_guard<std::mutex> lk(mu_);
                if (preferred_session_id_ == pref) {
                    preferred_session_id_.reset();
                }
            }

            if (!chosen) {
                try {
                    auto sys_cur = impl_->manager.GetCurrentSession();
                    if (sys_cur) {
                        for (const auto& e : impl_->session_entries) {
                            if (e.session == sys_cur) {
                                chosen = e.session;
                                chosen_id = e.id;
                                break;
                            }
                        }
                    }
                } catch (...) {}
            }

            if (!chosen && !impl_->session_entries.empty()) {
                chosen = impl_->session_entries[0].session;
                chosen_id = impl_->session_entries[0].id;
            }

            if (!chosen) {
                rebind_active(L"", nullptr);
                impl_->cached_key.clear();
                impl_->cached_w = 0;
                impl_->cached_h = 0;
                impl_->cached_bgra.clear();
                impl_->cached_thumb_hash = 0;
                impl_->prev_track_thumb_hash = 0;
                impl_->lazy_thumb_retries_left = 0;
                impl_->cached_accent = core::FALLBACK_ACCENT;
                {
                    std::lock_guard<std::mutex> lk(mu_);
                    snapshot_.media.reset();
                    snapshot_.sessions = std::move(info_list);
                }
                if (hwnd_ && IsWindow(hwnd_)) {
                    PostMessageW(hwnd_, notify_msg_, static_cast<WPARAM>(gen), 0);
                }
                return;
            }

            rebind_active(chosen_id, chosen);

            auto props = chosen.TryGetMediaPropertiesAsync().get();
            auto pb = chosen.GetPlaybackInfo();
            auto tl = chosen.GetTimelineProperties();

            core::MediaTrack track{};
            track.simulated = false;
            track.session_id = chosen_id;
            track.source_app = friendly_app_name(std::wstring{chosen.SourceAppUserModelId()});
            track.title = props ? std::wstring{props.Title()} : L"";
            track.artist = props ? std::wstring{props.Artist()} : L"";
            if (track.title.empty()) track.title = track.source_app;

            const auto status = pb.PlaybackStatus();
            track.playing = (status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);

            const auto ctrls = pb.Controls();
            track.can_play_pause = ctrls.IsPlayPauseToggleEnabled() || ctrls.IsPauseEnabled() || ctrls.IsPlayEnabled();
            track.can_next = ctrls.IsNextEnabled();
            track.can_prev = ctrls.IsPreviousEnabled();

            const int64_t start_t = tl.StartTime().count();
            const int64_t end_t = tl.EndTime().count();
            const int64_t pos_t = tl.Position().count();
            const int64_t dur_sec = (end_t > start_t) ? ((end_t - start_t) / 10'000'000LL) : 0LL;
            int64_t pos_sec = (pos_t > start_t) ? ((pos_t - start_t) / 10'000'000LL) : 0LL;
            if (track.playing && dur_sec > 0) {
                const int64_t last_upd_100ns = tl.LastUpdatedTime().time_since_epoch().count();
                FILETIME ft{};
                GetSystemTimeAsFileTime(&ft);
                ULARGE_INTEGER u{};
                u.LowPart = ft.dwLowDateTime;
                u.HighPart = ft.dwHighDateTime;
                const int64_t now_100ns = static_cast<int64_t>(u.QuadPart);
                if (last_upd_100ns > 0 && now_100ns > last_upd_100ns) {
                    const int64_t age_sec = (now_100ns - last_upd_100ns) / 10'000'000LL;
                    if (age_sec >= 0 && age_sec <= dur_sec) {
                        pos_sec += age_sec;
                    }
                }
            }
            track.duration_sec = (dur_sec > 0) ? static_cast<uint32_t>(std::min<int64_t>(dur_sec, 86400)) : 0u;
            track.position_sec = (dur_sec > 0)
                ? static_cast<uint32_t>(std::clamp<int64_t>(pos_sec, 0, dur_sec))
                : 0u;
            track.anchor_position_sec = track.position_sec;
            track.anchor_mono_ms = monotonic_steady_ms();
            track.can_seek = ctrls.IsPlaybackPositionEnabled() && (track.duration_sec > 0);

            const bool dirty_props = props_dirty_.exchange(false);
            const std::wstring cache_key = core::make_track_key(chosen_id, track.title, track.artist);
            const bool track_key_changed = (cache_key != impl_->cached_key);
            if (track_key_changed) {
                if (!impl_->cached_key.empty() && impl_->cached_thumb_hash != 0) {
                    impl_->prev_track_thumb_hash = impl_->cached_thumb_hash;
                }
                impl_->cached_key = cache_key;
                impl_->lazy_thumb_retries_left = 2;
            }

            if (track_key_changed || dirty_props || impl_->cached_bgra.empty()) {
                std::vector<uint8_t> raw_bytes;
                uint64_t raw_hash = 0;
                const bool got_raw = (props && props.Thumbnail()) &&
                    read_thumbnail_bytes(props.Thumbnail(), raw_bytes, raw_hash);

                if (got_raw) {
                    if (raw_hash != impl_->cached_thumb_hash || impl_->cached_bgra.empty()) {
                        impl_->lookup_or_decode(raw_bytes, raw_hash);
                    }
                    if (raw_hash != impl_->prev_track_thumb_hash) {
                        impl_->lazy_thumb_retries_left = 0;
                    }
                } else if (track_key_changed) {
                    impl_->cached_w = 0;
                    impl_->cached_h = 0;
                    impl_->cached_bgra.clear();
                    impl_->cached_thumb_hash = 0;
                    impl_->cached_accent = core::FALLBACK_ACCENT;
                }
            }
            track.cover_w = impl_->cached_w;
            track.cover_h = impl_->cached_h;
            track.cover_bgra = impl_->cached_bgra;
            track.cover_hash = impl_->cached_thumb_hash;
            track.accent = impl_->cached_accent;
            track.cover_seed = static_cast<uint32_t>(std::hash<std::wstring>{}(cache_key) & 0xFFFFu);

            if (gen != generation_.load()) {
                return;
            }

            {
                std::lock_guard<std::mutex> lk(mu_);
                snapshot_.media = std::move(track);
                snapshot_.sessions = std::move(info_list);
            }
            if (hwnd_ && IsWindow(hwnd_)) {
                PostMessageW(hwnd_, notify_msg_, static_cast<WPARAM>(gen), 0);
            }
        } catch (...) {
            // Leave tray and app intact if a player disappears mid-read
        }
    };

    try {
        impl_->manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().get();
    } catch (...) {
        impl_->manager = nullptr;
    }

    if (impl_->manager) {
        impl_->sessions_changed_tok = impl_->manager.SessionsChanged([schedule_refresh](auto&&, auto&&) { schedule_refresh(true); });
        impl_->current_changed_tok = impl_->manager.CurrentSessionChanged([schedule_refresh](auto&&, auto&&) { schedule_refresh(true); });
        props_dirty_.store(true);
        need_refresh_.store(true);
    }

    while (true) {
        std::function<void()> task;
        bool do_refresh = false;
        {
            std::unique_lock<std::mutex> lk(mu_);
            auto wake_pred = [&]() { return stopping_ || !queue_.empty() || need_refresh_.load(); };
            if (impl_->lazy_thumb_retries_left > 0) {
                const bool woken = cv_.wait_for(lk, std::chrono::milliseconds(300), wake_pred);
                if (!woken && !stopping_) {
                    --impl_->lazy_thumb_retries_left;
                    props_dirty_.store(true);
                    need_refresh_.store(true);
                }
            } else {
                cv_.wait(lk, wake_pred);
            }
            if (stopping_) break;
            if (!queue_.empty()) {
                task = std::move(queue_.front());
                queue_.pop_front();
            }
            if (need_refresh_.exchange(false)) {
                do_refresh = true;
            }
        }
        if (task) {
            task();
        }
        if (do_refresh || need_refresh_.exchange(false)) {
            refresh();
        }
    }

    impl_->unhook_manager();
    winrt::uninit_apartment();
}

} // namespace gogo::platform
