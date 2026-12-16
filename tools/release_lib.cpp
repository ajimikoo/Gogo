#include "release_lib.hpp"

#include <windows.h>
#include <bcrypt.h>

#include <algorithm>
#include <charconv>
#include <cstdio>
#include <fstream>
#include <sstream>
#include <vector>

namespace gogo::release {

namespace {

bool read_text_file(const std::filesystem::path& p, std::string& out) {
    std::ifstream f(p, std::ios::binary);
    if (!f) return false;
    std::ostringstream ss;
    ss << f.rdbuf();
    out = ss.str();
    return true;
}

bool write_text_file(const std::filesystem::path& p, const std::string& content) {
    std::ofstream f(p, std::ios::binary | std::ios::trunc);
    if (!f) return false;
    f.write(content.data(), static_cast<std::streamsize>(content.size()));
    return f.good();
}

std::string trim(std::string s) {
    while (!s.empty() && (s.back() == '\r' || s.back() == '\n' || s.back() == ' ' || s.back() == '\t')) {
        s.pop_back();
    }
    size_t i = 0;
    while (i < s.size() && (s[i] == ' ' || s[i] == '\t' || s[i] == '\r' || s[i] == '\n')) {
        ++i;
    }
    return s.substr(i);
}

bool parse_strict_uint(const std::string& part, uint32_t& out) {
    if (part.empty()) return false;
    if (part.size() > 1 && part[0] == '0') return false;
    for (char c : part) {
        if (c < '0' || c > '9') return false;
    }
    auto [ptr, ec] = std::from_chars(part.data(), part.data() + part.size(), out);
    return ec == std::errc() && ptr == part.data() + part.size();
}

bool json_bool_true(const std::string& json, const std::string& key) {
    const std::string needle = "\"" + key + "\"";
    const size_t pos = json.find(needle);
    if (pos == std::string::npos) return false;
    const size_t colon = json.find(':', pos + needle.size());
    if (colon == std::string::npos) return false;
    size_t val = colon + 1;
    while (val < json.size() && (json[val] == ' ' || json[val] == '\t' || json[val] == '\r' || json[val] == '\n')) {
        ++val;
    }
    return json.compare(val, 4, "true") == 0;
}

} // namespace

std::string SemVer::to_string() const {
    return std::to_string(major) + "." + std::to_string(minor) + "." + std::to_string(patch);
}

std::optional<SemVer> parse_semver(const std::string& input) {
    const std::string s = trim(input);
    const size_t d1 = s.find('.');
    if (d1 == std::string::npos) return std::nullopt;
    const size_t d2 = s.find('.', d1 + 1);
    if (d2 == std::string::npos) return std::nullopt;
    if (s.find('.', d2 + 1) != std::string::npos) return std::nullopt;

    SemVer v{};
    if (!parse_strict_uint(s.substr(0, d1), v.major)) return std::nullopt;
    if (!parse_strict_uint(s.substr(d1 + 1, d2 - d1 - 1), v.minor)) return std::nullopt;
    if (!parse_strict_uint(s.substr(d2 + 1), v.patch)) return std::nullopt;
    return v;
}

std::optional<SemVer> parse_tag(const std::string& tag) {
    const std::string t = trim(tag);
    if (t.empty() || t[0] != 'v') return std::nullopt;
    return parse_semver(t.substr(1));
}

bool validate_m5_report(const std::filesystem::path& report_path, std::string& out_err) {
    std::string raw;
    if (!read_text_file(report_path, raw)) {
        out_err = "Laporan M5 tidak ditemukan: " + report_path.string();
        return false;
    }
    const char* keys[] = {
        "m0_passed", "m1_passed", "m2_passed", "m3_passed",
        "m4_passed", "m5_passed", "gi01_to_gi15_passed", "maintainer_approved"
    };
    for (const char* k : keys) {
        if (!json_bool_true(raw, k)) {
            out_err = std::string("Syarat M4/M5 belum terpenuhi pada laporan: ") + k + " != true";
            return false;
        }
    }
    return true;
}

bool compute_next_version(
    BumpKind bump,
    const std::optional<SemVer>& latest_tag,
    const std::optional<std::filesystem::path>& m5_report_path,
    SemVer& out_ver,
    std::string& out_err) {
    if (bump == BumpKind::Initial) {
        if (latest_tag.has_value()) {
            out_err = "Bump initial ditolak karena tag sudah ada: v" + latest_tag->to_string();
            return false;
        }
        out_ver = SemVer{0, 0, 1};
        return true;
    }
    if (!latest_tag.has_value()) {
        out_err = "Belum ada tag rilis; gunakan --bump initial untuk v0.0.1.";
        return false;
    }

    switch (bump) {
        case BumpKind::Patch:
            out_ver = SemVer{latest_tag->major, latest_tag->minor, latest_tag->patch + 1};
            return true;
        case BumpKind::Minor:
            out_ver = SemVer{latest_tag->major, latest_tag->minor + 1, 0};
            return true;
        case BumpKind::Stable:
            if (!m5_report_path.has_value()) {
                out_err = "Versi stabil 1.0.0 ditolak: laporan M5 (--m5-report) belum tersedia.";
                return false;
            }
            if (!validate_m5_report(*m5_report_path, out_err)) {
                return false;
            }
            out_ver = SemVer{1, 0, 0};
            return true;
        default:
            out_err = "Jenis bump tidak dikenal.";
            return false;
    }
}

bool read_version_file(const std::filesystem::path& repo_root, std::string& out_ver, std::string& out_err) {
    std::string raw;
    const auto p = repo_root / "VERSION";
    if (!read_text_file(p, raw)) {
        out_err = "Gagal membaca VERSION di " + p.string();
        return false;
    }
    const std::string t = trim(raw);
    if (!parse_semver(t).has_value()) {
        out_err = "Isi VERSION tidak valid: '" + t + "'";
        return false;
    }
    out_ver = t;
    return true;
}

bool prepare_version_files(
    const std::filesystem::path& repo_root,
    const SemVer& next_ver,
    const std::string& sha,
    const std::string& note,
    std::string& out_err) {
    const std::string ver_str = next_ver.to_string();
    if (!write_text_file(repo_root / "VERSION", ver_str + "\n")) {
        out_err = "Gagal menulis file VERSION.";
        return false;
    }

    std::string changelog;
    const auto cl_path = repo_root / "CHANGELOG.md";
    if (!read_text_file(cl_path, changelog)) {
        changelog = "# Changelog\n\nSemua perubahan GogoIsland dicatat di berkas ini.\n";
    }
    const std::string heading = "## [v" + ver_str + "]";
    if (changelog.find(heading) == std::string::npos) {
        const std::string status = next_ver.is_prerelease() ? "Pre-release · Prototipe" : "Stabil";
        const std::string short_sha = sha.size() > 7 ? sha.substr(0, 7) : sha;
        const std::string entry =
            "\n" + heading + " (" + status + ")\n\n"
            "- Basis commit: `" + short_sha + "`\n"
            "- " + note + "\n";
        const size_t first_h2 = changelog.find("\n## ");
        if (first_h2 != std::string::npos) {
            changelog.insert(first_h2, entry);
        } else {
            changelog += entry;
        }
        if (!write_text_file(cl_path, changelog)) {
            out_err = "Gagal menulis CHANGELOG.md.";
            return false;
        }
    }
    return true;
}

bool sha256_file_hex(const std::filesystem::path& file_path, std::string& out_hex, std::string& out_err) {
    std::ifstream f(file_path, std::ios::binary);
    if (!f) {
        out_err = "Gagal membuka berkas untuk SHA-256: " + file_path.string();
        return false;
    }

    BCRYPT_ALG_HANDLE alg = nullptr;
    BCRYPT_HASH_HANDLE hash = nullptr;
    if (!BCRYPT_SUCCESS(BCryptOpenAlgorithmProvider(&alg, BCRYPT_SHA256_ALGORITHM, nullptr, 0))) {
        out_err = "BCryptOpenAlgorithmProvider gagal.";
        return false;
    }
    if (!BCRYPT_SUCCESS(BCryptCreateHash(alg, &hash, nullptr, 0, nullptr, 0, 0))) {
        BCryptCloseAlgorithmProvider(alg, 0);
        out_err = "BCryptCreateHash gagal.";
        return false;
    }

    std::vector<uint8_t> buf(65536);
    while (f) {
        f.read(reinterpret_cast<char*>(buf.data()), static_cast<std::streamsize>(buf.size()));
        const std::streamsize got = f.gcount();
        if (got > 0) {
            BCryptHashData(hash, buf.data(), static_cast<ULONG>(got), 0);
        }
    }

    uint8_t digest[32]{};
    const bool ok = BCRYPT_SUCCESS(BCryptFinishHash(hash, digest, sizeof(digest), 0));
    BCryptDestroyHash(hash);
    BCryptCloseAlgorithmProvider(alg, 0);
    if (!ok) {
        out_err = "BCryptFinishHash gagal.";
        return false;
    }

    static constexpr char kHex[] = "0123456789abcdef";
    out_hex.clear();
    out_hex.reserve(64);
    for (uint8_t b : digest) {
        out_hex.push_back(kHex[(b >> 4) & 0xF]);
        out_hex.push_back(kHex[b & 0xF]);
    }
    return true;
}

bool verify_pe_x64_and_version(
    const std::filesystem::path& exe_path,
    const SemVer& expected_ver,
    std::string& out_err) {
    std::ifstream f(exe_path, std::ios::binary);
    if (!f) {
        out_err = "Executable tidak ditemukan: " + exe_path.string();
        return false;
    }
    uint8_t hdr[4096]{};
    f.read(reinterpret_cast<char*>(hdr), sizeof(hdr));
    const size_t n = static_cast<size_t>(f.gcount());
    if (n < 64 || hdr[0] != 'M' || hdr[1] != 'Z') {
        out_err = "Bukan berkas PE valid (MZ hilang).";
        return false;
    }
    const uint32_t pe_off = *reinterpret_cast<const uint32_t*>(hdr + 60);
    if (static_cast<size_t>(pe_off) + 6 > n ||
        hdr[pe_off] != 'P' || hdr[pe_off + 1] != 'E' || hdr[pe_off + 2] != 0 || hdr[pe_off + 3] != 0) {
        out_err = "Header PE tidak valid.";
        return false;
    }
    const uint16_t machine = *reinterpret_cast<const uint16_t*>(hdr + pe_off + 4);
    if (machine != 0x8664) {
        out_err = "Arsitektur executable bukan x64 (AMD64).";
        return false;
    }

    const std::wstring wexe = exe_path.wstring();
    DWORD dummy = 0;
    const DWORD info_sz = GetFileVersionInfoSizeW(wexe.c_str(), &dummy);
    if (info_sz == 0) {
        out_err = "VS_VERSION_INFO tidak tertanam di executable.";
        return false;
    }
    std::vector<uint8_t> buf(info_sz);
    if (!GetFileVersionInfoW(wexe.c_str(), 0, info_sz, buf.data())) {
        out_err = "GetFileVersionInfoW gagal.";
        return false;
    }
    VS_FIXEDFILEINFO* ffi = nullptr;
    UINT len = 0;
    if (!VerQueryValueW(buf.data(), L"\\", reinterpret_cast<void**>(&ffi), &len) || !ffi) {
        out_err = "VerQueryValueW gagal membaca VS_FIXEDFILEINFO.";
        return false;
    }
    const uint32_t maj = HIWORD(ffi->dwFileVersionMS);
    const uint32_t min = LOWORD(ffi->dwFileVersionMS);
    const uint32_t pat = HIWORD(ffi->dwFileVersionLS);
    if (maj != expected_ver.major || min != expected_ver.minor || pat != expected_ver.patch) {
        out_err = "Versi tertanam di executable tidak cocok dengan VERSION.";
        return false;
    }
    return true;
}

bool package_portable_bundle(
    const std::filesystem::path& exe_path,
    const std::filesystem::path& repo_root,
    const std::filesystem::path& out_dir,
    std::string& out_zip_name,
    std::string& out_zip_sha256,
    std::string& out_err) {
    std::string ver_str;
    if (!read_version_file(repo_root, ver_str, out_err)) {
        return false;
    }
    const auto ver = parse_semver(ver_str);
    if (!ver.has_value()) {
        out_err = "Versi VERSION tidak valid.";
        return false;
    }
    if (!verify_pe_x64_and_version(exe_path, *ver, out_err)) {
        return false;
    }

    std::error_code ec;
    std::filesystem::create_directories(out_dir, ec);
    const std::filesystem::path stage_root = out_dir / "_stage_portable";
    std::filesystem::remove_all(stage_root, ec);
    const std::string inner_dir_name = "GogoIsland-v" + ver_str + "-windows-x64";
    const std::filesystem::path stage_dir = stage_root / inner_dir_name;
    std::filesystem::create_directories(stage_dir / "assets", ec);

    std::filesystem::copy_file(exe_path, stage_dir / "GogoIsland.exe", std::filesystem::copy_options::overwrite_existing, ec);
    if (ec) {
        out_err = "Gagal menyalin executable ke staging portable.";
        return false;
    }

    const char* docs[] = {
        "README.md",
        "LICENSE",
        "PROTOTYPE_LIMITATIONS.md",
        "THIRD_PARTY_NOTICES.md",
        "BUILD_FROM_SOURCE.md",
        "CHANGELOG.md",
    };
    for (const char* d : docs) {
        if (std::filesystem::exists(repo_root / d)) {
            std::filesystem::copy_file(repo_root / d, stage_dir / d, std::filesystem::copy_options::overwrite_existing, ec);
        }
    }

    const char* asset_files[] = {"gogoisland.ico", "gogoisland-mono.ico", "logo.svg", "logo-mono.svg",
                                 "logo-solid.svg", "logo-tray.svg", "gogoisland-tray.ico"};
    for (const char* a : asset_files) {
        if (std::filesystem::exists(repo_root / "assets" / a)) {
            std::filesystem::copy_file(repo_root / "assets" / a, stage_dir / "assets" / a, std::filesystem::copy_options::overwrite_existing, ec);
        }
    }

    out_zip_name = "GogoIsland-v" + ver_str + "-windows-x64-portable.zip";
    const std::filesystem::path zip_path = out_dir / out_zip_name;
    std::filesystem::remove(zip_path, ec);

    // Windows 10/11 built-in bsdtar creates standard Deflate ZIP with forward-slash paths
    const std::wstring cmd = L"tar.exe -a -cf \"" + zip_path.wstring() + L"\" -C \"" +
        stage_root.wstring() + L"\" \"" + std::filesystem::path(inner_dir_name).wstring() + L"\"";
    STARTUPINFOW si{};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi{};
    std::wstring cmd_mut = cmd;
    if (!CreateProcessW(nullptr, cmd_mut.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {
        out_err = "Gagal menjalankan tar.exe untuk membuat ZIP.";
        return false;
    }
    WaitForSingleObject(pi.hProcess, 30000);
    DWORD exit_code = 1;
    GetExitCodeProcess(pi.hProcess, &exit_code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    std::filesystem::remove_all(stage_root, ec);

    if (exit_code != 0 || !std::filesystem::exists(zip_path)) {
        out_err = "tar.exe gagal membuat arsip ZIP portable.";
        return false;
    }

    if (!sha256_file_hex(zip_path, out_zip_sha256, out_err)) {
        return false;
    }

    const auto standalone = out_dir / "GogoIsland.exe";
    std::filesystem::copy_file(exe_path, standalone, std::filesystem::copy_options::overwrite_existing, ec);
    if (ec) {
        out_err = "Gagal menyalin EXE ke folder distribusi.";
        return false;
    }
    std::string exe_hash;
    if (!sha256_file_hex(standalone, exe_hash, out_err)) return false;
    const std::string sums = out_zip_sha256 + "  " + out_zip_name + "\n"
        + exe_hash + "  GogoIsland.exe\n";
    if (!write_text_file(out_dir / "SHA256SUMS.txt", sums)) {
        out_err = "Gagal menulis SHA256SUMS.txt.";
        return false;
    }
    return true;
}

bool validate_release_plan(const ValidateReleaseInput& in, std::string& out_summary, std::string& out_err) {
    const auto ver = parse_semver(in.version);
    if (!ver.has_value()) {
        out_err = "Format versi harus tiga bilangan ketat tanpa awalan v atau nol pembuka: '" + in.version + "'";
        return false;
    }
    const auto man = parse_semver(in.manifest_version);
    if (!man.has_value() || *man != *ver) {
        out_err = "Ketidakcocokan versi antara input (" + in.version + ") dan VERSION (" + in.manifest_version + ").";
        return false;
    }
    if (!in.on_main) {
        out_err = "SHA commit target bukan bagian dari cabang main.";
        return false;
    }
    if (!in.last_published.empty()) {
        const auto last = parse_semver(in.last_published);
        if (last.has_value() && *ver <= *last) {
            out_err = "Versi " + ver->to_string() + " harus lebih baru dari rilis terakhir " + last->to_string();
            return false;
        }
    }
    if (!in.existing_tag_sha.empty() && in.existing_tag_sha != in.sha) {
        out_err = "Tag v" + ver->to_string() + " sudah menunjuk commit berbeda (" + in.existing_tag_sha + ").";
        return false;
    }
    if (!in.simulate && in.existing_release == "published") {
        out_err = "Release publik v" + ver->to_string() + " sudah ada; menolak menimpa.";
        return false;
    }
    if (ver->is_stable()) {
        if (in.m5_report.empty()) {
            out_err = "Versi stabil >= 1.0.0 ditolak sebelum laporan M5 tersedia.";
            return false;
        }
        if (!validate_m5_report(in.m5_report, out_err)) {
            return false;
        }
    }

    out_summary = "validated version=" + ver->to_string() +
        " prerelease=" + (ver->is_prerelease() ? "true" : "false") +
        " latest=" + (ver->is_stable() ? "true" : "false");
    return true;
}

} // namespace gogo::release
