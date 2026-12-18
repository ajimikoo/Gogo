> R03 update. Native uses one sampled analytical trajectory, keyframe replacement and expression reveal. See [motion ownership](NATIVE_RENDERER.md). The following R02 history is superseded.

# GogoIsland Motion Engine (Sprint R02)

## 1. Design Philosophy

GogoIsland's shell motion is modeled after Apple macOS / iOS Dynamic Island physics:
- **Continuous velocity-preserving retargeting**: Changing target state mid-flight (for example, rapid pointer enter/leave reversals or a Volume HUD interruption during expansion) never resets velocity to zero and never jumps position.
- **Deterministic fixed-step integration**: All 5 morph channels (`width`, `height`, `radius`, `content_opacity`, `content_scale`) integrate using pure-Rust critically/lightly damped second-order spring equations in `rust/src/core/motion.rs` (zero Win32 or Slint dependencies).
- **Zero idle drift**: Once all 5 channels satisfy both position and velocity settle thresholds, every channel snaps to its exact target with `velocity = 0.0` so `is_settled()` flips to `true` and `FrameClock` suspends immediately.

## 2. Centralized Motion Tokens (`MotionTokens` / `MOTION_TOKENS`)

Sprint R02 (`e1cb58c`) centralizes all spring parameters and timing guardrails in `core/motion.rs` (`SELAT05_MOTION` / `MOTION_TOKENS`):
- **Expand transitions** (`Idle → Expanded`, `Compact → Expanded`): Tuned for crisp initial acceleration with subtle, controlled Apple-like overshoot (`M01` median settle duration improved from `450.0 ms` in R01.1 to **`360.0 ms`** in R02).
- **Collapse / Width adjustments** (`Expanded → Compact`, `Compact` width change, `Music → Focus`): Tighter damping for fast, clean retraction without distracting bounce (`M02` `400.0 ms` → **`240.0 ms`**, `M04` `440.0 ms` → **`210.0 ms`**, `M08` `300.0 ms` → **`210.0 ms`**).
- **Rapid hover reversals (`M10`)**: Continuous momentum handoff settles cleanly in **`270.0 ms`** (down from `350.0 ms`) with zero position discontinuities.

## 3. Stability & Edge-Case Guards

1. **Sleep / Hibernate / Long Pause Clamp (`>= 10_000 ms`)**:
   - If the elapsed wall-clock delta between frames reaches `>= 10_000 ms` (for example, after laptop lid close/sleep or debugger pause), `ShellMotionModel` snaps directly to `(target, 0.0)` instead of running a huge sub-step loop or exploding spring energy.
2. **All-Channel Settle Verification**:
   - `is_settled()` checks all 5 channels (`width`, `height`, `radius`, `content_opacity`, `content_scale`) for both `|position - target| <= epsilon` and `|velocity| <= velocity_epsilon` before declaring completion.
3. **Exact Snap on Settle**:
   - Settling assigns exact `target` values and zeroes velocities so subsequent geometry calculations produce identical DIP coordinates and zero subpixel jitter.
4. **Reduced Motion Support**:
   - When Windows Reduced Motion / reduced-motion preference is active, transitions snap immediately to target geometry with zero spring animation frames.

## 4. Regression Coverage (`rust/tests/core_tests.rs`, commit `f0456b1`)

Deterministic unit and integration tests verify:
- Velocity preservation and bounded overshoot on mid-flight reversals.
- Exact target snap and zero velocity after settle across all 5 channels.
- `>= 10_000 ms` sleep/resume clamp behavior.
- Volume HUD interruption and recovery without position discontinuities.
- Reduced-motion immediate snap behavior.

## Sprint R04 Motion Continuity & Reveal Update

- Restored mid-flight reversal continuity in 
ative/animation.rs and 
ative/paint.rs via eval_ease_out, Track2/Track3 cubic-bezier sampling, and motion_gen ownership (mid_flight_reversal_samples_intermediate_position_not_old_target).
- Added geometry-aware RevealMask::from_ui gating header, artist, controls, and lyrics, with lyrics clamped strictly above seek_track.y - 6.0 * f.
