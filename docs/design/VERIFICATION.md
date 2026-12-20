# Activity First acceptance checklist

[Design index](README.md) · [Open the preview](laguna_activity_first.html)

## Reference capture

The six PNGs in [reference](reference/) are Chrome headless captures of the approved HTML at 700 × 700 CSS pixels, scale factor 1, Apple OLED and Notch. Each image includes 32 px on either side and 32 px below the island. For odd widths the crop origin is rounded down. Use the shell dimensions below for comparison, not the full PNG bounds.

| Capture | Reproduce from a fresh page | Outer width × height |
| --- | --- | ---: |
| [Music](reference/music.png) | Open Music on the first track | 440 × 208 |
| [Compact Music](reference/compact-music.png) | Compact while playing | 218 × 36 |
| [Pomodoro](reference/pomodoro.png) | Pomodoro, stopped at 25 minutes | 462 × 190 |
| [Compact Focus](reference/compact-focus.png) | Start the 25-minute timer, then Compact | 218 × 36 |
| [Completion](reference/done.png) | Start focus, Compact, Simulasi → Sesi selesai | 268 × 94 |
| [Low battery](reference/low.png) | Simulasi → Baterai 12% | 237 × 82 |

The captures document settled HTML states. The checks below are acceptance criteria for subsequent work. Native verification is still required.

## Interaction and motion

- [ ] Open the page. Music starts unlocked. Exercise keys 1 and 2, the picker and a wheel burst. None enables lock. Pin explicitly, change widget, receive a banner, then leave. Expanded remains. Unpin and leave for 380 ms to collapse.
- [ ] In Compact, verify that Hover opens the panel after the selected delay (60 ms by default). In Click mode, moving across the cover, center, and waveform keeps the panel closed until a click. Check that Space on the page controls visible music even if the last widget was Pomodoro.
- [ ] Test idle, paused media, playing, lyric, session and power. Verify the center remains fixed to within one physical pixel after rounding and side anchors mirror each other. A session wins over charging even when paused. Check the 21 px Compact ring and 7.2 px full-size Expanded stroke.
- [ ] Open lyrics, switch to Pomodoro, reverse after 35–50 ms, then repeat rapidly in both directions. Check intermediate frames for duplicate glyphs, clipping, blank frames and stale actions. Confirm that only the destination controls remain operable.
- [ ] Toggle microphone repeatedly in Compact. The short and long labels have distinct widths and return to the original width. Check the leading inset throughout. In Expanded verify different active and inactive labels for Caps Lock and mic.
- [ ] Start focus, go Compact and preview charging. After 2300 ms the timer is still running. Test unplug, a 12% warning followed by charging, and completion followed by a five-minute break.
- [ ] While each manual decision is visible, select another simulation or navigate directly to another widget. Confirm no old timeout restores a dismissed preview. Separately inject **non-preview** call → completion → low battery into the event model. After call resolution expect battery before completion.
- [ ] Verify 320 px, both sides of 400 and 650 px, long text, empty playback, unavailable lyrics, all four materials, both silhouettes, keyboard focus and reduced motion.

## Native release evidence

Compare matching data, DPI, clock and media position. Separate rasterization differences from geometric errors. Check 100%, 125%, 150%, 175% and 200% DPI, monitor changes, transparent-corner click-through, fullscreen, nonactivation, resource recovery and zero idle polling. Record actual display refresh rate separately from simulated frame steps.

Follow [repository verification](../../AGENTS.md) for Rust, packaging and interactive GPU tests. A successful build alone cannot establish visual parity.
