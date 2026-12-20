# Activity First motion

[Design index](README.md) · [Reference](laguna_activity_first.html) · [Verification](VERIFICATION.md)

## Presentation state

Use one presentation clock for shell dimensions, corners, slide offsets, shared anchors and visibility. Preserve the current position **and velocity** on retarget. The geometric midpoint stays fixed even on reversal. See `target`, `place`, `reveal`, `animate` and `render` in the reference.

The live HTML previews adaptive Laguna Signature. Opening and battery feedback use Signature. Closing blends Responsive and Silky equally. Widget switches, the picker and calls use Balanced. Lyrics and session completion use Silky. Playback controls, mic, volume and Caps Lock use Responsive. See `selectMotion` and `integrate` for profile selection and spring parameters.

The original [Motion Lab](laguna_motion_lab.html) baseline uses critical damping. The table below gives base rates in inverse seconds. The preview scales these rates for each profile. Choose the base rate when the destination layer set changes. A repeated update to an existing notice can retain its current response.

| Destination | Response |
| --- | ---: |
| Expanded or picker without a page change | 26 |
| Widget switch | 30 |
| Compact | 31 |
| Volume | 48 |
| Mic or Caps Lock | 36 |
| Charging | 29 |
| Incoming call | 34 |
| Completed interval | 23 |
| Other full feedback | 31 |

For a scalar position x, velocity v and target g, use the following update with elapsed seconds clamped to [0, 0.04]. Use wall-clock deadlines separately for timer and notification expiry.

```text
d = x − g
b = v + ωd
e = exp(−ωΔt)
x_next = g + (d + bΔt)e
v_next = (v − ωbΔt)e
```

Settle precisely when absolute remaining displacement is below 0.001 and speed below 0.025. Keep spring state per property. On native Windows use retained compositor visuals as described in [motion architecture](../architecture/MOTION.md). The reference equations describe the trajectory. They do not require a per-frame CPU shell redraw.

## Choreography

On a destination change, use a lead of 38 ms except at first presentation. After that, admit each group independently once both its delay and available height are satisfied. Keep already-visible groups in place.

| Group | Additional delay (ms) | Required height |
| --- | ---: | ---: |
| Header | 0 | 0 |
| Compact | 24 | 0 |
| Music metadata | 16 | 108 |
| Playback controls | 48 | 153 |
| Lyrics | 55 | Target height − 36 |
| Pomodoro controls | 20 | 117 |
| Picker | 24 | 108 |
| Full notice | 0 | 0 |

Group fades enter in 144 ms, full notices in 110 ms, and exit in 62 ms. Use quadratic ease-out. Scale duration by the square root of the remaining opacity difference. A partially visible object reverses without a new start delay. Disable outgoing hit targets immediately and limit active input to the new controls.

Shared anchors enter in 108 ms and exit in 68 ms. Delay a fully hidden battery by 28 ms, artwork and ring by 35 ms, handset by 40 ms, clock and countdown by 48 ms, and date by 80 ms. Preserve each visible anchor through size changes.

## Identity and interruption

- Keep the cover through Compact, playback, pause and Expanded. Synchronize panel width, cover and metadata when opening lyrics. Reveal the rail over 245 ms. The Compact bars contract into pause on hover. Keep the hit area stable as the icon changes.
- Music and Pomodoro switch with opposite horizontal offsets of 8 px. Keep the header still. When the outgoing anchor is over 25% visible and the incoming anchor hidden, seed the incoming position and velocity from the outgoing object. Multiply scale by 0.83 going to the ring or 1.2 going to artwork.
- Animate only changed, visible digits over 165 ms with a −0.065 em starting offset and initial opacity 0.68. Keep the numeric baseline and advance stable.
- Preserve the same ring through session completion and the next interval. Draw the check over 320 ms after 180 ms. Stagger the detail and action row by 55 and 100 ms. Keep one battery across warning, charging and Compact, and one handset across acceptance and connected states.
- Measure mic content before resizing. Place the icon relative to the current leading edge on every frame. Do not assign the final icon coordinate at the beginning of a transition.
- Cancel stale fades, deadlines, callbacks and input ownership when interrupted. New content must never inherit the opacity timeline of an unrelated notice. Stop scheduling animation work after settling.

## Reduced motion

Honor either the system preference or the preview toggle. Resolve geometry and opacity directly, suppress decorative pulses and digit effects, and preserve the same layout, actions, priorities and deadlines. Native idle must have no polling timer.
