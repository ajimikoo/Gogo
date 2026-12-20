//! Short-lived UI transitions for Settings controls.
//! Pure state machine: callers arm a Win32 timer strictly while `has_active()`
//! is true and kill it the moment `step()` finishes the last animation.
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(super) const TOGGLE_DURATION: Duration = Duration::from_millis(180);
pub(super) const HOVER_DURATION: Duration = Duration::from_millis(140);
pub(super) const SELECT_DURATION: Duration = Duration::from_millis(160);

#[derive(Clone, Copy, Debug)]
struct Track {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

impl Track {
    fn sample(&self, now: Instant) -> (f32, bool) {
        if self.duration.is_zero() {
            return (self.to, true);
        }
        let elapsed = now.saturating_duration_since(self.start);
        let raw = elapsed.as_secs_f32() / self.duration.as_secs_f32();
        if raw >= 1.0 {
            (self.to, true)
        } else {
            let t = raw.clamp(0.0, 1.0);
            let eased = ease_out_cubic(t);
            (self.from + (self.to - self.from) * eased, false)
        }
    }
}

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

/// Linearly interpolates two packed `0xRRGGBB` colors in sRGB space.
pub(super) fn lerp_rgb(a: u32, b: u32, t: f32) -> u32 {
    let k = t.clamp(0.0, 1.0);
    let mix = |shift: u32| -> u32 {
        let ca = ((a >> shift) & 0xff) as f32;
        let cb = ((b >> shift) & 0xff) as f32;
        (ca + (cb - ca) * k).round().clamp(0.0, 255.0) as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Channel {
    Toggle,
    Hover,
    Select,
}

#[derive(Default)]
pub(super) struct ControlAnimState {
    values: HashMap<(i32, Channel), f32>,
    tracks: HashMap<(i32, Channel), Track>,
}

impl ControlAnimState {
    pub(super) fn value(&self, id: i32, ch: Channel, fallback: f32) -> f32 {
        self.values.get(&(id, ch)).copied().unwrap_or(fallback)
    }

    pub(super) fn snap(&mut self, id: i32, ch: Channel, target: f32) {
        self.tracks.remove(&(id, ch));
        self.values.insert((id, ch), target);
    }

    /// Sets `target` for `(id, ch)`. Returns `true` if a new animation track started
    /// or the snapped value changed.
    pub(super) fn set_target(
        &mut self,
        id: i32,
        ch: Channel,
        target: f32,
        duration: Duration,
        now: Instant,
        reduced_motion: bool,
    ) -> bool {
        let key = (id, ch);
        let cur = self.values.get(&key).copied().unwrap_or(target);
        if reduced_motion || duration.is_zero() {
            let changed = (cur - target).abs() > 0.001 || self.tracks.remove(&key).is_some();
            self.values.insert(key, target);
            return changed;
        }
        if let Some(existing) = self.tracks.get(&key) {
            if (existing.to - target).abs() < 0.001 {
                return false;
            }
        } else if (cur - target).abs() < 0.001 {
            return false;
        }
        self.tracks.insert(
            key,
            Track {
                from: cur,
                to: target,
                start: now,
                duration,
            },
        );
        true
    }

    /// Snaps all in-flight animations to their destination immediately.
    pub(super) fn finish_all(&mut self) -> Vec<i32> {
        let mut dirty = Vec::new();
        for ((id, ch), tr) in self.tracks.drain() {
            self.values.insert((id, ch), tr.to);
            if !dirty.contains(&id) {
                dirty.push(id);
            }
        }
        dirty
    }

    pub(super) fn clear_tracks(&mut self) {
        for ((id, ch), tr) in self.tracks.drain() {
            self.values.insert((id, ch), tr.to);
        }
    }

    pub(super) fn has_active(&self) -> bool {
        !self.tracks.is_empty()
    }

    /// Advances active tracks to `now` and returns unique control IDs needing repaint.
    pub(super) fn step(&mut self, now: Instant) -> Vec<i32> {
        let mut dirty = Vec::new();
        let mut done = Vec::new();
        for (&key, track) in &self.tracks {
            let (val, finished) = track.sample(now);
            self.values.insert(key, val);
            if !dirty.contains(&key.0) {
                dirty.push(key.0);
            }
            if finished {
                done.push(key);
            }
        }
        for key in done {
            self.tracks.remove(&key);
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_rgb_blends_channels_cleanly() {
        assert_eq!(lerp_rgb(0x000000, 0xffffff, 0.0), 0x000000);
        assert_eq!(lerp_rgb(0x000000, 0xffffff, 1.0), 0xffffff);
        assert_eq!(lerp_rgb(0x56565c, 0x368bee, 0.0), 0x56565c);
        assert_eq!(lerp_rgb(0x56565c, 0x368bee, 1.0), 0x368bee);
        let mid = lerp_rgb(0x000000, 0xffffff, 0.5);
        assert_eq!(mid, 0x808080);
    }

    #[test]
    fn toggle_transition_eases_reverses_mid_flight_and_disarms() {
        let mut anim = ControlAnimState::default();
        let t0 = Instant::now();
        anim.snap(10, Channel::Toggle, 0.0);
        assert!(!anim.has_active());

        assert!(anim.set_target(10, Channel::Toggle, 1.0, TOGGLE_DURATION, t0, false));
        assert!(anim.has_active());

        let dirty = anim.step(t0 + Duration::from_millis(90));
        assert_eq!(dirty, vec![10]);
        let mid = anim.value(10, Channel::Toggle, 0.0);
        assert!(
            mid > 0.7 && mid < 0.99,
            "ease-out cubic at 50% should be ~0.875, got {mid}"
        );

        // Reverse mid-flight preserves live position.
        assert!(anim.set_target(
            10,
            Channel::Toggle,
            0.0,
            TOGGLE_DURATION,
            t0 + Duration::from_millis(90),
            false
        ));
        let rev_dirty = anim.step(t0 + Duration::from_millis(90));
        assert_eq!(rev_dirty, vec![10]);
        assert!((anim.value(10, Channel::Toggle, 0.0) - mid).abs() < 0.02);

        // Completing disarms completely.
        anim.step(t0 + Duration::from_millis(300));
        assert!(!anim.has_active());
        assert_eq!(anim.value(10, Channel::Toggle, 1.0), 0.0);
    }

    #[test]
    fn reduced_motion_snaps_immediately_without_arming_timer() {
        let mut anim = ControlAnimState::default();
        let t0 = Instant::now();
        anim.snap(42, Channel::Toggle, 0.0);
        assert!(anim.set_target(42, Channel::Toggle, 1.0, TOGGLE_DURATION, t0, true));
        assert!(!anim.has_active());
        assert_eq!(anim.value(42, Channel::Toggle, 0.0), 1.0);
    }
}
