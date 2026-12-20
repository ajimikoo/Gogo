# Activity First notifications

[Design index](README.md) · [Geometry](DESIGN_SYSTEM.md) · [Motion](MOTION_GUIDELINES.md)

## Presentation

A full notice temporarily owns the island. Preserve the selected widget, pin, playing position and session deadline. In Expanded with no full notice, mic and Caps Lock replace Settings with a short, explicit state label. Volume temporarily repurposes the Music rail when available and otherwise displays a percentage in the header. Inline mic lasts 1650 ms. Inline Caps Lock and volume last 1450 ms.

The table describes **full** notices in the [HTML](laguna_activity_first.html). Widths exclude notch shoulders. A decision persists until resolved or explicitly replaced in the simulator.

| Event | Base width | Height | Lifetime in ms |
| --- | --- | ---: | --- |
| Volume | 246 | 38 | 1500 |
| Mic | Measured | 40 | 1650 |
| Caps Lock | Measured | 38 | 1350 |
| Plug or unplug | Measured | 44 | 2300 |
| Bluetooth connected | Measured | 54 | 3000 |
| Battery warning at 20% | Measured | 44 | 2500 |
| Battery decision at 12% | Measured | 82 | Decision |
| Power saver confirmation | Measured | 44 | 1350 |
| Focus or break complete | Measured | 94 | Decision |
| Incoming call | Measured, minimum 280 | 66 | Decision |
| Connected call | Measured | 46 | 1650 |
| Ended call | Measured | 42 | 1500 |

## Measurement

1. Construct the visible localized content, including glyph boxes, labels and actions. Measure the unconstrained row or widest row of a stack. Reserve a slot for a shared anchor exactly once.
2. Round up the width, add 46 and apply the minimum of 144, or 280 for a call. Fixed volume uses 246. Add 14 on each side for Notch only, then apply the [shell clamp](DESIGN_SYSTEM.md). Radius input is min(27, height/2).
3. Keep 23 units of leading inset inside the shell body. In Notch, the mic glyph's left edge stays 37 units from the outer bounding box. Preserve the SVG across toggles, animate the slash and recolor it. Check both expansion and contraction.
4. Recompute for label, font, DPI and available width changes. Preserve action labels, trim secondary information first and keep focusable controls inside the contour.

With the captured Indonesian fixtures, the low battery body measured **209 × 82** and focus completion **240 × 94**. These are examples, not hard-coded widths. Both use an 8-unit gap and 28-unit buttons. Keep the secondary action quiet and the primary action filled. Avoid unused side columns.

## Decisions and priority

| Rank | Event | Actions and result |
| ---: | --- | --- |
| 3 | Incoming call | **Tolak** dismisses. **Terima** shows connected confirmation, then exposes end-call in Compact. |
| 2 | Low battery | **Nanti** dismisses. **Hemat daya** confirms the simulated change. Connecting power clears the pending warning while retaining the percentage. |
| 1 | Interval ended | **Lewati** dismisses. **Istirahat 5 menit** starts a break. **Mulai fokus** advances the session and starts 25 minutes. |
| 0 | Timed feedback | Replace or expire it. Do not queue obsolete transient feedback. |

For scheduled events, a higher ranked decision preempts a lower one. Deduplicate by kind and sort waiting decisions by descending priority. After resolution show any direct confirmation, then the highest waiting decision. Restore the underlying activity when the queue empties. Retire old click targets and expiry callbacks immediately.

## Simulation versus normal delivery

- **Simulasi** passes the preview flag to `show()`. Selecting a different preview replaces the previous manual notice. Compact, Music, Pomodoro, keys 1 and 2 and wheel navigation can leave a manual preview without accepting it. `closePreview()` clears its expiry. An unresolved scheduled decision remains protected.
- Manual charging feedback can interrupt Compact Pomodoro for 2300 ms. Restore the countdown and keep the deadline. An ordinary plug event during a running or paused Compact session leaves its three regions untouched. When eligible, the charging indicator remains until unplugged. The panel changes **Pengisian daya** to **Lepas charger**.
- The preview offers 20% and 12% battery fixtures. Do not infer other OS thresholds, physical power actions, microphone capture or a live Discord provider. Calls, power saving and hardware events are simulated.

Use `show`, `enqueue`, `finish`, `closePreview` and `go` for debugging. See [verification](VERIFICATION.md) for the separate preview and scheduler tests.
