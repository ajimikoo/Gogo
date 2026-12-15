use std::fs;
use std::path::Path;

use cargo_metadata::MetadataCommand;
use toml_edit::{DocumentMut, value};

use crate::{
    gate::{M5ReadinessReport, validate_stable_gate},
    semver::SemVer,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExistingReleaseState {
    None,
    Draft,
    Published,
}

#[derive(Debug, Clone)]
pub struct ReleasePlanInput {
    pub version: String,
    pub manifest_version: String,
    pub target_sha: String,
    pub on_main_branch: bool,
    pub last_published_version: Option<String>,
    pub existing_tag_sha: Option<String>,
    pub existing_release: ExistingReleaseState,
    pub simulate: bool,
    pub m5_report: Option<M5ReadinessReport>,
    pub portable_zip_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedReleasePlan {
    pub version: String,
    pub tag_name: String,
    pub target_sha: String,
    pub is_prerelease: bool,
    pub is_latest: bool,
    pub simulate_only: bool,
}

pub fn validate_release_plan(input: &ReleasePlanInput) -> Result<ValidatedReleasePlan, String> {
    let ver = SemVer::parse(&input.version)?;
    let manifest_ver = SemVer::parse(&input.manifest_version)?;
    if ver != manifest_ver {
        return Err(format!(
            "Versi input '{ver}' tidak cocok dengan versi manifest Cargo '{manifest_ver}'."
        ));
    }
    if !input.on_main_branch {
        return Err("SHA kandidat harus berasal dari cabang 'main'.".into());
    }
    if let Some(last) = &input.last_published_version {
        let last_ver = SemVer::parse(last)?;
        if ver <= last_ver {
            return Err(format!(
                "Versi '{ver}' harus lebih tinggi secara numerik daripada versi terbit terakhir '{last_ver}'."
            ));
        }
    }
    if let Some(tag_sha) = &input.existing_tag_sha
        && tag_sha != &input.target_sha
    {
        return Err(format!(
            "Tag v{ver} sudah ada dan menunjuk ke SHA '{tag_sha}', bukan '{}'.",
            input.target_sha
        ));
    }
    if input.existing_release == ExistingReleaseState::Published {
        return Err(format!(
            "GitHub Release publik untuk v{ver} sudah ada. Jangan menimpa rilis publik; naikkan versi."
        ));
    }

    if !ver.is_prerelease_series() {
        let report = input.m5_report.as_ref().ok_or_else(|| {
            "Rilis stabil v1.0.0 ditolak: laporan bukti M5 wajib dilampirkan dan lolos penuh."
                .to_string()
        })?;
        let zip_sha = input.portable_zip_sha256.as_deref().unwrap_or("");
        validate_stable_gate(report, &input.target_sha, zip_sha)?;
    }

    Ok(ValidatedReleasePlan {
        version: ver.to_string(),
        tag_name: format!("v{ver}"),
        target_sha: input.target_sha.clone(),
        is_prerelease: ver.is_prerelease_series(),
        is_latest: !ver.is_prerelease_series(),
        simulate_only: input.simulate,
    })
}

pub fn read_cargo_package_version(repo_root: &Path, package_name: &str) -> Result<String, String> {
    let manifest = repo_root.join("Cargo.toml");
    let meta = MetadataCommand::new()
        .manifest_path(manifest)
        .no_deps()
        .exec()
        .map_err(|e| format!("cargo metadata gagal: {e}"))?;
    let pkg = meta
        .packages
        .into_iter()
        .find(|p| p.name.as_str() == package_name)
        .ok_or_else(|| format!("Paket '{package_name}' tidak ditemukan di metadata Cargo."))?;
    Ok(pkg.version.to_string())
}

pub fn update_workspace_version_and_changelog(
    repo_root: &Path,
    new_version: &SemVer,
    summary_note: &str,
) -> Result<(), String> {
    let cargo_path = repo_root.join("Cargo.toml");
    let raw = fs::read_to_string(&cargo_path).map_err(|e| e.to_string())?;
    let mut doc: DocumentMut = raw.parse().map_err(|e| format!("Parse Cargo.toml: {e}"))?;
    doc["workspace"]["package"]["version"] = value(new_version.to_string());
    fs::write(&cargo_path, doc.to_string()).map_err(|e| e.to_string())?;

    let changelog_path = repo_root.join("CHANGELOG.md");
    let old_changelog = fs::read_to_string(&changelog_path).unwrap_or_default();
    let heading = format!("## [{new_version}]");
    if !old_changelog.contains(&heading) {
        let insertion = format!("\n{heading} - Pending\n\n- {summary_note}\n");
        let updated = if let Some(pos) = old_changelog.find("## [") {
            let mut s = old_changelog[..pos].to_string();
            s.push_str(&insertion);
            s.push('\n');
            s.push_str(&old_changelog[pos..]);
            s
        } else {
            format!("{old_changelog}\n{insertion}")
        };
        fs::write(&changelog_path, updated).map_err(|e| e.to_string())?;
    }
    Ok(())
}
