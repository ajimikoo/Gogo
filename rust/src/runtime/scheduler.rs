use std::collections::BTreeMap;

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
        self.tasks.remove(&key).is_some()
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
}
