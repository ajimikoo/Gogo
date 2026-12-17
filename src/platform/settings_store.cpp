#include "settings_store.hpp"

#include <shlobj.h>
#include <windows.h>

#include <cctype>
#include <fstream>
#include <sstream>
#include <string>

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

std::string json_escape(const std::string& s) {
    std::string out;
    out.reserve(s.size() + 8);
    for (char c : s) {
        switch (c) {
            case '"': out += "\\\""; break;
            case '\\': out += "\\\\"; break;
            case '\n': out += "\\n"; break;
            case '\r': out += "\\r"; break;
            case '\t': out += "\\t"; break;
            default: out.push_back(c); break;
        }
    }
    return out;
}

bool find_key_value_pos(const std::string& json, const std::string& key, size_t& out_pos) {
    const std::string needle = "\"" + key + "\"";
    const size_t p = json.find(needle);
    if (p == std::string::npos) return false;
    const size_t colon = json.find(':', p + needle.size());
    if (colon == std::string::npos) return false;
    size_t i = colon + 1;
    while (i < json.size() && std::isspace(static_cast<unsigned char>(json[i]))) ++i;
    if (i >= json.size()) return false;
    out_pos = i;
    return true;
}

std::optional<bool> parse_bool(const std::string& json, const std::string& key) {
    size_t pos = 0;
    if (!find_key_value_pos(json, key, pos)) return std::nullopt;
    if (json.compare(pos, 4, "true") == 0) return true;
    if (json.compare(pos, 5, "false") == 0) return false;
    return std::nullopt;
}

std::optional<std::string> parse_string(const std::string& json, const std::string& key) {
    size_t pos = 0;
    if (!find_key_value_pos(json, key, pos)) return std::nullopt;
    if (json[pos] != '"') return std::nullopt;
    ++pos;
    std::string out;
    while (pos < json.size()) {
        char c = json[pos++];
        if (c == '"') return out;
        if (c == '\\' && pos < json.size()) {
            char esc = json[pos++];
            switch (esc) {
                case '"': out.push_back('"'); break;
                case '\\': out.push_back('\\'); break;
                case 'n': out.push_back('\n'); break;
                case 'r': out.push_back('\r'); break;
                case 't': out.push_back('\t'); break;
                default: out.push_back(esc); break;
            }
        } else {
            out.push_back(c);
        }
    }
    return std::nullopt;
}

} // namespace

std::filesystem::path default_settings_path() {
    PWSTR appdata = nullptr;
    std::filesystem::path dir;
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &appdata)) && appdata) {
        dir = std::filesystem::path(appdata) / L"GogoIsland";
        CoTaskMemFree(appdata);
    } else {
        dir = std::filesystem::temp_directory_path() / L"GogoIsland";
    }
    return dir / L"settings.json";
}

core::AppConfig load_config_from_path(const std::filesystem::path& path, const core::AppConfig& fallback) {
    core::AppConfig cfg = fallback;
    std::ifstream f(path, std::ios::binary);
    if (!f) {
        return cfg;
    }
    std::ostringstream ss;
    ss << f.rdbuf();
    const std::string json = ss.str();
    if (json.empty() || json.find('{') == std::string::npos) {
        return cfg;
    }

    if (auto s = parse_string(json, "shape")) {
        if (*s == "capsule") cfg.shape = core::OverlayShape::Capsule;
        else if (*s == "notch") cfg.shape = core::OverlayShape::Notch;
    }
    if (auto s = parse_string(json, "scale")) {
        if (*s == "small") cfg.scale = core::PanelScale::Small;
        else if (*s == "large") cfg.scale = core::PanelScale::Large;
        else if (*s == "standard") cfg.scale = core::PanelScale::Standard;
    }
    if (auto b = parse_bool(json, "hide_when_idle")) cfg.hide_when_idle = *b;
    if (auto s = parse_string(json, "language")) {
        if (*s == "en") cfg.language = core::Language::En;
        else if (*s == "id") cfg.language = core::Language::Id;
    }
    if (auto b = parse_bool(json, "reduced_motion")) cfg.reduced_motion = *b;
    if (auto b = parse_bool(json, "slow_motion")) cfg.slow_motion = *b;
    if (auto s = parse_string(json, "monitor_device")) cfg.monitor_device = utf8_to_wide(*s);
    if (auto b = parse_bool(json, "hud_volume_enabled")) cfg.hud_volume_enabled = *b;
    if (auto b = parse_bool(json, "hud_brightness_enabled")) cfg.hud_brightness_enabled = *b;
    if (auto b = parse_bool(json, "show_battery")) cfg.show_battery = *b;
    if (auto b = parse_bool(json, "show_mascot")) cfg.show_mascot = *b;
    if (auto b = parse_bool(json, "hotkey_enabled")) cfg.hotkey_enabled = *b;
    if (auto b = parse_bool(json, "first_run_hint_shown")) cfg.first_run_hint_shown = *b;
    if (auto b = parse_bool(json, "lyrics_enabled")) cfg.lyrics_enabled = *b;
    if (auto b = parse_bool(json, "lyrics_online_enabled")) cfg.lyrics_online_enabled = *b;

    return cfg;
}

bool save_config_to_path(const std::filesystem::path& path, const core::AppConfig& cfg) {
    std::error_code ec;
    std::filesystem::create_directories(path.parent_path(), ec);

    const char* shape_str = (cfg.shape == core::OverlayShape::Capsule) ? "capsule" : "notch";
    const char* scale_str = (cfg.scale == core::PanelScale::Small) ? "small"
        : (cfg.scale == core::PanelScale::Large) ? "large" : "standard";
    const char* lang_str = (cfg.language == core::Language::En) ? "en" : "id";
    auto bstr = [](bool v) { return v ? "true" : "false"; };

    std::ostringstream ss;
    ss << "{\n"
       << "  \"version\": 1,\n"
       << "  \"shape\": \"" << shape_str << "\",\n"
       << "  \"scale\": \"" << scale_str << "\",\n"
       << "  \"hide_when_idle\": " << bstr(cfg.hide_when_idle) << ",\n"
       << "  \"language\": \"" << lang_str << "\",\n"
       << "  \"reduced_motion\": " << bstr(cfg.reduced_motion) << ",\n"
       << "  \"slow_motion\": " << bstr(cfg.slow_motion) << ",\n"
       << "  \"monitor_device\": \"" << json_escape(wide_to_utf8(cfg.monitor_device)) << "\",\n"
       << "  \"hud_volume_enabled\": " << bstr(cfg.hud_volume_enabled) << ",\n"
       << "  \"hud_brightness_enabled\": " << bstr(cfg.hud_brightness_enabled) << ",\n"
       << "  \"show_battery\": " << bstr(cfg.show_battery) << ",\n"
       << "  \"show_mascot\": " << bstr(cfg.show_mascot) << ",\n"
       << "  \"hotkey_enabled\": " << bstr(cfg.hotkey_enabled) << ",\n"
       << "  \"first_run_hint_shown\": " << bstr(cfg.first_run_hint_shown) << ",\n"
       << "  \"lyrics_enabled\": " << bstr(cfg.lyrics_enabled) << ",\n"
       << "  \"lyrics_online_enabled\": " << bstr(cfg.lyrics_online_enabled) << "\n"
       << "}\n";

    std::filesystem::path tmp = path;
    tmp += L".tmp";
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        if (!f) return false;
        const std::string body = ss.str();
        f.write(body.data(), static_cast<std::streamsize>(body.size()));
        f.flush();
        if (!f.good()) return false;
    }

    return MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
}

AsyncSettingsWriter::AsyncSettingsWriter(
    std::filesystem::path path,
    std::chrono::milliseconds debounce)
    : path_(std::move(path)), debounce_(debounce) {
    if (!path_.empty()) {
        worker_ = std::thread([this]() { worker_loop(); });
    }
}

AsyncSettingsWriter::~AsyncSettingsWriter() {
    flush_and_stop();
}

void AsyncSettingsWriter::request_save(const core::AppConfig& cfg) {
    if (path_.empty()) {
        return;
    }
    {
        std::lock_guard<std::mutex> lk(mu_);
        if (stopped_ || stopping_) {
            return;
        }
        pending_ = cfg;
        flush_at_ = std::chrono::steady_clock::now() + debounce_;
    }
    cv_.notify_one();
}

void AsyncSettingsWriter::flush_and_stop() {
    {
        std::lock_guard<std::mutex> lk(mu_);
        if (stopped_) {
            return;
        }
        stopping_ = true;
    }
    cv_.notify_all();
    if (worker_.joinable()) {
        worker_.join();
    }
    stopped_ = true;
}

void AsyncSettingsWriter::worker_loop() {
    while (true) {
        std::optional<core::AppConfig> to_write;
        {
            std::unique_lock<std::mutex> lk(mu_);
            if (!pending_.has_value()) {
                cv_.wait(lk, [&]() { return stopping_ || pending_.has_value(); });
            }
            if (pending_.has_value() && !stopping_) {
                while (!stopping_ && pending_.has_value()) {
                    const auto now = std::chrono::steady_clock::now();
                    if (now >= flush_at_) {
                        break;
                    }
                    cv_.wait_until(lk, flush_at_);
                }
            }
            if (pending_.has_value()) {
                to_write = std::move(pending_);
                pending_.reset();
            } else if (stopping_) {
                break;
            }
        }
        if (to_write.has_value()) {
            save_config_to_path(path_, *to_write);
        }
    }
}

} // namespace gogo::platform
