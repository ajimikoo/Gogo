# Migration Guide: C++20 / Slint → Rust Native (Sprint R05)

## Summary of Changes

Sprint R05 completed the permanent migration of GogoIsland to a single **Rust Native (`Windows.UI.Composition`)** implementation at the repository root:

1. **Root Promotion**: Moved the Rust project from `rust/` to the repository root (`D:\GogoIsland`).
2. **Removed Legacy C++20**: Deleted C++20 `src/`, `tests/`, `tools/release_tool.cpp`, `CMakeLists.txt`, and `cmake/`.
3. **Removed Slint & Legacy Native R04**: Deleted all `.slint` UI files, `slint`/`slint-build` crates, `src/ui/overlay.rs`, `src/ui/slint_platform.rs`, and `src/render/native/` (after extracting WGC capture to `src/render/compositor/capture.rs`).
4. **Removed Renderer Switching**: Removed `render::Selection`, `renderer.txt`, and `--renderer <slint|native|compositor>` CLI flags (passing `--renderer` now exits with a clear error).
5. **Native Win32 Settings Window**: Replaced `ui/settings.slint` with a pure Win32 dark-mode native dialog (`src/ui/settings_window.rs`).
6. **Unified Tooling & CI**: Replaced CMake/dual-CI workflows with `build.ps1`, `tools/release.ps1`, and a single Rust Native `ci.yml`.

## Historical Rollback Reference

- **Last C++20 production tag**: `v0.2.0` (`origin/main` head `68da5d355d1cd99585734cf6dbd87ffb07c3feae`)
- **Pre-R05 Rust R04.3B baseline commit**: `7437d579afcc99129dfe488a77fbcd051637313a`
- **Archived evaluation reports**: preserved in Git history at commit `1cb9858` (`docs/archive/rust-rewrite/`)
- **Local ignored audit archive**: `artifacts/archive/build-pre-r05/` (untracked, ignored by `.gitignore`)
