# Motion Guidelines

## Apple-Inspired Physical Feel

- **Immediate Hover Response**: Hovering over the idle or compact island triggers expansion immediately without sluggish debounce.
- **Width Leads Height**: On expansion, horizontal width expands slightly ahead of vertical height with a subtle damped spring curve; collapse reverses cleanly without visual bounce clipping.
- **100% Interruptible**: Any mid-flight hover leave, re-entry, or mode switch retargets smoothly from the live analytical position and velocity — never snapping or restarting from zero.
- **Compositor-Native**: Every transition runs on `Windows.UI.Composition` at the display's native refresh rate (`60 Hz`–`165 Hz+`) with zero per-frame CPU rasterization.
- **Respects Reduced Motion**: When Windows reduced motion or the user's `reduced_motion` setting is enabled, all morphs snap cleanly in `0 ms`.
- **Quiet Idle**: Once settled, zero animation ticks or Win32 timer wakeups occur.
