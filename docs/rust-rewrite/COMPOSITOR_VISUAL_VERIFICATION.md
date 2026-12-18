# R04.3A visual verification

## Evidence and coordinates

The Slint software snapshots are the visual reference. Neither the Slint layout nor its drawing code changed. Widget rectangles are body-relative DIPs. Both native paths now use `canvas_rect`, which adds the body origin before multiplying by DPI. Both clip to the body bounds and draw the same center-cropped rounded artwork. The offscreen path paints the requested destination directly. Only WGC can show the actual movement, ordering and filtering of the retained sprites.

The previous flat RGB PNGs were composited over white. AlphaMatchPct measured no meaningful mask agreement and is withdrawn. The new exporter also saves the original alpha in three equal grayscale channels in the alpha folder, before flattening. Both images use the same crop. Compare full-resolution images with no alignment search. Compute RGB mean absolute channel error on the white composite and silhouette intersection over union at alpha >= 128. RGB error includes font coverage and geometry. Mask overlap measures silhouette, with no conclusion about text.

Under `build/audit-r04-3a/delivery/`:

| Source | Evidence | Interpretation |
|---|---|---|
| Slint software | snap-slint | Reference pixels |
| WGC window | visible-snap and visible-snap.err | 13/13 WgcLiveWindow at 100%, repeated under scale125 at 125% |
| D2D offscreen | snap-compositor and snap-compositor.err | 13 static target scenes. The hidden HWND failed CreateForWindow with 0x80070057 |
| Analytical geometry | UI layout and region tests | Intended placement and containment |
| Predicted trajectory | proof.log | Bézier prediction only |
| Recorded motion | record and reversals | WGC window frames, event times and received alpha bounds |

The paired sheets live-sheet.png and sheet.png show Slint, then either WGC or offscreen, then absolute RGB differences. Per-image differences are in live-diff and diff. Raw tables are live-visual.csv, visual.csv and bounds.csv. The latter measures foreground in fixed 100% reference regions. It flags contact with a region edge for inspection. The Slint title reaches its reference region boundary. Its descender remains visible. The overlaps.csv check found no intersection among 408 pairs of measured ink boxes across all three sources. Fixed regions can miss ink beyond their boundaries. The method does not identify arbitrary text or prove absence of every overlap.

## Inspection at 100%

| Scenario | WGC RGB MAE | Silhouette IoU | Inspection |
|---|---:|---:|---|
| Idle notch | 0.62 | 99.72% | Symmetric shoulders, colored Laguna eyes |
| Idle capsule | 0.43 | 99.68% | Rounded ends and centered eyes |
| Compact Music | 2.24 | 99.83% | Both covers start at (33, 4) and measure 22 × 22 px |
| Expanded Music | 2.09 | 99.98% | Artwork plus badge at (46, 38), pause ink at (219, 149), 14 × 16 px on both |
| Expanded Lyrics | 4.88 | 99.99% | All three lines visible. Active line width 242 vs 250 px |
| Compact Lyrics | 5.52 | 99.84% | Different text weight and visualizer spacing |
| Device | 3.33 | 99.98% | Output ends before x=179, metadata starts at 245, slider below |
| Multiple sessions | 2.04 | 99.98% | Both arrows flank artwork and text |
| Timer | 3.12 | 99.98% | Full time and controls on one card |
| Stopwatch | 3.33 | 99.98% | Full elapsed value and toggle, slight stroke differences |
| Volume HUD | 2.69 | 99.83% | Track and percent aligned, speaker contour differs |
| No media | 2.10 | 99.98% | Single centered prompt |
| Mode grid | 3.98 | 99.98% | Title in header, three tiles and selected check. Gradient and text differ |

A matching title width with a one-pixel height difference can be consistent with rasterization. The narrower lyric lines are a measurable typography difference. The compact lyrics error increases to 9.86 at 125%. At that scale capsule IoU falls to 97.46%. The 30 DIP compact height spans 37.5 physical pixels at 125%, making rounding a suspect. No pixel-perfect claim is made.

## Motion and capture boundaries

In the normal recording a synthetic hover dispatched at 253.239 ms took 2.955 ms through dispatch and drawing. At 272 ms the frame still measured 206 × 30 px. At 294 ms it measured 278 × 82. The first observed response was therefore about 40.8 ms after dispatch. WGC delivery includes buffering, sampling, readback and clock quantization. It cannot measure physical mouse-to-display latency. A second enter produced an observed change after 30.5 ms.

The forced reversal sweep changed targets after 22.7, 60.7, 121.3, 178.3 and 215.6 ms of the 240 ms expansion. Observed peak heights were 76, 135, 174, 182 and 182 px. Every sequence returned to 30 px. This test bypasses leave grace for the target change. The ordinary recording retains production grace. The capture rate cannot prove continuity of velocity. Compare start, mid-flight and settled frames for artwork drift, text clipping, detached badges, shoulder seams and reveal timing. Expansion controls previously appeared before there was room for them. The revised reveal schedule addresses that observed defect. Collapsing secondary layers can still disappear abruptly.

## Reproduce

Run from an unlocked interactive desktop with the compositor selection and a fresh directory. Set `GOGO_VISIBLE_SNAPSHOTS=1` for `--snapshot-dir <folder>` and check every stderr provenance line. Clear it and repeat to obtain the hidden-window comparison. Run `--record-native <folder>` with the compositor selected, then repeat with `GOGO_REVERSALS=1`. Only the owned window is recorded. Capture sessions close after texture readback.

The hidden HWND reproduced E_INVALIDARG at [CreateForWindow](https://learn.microsoft.com/en-us/windows/win32/api/windows.graphics.capture.interop/nf-windows-graphics-capture-interop-igraphicscaptureiteminterop-createforwindow). The visible window succeeded on this desktop. The earlier access denial 0x80070005 was not reproduced here. Treat permission denials as blocked, respect capture policy and retry only in a permitted user session. Never infer live parity from a fallback. Review high contrast, localized long labels, real external covers and mixed-DPI monitor transitions before sign-off.
