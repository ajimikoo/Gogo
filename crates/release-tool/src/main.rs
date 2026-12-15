use std::path::PathBuf;
use std::process;

use release_tool::{
    gate::M5ReadinessReport,
    package::{create_portable_bundle, sha256_file, verify_portable_bundle, write_sha256_sums},
    semver::{BumpKind, SemVer, compute_next_version},
    version_files::{
        ExistingReleaseState, ReleasePlanInput, read_cargo_package_version,
        update_workspace_version_and_changelog, validate_release_plan,
    },
};

fn main() {
    if let Err(err) = run_cli() {
        eprintln!("ERROR: {err}");
        process::exit(1);
    }
}

fn run_cli() -> Result<(), String> {
    let all_args: Vec<String> = std::env::args().skip(1).collect();
    let Some((sub, rest)) = all_args.split_first() else {
        return Err(
            "Gunakan subperintah: cargo-version | compute-next | package-portable | verify-portable | validate-release | prepare-version"
                .to_string(),
        );
    };

    match sub.as_str() {
        "cargo-version" => {
            let root = opt_flag(rest, "--repo-root")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let ver = read_cargo_package_version(&root, "gogoisland")?;
            println!("{ver}");
        }
        "compute-next" => {
            let bump = BumpKind::parse(&req_flag(rest, "--bump")?)?;
            let latest = opt_flag(rest, "--latest-tag")?;
            let latest_parsed = latest
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| SemVer::parse(s.trim_start_matches('v')))
                .transpose()?;
            let stable_ok = opt_flag(rest, "--stable-gate-ok")?.as_deref() == Some("true");
            let next = compute_next_version(latest_parsed.as_ref(), bump, stable_ok)?;
            println!("{next}");
        }
        "prepare-version" => {
            let root = opt_flag(rest, "--repo-root")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let bump = BumpKind::parse(&req_flag(rest, "--bump")?)?;
            let latest = opt_flag(rest, "--latest-tag")?;
            let latest_parsed = latest
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| SemVer::parse(s.trim_start_matches('v')))
                .transpose()?;
            let m5_path = opt_flag(rest, "--m5-report")?;
            let target_sha = opt_flag(rest, "--sha")?.unwrap_or_default();
            let stable_ok = if bump == BumpKind::Stable {
                if let Some(p) = m5_path {
                    let raw = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
                    let report: M5ReadinessReport =
                        serde_json::from_str(&raw).map_err(|e| e.to_string())?;
                    let hash = report.portable_zip_sha256.clone();
                    release_tool::gate::validate_stable_gate(&report, &target_sha, &hash).is_ok()
                } else {
                    false
                }
            } else {
                false
            };
            let next = compute_next_version(latest_parsed.as_ref(), bump, stable_ok)?;
            let note = opt_flag(rest, "--note")?
                .unwrap_or_else(|| "Pembaruan versi persiapan rilis.".to_string());
            update_workspace_version_and_changelog(&root, &next, &note)?;
            println!("{next}");
        }
        "package-portable" => {
            let exe = PathBuf::from(req_flag(rest, "--exe")?);
            let root = opt_flag(rest, "--repo-root")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let out_dir = opt_flag(rest, "--out-dir")?
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("dist"));
            let ver = read_cargo_package_version(&root, "gogoisland")?;
            let zip_name = format!("GogoIsland-v{ver}-windows-x64-portable.zip");
            let zip_path = out_dir.join(&zip_name);
            create_portable_bundle(&exe, &root, &zip_path)?;
            let sums_path = out_dir.join("SHA256SUMS.txt");
            write_sha256_sums(&[&zip_path], &sums_path)?;
            verify_portable_bundle(&zip_path, &sums_path, &ver)?;
            let digest = sha256_file(&zip_path)?;
            println!("zip={}", zip_path.display());
            println!("sha256sums={}", sums_path.display());
            println!("sha256={digest}");
        }
        "verify-portable" => {
            let zip = PathBuf::from(req_flag(rest, "--zip")?);
            let sums = PathBuf::from(req_flag(rest, "--sums")?);
            let ver = req_flag(rest, "--version")?;
            verify_portable_bundle(&zip, &sums, &ver)?;
            println!("OK");
        }
        "validate-release" => {
            let version = req_flag(rest, "--version")?;
            let manifest_version = req_flag(rest, "--manifest-version")?;
            let target_sha = req_flag(rest, "--sha")?;
            let on_main_branch = req_flag(rest, "--on-main")? == "true";
            let last_published = opt_flag(rest, "--last-published")?
                .map(|s| s.trim_start_matches('v').to_string())
                .filter(|s| !s.is_empty());
            let existing_tag_sha = opt_flag(rest, "--existing-tag-sha")?.filter(|s| !s.is_empty());
            let release_state_str =
                opt_flag(rest, "--existing-release")?.unwrap_or_else(|| "none".into());
            let existing_release = match release_state_str.as_str() {
                "draft" => ExistingReleaseState::Draft,
                "published" => ExistingReleaseState::Published,
                _ => ExistingReleaseState::None,
            };
            let simulate = req_flag(rest, "--simulate")? == "true";
            let zip_sha = opt_flag(rest, "--zip-sha256")?;
            let m5_report = opt_flag(rest, "--m5-report")?
                .filter(|s| !s.is_empty())
                .map(|p| {
                    let raw = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
                    serde_json::from_str::<M5ReadinessReport>(&raw).map_err(|e| e.to_string())
                })
                .transpose()?;

            let plan = validate_release_plan(&ReleasePlanInput {
                version,
                manifest_version,
                target_sha,
                on_main_branch,
                last_published_version: last_published,
                existing_tag_sha,
                existing_release,
                simulate,
                m5_report,
                portable_zip_sha256: zip_sha,
            })?;
            println!(
                "tag={} prerelease={} latest={} simulate={}",
                plan.tag_name, plan.is_prerelease, plan.is_latest, plan.simulate_only
            );
        }
        other => return Err(format!("Subperintah tidak dikenal: {other}")),
    }

    Ok(())
}

fn req_flag(args: &[String], flag: &str) -> Result<String, String> {
    opt_flag(args, flag)?.ok_or_else(|| format!("Mengharapkan {flag}"))
}

fn opt_flag(args: &[String], flag: &str) -> Result<Option<String>, String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            let val = args
                .get(i + 1)
                .ok_or_else(|| format!("Nilai untuk {flag} tidak ada"))?;
            return Ok(Some(val.clone()));
        }
        i += 1;
    }
    Ok(None)
}
