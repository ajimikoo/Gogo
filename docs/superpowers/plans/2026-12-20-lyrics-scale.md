# Lyrics and monitor scaling Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Improve monitor legibility, YouTube matching, playback sync and lyric movement.

**Architecture:** Resolve scale at the monitor boundary. Validate online candidates in the existing worker and animate retained text children.

**Tech Stack:** Rust 2021, Win32, DirectWrite, Windows.UI.Composition.

**Spec:** `docs/superpowers/specs/2026-12-20-lyrics-scale-design.md`

## Global Constraints

13 DIP Compact lyrics. No new dependencies, idle polling, version changes or writes to unrelated settings. Preserve reduced motion and online consent.

## Review Focus

- Unknown monitor type uses 100% in Auto.
- Legacy scale values round-trip.
- Browser identity alone cannot identify YouTube.
- Equal-duration covers cannot steal original lyrics.
- Backward seeks must clear stale lines.

---

### Task 1: Scale

Files: `src/core/{model,layout}.rs`, `src/platform/{win_util,settings_store}.rs`, `src/app.rs`, `src/app/{widgets,input}.rs`, `src/shell/geometry.rs`, `src/ui/settings_window.rs`, `tests/core_tests.rs`.

- [ ] Add `auto_scale_per_monitor` asserting `PanelScale::Auto.resolve(Some(true),1.25)==PanelScale::Small`, external 1.0 resolves Large, unknown resolves Standard. Test explicit factors and JSON `small`, `standard`, `large`, `auto`.
- [ ] Run `cargo test --locked auto_scale` and confirm missing Auto.
- [ ] Implement `PanelScale::resolve(self, internal: Option<bool>, dpi: f32) -> Self`. Use active display paths to identify internal panels. Apply Small on internal high DPI, Large on external 100%, Standard otherwise. Resolve once for geometry, text and input. Keep raw selection for persistence, localize all four choices and replace 115% with 120%.
- [ ] Rerun scale and geometry tests; check monitor switching and Settings round-trip. Commit only these paths.

### Task 2: Lookup and playback

Files: `src/platform/{lyrics_bridge,gsmtc}.rs`, `src/core/state_machine.rs`, `src/widgets/music/mod.rs`, `tests/core_tests.rs`.

- [ ] Add `video_match` fixtures for official video, ambiguous browser, podcast, mismatched artist at equal duration, live version, stale cache and Spotify. Add `lyric_seek` assertions for previous line after rewind, pause and resume.
- [ ] Run `cargo test --locked video_match` and `cargo test --locked lyric_seek`; record failures.
- [ ] Pass source metadata from `MediaTrack` into `Request`. Implement `video_match(req: &Request, candidate: &serde_json::Value) -> bool` checking normalized artist/title, version and duration within three seconds. Reject nonmusic before network. Scope cached video matches to duration and consent. Preserve local files and Spotify. Recalculate active index and next lyric deadline on timeline changes.
- [ ] Rerun both filters and `cargo test --locked lyrics_bridge`; commit only these paths when green.

### Task 3: Motion and delivery

Files: `src/render/compositor/{content,mod,widgets}.rs`, `src/ui/view_model.rs`, `src/app/widgets.rs`.

- [ ] Test `lyric_motion` for Compact 300 ms, Expanded 380 ms, reduced motion and skipped lines returning no movement. Extend WGC coverage to verify intermediate positions.
- [ ] Run `cargo test --locked lyric_motion` and confirm missing timing policy.
- [ ] Implement `lyric_motion(id: ElementId, reduced: bool, adjacent: bool) -> Option<u64>`. Use retained child offsets and opacity with measured row distances for adjacent lines. Keep timer animation at 165 ms.
- [ ] Run `cargo fmt --all -- --check`, `cargo check --locked`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`, `cargo test --locked --lib -- --ignored --test-threads=1`, `.\build.ps1 -Config Release -Package`. Require successful exits.
- [ ] Stop the old app, back up the active settings, change only scale to Auto, relaunch and verify both monitors. Commit scoped motion changes after native verification.
