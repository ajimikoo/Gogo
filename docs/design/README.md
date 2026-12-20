# Laguna Activity First — locked design

[Open Activity First](laguna_activity_first.html) in a desktop browser. Start in Music, expanded and unlocked. Use **Compact**, **Music**, **Pomodoro** and **Simulasi** to exercise the states below. The settings button exposes four materials, Capsule and reduced motion.

This is the approved visual and interaction reference for GogoIsland. The design has two widgets, three Compact regions and no mascot anywhere on the island. Branding belongs in Settings, the tray and the app icon. Keep the white playback rail, black default surface, centered date and time, and familiar V2 proportions.

| Area | Authoritative details |
| --- | --- |
| Geometry, typography and materials | [Design system](DESIGN_SYSTEM.md) |
| Controls, priority, pin and keyboard behavior | [Interaction specification](UI_UX_SPEC.md) |
| Spring, interruptions and shared elements | [Motion guidelines](MOTION_GUIDELINES.md) |
| Banners, inline feedback and decisions | [Notifications](NOTIFICATIONS.md) |
| Reproduction and acceptance | [Verification checklist](VERIFICATION.md) |

## Approved snapshots

| Music | Pomodoro |
| --- | --- |
| ![Compact Music](reference/compact-music.png) | ![Compact Focus](reference/compact-focus.png) |
| ![Music](reference/music.png) | ![Pomodoro](reference/pomodoro.png) |

| Battery decision | Completed interval |
| --- | --- |
| ![Battery](reference/low.png) | ![Completion](reference/done.png) |

These crops include desktop margins and shadow. Use the geometry tables for bounds. Clock, song position and waveform phase vary. The HTML defines behavior and pixels where these notes are silent. Record any discrepancy before adjusting an implementation.

## Baseline and scope

Activity First now previews **Laguna Signature** with adaptive motion. [Motion Lab](laguna_motion_lab.html) preserves the approved baseline in its embedded snapshot. Its SHA-256 as UTF-8 with LF line endings is `eb84137c3f3f5bc449e4f3987668d204ca813f9b0a21960eea22ff8901ffa6a4`. Keep that snapshot unchanged during the trial. Update the approved digest and affected captures when the motion is locked.

The ignored local file `gogoisland_apple_mockup.html` is retained solely for [the historical comparison tool](../../tools/laguna-compare.cjs). That tool uses old DOM selectors. Earlier parity reports cover a different baseline. Repoint and adapt the harness before using it to claim Activity First parity. Retire references to Selat, Pure and Living Island for new design decisions.

## Native handoff

Follow [AGENTS.md](../../AGENTS.md) and [ADR-001](../architecture/ADR-001-renderer.md). Keep one nonactivating Win32 overlay with Rust, Windows.UI.Composition, D3D11, Direct2D and DirectWrite. Use native Settings. Preserve existing Windows integration, preferences, fullscreen behavior, DPI handling and resource recovery. Retain device events for notifications without exposing a Device page.

The wallpaper, demo dock, fixtures, simulated calls, inline JavaScript and browser timers belong only to the preview. The design lock covers the island. It does not authorize a browser runtime, recording microphone audio, changing power settings or adding external services. Native implementation and hardware verification remain separate work.
