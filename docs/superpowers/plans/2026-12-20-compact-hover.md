# Compact hover and display scaling Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Use three DPI-aware sizes, make Compact hover-only and show a passive low battery alert.

**Architecture:** Keep DPI conversion in the monitor projection. Derive pointer and focus targets from native geometry and mirror the same behavior in both HTML previews.

**Tech Stack:** Rust, Win32, Windows.UI.Composition, HTML and JavaScript previews.

**Spec:** User-approved interaction revision, 2026-12-20, below.

## Global Constraints

90%, 100% (default), 120% on every screen. Keep Expanded controls and actionable notifications. No new runtime dependencies. Preserve unrelated local design edits.

## Review Focus

- Old `auto` settings open at 100%.
- Moving between displays applies DPI exactly once.
- Cover and waveform hover use the same delay as the clock.
- Clicks on a Compact countdown cannot change timer state.
- Battery alerts expire once and reveal pending Pomodoro controls.

### Task 1: Scale

- [x] Test default and legacy `auto` migration in `tests/core_tests.rs` and `src/platform/settings_store.rs`.
- [x] Confirm the old default fails `cargo test --locked scale`.
- [x] Remove display-type compensation and the fourth choice. Keep `PanelScale::factor(self) -> f32` and test 1.0 and 1.25 DPI.
- [x] Rerun scale tests and commit the scale change.

### Task 2: Compact input

- [x] Test focus, cover, waveform and timer targets in `tests/laguna.rs` and `src/shell/interaction.rs`.
- [x] Confirm the old hit zone fails `cargo test --locked compact`.
- [x] Remove Compact actions and hover exclusions. Keep static paused bars, timer ring, countdown and Expanded controls.
- [x] Rerun Compact tests and commit the interaction change.

### Task 3: Battery and previews

- [x] Test 44 DIP, no action targets, expiry and recovery of pending activities.
- [x] Confirm the old 82 DIP persistent layout fails `cargo test --locked battery`.
- [x] Expire the warning once after 4000 ms and remove battery actions.
- [x] Update `docs/design/laguna_activity_first.html` and the embedded copy in `docs/design/laguna_motion_lab.html`. Check Compact hover, inactive clicks, battery expiry, call actions and Pomodoro completion in both previews.
- [x] Run `cargo test --locked battery`, all AGENTS.md verification commands, inspect native snapshots, and relaunch the release. Commit scoped native changes and keep existing untracked previews in place.
