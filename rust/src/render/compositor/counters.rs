//! Atomic operation counters for proving compositor independence (`--compositor-proof`)
//! and measuring per-transition CPU/GPU resource work in Sprint R04.1.

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompositorStats {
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
    pub property_updates: u64,
    pub layer_sync_calls: u64,
    pub rebuilds: u64,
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
            property_updates: self
                .property_updates
                .saturating_sub(earlier.property_updates),
            layer_sync_calls: self
                .layer_sync_calls
                .saturating_sub(earlier.layer_sync_calls),
            rebuilds: self.rebuilds.saturating_sub(earlier.rebuilds),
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
    pub property_updates: AtomicU64,
    pub layer_sync_calls: AtomicU64,
    pub rebuilds: AtomicU64,
}

impl CounterBank {
    #[inline]
    pub fn inc(c: &AtomicU64) {
        c.fetch_add(1, Ordering::Relaxed);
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
            property_updates: self.property_updates.load(Ordering::Relaxed),
            layer_sync_calls: self.layer_sync_calls.load(Ordering::Relaxed),
            rebuilds: self.rebuilds.load(Ordering::Relaxed),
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
        self.property_updates.store(0, Ordering::Relaxed);
        self.layer_sync_calls.store(0, Ordering::Relaxed);
        self.rebuilds.store(0, Ordering::Relaxed);
    }
}
