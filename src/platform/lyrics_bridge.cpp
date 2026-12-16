#include "lyrics_bridge.hpp"

#include <shlobj.h>
#include <winhttp.h>

#include <algorithm>
#include <cstdio>
#include <filesystem>
#include <fstream>
#include <sstream>

namespace gogo::platform {
namespace {

std::string wide_to_utf8(const std::wstring& ws) {
    if (ws.empty()) return {};
    const int n = WideCharToMultiByte(CP_UTF8, 0, ws.c_str(), static_cast<int>(ws.size()), nullptr, 0, nullptr, nullptr);
    if (n <= 0) return {};
    std::string out(static_cast<size_t>(n), '\0');
    WideCharToMultiByte(CP_UTF8, 0, ws.c_str(), static_cast<int>(ws.size()), out.data(), n, nullptr, nullptr);
    return out;
}

std::wstring utf8_to_wide(const std::string& s) {
    if (s.empty()) return {};
    const int n = MultiByteToWideChar(CP_UTF8, 0, s.c_str(), static_cast<int>(s.size()), nullptr, 0);
    if (n <= 0) return {};
    std::wstring out(static_cast<size_t>(n), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.c_str(), static_cast<int>(s.size()), out.data(), n);
    return out;
}

std::wstring url_encode_wide(const std::wstring& ws) {
    const std::string utf8 = wide_to_utf8(ws);
    std::wstring out;
    out.reserve(utf8.size() * 2);
    for (unsigned char c : utf8) {
        if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
            c == '-' || c == '_' || c == '.' || c == '~') {
            out.push_back(static_cast<wchar_t>(c));
        } else if (c == ' ') {
            out += L"%20";
        } else {
            wchar_t hex[4]{};
            swprintf_s(hex, L"%%%02X", c);
            out += hex;
        }
    }
    return out;
}

std::wstring sanitize_filename(const std::wstring& s) {
    std::wstring out;
    out.reserve(s.size());
    for (wchar_t c : s) {
        if (c == L'\\' || c == L'/' || c == L':' || c == L'*' ||
            c == L'?' || c == L'"' || c == L'<' || c == L'>' || c == L'|') {
            out.push_back(L'_');
        } else {
            out.push_back(c);
        }
    }
    return out;
}

bool try_load_local_lrc(const std::wstring& artist, const std::wstring& title, std::vector<core::LyricLine>& out_lines) {
    out_lines.clear();
    if (title.empty()) return false;

    PWSTR music_dir = nullptr;
    if (FAILED(SHGetKnownFolderPath(FOLDERID_Music, 0, nullptr, &music_dir)) || !music_dir) {
        return false;
    }
    std::filesystem::path base(music_dir);
    CoTaskMemFree(music_dir);

    const std::wstring safe_title = sanitize_filename(title);
    const std::wstring safe_artist = sanitize_filename(artist);

    std::vector<std::filesystem::path> candidates;
    if (!safe_artist.empty()) {
        candidates.push_back(base / (safe_artist + L" - " + safe_title + L".lrc"));
        candidates.push_back(base / L"Lyrics" / (safe_artist + L" - " + safe_title + L".lrc"));
    }
    candidates.push_back(base / (safe_title + L".lrc"));
    candidates.push_back(base / L"Lyrics" / (safe_title + L".lrc"));

    for (const auto& p : candidates) {
        std::error_code ec;
        if (!std::filesystem::exists(p, ec)) continue;
        const auto sz = std::filesystem::file_size(p, ec);
        if (ec || sz == 0 || sz > 512 * 1024) continue;
        std::ifstream f(p, std::ios::binary);
        if (!f) continue;
        std::ostringstream ss;
        ss << f.rdbuf();
        out_lines = core::parse_lrc_text(utf8_to_wide(ss.str()));
        if (!out_lines.empty()) {
            return true;
        }
    }
    return false;
}

std::optional<std::string> extract_json_string_field(const std::string& json, const std::string& key) {
    const std::string needle = "\"" + key + "\"";
    size_t search_from = 0;
    while (true) {
        const size_t p = json.find(needle, search_from);
        if (p == std::string::npos) return std::nullopt;
        const size_t colon = json.find(':', p + needle.size());
        if (colon == std::string::npos) return std::nullopt;
        size_t i = colon + 1;
        while (i < json.size() && (json[i] == ' ' || json[i] == '\t' || json[i] == '\r' || json[i] == '\n')) ++i;
        if (i + 4 <= json.size() && json.compare(i, 4, "null") == 0) {
            search_from = i + 4;
            continue;
        }
        if (i >= json.size() || json[i] != '"') {
            search_from = i;
            continue;
        }
        ++i;
        std::string out;
        while (i < json.size()) {
            const char c = json[i++];
            if (c == '"') {
                if (!out.empty()) return out;
                search_from = i;
                break;
            }
            if (c == '\\' && i < json.size()) {
                const char esc = json[i++];
                switch (esc) {
                    case '"': out.push_back('"'); break;
                    case '\\': out.push_back('\\'); break;
                    case '/': out.push_back('/'); break;
                    case 'n': out.push_back('\n'); break;
                    case 'r': out.push_back('\r'); break;
                    case 't': out.push_back('\t'); break;
                    case 'u': {
                        if (i + 4 <= json.size()) {
                            unsigned int cp = 0;
                            bool ok_hex = true;
                            for (int h = 0; h < 4; ++h) {
                                const char hc = json[i + h];
                                cp <<= 4;
                                if (hc >= '0' && hc <= '9') cp |= static_cast<unsigned int>(hc - '0');
                                else if (hc >= 'a' && hc <= 'f') cp |= static_cast<unsigned int>(hc - 'a' + 10);
                                else if (hc >= 'A' && hc <= 'F') cp |= static_cast<unsigned int>(hc - 'A' + 10);
                                else { ok_hex = false; break; }
                            }
                            if (ok_hex) {
                                i += 4;
                                if (cp < 0x80) {
                                    out.push_back(static_cast<char>(cp));
                                } else if (cp < 0x800) {
                                    out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
                                    out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
                                } else {
                                    out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
                                    out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
                                    out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
                                }
                                break;
                            }
                        }
                        out.push_back('u');
                        break;
                    }
                    default: out.push_back(esc); break;
                }
            } else {
                out.push_back(c);
            }
        }
    }
}

bool winhttp_get_utf8(const std::wstring& path_and_query, std::string& out_body) {
    out_body.clear();
    HINTERNET session = WinHttpOpen(
        L"GogoIsland/0.0.2",
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_NO_PROXY_NAME,
        WINHTTP_NO_PROXY_BYPASS,
        0);
    if (!session) return false;
    WinHttpSetTimeouts(session, 4000, 4000, 4000, 4000);

    HINTERNET conn = WinHttpConnect(session, L"lrclib.net", INTERNET_DEFAULT_HTTPS_PORT, 0);
    if (!conn) {
        WinHttpCloseHandle(session);
        return false;
    }

    HINTERNET req = WinHttpOpenRequest(
        conn, L"GET", path_and_query.c_str(), nullptr,
        WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE);
    if (!req) {
        WinHttpCloseHandle(conn);
        WinHttpCloseHandle(session);
        return false;
    }

    bool ok = false;
    if (WinHttpSendRequest(req, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) &&
        WinHttpReceiveResponse(req, nullptr)) {
        DWORD status = 0;
        DWORD status_sz = sizeof(status);
        WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            WINHTTP_HEADER_NAME_BY_INDEX, &status, &status_sz, WINHTTP_NO_HEADER_INDEX);
        if (status >= 200 && status < 300) {
            constexpr size_t kMaxBytes = 512 * 1024;
            DWORD avail = 0;
            while (WinHttpQueryDataAvailable(req, &avail) && avail > 0 && out_body.size() < kMaxBytes) {
                const size_t chunk = std::min<size_t>(avail, kMaxBytes - out_body.size());
                const size_t prev = out_body.size();
                out_body.resize(prev + chunk);
                DWORD read_bytes = 0;
                if (!WinHttpReadData(req, out_body.data() + prev, static_cast<DWORD>(chunk), &read_bytes) || read_bytes == 0) {
                    out_body.resize(prev);
                    break;
                }
                out_body.resize(prev + read_bytes);
            }
            ok = !out_body.empty();
        }
    }

    WinHttpCloseHandle(req);
    WinHttpCloseHandle(conn);
    WinHttpCloseHandle(session);
    return ok;
}

} // namespace

LyricsBridge::LyricsBridge(HWND hwnd, UINT notify_msg)
    : hwnd_(hwnd), notify_msg_(notify_msg) {
    worker_ = std::thread([this]() { worker_loop(); });
}

LyricsBridge::~LyricsBridge() {
    {
        std::lock_guard<std::mutex> lk(mu_);
        stopping_ = true;
        pending_.reset();
    }
    cv_.notify_all();
    if (worker_.joinable()) {
        worker_.join();
    }
}

void LyricsBridge::request_lyrics(const core::MediaTrack& track) {
    if (track.simulated || track.title.empty()) {
        return;
    }
    const std::wstring key = track.session_id + L"|" + track.title + L"|" + track.artist;
    const uint64_t g = ++generation_;
    {
        std::lock_guard<std::mutex> lk(mu_);
        if (stopping_) return;
        pending_ = Request{key, track.title, track.artist, track.duration_sec, g};
    }
    cv_.notify_one();
}

core::LyricsState LyricsBridge::latest_result() const {
    std::lock_guard<std::mutex> lk(mu_);
    return latest_;
}

void LyricsBridge::worker_loop() {
    (void)CoInitializeEx(nullptr, COINIT_MULTITHREADED);

    while (true) {
        Request req{};
        {
            std::unique_lock<std::mutex> lk(mu_);
            cv_.wait(lk, [&]() { return stopping_ || pending_.has_value(); });
            if (stopping_) break;
            req = std::move(*pending_);
            pending_.reset();
        }

        if (req.gen != generation_.load()) {
            continue;
        }

        // 1. Bounded RAM LRU cache check
        std::optional<core::LyricsState> cached_hit;
        {
            std::lock_guard<std::mutex> lk(mu_);
            for (size_t i = 0; i < lru_cache_.size(); ++i) {
                if (lru_cache_[i].track_key == req.track_key) {
                    cached_hit = lru_cache_[i];
                    lru_cache_.erase(lru_cache_.begin() + static_cast<ptrdiff_t>(i));
                    lru_cache_.push_back(*cached_hit);
                    break;
                }
            }
        }
        if (cached_hit.has_value()) {
            {
                std::lock_guard<std::mutex> lk(mu_);
                latest_ = *cached_hit;
            }
            if (req.gen == generation_.load() && hwnd_ && IsWindow(hwnd_)) {
                PostMessageW(hwnd_, notify_msg_, 0, 0);
            }
            continue;
        }

        core::LyricsState res{};
        res.track_key = req.track_key;
        res.status = core::LyricsStatus::NotFound;

        // 2. Local offline .lrc check in user's Music directory
        if (try_load_local_lrc(req.artist, req.title, res.lines)) {
            res.status = core::LyricsStatus::Synced;
        } else {
            // 3. Opt-in online lookup via lrclib.net (only runs when Lyrics toggle is ON)
            std::wstring query = L"/api/get?track_name=" + url_encode_wide(req.title);
            if (!req.artist.empty()) {
                query += L"&artist_name=" + url_encode_wide(req.artist);
            }
            if (req.duration_sec > 0) {
                query += L"&duration=" + std::to_wstring(req.duration_sec);
            }

            std::string body;
            bool fetched = winhttp_get_utf8(query, body);
            if (!fetched && req.gen == generation_.load()) {
                const std::wstring sq = L"/api/search?q=" +
                    url_encode_wide(req.artist.empty() ? req.title : (req.artist + L" " + req.title));
                fetched = winhttp_get_utf8(sq, body);
            }

            if (fetched) {
                if (auto synced = extract_json_string_field(body, "syncedLyrics")) {
                    res.lines = core::parse_lrc_text(utf8_to_wide(*synced));
                    if (!res.lines.empty()) {
                        res.status = core::LyricsStatus::Synced;
                    }
                }
                if (res.status == core::LyricsStatus::NotFound) {
                    if (auto plain = extract_json_string_field(body, "plainLyrics")) {
                        std::wstring wp = utf8_to_wide(*plain);
                        size_t eol = wp.find(L'\n');
                        std::wstring first = (eol == std::wstring::npos) ? wp : wp.substr(0, eol);
                        if (!first.empty()) {
                            res.status = core::LyricsStatus::Unsynced;
                            res.lines.push_back(core::LyricLine{0, std::move(first)});
                        }
                    }
                }
            }
        }

        if (req.gen != generation_.load()) {
            continue;
        }

        {
            std::lock_guard<std::mutex> lk(mu_);
            if (lru_cache_.size() >= 8) {
                lru_cache_.erase(lru_cache_.begin());
            }
            lru_cache_.push_back(res);
            latest_ = std::move(res);
        }
        if (hwnd_ && IsWindow(hwnd_)) {
            PostMessageW(hwnd_, notify_msg_, 0, 0);
        }
    }

    CoUninitialize();
}

} // namespace gogo::platform
