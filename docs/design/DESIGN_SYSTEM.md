# Activity First design system

[Design index](README.md) · [Interactive reference](laguna_activity_first.html) · [HUD geometry](NOTIFICATIONS.md)

## Geometry

Map one CSS pixel at 100% to one Windows DIP. Use monitor-local scaling at the physical boundary. All table widths exclude notch shoulders. In `render()`, set E to 14 for Notch and 0 for Capsule. Final width W = min(base + 2E, available width − 20, 700). Inner width B = W − 2E. Hold the same horizontal center throughout a morph. Keep fractional coordinates until rasterization.

| State | Base width | Height | Radius input |
| --- | ---: | ---: | ---: |
| Idle clock | 116 | 36 | 18 |
| Paused media | 174 | 36 | 18 |
| Playback, session, charging or connected call | 190 | 36 | 18 |
| Compact lyric | 174–390 | 36 | 18 |
| Two-widget picker | 296 | 156 | 28 |
| Music, including empty | 412 | 208 | 28 |
| Lyrics at viewport ≥ 650, including unavailable | 624 | 214 | 30 |
| Lyrics below 650 | 412 | 302 | 30 |
| Unavailable lyrics below 650 | 412 | 248 | 30 |
| Pomodoro | 434 | 190 | 30 |

For Compact lyrics use clamp(ceil(measured line width) + 100, 174, 390). Ellipsize on one line. In Compact the left and right signal centers are ±(B/2 − 26) from the midpoint. The center stays fixed even with empty side regions. Expanded places the combined date and time at the midpoint, separated by 7 units. The lock and settings do not push it sideways.

Notch touches y = 0. Capsule starts at y = 12. Reproduce the mirrored path in `animate()`, including changing shoulders. Lower corner extent is min(r × (1 + 0.35E/14), h − E, B/2). Upper rounding is r × (1 − E/14). Use the same contour for rendering and hit testing. Exclude shadows and transparent corners.

## Visual tokens

| Material | Surface | Primary | Secondary |
| --- | --- | --- | --- |
| Apple OLED, default | #000000 | #FFFFFF | #A2A2AA |
| Frost Dark | #10111ACC | #FFFFFF | #CACBD1 |
| Warm Paper | #F5F3EE | #19191F | #57575F |
| Frost Light | #FAFAFADC | #19191F | #57575F |

The reference uses backdrop blur 26, saturation 145% and drop shadow (0, 9, 13, #080C1C44). Keep OLED opaque without an artwork glow. Dark focus and break accents are #FFAD36 and #39CE82. Light equivalents are #AA5000 and #12774B. Color supplements a label, glyph or shape.

Use Segoe UI Variable with system fallback, tabular numerals, and measured baselines. Compact clock 16/600, header time 16 × 0.82, date 12/500, title 18/625, artist 14, timestamps 11/500. Countdown 44/600 scales to 0.365 in Compact and 0.83 in narrow Expanded. Match visible ink as well as bounding boxes.

## Component details

- Music artwork is 80 square with radius 18, centered at y = 87. Compact scales it to 20. Narrow Music at ≤ 400 scales to 66. Keep the playback rail white on OLED and grow its thickness from 3 to 6 on hover, focus or drag.
- Pomodoro uses a 96-unit SVG. Expanded radius 43.4 and stroke 7.2, with round caps. Scale by min(1, B/360). Compact uses radius 42 and stroke 8.9 at scale 0.21875 for **21 outer diameter and 2.625 stroke**. Keep the track at 19% opacity. The session counter appears once in the expanded dial.
- The shell has no mascot, decorative eyes, water fill, extra badges or persistent expanded waveform. Preserve negative space and the plain black surface.
