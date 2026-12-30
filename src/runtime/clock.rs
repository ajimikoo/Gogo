//! Shared monotonic clock anchored to `GetTickCount64()` at process startup.
//!
//! Animation, input, and view-model timestamps derive from this single epoch so
//! sub-millisecond transitions avoid 1 ms truncation jitter while staying aligned
//! with `GetTickCount64()` anchors produced by platform bridges (GSMTC).

use std::sync::OnceLock;
use std::time::Instant;

struct ClockEpoch {
    base_ms: u64,
    start: Instant,
}

fn epoch() -> &'static ClockEpoch {
    static EPOCH: OnceLock<ClockEpoch> = OnceLock::new();
    EPOCH.get_or_init(|| {
        #[cfg(windows)]
        let base_ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        #[cfg(not(windows))]
        let base_ms = 0;
        ClockEpoch {
            base_ms,
            start: Instant::now(),
        }
    })
}

/// Monotonic microseconds since the process clock epoch.
#[inline]
pub fn now_us() -> u64 {
    let e = epoch();
    e.base_ms
        .saturating_mul(1_000)
        .saturating_add(e.start.elapsed().as_micros() as u64)
}

/// Monotonic milliseconds rounded to the nearest millisecond.
#[inline]
pub fn now_ms() -> u64 {
    us_to_ms(now_us())
}

/// Convert microseconds to milliseconds, rounding to the nearest millisecond.
#[inline]
pub const fn us_to_ms(us: u64) -> u64 {
    us.saturating_add(500) / 1_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_is_monotonic_and_rounding_matches_half_ms() {
        let a = now_us();
        let b = now_us();
        assert!(b >= a);
        assert_eq!(us_to_ms(0), 0);
        assert_eq!(us_to_ms(499), 0);
        assert_eq!(us_to_ms(500), 1);
        assert_eq!(us_to_ms(1_499), 1);
        assert_eq!(us_to_ms(1_500), 2);
        assert_eq!(us_to_ms(u64::MAX), u64::MAX / 1_000);
    }
}
