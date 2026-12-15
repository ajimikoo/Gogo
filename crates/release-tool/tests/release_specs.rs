use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new() -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("gogoisland-test-{}-{unique}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

use release_tool::{
    gate::{AcceptanceStatus, GiCheck, M5ReadinessReport, validate_stable_gate},
    package::{create_portable_bundle, verify_portable_bundle, write_sha256_sums},
    semver::{BumpKind, SemVer, compute_next_version},
    version_files::{ExistingReleaseState, ReleasePlanInput, validate_release_plan},
};

#[test]
fn semver_rejects_leading_zeros_and_handles_0_0_9_to_0_0_10() {
    assert!(SemVer::parse("01.0.0").is_err());
    assert!(SemVer::parse("0.01.0").is_err());
    assert!(SemVer::parse("0.0.01").is_err());
    assert!(SemVer::parse("0.0.1-beta").is_err());
    assert!(SemVer::parse("v0.0.1").is_err());

    let v009 = SemVer::parse("0.0.9").unwrap();
    let v0010 = SemVer::parse("0.0.10").unwrap();
    assert!(v0010 > v009);
    assert_eq!(
        compute_next_version(Some(&v009), BumpKind::Patch, false).unwrap(),
        v0010
    );
    assert_eq!(
        compute_next_version(None, BumpKind::Initial, false).unwrap(),
        SemVer::parse("0.0.1").unwrap()
    );
    assert!(compute_next_version(Some(&v009), BumpKind::Initial, false).is_err());
}

#[test]
fn premature_stable_release_is_rejected_without_complete_m5_evidence() {
    let report = M5ReadinessReport::incomplete_template("deadbeef");
    let err = validate_stable_gate(&report, "deadbeef", "abc123").unwrap_err();
    assert!(err.contains("GI-01") || err.contains("M5") || err.contains("belum"));

    // Even with all GI checks PASS, SHA mismatch must fail
    let mut full = M5ReadinessReport {
        candidate_sha: "sha_old".to_string(),
        portable_zip_sha256: "hash_match".to_string(),
        windows_10_tested: true,
        windows_11_tested: true,
        m4_installer_verified: true,
        performance_measured: true,
        deviations_resolved: true,
        maintainer_approved: true,
        checks: (1..=15)
            .map(|i| GiCheck {
                id: format!("GI-{i:02}"),
                status: AcceptanceStatus::Pass,
            })
            .collect(),
    };
    assert!(validate_stable_gate(&full, "sha_new", "hash_match").is_err());

    // Hash mismatch must fail
    full.candidate_sha = "sha_new".to_string();
    assert!(validate_stable_gate(&full, "sha_new", "hash_other").is_err());

    // Any Pending or Fail GI item must fail
    full.checks[11].status = AcceptanceStatus::Pending;
    assert!(validate_stable_gate(&full, "sha_new", "hash_match").is_err());

    // Full matching report succeeds
    full.checks[11].status = AcceptanceStatus::Pass;
    assert!(validate_stable_gate(&full, "sha_new", "hash_match").is_ok());
}

#[test]
fn duplicate_version_and_wrong_tag_sha_and_public_overwrite_are_rejected() {
    let base_input = ReleasePlanInput {
        version: "0.0.1".to_string(),
        manifest_version: "0.0.1".to_string(),
        target_sha: "abc1234".to_string(),
        on_main_branch: true,
        last_published_version: None,
        existing_tag_sha: None,
        existing_release: ExistingReleaseState::None,
        simulate: true,
        m5_report: None,
        portable_zip_sha256: Some("00".repeat(32)),
    };

    // Valid initial 0.0.1 pre-release simulation
    let plan = validate_release_plan(&base_input).unwrap();
    assert!(plan.is_prerelease);
    assert!(!plan.is_latest);
    assert!(plan.simulate_only);

    // Duplicate version <= last published rejected
    let dup = ReleasePlanInput {
        last_published_version: Some("0.0.1".to_string()),
        ..base_input.clone()
    };
    assert!(validate_release_plan(&dup).is_err());

    // Existing tag on DIFFERENT SHA rejected
    let bad_tag = ReleasePlanInput {
        existing_tag_sha: Some("other999".to_string()),
        ..base_input.clone()
    };
    assert!(validate_release_plan(&bad_tag).is_err());

    // Overwriting an already published public release rejected
    let public_dup = ReleasePlanInput {
        existing_tag_sha: Some("abc1234".to_string()),
        existing_release: ExistingReleaseState::Published,
        ..base_input.clone()
    };
    assert!(validate_release_plan(&public_dup).is_err());

    // Resuming an incomplete draft on the EXACT same SHA & tag is allowed
    let resume_draft = ReleasePlanInput {
        existing_tag_sha: Some("abc1234".to_string()),
        existing_release: ExistingReleaseState::Draft,
        simulate: false,
        ..base_input.clone()
    };
    let resumed = validate_release_plan(&resume_draft).unwrap();
    assert!(!resumed.simulate_only);

    // Jumping to 1.0.0 without M5 report rejected
    let jump_stable = ReleasePlanInput {
        version: "1.0.0".to_string(),
        manifest_version: "1.0.0".to_string(),
        ..base_input
    };
    assert!(validate_release_plan(&jump_stable).is_err());
}

#[test]
fn portable_bundle_creation_and_corrupt_hash_detection() {
    let tmp = ScopedTempDir::new();
    let src_dir = tmp.path().join("src");
    let out_dir = tmp.path().join("dist");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&out_dir).unwrap();

    // Minimal valid PE x64 header + embedded UTF-16 "0.0.1" marker for verification test
    let mut fake_pe = vec![0u8; 512];
    fake_pe[0..2].copy_from_slice(b"MZ");
    fake_pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
    fake_pe[0x80..0x84].copy_from_slice(b"PE\0\0");
    fake_pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
    let ver_utf16: Vec<u8> = "0.0.1"
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    fake_pe[0x100..0x100 + ver_utf16.len()].copy_from_slice(&ver_utf16);

    let exe_path = src_dir.join("gogoisland.exe");
    fs::write(&exe_path, &fake_pe).unwrap();
    for name in [
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
        "README.md",
        "CHANGELOG.md",
        "PROTOTYPE_LIMITATIONS.md",
        "BUILD_FROM_SOURCE.md",
    ] {
        fs::write(src_dir.join(name), format!("content of {name}")).unwrap();
    }

    let zip_path = out_dir.join("GogoIsland-v0.0.1-windows-x64-portable.zip");
    create_portable_bundle(&exe_path, &src_dir, &zip_path).unwrap();
    let sums_path = out_dir.join("SHA256SUMS.txt");
    write_sha256_sums(&[&zip_path], &sums_path).unwrap();

    // Valid bundle passes
    verify_portable_bundle(&zip_path, &sums_path, "0.0.1").unwrap();

    // Corrupt hash fails verification
    fs::write(
        &sums_path,
        format!(
            "{} *GogoIsland-v0.0.1-windows-x64-portable.zip\n",
            "f".repeat(64)
        ),
    )
    .unwrap();
    assert!(verify_portable_bundle(&zip_path, &sums_path, "0.0.1").is_err());
}
