#pragma once

#include <cstdint>
#include <filesystem>
#include <optional>
#include <string>

namespace gogo::release {

struct SemVer {
    uint32_t major = 0;
    uint32_t minor = 0;
    uint32_t patch = 0;

    bool operator==(const SemVer&) const = default;
    auto operator<=>(const SemVer&) const = default;
    bool is_stable() const { return major >= 1; }
    bool is_prerelease() const { return major == 0; }
    std::string to_string() const;
};

enum class BumpKind {
    Initial,
    Patch,
    Minor,
    Stable,
};

struct M5Report {
    bool m0_passed = false;
    bool m1_passed = false;
    bool m2_passed = false;
    bool m3_passed = false;
    bool m4_passed = false;
    bool m5_passed = false;
    bool gi01_to_gi15_passed = false;
    bool maintainer_approved = false;
};

std::optional<SemVer> parse_semver(const std::string& input);
std::optional<SemVer> parse_tag(const std::string& tag);

bool compute_next_version(
    BumpKind bump,
    const std::optional<SemVer>& latest_tag,
    const std::optional<std::filesystem::path>& m5_report_path,
    SemVer& out_ver,
    std::string& out_err);

bool read_version_file(const std::filesystem::path& repo_root, std::string& out_ver, std::string& out_err);
bool prepare_version_files(
    const std::filesystem::path& repo_root,
    const SemVer& next_ver,
    const std::string& sha,
    const std::string& note,
    std::string& out_err);

bool validate_m5_report(const std::filesystem::path& report_path, std::string& out_err);
bool sha256_file_hex(const std::filesystem::path& file_path, std::string& out_hex, std::string& out_err);
bool verify_pe_x64_and_version(
    const std::filesystem::path& exe_path,
    const SemVer& expected_ver,
    std::string& out_err);

bool package_portable_bundle(
    const std::filesystem::path& exe_path,
    const std::filesystem::path& repo_root,
    const std::filesystem::path& out_dir,
    std::string& out_zip_name,
    std::string& out_zip_sha256,
    std::string& out_err);

struct ValidateReleaseInput {
    std::string version;
    std::string manifest_version;
    std::string sha;
    bool on_main = false;
    std::string last_published;
    std::string existing_tag_sha;
    std::string existing_release = "none";
    bool simulate = true;
    std::string zip_sha256;
    std::string m5_report;
};

bool validate_release_plan(const ValidateReleaseInput& in, std::string& out_summary, std::string& out_err);

} // namespace gogo::release
