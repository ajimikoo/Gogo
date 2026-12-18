//! Refresh-rate-aware animation frame pacing abstraction (`FrameClock`, R02-C).
//!
//! Separates visual animation pacing from `DeadlineScheduler` background tasks.
//! Uses `DwmGetCompositionTimingInfo` (with `EnumDisplaySettingsW` and 60 Hz
//! fallbacks), supports fractional refresh rates (e.g. 59.94 Hz), coalesces
//! redundant render requests, skips obsolete missed-frame backlogs, and
//! suspends completely when motion settles.

use crate::runtime::frame_timing::{query_display_timing, DisplayTimingInfo};

/// Refresh-rate-aware frame pacer for active shell animations.
#[derive(Clone, Debug)]
pub struct FrameClock {
    display: DisplayTimingInfo,
    active: bool,
    render_pending: bool,
    phase_anchor_us: u64,
    last_frame_ms: Option<u64>,
    next_frame_ms: Option<u64>,
    missed_opportunities: u64,
}

impl FrameClock {
    pub fn new(display: DisplayTimingInfo) -> Self {
        Self {
            display,
            active: false,
            render_pending: false,
            phase_anchor_us: 0,
            last_frame_ms: None,
            next_frame_ms: None,
            missed_opportunities: 0,
        }
    }

    pub fn from_monitor(monitor_device: &str, dpi_scale: f32) -> Self {
        Self::new(query_display_timing(monitor_device, dpi_scale))
    }

    /// Re-query active display refresh timing (monitor/DPI/resume/unlock changes).
    pub fn refresh_from_display(&mut self, monitor_device: &str, dpi_scale: f32) {
        self.display = query_display_timing(monitor_device, dpi_scale);
        self.phase_anchor_us = 0;
    }

    /// Override refresh rate deterministically for tests and synthetic validation.
    pub fn set_synthetic_refresh_hz(&mut self, hz: f64) {
        let clamped = hz.clamp(20.0, 500.0);
        self.display.refresh_hz = clamped;
        self.display.period_ms = 1000.0 / clamped;
        self.display.source = "synthetic";
        self.phase_anchor_us = 0;
    }

    #[inline]
    pub fn display(&self) -> &DisplayTimingInfo {
        &self.display
    }

    #[inline]
    pub fn refresh_hz(&self) -> f64 {
        self.display.refresh_hz
    }

    #[inline]
    pub fn period_ms(&self) -> f64 {
        self.display.period_ms
    }

    #[inline]
    pub fn period_us(&self) -> u64 {
        (self.display.period_ms * 1000.0).round().max(1_000.0) as u64
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.next_frame_ms
    }

    #[inline]
    pub fn missed_opportunities(&self) -> u64 {
        self.missed_opportunities
    }

    /// Coalesce redundant render requests within the same frame window.
    /// Returns `true` when this call transitioned `render_pending` from false to true.
    pub fn request_render(&mut self) -> bool {
        if self.render_pending {
            false
        } else {
            self.render_pending = true;
            true
        }
    }

    /// Suspend animation pacing completely (zero background wakeups while idle).
    pub fn suspend(&mut self) {
        self.active = false;
        self.render_pending = false;
        self.next_frame_ms = None;
        self.last_frame_ms = None;
        self.phase_anchor_us = 0;
    }

    /// Reset pacing anchor after sleep/resume or display power-off so elapsed
    /// suspend duration never triggers a catch-up frame backlog.
    pub fn on_resume(&mut self, monitor_device: &str, dpi_scale: f32) {
        self.refresh_from_display(monitor_device, dpi_scale);
        self.last_frame_ms = None;
        self.phase_anchor_us = 0;
    }

    /// Record a completed animation frame at `now_ms` and return the next
    /// refresh-aligned deadline in milliseconds, or `None` when settled.
    ///
    /// If one or more refresh intervals were missed since `last_frame_ms`, the
    /// clock advances directly to the next future opportunity (never emitting a
    /// backlog of stale frames).
    pub fn on_frame_rendered(&mut self, now_ms: u64, still_moving: bool) -> Option<u64> {
        self.render_pending = false;
        if !still_moving {
            self.suspend();
            return None;
        }

        let period_us = self.period_us();
        let now_us = now_ms.saturating_mul(1_000);

        if !self.active || self.phase_anchor_us == 0 || now_us < self.phase_anchor_us {
            self.active = true;
            self.phase_anchor_us = now_us;
        } else if let Some(prev_ms) = self.last_frame_ms {
            let elapsed_us = now_ms.saturating_sub(prev_ms).saturating_mul(1_000);
            if elapsed_us > (period_us * 3) / 2 {
                let skipped = (elapsed_us / period_us).saturating_sub(1);
                self.missed_opportunities = self.missed_opportunities.saturating_add(skipped);
            }
        }

        self.last_frame_ms = Some(now_ms);

        // Compute the next refresh-aligned opportunity strictly after `now_us`.
        let since_anchor = now_us.saturating_sub(self.phase_anchor_us);
        let next_slot = (since_anchor / period_us).saturating_add(1);
        let next_us = self
            .phase_anchor_us
            .saturating_add(next_slot.saturating_mul(period_us));
        let next_ms = next_us.div_ceil(1_000).max(now_ms.saturating_add(1));
        self.next_frame_ms = Some(next_ms);
        Some(next_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_clock_supports_standard_and_fractional_refresh_rates() {
        let rates = [
            (59.94, 16.683),
            (60.0, 16.667),
            (75.0, 13.333),
            (90.0, 11.111),
            (100.0, 10.000),
            (120.0, 8.333),
            (144.0, 6.944),
            (165.0, 6.061),
        ];
        for (hz, expected_ms) in rates {
            let mut clock = FrameClock::new(DisplayTimingInfo::default());
            clock.set_synthetic_refresh_hz(hz);
            assert!((clock.period_ms() - expected_ms).abs() < 0.01);

            // First frame at t=1000 schedules strictly in the future by ~1 period.
            let next = clock
                .on_frame_rendered(1_000, true)
                .expect("active motion must schedule next frame");
            let delta = next - 1_000;
            let expected_ceil = expected_ms.ceil() as u64;
            assert!(
                delta >= expected_ceil.saturating_sub(1) && delta <= expected_ceil + 1,
                "hz={hz} delta={delta} expected~={expected_ceil}"
            );
        }
    }

    #[test]
    fn frame_clock_coalesces_requests_skips_backlog_and_suspends_when_settled() {
        let mut clock = FrameClock::new(DisplayTimingInfo::default());
        clock.set_synthetic_refresh_hz(60.0);

        assert!(clock.request_render());
        assert!(
            !clock.request_render(),
            "duplicate render request must coalesce"
        );

        let d1 = clock.on_frame_rendered(1_000, true).unwrap();
        assert_eq!(d1, 1_017);
        assert!(clock.is_active());

        // Simulate a 100 ms stall (missed ~5 frames at 60 Hz): next deadline must
        // jump forward past now (1100), never emit stale backlog deadlines <= 1100.
        let d2 = clock.on_frame_rendered(1_100, true).unwrap();
        assert!(d2 > 1_100 && d2 <= 1_118, "d2={d2}");
        assert!(clock.missed_opportunities() >= 4);

        // Settling suspends pacing completely.
        assert_eq!(clock.on_frame_rendered(1_120, false), None);
        assert!(!clock.is_active());
        assert_eq!(clock.next_deadline_ms(), None);
    }
}
