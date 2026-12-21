//! Pure changelog parser and GitHub release-note sanitizer (no Win32/network deps).

pub const EMBEDDED_CHANGELOG: &str = include_str!("../../CHANGELOG.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeCategory {
    New,
    Improved,
    Fixed,
    Removed,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeEntry {
    pub category: ChangeCategory,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogRelease {
    pub version: String,
    pub date: Option<String>,
    pub entries: Vec<ChangeEntry>,
}

/// Remove HTML comments (`<!-- ... -->`), including multi-line comments.
pub fn strip_html_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 4..];
        if let Some(end) = after_open.find("-->") {
            rest = &after_open[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Strip common inline Markdown syntax, links, backticks, control characters,
/// and PR boilerplate into safe single-line plain text.
pub fn clean_markdown_text(raw: &str) -> String {
    let mut s = raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ' || *c == '\t')
        .collect::<String>();

    // Convert Markdown links [label](url) -> label.
    let mut unlinked = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open_b) = rest.find('[') {
        unlinked.push_str(&rest[..open_b]);
        let after_b = &rest[open_b + 1..];
        if let Some(close_b) = after_b.find("](") {
            let label = &after_b[..close_b];
            let after_lp = &after_b[close_b + 2..];
            if let Some(close_p) = after_lp.find(')') {
                unlinked.push_str(label);
                rest = &after_lp[close_p + 1..];
                continue;
            }
        }
        unlinked.push('[');
        rest = after_b;
    }
    unlinked.push_str(rest);
    s = unlinked;

    // Strip bold/italic/code markers.
    s = s.replace("**", "").replace("__", "").replace('`', "");
    // Strip standalone single '*' emphasis delimiters while keeping math/wildcard text readable.
    s = s.replace('*', "");

    let trimmed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    strip_trailing_pr_ref(&trimmed).to_string()
}

fn strip_trailing_pr_ref(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(open) = trimmed.rfind(" (#") {
        let tail = &trimmed[open + 3..];
        if let Some(digits) = tail.strip_suffix(')') {
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                return trimmed[..open].trim_end();
            }
        }
    }
    trimmed
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(text.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    out.push_str(chars.as_str());
    out
}

fn classify_heading_hint(heading: &str) -> Option<ChangeCategory> {
    let h = heading.to_ascii_lowercase();
    if h.contains("added") || h.contains("ditambahkan") || h.contains("new") || h.contains("baru") {
        Some(ChangeCategory::New)
    } else if h.contains("fixed") || h.contains("diperbaiki") || h.contains("fix") {
        Some(ChangeCategory::Fixed)
    } else if h.contains("removed")
        || h.contains("dihapus")
        || h.contains("deprecated")
        || h.contains("dihilangkan")
    {
        Some(ChangeCategory::Removed)
    } else if h.contains("changed")
        || h.contains("improved")
        || h.contains("diubah")
        || h.contains("ditingkatkan")
    {
        Some(ChangeCategory::Improved)
    } else {
        None
    }
}

/// Classify a conventional-commit bullet and return `(category, display_text)`.
pub fn classify_change_line(raw: &str, heading_hint: Option<ChangeCategory>) -> ChangeEntry {
    let cleaned = clean_markdown_text(raw);
    if let Some((prefix_raw, rest)) = cleaned.split_once(':') {
        let prefix = prefix_raw.trim();
        let body = rest.trim();
        let has_valid_scope = prefix.len() <= 36
            && !prefix.contains(' ')
            && prefix.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '(' | ')' | '-' | '_' | '/' | '.' | '!')
            });
        if has_valid_scope && !body.is_empty() {
            let kind = prefix
                .split(['(', '!'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let category = match kind.as_str() {
                "feat" | "feature" | "add" => Some(ChangeCategory::New),
                "fix" | "bugfix" | "hotfix" => Some(ChangeCategory::Fixed),
                "perf" | "refactor" | "style" | "polish" | "chore" | "docs" | "build" | "ci"
                | "improve" | "update" | "ux" | "ui" | "test" => Some(ChangeCategory::Improved),
                "remove" | "removed" | "revert" | "delete" | "deprecate" => {
                    Some(ChangeCategory::Removed)
                }
                _ => None,
            };
            if let Some(cat) = category {
                return ChangeEntry {
                    category: cat,
                    text: capitalize_first(body),
                };
            }
        }
    }

    let text = if let Some(rest) = cleaned.strip_prefix("codex/") {
        let human = rest.replace('-', " ");
        capitalize_first(human.trim())
    } else {
        capitalize_first(&cleaned)
    };

    let category = heading_hint.unwrap_or_else(|| {
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("fix ")
            || lower.starts_with("perbaiki ")
            || lower.starts_with("perbaikan ")
        {
            ChangeCategory::Fixed
        } else if lower.starts_with("remove ")
            || lower.starts_with("delete ")
            || lower.starts_with("hapus ")
            || lower.starts_with("revert ")
        {
            ChangeCategory::Removed
        } else if lower.starts_with("add ")
            || lower.starts_with("tambah ")
            || lower.starts_with("new ")
        {
            ChangeCategory::New
        } else {
            ChangeCategory::Note
        }
    });

    ChangeEntry { category, text }
}

fn is_iso_date(candidate: &str) -> bool {
    candidate.len() == 10
        && candidate.as_bytes()[4] == b'-'
        && candidate.as_bytes()[7] == b'-'
        && candidate
            .bytes()
            .enumerate()
            .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

fn parse_release_heading(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.trim().strip_prefix("## ")?.trim();
    let (raw_ver, tail) = if let Some(after_open) = rest.strip_prefix('[') {
        let close = after_open.find(']')?;
        let ver = after_open[..close].trim();
        let after_bracket = after_open[close + 1..].trim();
        // Skip optional Release Please compare link `](https://...)` before `(YYYY-MM-DD)`.
        let tail = if let Some(after_link_open) = after_bracket.strip_prefix('(') {
            after_link_open
                .find(')')
                .map(|idx| after_link_open[idx + 1..].trim())
                .unwrap_or(after_bracket)
        } else {
            after_bracket
        };
        (ver, tail)
    } else {
        let mut parts = rest.splitn(2, char::is_whitespace);
        let ver = parts.next()?.trim();
        let tail = parts.next().unwrap_or("").trim();
        (ver, tail)
    };
    if raw_ver.eq_ignore_ascii_case("unreleased") || raw_ver.is_empty() {
        return None;
    }
    let version = raw_ver.trim_start_matches(['v', 'V']).to_string();
    if !version.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return None;
    }
    let date = tail
        .strip_prefix('-')
        .map(str::trim)
        .filter(|d| is_iso_date(d))
        .or_else(|| {
            tail.strip_prefix('(')
                .and_then(|t| t.strip_suffix(')'))
                .map(str::trim)
                .filter(|d| is_iso_date(d))
        })
        .map(str::to_string);
    Some((version, date))
}

fn parse_semver_tuple(ver: &str) -> Option<(u64, u64, u64)> {
    let cleaned = ver.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    Some((major, minor, patch))
}

/// Returns true when `candidate` is strictly newer than `baseline`.
pub fn is_version_newer(baseline: &str, candidate: &str) -> bool {
    match (parse_semver_tuple(baseline), parse_semver_tuple(candidate)) {
        (Some(b), Some(c)) => c > b,
        _ => false,
    }
}

/// Returns true only after an upgrade (`last_seen` non-empty and older than `installed_version`).
/// Empty `last_seen` represents first-run state and never triggers a false badge.
pub fn has_unseen_changelog(last_seen: &str, installed_version: &str) -> bool {
    let seen = last_seen.trim();
    if seen.is_empty() {
        return false;
    }
    is_version_newer(seen, installed_version)
}

/// Parse `CHANGELOG.md` into structured release records in file order.
pub fn parse_changelog(markdown: &str) -> Vec<ChangelogRelease> {
    let cleaned = strip_html_comments(markdown);
    let mut releases: Vec<ChangelogRelease> = Vec::new();
    let mut current: Option<ChangelogRelease> = None;
    let mut heading_hint: Option<ChangeCategory> = None;

    for raw_line in cleaned.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("## ") {
            if let Some(rel) = current.take() {
                releases.push(rel);
            }
            heading_hint = None;
            if let Some((version, date)) = parse_release_heading(trimmed) {
                current = Some(ChangelogRelease {
                    version,
                    date,
                    entries: Vec::new(),
                });
            }
            continue;
        }
        let Some(rel) = current.as_mut() else {
            continue;
        };
        if let Some(sub) = trimmed.strip_prefix("### ") {
            heading_hint = classify_heading_hint(sub);
            continue;
        }
        if let Some(bullet) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let entry = classify_change_line(bullet, heading_hint);
            if !entry.text.is_empty() {
                rel.entries.push(entry);
            }
        }
    }
    if let Some(rel) = current.take() {
        releases.push(rel);
    }
    releases
}

/// Return up to `max_count` latest releases applicable to `installed_version`
/// (starting with `installed_version` when present, excluding unreleased future versions).
pub fn applicable_changelog_releases(
    markdown: &str,
    installed_version: &str,
    max_count: usize,
) -> Vec<ChangelogRelease> {
    let installed_key = parse_semver_tuple(installed_version);
    parse_changelog(markdown)
        .into_iter()
        .filter(
            |rel| match (installed_key, parse_semver_tuple(&rel.version)) {
                (Some(inst), Some(v)) => v <= inst,
                _ => true,
            },
        )
        .take(max_count)
        .collect()
}

/// Extract safe, bounded plain-text update preview from a GitHub release `body`.
///
/// Matches Gogo's release workflow format (`## Gogo v...`,
/// `### What's New`, bullets, `### Windows x64 (Rust Native)`):
/// - When a `### What's New` / `### Yang Baru` section is present, extracts only
///   the bullets/text in that section.
/// - Old install-only releases containing `Commit sumber terverifikasi:` or
///   `### Windows x64` without a `What's New` section return `None` so the UI
///   shows a clean fallback message.
pub fn sanitize_release_preview(body: &str, max_chars: usize, max_lines: usize) -> Option<String> {
    if max_chars == 0 || max_lines == 0 {
        return None;
    }
    let stripped = strip_html_comments(body);

    let mut in_whats_new = false;
    let mut found_whats_new = false;
    let mut is_install_only = false;
    let mut whats_new_lines: Vec<String> = Vec::new();
    let mut generic_lines: Vec<String> = Vec::new();

    for raw_line in stripped.lines() {
        let trimmed = raw_line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("commit sumber terverifikasi:") || lower.starts_with("### windows x64") {
            is_install_only = true;
        }
        if trimmed.starts_with("### ") || trimmed.starts_with("## ") {
            if in_whats_new {
                break;
            }
            if lower.contains("what's new") || lower.contains("yang baru") {
                in_whats_new = true;
                found_whats_new = true;
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        let content = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .unwrap_or(trimmed);
        let cleaned = clean_markdown_text(content);
        if cleaned.is_empty() {
            continue;
        }
        if in_whats_new {
            let entry = classify_change_line(content, None);
            if !entry.text.is_empty() {
                whats_new_lines.push(format!("• {}", entry.text));
            }
        } else {
            generic_lines.push(cleaned);
        }
    }

    let chosen = if found_whats_new {
        whats_new_lines
    } else if is_install_only {
        return None;
    } else {
        generic_lines
    };

    if chosen.is_empty() {
        return None;
    }

    let mut out = String::new();
    let mut truncated = false;
    for (idx, line) in chosen.iter().enumerate() {
        if idx >= max_lines {
            truncated = true;
            break;
        }
        let sep_len = usize::from(!out.is_empty());
        let line_chars = line.chars().count();
        let cur_chars = out.chars().count();
        if cur_chars + sep_len + line_chars > max_chars {
            let budget = max_chars.saturating_sub(cur_chars + sep_len + 1);
            if budget > 0 {
                if !out.is_empty() {
                    out.push('\n');
                }
                let slice: String = line.chars().take(budget).collect();
                out.push_str(slice.trim_end());
            }
            truncated = true;
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }

    if truncated && !out.is_empty() {
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_embedded_changelog_latest_three_versions_without_comments() {
        let releases = applicable_changelog_releases(EMBEDDED_CHANGELOG, "0.3.6", 3);
        assert_eq!(releases.len(), 3);
        assert_eq!(releases[0].version, "0.3.6");
        assert_eq!(releases[1].version, "0.3.5");
        assert_eq!(releases[2].version, "0.3.4");
        assert_eq!(releases[0].entries[0].category, ChangeCategory::New);
        assert_eq!(releases[1].entries[0].category, ChangeCategory::Fixed);
        assert_eq!(releases[2].entries[0].category, ChangeCategory::Fixed);
        for rel in &releases {
            for entry in &rel.entries {
                assert!(!entry.text.contains("<!--"));
                assert!(!entry.text.contains("release-pr"));
                assert!(!entry.text.contains("(#"));
            }
        }
    }

    #[test]
    fn classifies_conventional_commit_categories_and_fallback() {
        assert_eq!(
            classify_change_line("feat(ui): add open mode toggle (#40)", None),
            ChangeEntry {
                category: ChangeCategory::New,
                text: "Add open mode toggle".into(),
            }
        );
        assert_eq!(
            classify_change_line("perf(compositor): cut redraw latency", None).category,
            ChangeCategory::Improved
        );
        assert_eq!(
            classify_change_line("fix(win32): guard maximized restore", None).category,
            ChangeCategory::Fixed
        );
        assert_eq!(
            classify_change_line("remove(ui): drop placeholder emblem", None).category,
            ChangeCategory::Removed
        );
        assert_eq!(
            classify_change_line("codex/laguna native patch (#29)", None),
            ChangeEntry {
                category: ChangeCategory::Note,
                text: "Laguna native patch".into(),
            }
        );
    }

    #[test]
    fn release_preview_extracts_whats_new_and_falls_back_for_install_only_body() {
        let future_body = "\
## GogoIsland v0.3.7 (Pre-release · Prototipe)

### What's New

- feat(ui): click mode and maximized auto-hide (#41)
- fix(settings): restore authentic Gogo mascot icon (#42)

### Windows x64 (Rust Native)

Commit sumber terverifikasi: `abc1234`
- SHA-256 Installer: `deadbeef`
";
        let preview = sanitize_release_preview(future_body, 420, 8).expect("should extract");
        assert!(preview.contains("Click mode and maximized auto-hide"));
        assert!(preview.contains("Restore authentic Gogo mascot icon"));
        assert!(!preview.contains("Commit sumber terverifikasi"));
        assert!(!preview.contains("deadbeef"));

        let legacy_install_only = "\
## GogoIsland v0.3.6 (Pre-release · Prototipe)

### Windows x64 (Rust Native)

Commit sumber terverifikasi: `abc1234`

Buka **Settings -> Tentang** untuk memeriksa pembaruan.
";
        assert_eq!(sanitize_release_preview(legacy_install_only, 420, 8), None);
    }

    #[test]
    fn release_preview_is_bounded_and_strips_markdown() {
        let long = format!(
            "### What's New\n\n- **Bold** `code` [docs](https://example.com) {}\n",
            "word ".repeat(60)
        );
        let preview = sanitize_release_preview(&long, 80, 3).unwrap();
        assert!(preview.chars().count() <= 81);
        assert!(preview.ends_with('…'));
        assert!(!preview.contains("**"));
        assert!(!preview.contains('`'));
        assert!(!preview.contains("https://"));
    }

    #[test]
    fn parses_release_please_and_legacy_headings() {
        let md = "\
# Changelog

## [0.5.0](https://github.com/ajimikoo/Gogo/compare/v0.4.0...v0.5.0) (2026-12-21)

### Added

* **today:** inline calendar and time picker ([abc1234](https://github.com/ajimikoo/Gogo/commit/abc1234))

### Fixed

* **notes:** keep hover plate behind clipboard row text

## 0.4.1 (2026-12-20)

### Fixed

* patch fix

## [v0.4.0] (Pre-release · Prototipe)

- feat(ui): legacy entry (#36)
";
        let releases = applicable_changelog_releases(md, "0.5.0", 3);
        assert_eq!(releases.len(), 3);
        assert_eq!(releases[0].version, "0.5.0");
        assert_eq!(releases[0].date.as_deref(), Some("2026-12-21"));
        assert_eq!(releases[0].entries[0].category, ChangeCategory::New);
        assert_eq!(releases[0].entries[1].category, ChangeCategory::Fixed);
        assert_eq!(releases[1].version, "0.4.1");
        assert_eq!(releases[1].date.as_deref(), Some("2026-12-20"));
        assert_eq!(releases[2].version, "0.4.0");
        assert_eq!(releases[2].date, None);
    }

    #[test]
    fn unseen_changelog_badge_avoids_first_run_false_positive() {
        assert!(!has_unseen_changelog("", "0.3.6"));
        assert!(!has_unseen_changelog("0.3.6", "0.3.6"));
        assert!(!has_unseen_changelog("v0.3.6", "0.3.6"));
        assert!(!has_unseen_changelog("0.4.0", "0.3.6"));
        assert!(has_unseen_changelog("0.3.5", "0.3.6"));
        assert!(has_unseen_changelog("v0.3.4", "0.3.6"));
    }
}
