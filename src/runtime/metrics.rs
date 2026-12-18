//! Lightweight runtime instrumentation counters (R01-C / R01.1).
//!
//! Disabled overhead is a single relaxed atomic boolean check. Counters are
//! enabled automatically under `cfg(test)` or when explicitly enabled at runtime
//! (for example via `--perf-audit`, `--idle-timer-test`, or `GOGOISLAND_METRICS=1`).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static METRICS_ENABLED: AtomicBool = AtomicBool::new(cfg!(test));

static RENDER_REQUESTS: AtomicU64 = AtomicU64::new(0);
static ACTUAL_RENDERS: AtomicU64 = AtomicU64::new(0);
static PRESENT_CALLS: AtomicU64 = AtomicU64::new(0);
static ARTWORK_CONVERSIONS: AtomicU64 = AtomicU64::new(0);
static ARTWORK_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static SCHEDULER_WAKEUPS: AtomicU64 = AtomicU64::new(0);
static WIDGET_UPDATES: AtomicU64 = AtomicU64::new(0);
static NATIVE_TIMER_DELIVERIES: AtomicU64 = AtomicU64::new(0);
static EMPTY_TIMER_DELIVERIES: AtomicU64 = AtomicU64::new(0);
static NATIVE_TIMER_ARMS: AtomicU64 = AtomicU64::new(0);
static NATIVE_TIMER_CANCELS: AtomicU64 = AtomicU64::new(0);
static SCHEDULER_TASKS_EXECUTED: AtomicU64 = AtomicU64::new(0);
static SCHEDULER_TASKS_CANCELLED: AtomicU64 = AtomicU64::new(0);
static WORKER_WAKEUPS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeMetricsSnapshot {
    pub enabled: bool,
    pub render_requests: u64,
    pub actual_renders: u64,
    pub present_calls: u64,
    pub artwork_conversions: u64,
    pub artwork_cache_hits: u64,
    pub scheduler_wakeups: u64,
    pub widget_updates: u64,
    pub native_timer_deliveries: u64,
    pub empty_timer_deliveries: u64,
    pub native_timer_arms: u64,
    pub native_timer_cancels: u64,
    pub scheduler_tasks_executed: u64,
    pub scheduler_tasks_cancelled: u64,
    pub worker_wakeups: u64,
}

pub fn set_enabled(enabled: bool) {
    METRICS_ENABLED.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn is_enabled() -> bool {
    METRICS_ENABLED.load(Ordering::Relaxed)
}

pub fn init_from_env() {
    if let Ok(val) = std::env::var("GOGOISLAND_METRICS") {
        let on = matches!(val.trim(), "1" | "true" | "TRUE" | "yes" | "YES");
        set_enabled(on);
    }
}

pub fn reset() {
    RENDER_REQUESTS.store(0, Ordering::Relaxed);
    ACTUAL_RENDERS.store(0, Ordering::Relaxed);
    PRESENT_CALLS.store(0, Ordering::Relaxed);
    ARTWORK_CONVERSIONS.store(0, Ordering::Relaxed);
    ARTWORK_CACHE_HITS.store(0, Ordering::Relaxed);
    SCHEDULER_WAKEUPS.store(0, Ordering::Relaxed);
    WIDGET_UPDATES.store(0, Ordering::Relaxed);
    NATIVE_TIMER_DELIVERIES.store(0, Ordering::Relaxed);
    EMPTY_TIMER_DELIVERIES.store(0, Ordering::Relaxed);
    NATIVE_TIMER_ARMS.store(0, Ordering::Relaxed);
    NATIVE_TIMER_CANCELS.store(0, Ordering::Relaxed);
    SCHEDULER_TASKS_EXECUTED.store(0, Ordering::Relaxed);
    SCHEDULER_TASKS_CANCELLED.store(0, Ordering::Relaxed);
    WORKER_WAKEUPS.store(0, Ordering::Relaxed);
}

pub fn snapshot() -> RuntimeMetricsSnapshot {
    RuntimeMetricsSnapshot {
        enabled: is_enabled(),
        render_requests: RENDER_REQUESTS.load(Ordering::Relaxed),
        actual_renders: ACTUAL_RENDERS.load(Ordering::Relaxed),
        present_calls: PRESENT_CALLS.load(Ordering::Relaxed),
        artwork_conversions: ARTWORK_CONVERSIONS.load(Ordering::Relaxed),
        artwork_cache_hits: ARTWORK_CACHE_HITS.load(Ordering::Relaxed),
        scheduler_wakeups: SCHEDULER_WAKEUPS.load(Ordering::Relaxed),
        widget_updates: WIDGET_UPDATES.load(Ordering::Relaxed),
        native_timer_deliveries: NATIVE_TIMER_DELIVERIES.load(Ordering::Relaxed),
        empty_timer_deliveries: EMPTY_TIMER_DELIVERIES.load(Ordering::Relaxed),
        native_timer_arms: NATIVE_TIMER_ARMS.load(Ordering::Relaxed),
        native_timer_cancels: NATIVE_TIMER_CANCELS.load(Ordering::Relaxed),
        scheduler_tasks_executed: SCHEDULER_TASKS_EXECUTED.load(Ordering::Relaxed),
        scheduler_tasks_cancelled: SCHEDULER_TASKS_CANCELLED.load(Ordering::Relaxed),
        worker_wakeups: WORKER_WAKEUPS.load(Ordering::Relaxed),
    }
}

#[inline]
fn bump(counter: &AtomicU64) {
    if is_enabled() {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub fn record_render_request() {
    bump(&RENDER_REQUESTS);
}

#[inline]
pub fn record_actual_render() {
    bump(&ACTUAL_RENDERS);
}

#[inline]
pub fn record_present_call() {
    bump(&PRESENT_CALLS);
}

#[inline]
pub fn record_artwork_conversion() {
    bump(&ARTWORK_CONVERSIONS);
}

#[inline]
pub fn record_artwork_cache_hit() {
    bump(&ARTWORK_CACHE_HITS);
}

#[inline]
pub fn record_scheduler_wakeup() {
    bump(&SCHEDULER_WAKEUPS);
}

#[inline]
pub fn record_widget_update() {
    bump(&WIDGET_UPDATES);
}

#[inline]
pub fn record_native_timer_delivery() {
    bump(&NATIVE_TIMER_DELIVERIES);
}

#[inline]
pub fn record_empty_timer_delivery() {
    bump(&EMPTY_TIMER_DELIVERIES);
}

#[inline]
pub fn record_native_timer_arm() {
    bump(&NATIVE_TIMER_ARMS);
}

#[inline]
pub fn record_native_timer_cancel() {
    bump(&NATIVE_TIMER_CANCELS);
}

#[inline]
pub fn record_scheduler_task_executed() {
    bump(&SCHEDULER_TASKS_EXECUTED);
}

#[inline]
pub fn record_scheduler_task_cancelled() {
    bump(&SCHEDULER_TASKS_CANCELLED);
}

#[inline]
pub fn record_worker_wakeup() {
    bump(&WORKER_WAKEUPS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disable_suppresses_counter_increments() {
        reset();
        set_enabled(true);
        record_render_request();
        record_actual_render();
        record_present_call();
        record_artwork_conversion();
        record_artwork_cache_hit();
        record_scheduler_wakeup();
        record_widget_update();
        record_native_timer_delivery();
        record_empty_timer_delivery();
        record_native_timer_arm();
        record_native_timer_cancel();
        record_scheduler_task_executed();
        record_scheduler_task_cancelled();
        record_worker_wakeup();
        let snap = snapshot();
        assert_eq!(snap.render_requests, 1);
        assert_eq!(snap.actual_renders, 1);
        assert_eq!(snap.present_calls, 1);
        assert_eq!(snap.artwork_conversions, 1);
        assert_eq!(snap.artwork_cache_hits, 1);
        assert_eq!(snap.scheduler_wakeups, 1);
        assert_eq!(snap.widget_updates, 1);
        assert_eq!(snap.native_timer_deliveries, 1);
        assert_eq!(snap.empty_timer_deliveries, 1);
        assert_eq!(snap.native_timer_arms, 1);
        assert_eq!(snap.native_timer_cancels, 1);
        assert_eq!(snap.scheduler_tasks_executed, 1);
        assert_eq!(snap.scheduler_tasks_cancelled, 1);
        assert_eq!(snap.worker_wakeups, 1);

        set_enabled(false);
        record_render_request();
        record_native_timer_delivery();
        assert_eq!(snapshot().render_requests, 1);
        assert_eq!(snapshot().native_timer_deliveries, 1);
        set_enabled(true);
    }
}
