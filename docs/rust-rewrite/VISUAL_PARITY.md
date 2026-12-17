> R03 update. Inspect build/audit-r03/screenshots for 13 pairs and each backend’s intermediate folder for 11 motion samples. Native uses window capture, Slint uses its DIB. Early reveals can clip edge items. Device and Focus backgrounds, typography, grid, badge and icon strokes differ. Historical C++ images use different DPI. The following R02 history is superseded.

# GogoIsland Rust Visual Parity Report (Sprint R02)

## 1. Sprint R02 Visual Verification

Sprint R02 preserves all R01.1 visual refinements while adding intermediate spring-morph capture verification to confirm that fast-path geometry updates (`apply_morph_geometry`) produce clean, glitch-free mid-transition frames.

- **Full State Snapshot Suite (`D:\GogoIsland\build\audit-r02\screenshots\r02\`) — 11 PNGs verified**:
  - `01_idle_notch.png`, `02_idle_capsule.png`, `03_compact_music.png`, `04_expanded_music.png`, `05_expanded_music_lyrics.png`, `06_compact_lyrics.png`, `07_device.png`, `08_multiple_media_sessions.png`, `09_timer.png`, `10_stopwatch.png`, `extra_mode_grid.png`
- **Intermediate Morph Frames (`D:\GogoIsland\build\audit-r02\screenshots\intermediate\`) — 7 PNGs verified**:
  - `expand_25.png`, `expand_50.png`, `expand_75.png` (Notch/Compact → Expanded Music)
  - `collapse_25.png`, `collapse_50.png`, `collapse_75.png` (Expanded Music → Compact)
  - `reversal_mid.png` (Mid-flight continuous spring retargeting on rapid hover reversal)

All 18 PNG artifacts rendered cleanly with zero regressions against the R01.1 baseline (`D:\GogoIsland\build\audit-r01-1\`) and C++ visual reference (`a9818f1`).

## 2. R01.1 Visual Fixes Preserved in R02

| Area | R01 Issue | R01.1 Fix (Preserved in R02) | Verified Result |
| --- | --- | --- | --- |
| **7A Shadow** (`surface.slint`) | 2 stepped semi-transparent outer `Rectangle` layers created visible gray banding under expanded surfaces on light wallpaper. | Removed stepped outer rectangle bands for a clean surface contour. | Zero gray banding on light `#E8EDF2` backdrop across all states. |
| **7B Typography** (`tokens.slint`, `header.slint`, `music/expanded.slint`, `device/expanded.slint`, `mode_grid.slint`) | Thin/soft title, artist, clock, and dimmed inactive lyric hierarchy. | Bumped primary weights (`700` titles/active lyric/header mode), secondary weights (`500`/`600`), and raised contrast (`fg-secondary: #B8B6C2`, `fg-dim: #8A8992`). | Crisp visual hierarchy matching C++ DirectWrite readability. |
| **7C Playback Icons** (`icons.slint`) | Sharp polygonal corners on skip (`<<`/`>>`) and play triangles. | Added rounded stroke joins (`stroke-line-join: round`) and balanced play/pause bar proportions. | Smooth, rounded Apple-like transport glyphs at 1× DPI. |
| **7D Music Header Accent** (`app/widgets.rs`) | Header Music pill always showed salmon/coral (`#FF9585`) instead of C++ blue/cyan (`active_music_or_mode_accent`). | Bound `active_mode_accent` to `media.accent` (or `#39BCFF` fallback) for Music while keeping Mint (`#5BEFB1`) for Device and Amber (`#FFAC42`) for Focus. | Exact parity with C++ `04_expanded_music` and `05_expanded_music_lyrics`. |
| **7E Mode Grid** (`mode_grid.slint`) | Slightly small tiles (`30×30`), flat selected card, softer label contrast. | Increased tile to `32×32` (`r=9.5`), added subtle accent selection border, refined checkmark offset, and `700` selected label weight. | Cleaner optical balance and stronger active-mode feedback. |
| **7F Device Output Name** (`app/widgets.rs`, `device/expanded.slint`) | Verbose WASAPI names truncated awkwardly (`Speakers (Realtek Aud...`). | Added `format_compact_output_name()` stripping redundant WASAPI noise (`(R)`, `Audio`, `High Definition Audio`, `Stereo`) + widened title column. | Displays `Speakers (Realtek)` cleanly without ellipsis alongside `Battery 84% ↑ · Brightness 65%`. |
| **7G Time Widget** (`time/expanded.slint`) | Aligned with design system; no new features added. | Preserved Timer/Stopwatch layout and Focus Amber styling. | Consistent with Device single-card design language. |

## 3. Remaining Rendering Trade-Offs

- Software-rendered Slint (`MinimalSoftwareWindow`) does not apply a GPU Gaussian drop-shadow blur; keeping the contour band-free is intentional to avoid stepped alpha artifacts on light desktop wallpapers.
- DirectWrite subpixel ClearType vs. Slint grayscale antialiasing remains a minor inherent difference between D2D/DirectWrite and Slint's software renderer.
