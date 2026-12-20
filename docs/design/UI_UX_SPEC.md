# Activity First interaction specification

[Design index](README.md) · [Visual dimensions](DESIGN_SYSTEM.md) · [Motion](MOTION_GUIDELINES.md) · [Notifications](NOTIFICATIONS.md)

## Compact

Resolve one activity for each of three regions. A full notice temporarily owns the shell. Never stack indicators or move the clock to balance an empty side.

| State | Left | Center | Right |
| --- | --- | --- | --- |
| No media | Empty | Local time | Empty |
| Playing | Album cover | Local time or one lyric | Four bars, pause on hover |
| Paused media | Album cover | Local time | Pause glyph, play on hover |
| Charging | Battery with bolt | Local time | Percentage |
| Focus or break, running | Remaining ring | MM:SS | Pause |
| Focus or break, paused | Remaining ring | MM:SS | Resume |
| Connected call | End call | Countdown during a session, otherwise time | Winning signal |

A session includes its paused state. Priority is session → charging → media → clock. A connected call moves the winning ring or battery to the right. With music it retains the media control on the right. Suppress lyrics during calls, charging or a session. Require playing media with available lyrics and the lyrics option enabled.

Hover the artwork to enlarge its image slightly. Click to open Music. The waveform resolves into a pause control and returns to a waveform when the pointer leaves during playback. Click it to toggle playback in place. The timer control also works in place. Side controls must never arm hover expansion. The center opens Pomodoro during a session, Music when media exists, otherwise the last selected widget.

## Open, pin and switch

- The reference starts on expanded Music with the pin **off**. Only the pin button may turn it on. Switching via wheel, picker, keyboard or dock preserves the current pin while expanded. Explicitly entering Compact clears the pin.
- A mouse dwelling over the Compact center for 290 ms expands it. Leaving an unlocked expanded island schedules collapse after 380 ms. Reentry cancels collapse. A visible notice or open tray prevents that scheduled collapse. Clicking outside also collapses an unlocked island when no notice is active.
- The header places the pin left, date and time centered, and Settings right. Temporary status text replaces Settings visually and semantically. Clicking the date/time or page indicator opens the two-choice picker. Show the position hint for 1650 ms on entry or switch and reveal it on hover or keyboard focus.
- Accumulate vertical wheel input. Ignore Ctrl-wheel and deltas smaller than 1. Multiply nonpixel deltas by 30. Switch once when magnitude reaches 34. Rearm after a gap over 155 ms or a direction reversal with magnitude over 6. Preserve natural scrolling outside the island.
- In the preview, 1 selects Music and 2 selects Pomodoro. Escape closes the active picker, tray or notification before collapsing the island. Enter or Space on the focused Compact control opens it. Focused buttons keep standard activation. With page focus, Space operates the expanded widget or the visible Compact session, then eligible media. Ignore repeats and avoid intercepting text, range and select controls. Do not register global desktop shortcuts from this preview behavior.

## Music

Keep the original cover, title, artist, playback rail, elapsed time and negative time remaining. Previous and next switch track and start at zero. Clicking a lyric seeks to that line. Highlight the current line among its nearest neighbors. The lyrics panel sits to the right at 650 px or wider and below otherwise. An unavailable transcript displays **Lirik tidak tersedia**. With no media, use a neutral music glyph and **Tidak ada musik**, disable seek and lyrics, and allow playback to start.

The volume action demonstrates temporary inline feedback. The slider controls volume while that feedback is active and returns to the track position afterwards. Preserve the underlying playback clock.

## Pomodoro

Start with a 25-minute focus interval and session 1 of 4. Focus presets are 15, 25 and 45 minutes. Break presets are 5, 10 and 15 minutes. Choosing a duration or mode sets a stopped interval. Running hides presets, shows the current phase, and exposes pause and reset. Pausing preserves the remaining time and Compact priority. Reset restores the selected duration and clears the session's claim on Compact.

Count down to a deadline. Keep the active timer running across widget changes, locks and notices. At zero show the [completion decision](NOTIFICATIONS.md). Starting a five-minute break keeps the session index. Starting focus from a completed break advances the index, wrapping 4 to 1. Skipping leaves zero until the next start or reset.

## Preview boundaries

The bottom dock and **Simulasi** are for review. Switching modes or choosing another simulation can replace a manual preview without acting on it. An actual scheduled decision retains its own priority. The native overlay must respect nonactivation, transparent hit regions, existing fullscreen policy and a separate Settings window. The HTML settings sheet is a fixture.
