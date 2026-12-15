use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AcceptanceStatus {
    Pass,
    Pending,
    Fail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GiCheck {
    pub id: String,
    pub status: AcceptanceStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct M5ReadinessReport {
    pub candidate_sha: String,
    pub portable_zip_sha256: String,
    pub windows_10_tested: bool,
    pub windows_11_tested: bool,
    pub m4_installer_verified: bool,
    pub performance_measured: bool,
    pub deviations_resolved: bool,
    pub maintainer_approved: bool,
    pub checks: Vec<GiCheck>,
}

impl M5ReadinessReport {
    pub fn incomplete_template(sha: &str) -> Self {
        Self {
            candidate_sha: sha.to_string(),
            portable_zip_sha256: String::new(),
            windows_10_tested: false,
            windows_11_tested: true,
            m4_installer_verified: false,
            performance_measured: false,
            deviations_resolved: false,
            maintainer_approved: false,
            checks: (1..=15)
                .map(|i| GiCheck {
                    id: format!("GI-{i:02}"),
                    status: AcceptanceStatus::Pending,
                })
                .collect(),
        }
    }
}

pub fn validate_stable_gate(
    report: &M5ReadinessReport,
    expected_sha: &str,
    expected_zip_sha256: &str,
) -> Result<(), String> {
    if report.candidate_sha != expected_sha {
        return Err(format!(
            "Laporan M5 terikat ke SHA '{}', bukan SHA kandidat '{}'. Ulangi pengujian.",
            report.candidate_sha, expected_sha
        ));
    }
    if report.portable_zip_sha256.is_empty()
        || !report
            .portable_zip_sha256
            .eq_ignore_ascii_case(expected_zip_sha256)
    {
        return Err(
            "Hash artefak pada laporan M5 tidak cocok dengan paket kandidat saat ini.".to_string(),
        );
    }
    if !report.windows_10_tested || !report.windows_11_tested {
        return Err(
            "Gerbang M5 menolak stabil: bukti Windows 10 dan Windows 11 wajib lengkap.".into(),
        );
    }
    if !report.m4_installer_verified {
        return Err("Gerbang M4/M5 menolak stabil: installer per pengguna dan verifikasi pembaruan bertanda tangan belum lulus.".into());
    }
    if !report.performance_measured {
        return Err(
            "Gerbang M5 menolak stabil: pengukuran performa lengkap belum dilampirkan.".into(),
        );
    }
    if !report.deviations_resolved {
        return Err(
            "Gerbang M5 menolak stabil: penyimpangan target belum diputuskan secara eksplisit."
                .into(),
        );
    }
    if !report.maintainer_approved {
        return Err(
            "Gerbang M5 menolak stabil: persetujuan eksplisit maintainer belum diberikan.".into(),
        );
    }

    for i in 1..=15 {
        let req_id = format!("GI-{i:02}");
        match report.checks.iter().find(|c| c.id == req_id) {
            Some(c) if c.status == AcceptanceStatus::Pass => {}
            Some(c) => {
                return Err(format!(
                    "Gerbang M5 menolak stabil: {req_id} berstatus {:?} (belum PASS).",
                    c.status
                ));
            }
            None => {
                return Err(format!(
                    "Gerbang M5 menolak stabil: bukti {req_id} belum ada."
                ));
            }
        }
    }

    Ok(())
}
