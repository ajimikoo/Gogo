use std::collections::BTreeMap;

use crate::runtime::metrics;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TaskPriority {
    Visual,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledTask<K> {
    pub key: K,
    pub deadline_ms: u64,
    pub priority: TaskPriority,
}

/// Desired transition for a Win32 periodic `SetTimer` backing `DeadlineScheduler`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTimerAction {
    Noop,
    Arm(u64),
    Disarm,
}

/// Tracks whether the OS periodic timer is genuinely armed vs. disarmed.
///
/// Win32 `SetTimer` is periodic: receiving `WM_TIMER` does NOT disarm it.
/// Keeping armed state explicit prevents the R01 bug where clearing a deadline
/// to `0` caused `next == 0` to skip `KillTimer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NativeTimerState {
    armed_deadline_ms: Option<u64>,
}

impl NativeTimerState {
    pub const fn new() -> Self {
        Self {
            armed_deadline_ms: None,
        }
    }

    #[inline]
    pub fn is_armed(&self) -> bool {
        self.armed_deadline_ms.is_some()
    }

    #[inline]
    pub fn armed_deadline_ms(&self) -> Option<u64> {
        self.armed_deadline_ms
    }

    /// Decide the OS timer operation needed to match `next_deadline`.
    ///
    /// Pass `fired_now = true` when called from a `WM_TIMER` handler so an
    /// already-armed periodic timer is always re-targeted (or killed if empty).
    pub fn plan_sync(&self, next_deadline: Option<u64>, fired_now: bool) -> NativeTimerAction {
        match (self.armed_deadline_ms, next_deadline) {
            (Some(current), Some(target)) if !fired_now && current == target => {
                NativeTimerAction::Noop
            }
            (_, Some(target)) => NativeTimerAction::Arm(target),
            (Some(_), None) => NativeTimerAction::Disarm,
            (None, None) => NativeTimerAction::Noop,
        }
    }

    pub fn on_arm_succeeded(&mut self, deadline_ms: u64) {
        self.armed_deadline_ms = Some(deadline_ms);
    }

    pub fn on_arm_failed(&mut self) {
        // Keep `armed_deadline_ms` as-is: if a timer was previously armed it may
        // still fire; if it was None it remains None rather than falsely armed.
    }

    pub fn on_disarmed(&mut self) {
        self.armed_deadline_ms = None;
    }
}

/// Coalesces work by key and exposes a single earliest monotonic deadline.
#[derive(Clone, Debug)]
pub struct DeadlineScheduler<K> {
    tasks: BTreeMap<K, ScheduledTask<K>>,
}

impl<K: Copy + Ord> Default for DeadlineScheduler<K> {
    fn default() -> Self {
        Self {
            tasks: BTreeMap::new(),
        }
    }
}

impl<K: Copy + Ord> DeadlineScheduler<K> {
    pub fn schedule(&mut self, key: K, deadline_ms: u64, priority: TaskPriority) -> bool {
        let task = ScheduledTask {
            key,
            deadline_ms,
            priority,
        };
        if self.tasks.get(&key) == Some(&task) {
            return false;
        }
        self.tasks.insert(key, task);
        true
    }

    pub fn cancel(&mut self, key: K) -> bool {
        if self.tasks.remove(&key).is_some() {
            metrics::record_scheduler_task_cancelled();
            true
        } else {
            false
        }
    }

    pub fn cancel_matching<F>(&mut self, mut predicate: F) -> usize
    where
        F: FnMut(&K) -> bool,
    {
        let before = self.tasks.len();
        self.tasks.retain(|key, _| !predicate(key));
        let removed = before.saturating_sub(self.tasks.len());
        for _ in 0..removed {
            metrics::record_scheduler_task_cancelled();
        }
        removed
    }

    pub fn deadline_ms(&self, key: K) -> Option<u64> {
        self.tasks.get(&key).map(|task| task.deadline_ms)
    }

    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.tasks.values().map(|task| task.deadline_ms).min()
    }

    pub fn pending_count(&self) -> usize {
        self.tasks.len()
    }

    pub fn take_due(&mut self, now_ms: u64) -> Vec<ScheduledTask<K>> {
        let due_keys: Vec<_> = self
            .tasks
            .iter()
            .filter_map(|(key, task)| (task.deadline_ms <= now_ms).then_some(*key))
            .collect();
        let mut due: Vec<_> = due_keys
            .into_iter()
            .filter_map(|key| self.tasks.remove(&key))
            .collect();
        due.sort_by_key(|task| (task.priority, task.deadline_ms, task.key));
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadlines_coalesce_cancel_and_order_visual_work_first() {
        let mut scheduler = DeadlineScheduler::default();
        assert!(scheduler.schedule(1, 200, TaskPriority::Background));
        assert!(scheduler.schedule(1, 100, TaskPriority::Visual));
        assert!(!scheduler.schedule(1, 100, TaskPriority::Visual));
        assert!(scheduler.schedule(2, 100, TaskPriority::Background));
        assert!(scheduler.schedule(3, 250, TaskPriority::Visual));
        assert_eq!(scheduler.next_deadline_ms(), Some(100));
        assert!(scheduler.cancel(3));
        assert_eq!(
            scheduler
                .take_due(100)
                .iter()
                .map(|task| task.key)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert_eq!(scheduler.pending_count(), 0);
    }

    #[test]
    fn simulated_widget_sets_scale_to_twenty_widgets() {
        for widget_count in [3usize, 10, 20] {
            let mut scheduler = DeadlineScheduler::default();
            for widget in 0..widget_count {
                scheduler.schedule(widget, 1_000 + widget as u64, TaskPriority::Background);
            }
            assert_eq!(scheduler.pending_count(), widget_count);
            assert_eq!(scheduler.next_deadline_ms(), Some(1_000));
            let ready = scheduler.take_due(2_000);
            assert_eq!(ready.len(), widget_count);
            assert_eq!(scheduler.pending_count(), 0);
        }
    }

    #[test]
    fn native_timer_state_always_disarms_when_scheduler_empties_after_fire() {
        let mut timer = NativeTimerState::new();
        assert!(!timer.is_armed());
        assert_eq!(timer.plan_sync(None, false), NativeTimerAction::Noop);

        // Arm for deadline 1000.
        assert_eq!(
            timer.plan_sync(Some(1_000), false),
            NativeTimerAction::Arm(1_000)
        );
        timer.on_arm_succeeded(1_000);
        assert!(timer.is_armed());

        // Duplicate arm for same deadline is a Noop.
        assert_eq!(timer.plan_sync(Some(1_000), false), NativeTimerAction::Noop);

        // When WM_TIMER fires and scheduler becomes empty, MUST Disarm (never Noop!).
        assert_eq!(timer.plan_sync(None, true), NativeTimerAction::Disarm);
        timer.on_disarmed();
        assert!(!timer.is_armed());

        // Stale WM_TIMER arriving after disarm with empty scheduler is a safe Noop.
        assert_eq!(timer.plan_sync(None, true), NativeTimerAction::Noop);
    }

    #[test]
    fn native_timer_state_rearms_after_stale_early_delivery_and_handles_settimer_failure() {
        let mut timer = NativeTimerState::new();
        assert_eq!(
            timer.plan_sync(Some(5_000), false),
            NativeTimerAction::Arm(5_000)
        );
        timer.on_arm_failed();
        assert!(
            !timer.is_armed(),
            "failed SetTimer must not mark timer armed"
        );

        // Retry succeeds.
        assert_eq!(
            timer.plan_sync(Some(5_000), false),
            NativeTimerAction::Arm(5_000)
        );
        timer.on_arm_succeeded(5_000);
        assert!(timer.is_armed());

        // Stale WM_TIMER fires early while deadline 5000 is still in future -> re-arms!
        assert_eq!(
            timer.plan_sync(Some(5_000), true),
            NativeTimerAction::Arm(5_000)
        );
    }
}
