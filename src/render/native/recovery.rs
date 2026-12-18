//! Bounded graphics resource recovery controller and fault-injection tests.
//!
//! Ensures failed native updates preserve dirty/invalidation flags rather than
//! leaving an empty overlay, while bounding retry frequency via exponential backoff
//! so persistent device failures never spin the UI thread.

use std::time::{Duration, Instant};

/// Maximum consecutive recovery failures before capping retry backoff.
pub(super) const MAX_BACKOFF_EXPONENT: u32 = 5;
/// Initial retry backoff after a failed recovery attempt (50 ms -> 100 -> 200 -> 400 -> 800 -> 1600 ms).
pub(super) const BASE_BACKOFF_MS: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RecoveryStage {
    Healthy,
    BackingOff {
        consecutive_failures: u32,
        next_retry_at: Instant,
    },
}

#[derive(Clone, Debug)]
pub(super) struct RecoveryController {
    stage: RecoveryStage,
    total_rebuilds: u32,
    total_failures: u32,
}

impl Default for RecoveryController {
    fn default() -> Self {
        Self::new()
    }
}

impl RecoveryController {
    pub(super) fn new() -> Self {
        Self {
            stage: RecoveryStage::Healthy,
            total_rebuilds: 0,
            total_failures: 0,
        }
    }

    /// Returns `true` if a render/recovery attempt is permitted at `now`.
    pub(super) fn can_attempt(&self, now: Instant) -> bool {
        match self.stage {
            RecoveryStage::Healthy => true,
            RecoveryStage::BackingOff { next_retry_at, .. } => now >= next_retry_at,
        }
    }

    pub(super) fn on_success(&mut self) {
        self.stage = RecoveryStage::Healthy;
    }

    pub(super) fn on_rebuild_attempted(&mut self) {
        self.total_rebuilds = self.total_rebuilds.saturating_add(1);
    }

    /// Records a failed update+recovery cycle and schedules bounded exponential backoff.
    pub(super) fn on_recovery_failed(&mut self, now: Instant) -> Duration {
        self.total_failures = self.total_failures.saturating_add(1);
        let prev = match self.stage {
            RecoveryStage::Healthy => 0,
            RecoveryStage::BackingOff {
                consecutive_failures,
                ..
            } => consecutive_failures,
        };
        let next_failures = prev.saturating_add(1);
        let shift = (next_failures - 1).min(MAX_BACKOFF_EXPONENT);
        let delay = Duration::from_millis(BASE_BACKOFF_MS << shift);
        self.stage = RecoveryStage::BackingOff {
            consecutive_failures: next_failures,
            next_retry_at: now + delay,
        };
        delay
    }

    /// Returns remaining milliseconds until the next autonomous recovery retry,
    /// or `None` when the renderer is healthy (no retry deadline should be armed).
    pub(super) fn next_retry_delay_ms(&self, now: Instant) -> Option<u64> {
        match self.stage {
            RecoveryStage::Healthy => None,
            RecoveryStage::BackingOff { next_retry_at, .. } => {
                let rem = next_retry_at.saturating_duration_since(now);
                Some((rem.as_millis() as u64).max(1))
            }
        }
    }

    #[cfg(test)]
    pub(super) fn consecutive_failures(&self) -> u32 {
        match self.stage {
            RecoveryStage::Healthy => 0,
            RecoveryStage::BackingOff {
                consecutive_failures,
                ..
            } => consecutive_failures,
        }
    }

    #[cfg(test)]
    pub(super) fn total_rebuilds(&self) -> u32 {
        self.total_rebuilds
    }
}

/// Pure-Rust orchestration helper that executes `update`, falls back to `rebuild` once,
/// and preserves `dirty` + `geometry_dirty` when recovery fails.
pub(super) fn run_with_recovery<T, E: std::fmt::Display>(
    ctx: &mut T,
    controller: &mut RecoveryController,
    dirty: &mut bool,
    geometry_dirty: &mut bool,
    now: Instant,
    update: impl FnOnce(&mut T) -> std::result::Result<bool, E>,
    rebuild: impl FnOnce(&mut T) -> std::result::Result<bool, E>,
) -> bool {
    if !*dirty && !*geometry_dirty {
        return false;
    }
    if !controller.can_attempt(now) {
        return false;
    }
    match update(ctx) {
        Ok(submitted) => {
            controller.on_success();
            *dirty = false;
            *geometry_dirty = false;
            submitted
        }
        Err(err) => {
            eprintln!("Native update failed: {err}. Rebuilding device resources once.");
            controller.on_rebuild_attempted();
            match rebuild(ctx) {
                Ok(submitted) => {
                    controller.on_success();
                    *dirty = false;
                    *geometry_dirty = false;
                    submitted
                }
                Err(rec_err) => {
                    let delay = controller.on_recovery_failed(now);
                    // CRITICAL: preserve dirty + geometry_dirty so the overlay recovers
                    // once the device is available again instead of staying blank.
                    *dirty = true;
                    *geometry_dirty = true;
                    eprintln!(
                        "Native recovery failed: {rec_err}. Retaining dirty state; retry backoff {} ms.",
                        delay.as_millis()
                    );
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    enum Fault {
        DeviceInit,
        SurfaceCreate,
        BeginDraw,
        EndDraw,
        DeviceRemoved,
    }

    impl std::fmt::Display for Fault {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "{self:?}")
        }
    }

    #[test]
    fn fault_injection_preserves_dirty_state_and_recovers_after_backoff() {
        let mut ctrl = RecoveryController::new();
        let mut dirty = true;
        let mut geom_dirty = true;
        let t0 = Instant::now();
        let mut ctx = ();

        // 1. DeviceRemoved during update + DeviceInit failure during first rebuild.
        let ok = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            t0,
            |_| Err(Fault::DeviceRemoved),
            |_| Err(Fault::DeviceInit),
        );
        assert!(!ok);
        assert!(dirty, "dirty must be preserved after failed recovery");
        assert!(
            geom_dirty,
            "geometry_dirty must be preserved after failed recovery"
        );
        assert_eq!(ctrl.consecutive_failures(), 1);
        assert_eq!(ctrl.total_rebuilds(), 1);

        // 2. Immediate retry inside backoff window must be suppressed (no hot retry loop).
        let ok_blocked = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            t0 + Duration::from_millis(10),
            |_| -> Result<bool, Fault> { panic!("must not run inside backoff") },
            |_| -> Result<bool, Fault> { panic!("must not rebuild inside backoff") },
        );
        assert!(!ok_blocked);
        assert!(dirty);

        // 3. Subsequent attempt after backoff succeeds via rebuild -> clears dirty & resets backoff.
        let ok_recovered = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            t0 + Duration::from_millis(60),
            |_| Err(Fault::BeginDraw),
            |_| Ok(true),
        );
        assert!(ok_recovered);
        assert!(!dirty);
        assert!(!geom_dirty);
        assert_eq!(ctrl.consecutive_failures(), 0);
        assert_eq!(ctrl.total_rebuilds(), 2);
    }

    #[test]
    fn fault_injection_covers_surface_begin_end_draw_and_repeated_backoff_cap() {
        let mut ctrl = RecoveryController::new();
        let mut dirty = true;
        let mut geom_dirty = true;
        let mut now = Instant::now();
        let mut ctx = ();

        for (fault, expected_delay_ms) in [
            (Fault::SurfaceCreate, 50u64),
            (Fault::BeginDraw, 100),
            (Fault::EndDraw, 200),
            (Fault::DeviceRemoved, 400),
            (Fault::DeviceInit, 800),
            (Fault::DeviceRemoved, 1600),
            (Fault::DeviceRemoved, 1600), // capped at 50 << 5 = 1600 ms
        ] {
            let ok = run_with_recovery(
                &mut ctx,
                &mut ctrl,
                &mut dirty,
                &mut geom_dirty,
                now,
                |_| Err(&fault),
                |_| Err(&fault),
            );
            assert!(!ok);
            assert!(dirty);
            assert!(geom_dirty);
            assert!(!ctrl.can_attempt(now + Duration::from_millis(expected_delay_ms - 1)));
            now += Duration::from_millis(expected_delay_ms);
            assert!(ctrl.can_attempt(now));
        }

        // Shutdown while in backoff leaves no background timers or panics.
        let _ = ctrl;
    }

    #[test]
    fn clean_update_clears_dirty_flags_without_rebuild() {
        let mut ctrl = RecoveryController::new();
        let mut dirty = true;
        let mut geom_dirty = true;
        let mut ctx = ();
        let ok = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            Instant::now(),
            |_| Ok::<bool, Fault>(true),
            |_| panic!("rebuild must not run on healthy update"),
        );
        assert!(ok);
        assert!(!dirty);
        assert!(!geom_dirty);
        assert_eq!(ctrl.total_rebuilds(), 0);
        assert_eq!(ctrl.next_retry_delay_ms(Instant::now()), None);
    }

    #[test]
    fn autonomous_idle_recovery_schedules_and_clears_deadline_without_user_input() {
        use crate::runtime::scheduler::DeadlineScheduler;
        use crate::widgets::{shell_task_priority, ShellTaskId, TaskKey};

        let mut scheduler = DeadlineScheduler::default();
        let mut ctrl = RecoveryController::new();
        let mut dirty = true;
        let mut geom_dirty = true;
        let mut ctx = ();
        let key = TaskKey::Shell(ShellTaskId::Recovery);

        // 1. Update fails, initial rebuild fails; app becomes completely idle.
        let t0 = Instant::now();
        let mono_t0 = 10_000u64;
        let ok = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            t0,
            |_| Err(Fault::DeviceRemoved),
            |_| Err(Fault::DeviceInit),
        );
        assert!(!ok);
        assert!(dirty && geom_dirty);

        // 2. Autonomous retry deadline is armed on the shared scheduler.
        let delay = ctrl
            .next_retry_delay_ms(t0)
            .expect("failed recovery must schedule an autonomous retry");
        assert_eq!(delay, BASE_BACKOFF_MS);
        scheduler.schedule(
            key,
            mono_t0 + delay,
            shell_task_priority(ShellTaskId::Recovery),
        );
        assert_eq!(scheduler.next_deadline_ms(), Some(mono_t0 + delay));

        // 3. No user/media events occur; scheduler fires at deadline -> recovery succeeds.
        let due = scheduler.take_due(mono_t0 + delay);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].key, key);

        let t1 = t0 + Duration::from_millis(delay);
        let recovered = run_with_recovery(
            &mut ctx,
            &mut ctrl,
            &mut dirty,
            &mut geom_dirty,
            t1,
            |_| Err(Fault::BeginDraw),
            |_| Ok(true),
        );
        assert!(recovered);
        assert!(!dirty && !geom_dirty);

        // 4. Recovery deadline is cleared; zero further idle wakeups remain.
        assert_eq!(ctrl.next_retry_delay_ms(t1), None);
        scheduler.cancel(key);
        assert_eq!(scheduler.next_deadline_ms(), None);
    }
}
