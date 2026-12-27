//! Exact symmetric concave-shoulder Win32 input region builder and deferred
//! collapse-shrink state machine for Sprint R04.2.
//!
//! Solves the R04.1 collapse-clipping defect:
//! - In R04.1, calling `SetWindowRgn` immediately on collapse shrank the Win32
//!   clip region to the compact target while the compositor was still animating
//!   down from the expanded island, hard-clipping visible output.
//! - In R04.2:
//!   1. Expanding or moving outside the active region applies the union/target
//!      region immediately (1 `SetWindowRgn(..., false)` call, 0 per-frame calls).
//!   2. Collapsing inside the active region **defers** the shrink until the
//!      compositor animation completes (scheduled via one-shot
//!      `ShellTaskId::CompositorSettle`), guaranteeing **zero visual clipping**
//!      during collapse and **true cross-process click-through** once settled.
//!   3. Mid-flight reversal (re-expanding before settle) cancels the pending
//!      shrink with **zero extra `SetWindowRgn` calls**.
//!   4. Notch mode uses an exact symmetric concave-shoulder `CreatePolygonRgn`
//!      with a 1 px outward AA margin so rounded corners and shoulders are never
//!      hard-clipped.

use super::counters::CounterBank;
use super::shell::ShellTarget;
use std::time::{Duration, Instant};
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{
            CreatePolygonRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, WINDING,
        },
    },
};

/// Extra guard margin (ms) after the nominal compositor animation duration before
/// applying a deferred collapse shrink, ensuring the last DWM frame has presented.
const SETTLE_GUARD_MS: u64 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RegionKey {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub r: i32,
    /// `>= 0` for Notch concave shoulder width; `-1` for Capsule.
    pub s: i32,
    /// Notch concave shoulder height (0 for Capsule).
    pub sh: i32,
}

impl RegionKey {
    pub(super) fn from_target(t: ShellTarget) -> Self {
        let is_notch = t.notch > 0.5;
        let s = if is_notch {
            t.s.round().max(0.0) as i32
        } else {
            -1
        };
        let sh = if is_notch {
            t.sh.round().max(t.s.round().max(0.0)) as i32
        } else {
            0
        };
        Self {
            x: t.x.floor() as i32,
            y: t.y.floor() as i32,
            w: t.w.ceil().max(1.0) as i32,
            h: t.h.ceil().max(1.0) as i32,
            r: t.r.round().max(0.0) as i32,
            s,
            sh,
        }
    }

    /// Bounding box including concave shoulders (if Notch).
    fn outer_bounds(self) -> (i32, i32, i32, i32) {
        let pad_x = self.s.max(0);
        (
            self.x - pad_x,
            self.y,
            self.x + self.w + pad_x,
            self.y + self.h,
        )
    }

    /// True if `self` completely covers `other` (including shoulders and corner radii).
    pub(super) fn encloses(self, other: Self) -> bool {
        let (ax0, ay0, ax1, ay1) = self.outer_bounds();
        let (bx0, by0, bx1, by1) = other.outer_bounds();
        // Require same shape family (notch vs capsule) so top corners never clip.
        let same_shape = (self.s >= 0) == (other.s >= 0);
        let corners_fit = self.r <= other.r
            || (self.x + self.r <= other.x && self.x + self.w - self.r >= other.x + other.w);
        let shoulders_fit =
            self.s <= 0 || self.s >= other.s || (self.x <= bx0 && self.x + self.w >= bx1);
        same_shape
            && corners_fit
            && shoulders_fit
            && ax0 <= bx0
            && ay0 <= by0
            && ax1 >= bx1
            && ay1 >= by1
    }

    /// Bounding union that safely contains both `self` and `other` during a lateral
    /// or cross-axis transition (e.g., narrow-tall -> wide-short) without clipping.
    pub(super) fn union_with(self, other: Self) -> Self {
        let (ax0, ay0, ax1, ay1) = self.outer_bounds();
        let (bx0, by0, bx1, by1) = other.outer_bounds();
        let x0 = ax0.min(bx0);
        let y0 = ay0.min(by0);
        let x1 = ax1.max(bx1);
        let y1 = ay1.max(by1);
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(1),
            h: (y1 - y0).max(1),
            r: 0,
            s: if other.s >= 0 { 0 } else { -1 },
            sh: 0,
        }
    }
}

/// Builds a compact, strictly symmetric concave-shoulder polygon for Notch mode
/// with a 1 px outward AA guard margin so `SetWindowRgn` never hard-clips Direct2D
/// or `ShapeVisual` antialiased outer edges.
pub(super) fn fill_input_region_points(points: &mut Vec<POINT>, key: RegionKey) {
    points.clear();
    let RegionKey {
        x,
        y,
        w,
        h,
        r,
        s,
        sh,
    } = key;
    if w <= 0 || h <= 0 {
        return;
    }
    let sh_eff = if s > 0 { sh.max(s) } else { 0 };
    let aa_pad = 1;
    let total_h = h + aa_pad;
    let row_inset = |row: i32| -> i32 {
        let clamped_row = row.min(h - 1);
        let t = clamped_row as f32 + 0.5;
        let arc = |rad: i32, d: f32| {
            let rf = rad as f32;
            rf - (rf * rf - d * d).max(0.0).sqrt()
        };
        let extent = (1.35 * r as f32)
            .min(w as f32 / 2.)
            .min((h - sh_eff) as f32);
        let inset = if s >= 0 && t > h as f32 - extent {
            extent * crate::core::layout::corner_y(1. - (h as f32 - t) / extent)
        } else if t > (h - r) as f32 {
            arc(r, t - (h - r) as f32)
        } else if s < 0 && t < r as f32 {
            arc(r, r as f32 - t)
        } else if s > 0 && sh_eff > 0 && t < sh_eff as f32 {
            -(s as f32) * (1.0 - crate::core::layout::shoulder_x(t / sh_eff as f32))
        } else {
            0.0
        };
        inset.round() as i32
    };

    for side in [false, true] {
        let mut prev_px: Option<i32> = None;
        for i in 0..total_h {
            let row = if side { total_h - i - 1 } else { i };
            let inset_px = row_inset(row);
            let px = if side {
                x + w - inset_px + aa_pad
            } else {
                x + inset_px - aa_pad
            };
            let next_same = i + 1 < total_h && {
                let next_row = if side { total_h - (i + 1) - 1 } else { i + 1 };
                let next_inset = row_inset(next_row);
                let next_px = if side {
                    x + w - next_inset + aa_pad
                } else {
                    x + next_inset - aa_pad
                };
                next_px == px
            };
            if prev_px == Some(px) && next_same {
                continue;
            }
            prev_px = Some(px);
            for offset in [side as i32, (!side) as i32] {
                points.push(POINT {
                    x: px,
                    y: y + row + offset,
                });
            }
        }
    }
}

fn apply_win32_region(hwnd: HWND, points: &mut Vec<POINT>, key: RegionKey) -> Result<()> {
    if key.w <= 0 || key.h <= 0 {
        return Ok(());
    }
    // SAFETY: HRGN ownership transfers to Win32 on successful SetWindowRgn.
    // `bRedraw = false` avoids GDI repaint flicker because DirectComposition owns presentation.
    unsafe {
        let hrgn = if key.s < 0 {
            let d = (key.r * 2 + 2).max(2);
            CreateRoundRectRgn(
                key.x - 1,
                key.y - 1,
                key.x + key.w + 2,
                key.y + key.h + 2,
                d,
                d,
            )
        } else {
            fill_input_region_points(points, key);
            if points.is_empty() {
                return Ok(());
            }
            CreatePolygonRgn(points, WINDING)
        };
        if hrgn.is_invalid() {
            return Err(windows::core::Error::from_thread());
        }
        if SetWindowRgn(hwnd, Some(hrgn), false) == 0 {
            let _ = DeleteObject(hrgn.into());
            return Err(windows::core::Error::from_thread());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RegionDecision {
    NoChange,
    ApplyNow(RegionKey),
    DeferShrink {
        final_key: RegionKey,
        settle_after_ms: u64,
    },
    ExpandThenShrink {
        immediate_key: RegionKey,
        final_key: RegionKey,
        settle_after_ms: u64,
    },
}

/// Tracks the currently active Win32 `HRGN` and any deferred post-animation shrink.
pub(super) struct RegionController {
    applied: Option<RegionKey>,
    pending_shrink: Option<(RegionKey, Instant)>,
    points: Vec<POINT>,
}

impl RegionController {
    pub(super) fn new() -> Self {
        Self {
            applied: None,
            pending_shrink: None,
            points: Vec::with_capacity(128),
        }
    }

    pub(super) fn reset(&mut self) {
        self.applied = None;
        self.pending_shrink = None;
    }

    pub(super) fn needs_initial_region(&self) -> bool {
        self.applied.is_none()
    }
    pub(super) fn pending_settle_delay_ms(&self) -> Option<u64> {
        let (_, deadline) = self.pending_shrink?;
        Some(
            deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u64,
        )
    }

    /// Pure decision logic (testable without an HWND).
    pub(super) fn plan_transition(&self, target: RegionKey, duration_ms: u64) -> RegionDecision {
        let Some(current) = self.applied else {
            return RegionDecision::ApplyNow(target);
        };
        if current == target {
            return RegionDecision::NoChange;
        }
        if duration_ms == 0 {
            return RegionDecision::ApplyNow(target);
        }
        if current.encloses(target) {
            // Shrinking inside current region: keep the larger region until the collapse
            // animation settles so visible pixels are never hard-clipped by Win32.
            return RegionDecision::DeferShrink {
                final_key: target,
                settle_after_ms: duration_ms.saturating_add(SETTLE_GUARD_MS),
            };
        }
        if target.encloses(current) {
            // Pure expansion: target encloses current, so apply target immediately.
            return RegionDecision::ApplyNow(target);
        }
        // Mixed transition (e.g., shape switch or orthogonal resize): apply union now
        // so neither start nor end clips during flight, then tighten on settle.
        RegionDecision::ExpandThenShrink {
            immediate_key: current.union_with(target),
            final_key: target,
            settle_after_ms: duration_ms.saturating_add(SETTLE_GUARD_MS),
        }
    }

    /// Pure decision logic with an optional elastic overshoot peak region.
    /// Computes at most one immediate `SetWindowRgn` call covering both the
    /// current region and overshoot peak, then defers shrinking to `final_key`
    /// until the animation settles.
    pub(super) fn plan_transition_with_peak(
        &self,
        final_key: RegionKey,
        peak_key: Option<RegionKey>,
        duration_ms: u64,
    ) -> RegionDecision {
        let Some(peak) = peak_key.filter(|p| *p != final_key && duration_ms > 0) else {
            return self.plan_transition(final_key, duration_ms);
        };
        let settle_after_ms = duration_ms.saturating_add(SETTLE_GUARD_MS);
        let Some(current) = self.applied else {
            let immediate_key = if peak.encloses(final_key) {
                peak
            } else {
                peak.union_with(final_key)
            };
            return RegionDecision::ExpandThenShrink {
                immediate_key,
                final_key,
                settle_after_ms,
            };
        };
        if current.encloses(peak) && current.encloses(final_key) {
            return if current == final_key {
                RegionDecision::NoChange
            } else {
                RegionDecision::DeferShrink {
                    final_key,
                    settle_after_ms,
                }
            };
        }
        let mut immediate_key = if peak.encloses(current) {
            peak
        } else {
            current.union_with(peak)
        };
        if !immediate_key.encloses(final_key) {
            immediate_key = immediate_key.union_with(final_key);
        }
        if immediate_key == final_key {
            RegionDecision::ApplyNow(final_key)
        } else {
            RegionDecision::ExpandThenShrink {
                immediate_key,
                final_key,
                settle_after_ms,
            }
        }
    }

    /// Updates the Win32 region for a new `ShellTarget` with an optional elastic
    /// overshoot peak, applying `SetWindowRgn` at most once per transition.
    /// Returns `Some(delay_ms)` if a one-shot settle timer should be armed.
    pub(super) fn on_target_with_peak(
        &mut self,
        hwnd: HWND,
        target: ShellTarget,
        peak_target: Option<ShellTarget>,
        duration_ms: u64,
        counters: &CounterBank,
    ) -> Result<Option<u64>> {
        let final_key = RegionKey::from_target(target);
        let peak_key = peak_target.map(RegionKey::from_target);
        match self.plan_transition_with_peak(final_key, peak_key, duration_ms) {
            RegionDecision::NoChange => {
                // If we were about to shrink back to something smaller, cancel that shrink
                // because we just reversed back to the already-applied larger region!
                self.pending_shrink = None;
                Ok(None)
            }
            RegionDecision::ApplyNow(k) => {
                self.pending_shrink = None;
                apply_win32_region(hwnd, &mut self.points, k)?;
                CounterBank::inc(&counters.set_window_rgn_calls);
                self.applied = Some(k);
                Ok(None)
            }
            RegionDecision::DeferShrink {
                final_key,
                settle_after_ms,
            } => {
                CounterBank::inc(&counters.region_clip_prevented);
                self.pending_shrink = Some((
                    final_key,
                    Instant::now() + Duration::from_millis(settle_after_ms),
                ));
                Ok(Some(settle_after_ms))
            }
            RegionDecision::ExpandThenShrink {
                immediate_key,
                final_key,
                settle_after_ms,
            } => {
                apply_win32_region(hwnd, &mut self.points, immediate_key)?;
                CounterBank::inc(&counters.set_window_rgn_calls);
                CounterBank::inc(&counters.region_clip_prevented);
                self.applied = Some(immediate_key);
                self.pending_shrink = Some((
                    final_key,
                    Instant::now() + Duration::from_millis(settle_after_ms),
                ));
                Ok(Some(settle_after_ms))
            }
        }
    }

    /// Applies any deferred collapse shrink once the animation has settled.
    pub(super) fn settle(&mut self, hwnd: HWND, counters: &CounterBank) -> Result<bool> {
        let Some((final_key, _)) = self.pending_shrink.take() else {
            return Ok(false);
        };
        if self.applied == Some(final_key) {
            return Ok(false);
        }
        apply_win32_region(hwnd, &mut self.points, final_key)?;
        CounterBank::inc(&counters.set_window_rgn_calls);
        CounterBank::inc(&counters.deferred_region_shrinks);
        self.applied = Some(final_key);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notch_compact() -> RegionKey {
        RegionKey {
            x: 100,
            y: 0,
            w: 192,
            h: 36,
            r: 12,
            s: 12,
            sh: 14,
        }
    }

    fn notch_expanded() -> RegionKey {
        RegionKey {
            x: 0,
            y: 0,
            w: 376,
            h: 178,
            r: 24,
            s: 16,
            sh: 18,
        }
    }

    #[test]
    fn notch_and_capsule_region_points_are_strictly_symmetric() {
        let mut pts = Vec::new();
        for key in [
            notch_compact(),
            notch_expanded(),
            RegionKey {
                x: 64,
                y: 12,
                w: 376,
                h: 178,
                r: 24,
                s: -1,
                sh: 0,
            },
        ] {
            fill_input_region_points(&mut pts, key);
            assert!(!pts.is_empty());
            let center_2x = 2 * key.x + key.w;
            let mut by_y = std::collections::BTreeMap::<i32, (i32, i32)>::new();
            for p in &pts {
                by_y.entry(p.y)
                    .and_modify(|(mn, mx)| {
                        *mn = (*mn).min(p.x);
                        *mx = (*mx).max(p.x);
                    })
                    .or_insert((p.x, p.x));
            }
            for (row_y, (mn, mx)) in by_y {
                assert_eq!(
                    mn + mx,
                    center_2x,
                    "Asymmetry at y={row_y}: mn={mn}, mx={mx}, expected sum={center_2x}"
                );
            }
        }
    }

    #[test]
    fn expand_applies_immediately_and_collapse_defers_shrink() {
        let mut ctrl = RegionController::new();
        // Initial compact
        assert_eq!(
            ctrl.plan_transition(notch_compact(), 0),
            RegionDecision::ApplyNow(notch_compact())
        );
        ctrl.applied = Some(notch_compact());

        // Expand: target encloses compact -> apply immediately
        assert_eq!(
            ctrl.plan_transition(notch_expanded(), 240),
            RegionDecision::ApplyNow(notch_expanded())
        );
        ctrl.applied = Some(notch_expanded());

        // Collapse: expanded encloses compact -> defer shrink to prevent visual clipping
        assert_eq!(
            ctrl.plan_transition(notch_compact(), 200),
            RegionDecision::DeferShrink {
                final_key: notch_compact(),
                settle_after_ms: 200 + SETTLE_GUARD_MS,
            }
        );

        // Mid-flight reversal back to expanded: no SetWindowRgn needed!
        assert_eq!(
            ctrl.plan_transition(notch_expanded(), 240),
            RegionDecision::NoChange
        );
    }

    #[test]
    fn equal_bounds_do_not_hide_corner_changes() {
        for s in [-1, 10] {
            let small = RegionKey {
                s,
                ..notch_compact()
            };
            let large = RegionKey { r: 15, ..small };
            assert!(!large.encloses(small));
            assert!(small.encloses(large));
        }
    }
    #[test]
    fn reduced_motion_collapse_applies_immediately() {
        let mut ctrl = RegionController::new();
        ctrl.applied = Some(notch_expanded());
        assert_eq!(
            ctrl.plan_transition(notch_compact(), 0),
            RegionDecision::ApplyNow(notch_compact())
        );
    }

    #[test]
    fn expand_with_peak_uses_single_expand_then_shrink_decision() {
        let mut ctrl = RegionController::new();
        let compact = notch_compact();
        let expanded = notch_expanded();
        let peak = RegionKey {
            x: -6,
            y: 0,
            w: 388,
            h: 188,
            r: 12,
            s: 16,
            sh: 18,
        };
        ctrl.applied = Some(compact);

        // Peak encloses both compact and expanded -> single ExpandThenShrink to peak.
        assert_eq!(
            ctrl.plan_transition_with_peak(expanded, Some(peak), 240),
            RegionDecision::ExpandThenShrink {
                immediate_key: peak,
                final_key: expanded,
                settle_after_ms: 240 + SETTLE_GUARD_MS,
            }
        );

        // Reduced motion ignores peak and applies final target directly.
        assert_eq!(
            ctrl.plan_transition_with_peak(expanded, Some(peak), 0),
            RegionDecision::ApplyNow(expanded)
        );

        // If peak does not enclose current (e.g., orthogonal resize), union covers both in one call.
        let wide_short = RegionKey {
            x: 0,
            y: 0,
            w: 392,
            h: 44,
            r: 14,
            s: 12,
            sh: 14,
        };
        let narrow_tall = RegionKey {
            x: 100,
            y: 0,
            w: 220,
            h: 160,
            r: 20,
            s: 12,
            sh: 14,
        };
        let narrow_tall_peak = RegionKey {
            x: 94,
            y: 0,
            w: 232,
            h: 168,
            r: 14,
            s: 12,
            sh: 14,
        };
        ctrl.applied = Some(wide_short);
        assert_eq!(
            ctrl.plan_transition_with_peak(narrow_tall, Some(narrow_tall_peak), 240),
            RegionDecision::ExpandThenShrink {
                immediate_key: wide_short.union_with(narrow_tall_peak),
                final_key: narrow_tall,
                settle_after_ms: 240 + SETTLE_GUARD_MS,
            }
        );

        // Current already enclosing both peak and target defers shrink with zero SetWindowRgn calls.
        let smaller_peak = RegionKey {
            x: -3,
            w: 382,
            h: 186,
            ..expanded
        };
        ctrl.applied = Some(peak);
        assert_eq!(
            ctrl.plan_transition_with_peak(expanded, Some(smaller_peak), 240),
            RegionDecision::DeferShrink {
                final_key: expanded,
                settle_after_ms: 240 + SETTLE_GUARD_MS,
            }
        );
    }

    #[test]
    fn expand_with_peak_from_unset_applied_and_equal_peak() {
        let ctrl = RegionController::new();
        let expanded = notch_expanded();
        let peak = RegionKey {
            x: -6,
            y: 0,
            w: 388,
            h: 188,
            r: 12,
            s: 16,
            sh: 18,
        };
        assert_eq!(
            ctrl.plan_transition_with_peak(expanded, Some(peak), 200),
            RegionDecision::ExpandThenShrink {
                immediate_key: peak,
                final_key: expanded,
                settle_after_ms: 200 + SETTLE_GUARD_MS,
            }
        );
        // When peak rounds to equal final_key, apply directly without scheduling a shrink.
        assert_eq!(
            ctrl.plan_transition_with_peak(expanded, Some(expanded), 200),
            RegionDecision::ApplyNow(expanded)
        );
    }
}
