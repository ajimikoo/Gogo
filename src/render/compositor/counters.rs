//! Atomic operation counters and stage-latency accumulators for proving compositor
//! independence (`--compositor-proof`), measuring per-transition CPU/GPU resource work,
//! and profiling first-submit stages in Sprint R04.2.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompositorStats {
    // Core R04.1 counters (preserved for apples-to-apples R04.1 vs R04.2 comparison)
    pub app_render_calls: u64,
    pub d2d_begin_draw_calls: u64,
    pub d2d_end_draw_calls: u64,
    pub shell_raster_ops: u64,
    pub surface_creations: u64,
    pub surface_reuses: u64,
    pub surface_uploads: u64,
    pub geometry_recreations: u64,
    pub set_window_rgn_calls: u64,
    pub set_window_pos_calls: u64,
    pub animation_creations: u64,
    pub animation_starts: u64,
    pub property_updates: u64,
    pub layer_sync_calls: u64,
    pub rebuilds: u64,
    // R04.2 optimization, resource lifecycle & correctness counters
    pub surface_cache_hits: u64,
    pub surface_cache_misses: u64,
    pub surface_cache_evictions: u64,
    pub brush_cache_hits: u64,
    pub brush_cache_creations: u64,
    pub layer_pool_reuses: u64,
    pub layer_creations: u64,
    pub layer_hides: u64,
    pub deferred_region_shrinks: u64,
    pub region_clip_prevented: u64,
    pub reversal_retargets: u64,
    // R04.2 stage-latency accumulators (microseconds)
    pub stage_shell_us: u64,
    pub stage_region_us: u64,
    pub stage_scene_build_us: u64,
    pub stage_content_sync_us: u64,
    pub stage_d2d_draw_us: u64,
    pub stage_anim_submit_us: u64,
}

impl CompositorStats {
    pub fn delta_since(self, earlier: Self) -> Self {
        Self {
            app_render_calls: self
                .app_render_calls
                .saturating_sub(earlier.app_render_calls),
            d2d_begin_draw_calls: self
                .d2d_begin_draw_calls
                .saturating_sub(earlier.d2d_begin_draw_calls),
            d2d_end_draw_calls: self
                .d2d_end_draw_calls
                .saturating_sub(earlier.d2d_end_draw_calls),
            shell_raster_ops: self
                .shell_raster_ops
                .saturating_sub(earlier.shell_raster_ops),
            surface_creations: self
                .surface_creations
                .saturating_sub(earlier.surface_creations),
            surface_reuses: self.surface_reuses.saturating_sub(earlier.surface_reuses),
            surface_uploads: self.surface_uploads.saturating_sub(earlier.surface_uploads),
            geometry_recreations: self
                .geometry_recreations
                .saturating_sub(earlier.geometry_recreations),
            set_window_rgn_calls: self
                .set_window_rgn_calls
                .saturating_sub(earlier.set_window_rgn_calls),
            set_window_pos_calls: self
                .set_window_pos_calls
                .saturating_sub(earlier.set_window_pos_calls),
            animation_creations: self
                .animation_creations
                .saturating_sub(earlier.animation_creations),
            animation_starts: self
                .animation_starts
                .saturating_sub(earlier.animation_starts),
            property_updates: self
                .property_updates
                .saturating_sub(earlier.property_updates),
            layer_sync_calls: self
                .layer_sync_calls
                .saturating_sub(earlier.layer_sync_calls),
            rebuilds: self.rebuilds.saturating_sub(earlier.rebuilds),
            surface_cache_hits: self
                .surface_cache_hits
                .saturating_sub(earlier.surface_cache_hits),
            surface_cache_misses: self
                .surface_cache_misses
                .saturating_sub(earlier.surface_cache_misses),
            surface_cache_evictions: self
                .surface_cache_evictions
                .saturating_sub(earlier.surface_cache_evictions),
            brush_cache_hits: self
                .brush_cache_hits
                .saturating_sub(earlier.brush_cache_hits),
            brush_cache_creations: self
                .brush_cache_creations
                .saturating_sub(earlier.brush_cache_creations),
            layer_pool_reuses: self
                .layer_pool_reuses
                .saturating_sub(earlier.layer_pool_reuses),
            layer_creations: self.layer_creations.saturating_sub(earlier.layer_creations),
            layer_hides: self.layer_hides.saturating_sub(earlier.layer_hides),
            deferred_region_shrinks: self
                .deferred_region_shrinks
                .saturating_sub(earlier.deferred_region_shrinks),
            region_clip_prevented: self
                .region_clip_prevented
                .saturating_sub(earlier.region_clip_prevented),
            reversal_retargets: self
                .reversal_retargets
                .saturating_sub(earlier.reversal_retargets),
            stage_shell_us: self.stage_shell_us.saturating_sub(earlier.stage_shell_us),
            stage_region_us: self.stage_region_us.saturating_sub(earlier.stage_region_us),
            stage_scene_build_us: self
                .stage_scene_build_us
                .saturating_sub(earlier.stage_scene_build_us),
            stage_content_sync_us: self
                .stage_content_sync_us
                .saturating_sub(earlier.stage_content_sync_us),
            stage_d2d_draw_us: self
                .stage_d2d_draw_us
                .saturating_sub(earlier.stage_d2d_draw_us),
            stage_anim_submit_us: self
                .stage_anim_submit_us
                .saturating_sub(earlier.stage_anim_submit_us),
        }
    }
}

#[derive(Default)]
pub struct CounterBank {
    pub app_render_calls: AtomicU64,
    pub d2d_begin_draw_calls: AtomicU64,
    pub d2d_end_draw_calls: AtomicU64,
    pub shell_raster_ops: AtomicU64,
    pub surface_creations: AtomicU64,
    pub surface_reuses: AtomicU64,
    pub surface_uploads: AtomicU64,
    pub geometry_recreations: AtomicU64,
    pub set_window_rgn_calls: AtomicU64,
    pub set_window_pos_calls: AtomicU64,
    pub animation_creations: AtomicU64,
    pub animation_starts: AtomicU64,
    pub property_updates: AtomicU64,
    pub layer_sync_calls: AtomicU64,
    pub rebuilds: AtomicU64,
    pub surface_cache_hits: AtomicU64,
    pub surface_cache_misses: AtomicU64,
    pub surface_cache_evictions: AtomicU64,
    pub brush_cache_hits: AtomicU64,
    pub brush_cache_creations: AtomicU64,
    pub layer_pool_reuses: AtomicU64,
    pub layer_creations: AtomicU64,
    pub layer_hides: AtomicU64,
    pub deferred_region_shrinks: AtomicU64,
    pub region_clip_prevented: AtomicU64,
    pub reversal_retargets: AtomicU64,
    pub stage_shell_us: AtomicU64,
    pub stage_region_us: AtomicU64,
    pub stage_scene_build_us: AtomicU64,
    pub stage_content_sync_us: AtomicU64,
    pub stage_d2d_draw_us: AtomicU64,
    pub stage_anim_submit_us: AtomicU64,
}

impl CounterBank {
    #[inline]
    pub fn inc(c: &AtomicU64) {
        c.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn add(c: &AtomicU64, delta: u64) {
        c.fetch_add(delta, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> CompositorStats {
        CompositorStats {
            app_render_calls: self.app_render_calls.load(Ordering::Relaxed),
            d2d_begin_draw_calls: self.d2d_begin_draw_calls.load(Ordering::Relaxed),
            d2d_end_draw_calls: self.d2d_end_draw_calls.load(Ordering::Relaxed),
            shell_raster_ops: self.shell_raster_ops.load(Ordering::Relaxed),
            surface_creations: self.surface_creations.load(Ordering::Relaxed),
            surface_reuses: self.surface_reuses.load(Ordering::Relaxed),
            surface_uploads: self.surface_uploads.load(Ordering::Relaxed),
            geometry_recreations: self.geometry_recreations.load(Ordering::Relaxed),
            set_window_rgn_calls: self.set_window_rgn_calls.load(Ordering::Relaxed),
            set_window_pos_calls: self.set_window_pos_calls.load(Ordering::Relaxed),
            animation_creations: self.animation_creations.load(Ordering::Relaxed),
            animation_starts: self.animation_starts.load(Ordering::Relaxed),
            property_updates: self.property_updates.load(Ordering::Relaxed),
            layer_sync_calls: self.layer_sync_calls.load(Ordering::Relaxed),
            rebuilds: self.rebuilds.load(Ordering::Relaxed),
            surface_cache_hits: self.surface_cache_hits.load(Ordering::Relaxed),
            surface_cache_misses: self.surface_cache_misses.load(Ordering::Relaxed),
            surface_cache_evictions: self.surface_cache_evictions.load(Ordering::Relaxed),
            brush_cache_hits: self.brush_cache_hits.load(Ordering::Relaxed),
            brush_cache_creations: self.brush_cache_creations.load(Ordering::Relaxed),
            layer_pool_reuses: self.layer_pool_reuses.load(Ordering::Relaxed),
            layer_creations: self.layer_creations.load(Ordering::Relaxed),
            layer_hides: self.layer_hides.load(Ordering::Relaxed),
            deferred_region_shrinks: self.deferred_region_shrinks.load(Ordering::Relaxed),
            region_clip_prevented: self.region_clip_prevented.load(Ordering::Relaxed),
            reversal_retargets: self.reversal_retargets.load(Ordering::Relaxed),
            stage_shell_us: self.stage_shell_us.load(Ordering::Relaxed),
            stage_region_us: self.stage_region_us.load(Ordering::Relaxed),
            stage_scene_build_us: self.stage_scene_build_us.load(Ordering::Relaxed),
            stage_content_sync_us: self.stage_content_sync_us.load(Ordering::Relaxed),
            stage_d2d_draw_us: self.stage_d2d_draw_us.load(Ordering::Relaxed),
            stage_anim_submit_us: self.stage_anim_submit_us.load(Ordering::Relaxed),
        }
    }

    pub fn reset(&self) {
        self.app_render_calls.store(0, Ordering::Relaxed);
        self.d2d_begin_draw_calls.store(0, Ordering::Relaxed);
        self.d2d_end_draw_calls.store(0, Ordering::Relaxed);
        self.shell_raster_ops.store(0, Ordering::Relaxed);
        self.surface_creations.store(0, Ordering::Relaxed);
        self.surface_reuses.store(0, Ordering::Relaxed);
        self.surface_uploads.store(0, Ordering::Relaxed);
        self.geometry_recreations.store(0, Ordering::Relaxed);
        self.set_window_rgn_calls.store(0, Ordering::Relaxed);
        self.set_window_pos_calls.store(0, Ordering::Relaxed);
        self.animation_creations.store(0, Ordering::Relaxed);
        self.animation_starts.store(0, Ordering::Relaxed);
        self.property_updates.store(0, Ordering::Relaxed);
        self.layer_sync_calls.store(0, Ordering::Relaxed);
        self.rebuilds.store(0, Ordering::Relaxed);
        self.surface_cache_hits.store(0, Ordering::Relaxed);
        self.surface_cache_misses.store(0, Ordering::Relaxed);
        self.surface_cache_evictions.store(0, Ordering::Relaxed);
        self.brush_cache_hits.store(0, Ordering::Relaxed);
        self.brush_cache_creations.store(0, Ordering::Relaxed);
        self.layer_pool_reuses.store(0, Ordering::Relaxed);
        self.layer_creations.store(0, Ordering::Relaxed);
        self.layer_hides.store(0, Ordering::Relaxed);
        self.deferred_region_shrinks.store(0, Ordering::Relaxed);
        self.region_clip_prevented.store(0, Ordering::Relaxed);
        self.reversal_retargets.store(0, Ordering::Relaxed);
        self.stage_shell_us.store(0, Ordering::Relaxed);
        self.stage_region_us.store(0, Ordering::Relaxed);
        self.stage_scene_build_us.store(0, Ordering::Relaxed);
        self.stage_content_sync_us.store(0, Ordering::Relaxed);
        self.stage_d2d_draw_us.store(0, Ordering::Relaxed);
        self.stage_anim_submit_us.store(0, Ordering::Relaxed);
    }
}
