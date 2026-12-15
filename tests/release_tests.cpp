#include "release_lib.hpp"

#include <cassert>
#include <iostream>

using namespace gogo::release;

int main() {
    // 1. Strict 3-int semver checks
    assert(parse_semver("0.0.1") == (SemVer{0, 0, 1}));
    assert(!parse_semver("v0.0.1").has_value());
    assert(!parse_semver("01.0.0").has_value());
    assert(!parse_semver("1.0.0-alpha").has_value());
    assert(parse_tag("v0.0.1") == (SemVer{0, 0, 1}));

    // 2. Patch bump from v0.0.1 -> v0.0.2 succeeds
    SemVer next{};
    std::string err;
    assert(compute_next_version(BumpKind::Patch, SemVer{0, 0, 1}, std::nullopt, next, err));
    assert(next == (SemVer{0, 0, 2}));

    // 3. Stable bump (1.0.0) without M5 report MUST BE REJECTED
    assert(!compute_next_version(BumpKind::Stable, SemVer{0, 0, 1}, std::nullopt, next, err));

    // 4. Release plan validation blocks 1.0.0 without M5 and allows 0.0.1 prerelease
    ValidateReleaseInput valid_pre{};
    valid_pre.version = "0.0.1";
    valid_pre.manifest_version = "0.0.1";
    valid_pre.sha = "abc1234";
    valid_pre.on_main = true;
    valid_pre.simulate = true;
    std::string summary;
    assert(validate_release_plan(valid_pre, summary, err));
    assert(summary.find("prerelease=true") != std::string::npos);

    ValidateReleaseInput bad_stable = valid_pre;
    bad_stable.version = "1.0.0";
    bad_stable.manifest_version = "1.0.0";
    assert(!validate_release_plan(bad_stable, summary, err));

    std::cout << "All release_tool_tests passed (4/4).\n";
    return 0;
}
