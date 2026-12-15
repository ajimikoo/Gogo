use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl SemVer {
    pub fn parse(input: &str) -> Result<Self, String> {
        let parts: Vec<&str> = input.split('.').collect();
        if parts.len() != 3 {
            return Err(format!(
                "Versi '{input}' harus berformat X.Y.Z tepat tiga bilangan."
            ));
        }
        let mut nums = [0u32; 3];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(format!(
                    "Komponen versi '{part}' pada '{input}' tidak valid."
                ));
            }
            if part.len() > 1 && part.starts_with('0') {
                return Err(format!(
                    "Komponen versi '{part}' pada '{input}' dilarang memiliki nol pembuka."
                ));
            }
            nums[i] = part
                .parse::<u32>()
                .map_err(|e| format!("Gagal mem-parse '{part}': {e}"))?;
        }
        Ok(Self {
            major: nums[0],
            minor: nums[1],
            patch: nums[2],
        })
    }

    pub fn is_prerelease_series(self) -> bool {
        self.major == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BumpKind {
    Initial,
    Patch,
    Minor,
    Stable,
}

impl BumpKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "initial" => Ok(Self::Initial),
            "patch" => Ok(Self::Patch),
            "minor" => Ok(Self::Minor),
            "stable" => Ok(Self::Stable),
            _ => Err(format!("Pilihan bump tidak dikenal: '{s}'")),
        }
    }
}

pub fn compute_next_version(
    latest_tag: Option<&SemVer>,
    bump: BumpKind,
    stable_gate_passed: bool,
) -> Result<SemVer, String> {
    match bump {
        BumpKind::Initial => {
            if let Some(existing) = latest_tag {
                return Err(format!(
                    "Pilihan 'initial' ditolak karena tag versi {existing} sudah ada."
                ));
            }
            Ok(SemVer {
                major: 0,
                minor: 0,
                patch: 1,
            })
        }
        BumpKind::Patch => {
            let cur = latest_tag.ok_or_else(|| {
                "Belum ada tag versi sebelumnya; gunakan 'initial' untuk v0.0.1.".to_string()
            })?;
            Ok(SemVer {
                major: cur.major,
                minor: cur.minor,
                patch: cur.patch + 1,
            })
        }
        BumpKind::Minor => {
            let cur = latest_tag.ok_or_else(|| {
                "Belum ada tag versi sebelumnya; gunakan 'initial' untuk v0.0.1.".to_string()
            })?;
            Ok(SemVer {
                major: cur.major,
                minor: cur.minor + 1,
                patch: 0,
            })
        }
        BumpKind::Stable => {
            if !stable_gate_passed {
                return Err(
                    "Kenaikan ke versi stabil v1.0.0 ditolak sebelum seluruh gerbang M4/M5 dan bukti GI-01..GI-15 lulus."
                        .to_string(),
                );
            }
            Ok(SemVer {
                major: 1,
                minor: 0,
                patch: 0,
            })
        }
    }
}
