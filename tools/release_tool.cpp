#include "release_lib.hpp"

#include <iostream>
#include <string>
#include <vector>

namespace {

std::string arg_val(const std::vector<std::string>& args, const std::string& flag, const std::string& def = "") {
    for (size_t i = 0; i + 1 < args.size(); ++i) {
        if (args[i] == flag) return args[i + 1];
    }
    return def;
}

} // namespace

int main(int argc, char** argv) {
    std::vector<std::string> args(argv + 1, argv + argc);
    if (args.empty()) {
        std::cerr << "Penggunaan: release_tool <version|prepare-version|package-portable|validate-release> ...\n";
        return 2;
    }
    const std::string& cmd = args[0];
    std::string err;

    if (cmd == "version") {
        const std::string root = arg_val(args, "--repo-root", ".");
        std::string ver;
        if (!gogo::release::read_version_file(root, ver, err)) {
            std::cerr << err << "\n";
            return 1;
        }
        std::cout << ver << "\n";
        return 0;
    }

    if (cmd == "prepare-version") {
        const std::string root = arg_val(args, "--repo-root", ".");
        const std::string bump_s = arg_val(args, "--bump");
        const std::string latest_s = arg_val(args, "--latest-tag");
        const std::string m5_s = arg_val(args, "--m5-report");
        const std::string sha = arg_val(args, "--sha", "HEAD");
        const std::string note = arg_val(args, "--note", "Pembaruan persiapan rilis.");

        gogo::release::BumpKind bump{};
        if (bump_s == "initial") bump = gogo::release::BumpKind::Initial;
        else if (bump_s == "patch") bump = gogo::release::BumpKind::Patch;
        else if (bump_s == "minor") bump = gogo::release::BumpKind::Minor;
        else if (bump_s == "stable") bump = gogo::release::BumpKind::Stable;
        else {
            std::cerr << "Jenis bump tidak dikenal: " << bump_s << "\n";
            return 1;
        }

        std::optional<gogo::release::SemVer> latest;
        if (!latest_s.empty()) {
            latest = gogo::release::parse_tag(latest_s);
            if (!latest.has_value()) {
                std::cerr << "Format --latest-tag tidak valid: " << latest_s << "\n";
                return 1;
            }
        }
        std::optional<std::filesystem::path> m5_path;
        if (!m5_s.empty()) m5_path = m5_s;

        gogo::release::SemVer next{};
        if (!gogo::release::compute_next_version(bump, latest, m5_path, next, err)) {
            std::cerr << err << "\n";
            return 1;
        }
        if (!gogo::release::prepare_version_files(root, next, sha, note, err)) {
            std::cerr << err << "\n";
            return 1;
        }
        std::cout << next.to_string() << "\n";
        return 0;
    }

    if (cmd == "package-portable") {
        const std::string exe = arg_val(args, "--exe");
        const std::string root = arg_val(args, "--repo-root", ".");
        const std::string out = arg_val(args, "--out-dir", "dist");
        std::string zip_name, zip_sha;
        if (!gogo::release::package_portable_bundle(exe, root, out, zip_name, zip_sha, err)) {
            std::cerr << err << "\n";
            return 1;
        }
        std::cout << "zip=" << zip_name << "\nsha256=" << zip_sha << "\n";
        return 0;
    }

    if (cmd == "validate-release") {
        gogo::release::ValidateReleaseInput in{};
        in.version = arg_val(args, "--version");
        in.manifest_version = arg_val(args, "--manifest-version");
        in.sha = arg_val(args, "--sha");
        in.on_main = (arg_val(args, "--on-main") == "true");
        in.last_published = arg_val(args, "--last-published");
        in.existing_tag_sha = arg_val(args, "--existing-tag-sha");
        in.existing_release = arg_val(args, "--existing-release", "none");
        in.simulate = (arg_val(args, "--simulate", "true") == "true");
        in.zip_sha256 = arg_val(args, "--zip-sha256");
        in.m5_report = arg_val(args, "--m5-report");

        std::string summary;
        if (!gogo::release::validate_release_plan(in, summary, err)) {
            std::cerr << err << "\n";
            return 1;
        }
        std::cout << summary << "\n";
        return 0;
    }

    std::cerr << "Subperintah tidak dikenal: " << cmd << "\n";
    return 2;
}
