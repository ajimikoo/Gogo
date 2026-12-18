# Final Renderer Recommendation — Sprint R04.3B

## Recommendation: **OUTCOME A — Adopt Rust + Slint Software Renderer for Sprint R05+**

> **Status**: Recommendation only. Default renderer is **unchanged** in R04.3B, neither candidate is eliminated, and `ADR-001` remains `Proposed` pending project owner decision.

## 1. Evidence Summary

1. **Decision Matrix (`build\audit-r04-3b\decision_matrix_verified.json`)**:
   - **Owner Baseline Weights (`30/15/15/15/10/10/5`)**: **Rust Slint `8.645`** vs **Rust Native Compositor `7.755`** (**`+0.890`** margin for Slint).
   - **Robustness**: Slint wins **all 4 sensitivity analyses** — including Low-RAM Student Laptop (`+1.375`), Motion-First 45% weight (`+0.535`), 20–30 Widget Maintainability (`+1.325`), and Equal Weights (`+1.114`).
2. **Alignment with Target Users (Students on 4–8 GB RAM Integrated-GPU Laptops)**:
   - Even after R04.3B's `-31.8%` private-commit optimization (`28.99 -> 19.76 MiB`), Compositor's structural Windows D3D11/D2D/DWrite/Composition floor (`17.14–19.76 MiB` commit + `9.18 MiB` DXGI local VRAM) remains **4.5x–5.1x heavier** than Slint (`3.85 MiB` commit, `0 MiB` VRAM).
   - Slint delivers **lower input-to-first-submit latency** across every batch (`P50 0.39–0.54 ms`, `P95 1.16–1.73 ms` vs Compositor `P50 0.75–1.47 ms`, `P95 2.50–8.01 ms`), zero deferred-collapse hit-region lag, zero GPU driver / device-loss failure surface, and declarative UI scalability for **20–30 future widgets**.
3. **What Compositor Proved (and Why It Is Still Valuable)**:
   - Compositor genuinely proved **3.3x–8.7x lower mean CPU/frame** during active animations, `0` per-frame shell rasterization, `0` animation creations after warmup, and `4.6x` fewer timer arms during transitions.
   - If the project owner later prioritizes 120–240 Hz displays or desktop-composited blur/glass effects over 4–8 GB RAM footprint and widget velocity, the R04.3B compositor codebase is clean, stress-verified, and ready to keep as an opt-in `--renderer compositor` backend.

## 2. Recommended Next Steps (Upon Owner Approval)
1. Owner runs interactive desktop WGC & `receiver.exe` spot-check (commands in `FINAL_MOTION_VALIDATION.md` & `COMPOSITOR_INPUT_ARCHITECTURE.md`) to confirm subjective feel on their display.
2. Owner updates `ADR-001` from `Proposed` to `Accepted` with chosen outcome (`A`, `B`, or `C`).
3. Only after owner approval, proceed to Sprint R05.
