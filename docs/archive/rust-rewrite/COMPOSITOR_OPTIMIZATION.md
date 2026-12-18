# Compositor Optimization Summary (Sprint R04.2)

## R04.3A update

A non-blocking message drain alone reduced local R04.2 required P95 from 16.299 to 0.586 ms with nearly identical creation counts. The earlier animation stage bundled several operations. Attributing its entirety to factory calls was unjustified. [Latency investigation](COMPOSITOR_LATENCY_INVESTIGATION.md) separates the accelerated and pumped loops. [Animation architecture](COMPOSITOR_ANIMATION_ARCHITECTURE.md) describes the retained progress, reveal channels, pooled bindings and reusable definitions that supersede the R04.2 recommendations below.

## Implemented Optimizations

1. **Pooled Retained Layer Lifecycle (`content.rs`)**: Replaced per-transition `CreateSpriteVisual` / destroy churn with a retained `HashMap<ElementId, RetainedLayer>` pool toggled via `SetIsVisible(true/false)`. Across 480 benchmark transitions: **`9,394` pool reuses** vs only **`55` layer creations**.
2. **Bounded Shared Caches (`d2d.rs`)**:
   - `BrushCache` (cap `64`): `242` hits, **`1` creation** across 480 transitions.
   - `TextFormatCache` (cap `64`): shared DirectWrite `IDWriteTextFormat` instances.
   - `SurfaceCache` (LRU cap `72`): **`1,777` hits**, **`95` misses** across 480 transitions; cut `d2d_begin_draw` and `surface_creations` by **97%**.
   - `CoverLru` (cap `4`): bounded album artwork GPU surface retention.
3. **RAII Direct2D Draw Guard (`d2d.rs`)**: `D2dDrawGuard` strictly drops `ID2D1DeviceContext` before `ICompositionDrawingSurfaceInterop::EndDraw()` even on error paths, guaranteeing balanced pairing (`Begin == End`).
4. **Deferred Collapse Region Shrink (`region.rs`)**: Exact symmetric concave-shoulder `CreatePolygonRgn` with 1 px AA padding. Expanding applies immediately; collapsing defers shrink until `ShellTaskId::CompositorSettle` fires (`region_clip_prevented=869`, `set_window_rgn_calls`: `721 -> 62`, **-91.4%**).
5. **Stage-Latency Profiling (`counters.rs`)**: Added microsecond accumulators across shell, region, scene build, content sync, D2D draw, and animation submit.

## Stage Profile — Batch 1 (480 transitions)

| Stage | Total (`us`) | Per-tx Mean (`ms`) | Share of `content_sync` |
| --- | ---: | ---: | ---: |
| `stage_scene_build_us` | `4,235` | `0.009` | 0.1% |
| `stage_d2d_draw_us` | `21,715` | `0.045` | 0.7% |
| `stage_region_us` | `36,191` | `0.075` | — |
| `stage_shell_us` | `1,667,823` | `3.475` | — |
| `stage_anim_submit_us` | `3,208,158` | `6.684` | **97.1%** |
| `stage_content_sync_us` | `3,305,013` | `6.885` | 100.0% |

## Key Engineering Finding

D2D painting, scene building, and Win32 region management are already fast (< 0.15 ms combined per transition). **Over 97% of `content_sync` time is WinRT `Windows.UI.Composition` animation creation & submission overhead** (`25,378` `Create*KeyFrameAnimation` / `StartAnimation` calls ≈ `126 us` per call).

Recommended next step for R04.3 if Compositor continues:
- Replace per-element `StartAnimation` calls with **shared `CompositionPropertySet` expressions** bound once at layer creation (matching how `RetainedShell` works), reducing per-transition animation allocations from ~53 to **1–4**.
- Reuse pre-allocated `ScalarKeyFrameAnimation` / `Vector3KeyFrameAnimation` templates instead of calling `Create*KeyFrameAnimation` per layer per transition.
