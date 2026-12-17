# GogoIsland Rust Visual Parity Report (Sprint R01.1)

3-way comparison artifacts (`C++ baseline a9818f1 | Rust R01 | Rust R01.1`) are stored in:
- `D:\GogoIsland\build\audit-r01-1\cpp\` (9 C++ reference PNGs)
- `D:\GogoIsland\build\audit-r01-1\rust-before\` (11 Rust R01 PNGs)
- `D:\GogoIsland\build\audit-r01-1\rust-after\` (11 Rust R01.1 PNGs)
- `D:\GogoIsland\build\audit-r01-1\comparison\` (11 individual 3-way PNGs + `contact_sheet_r01_1.png`)

## 1. Visual Fixes Completed in R01.1

| Area | R01 Issue | R01.1 Fix | Verified Result |
| --- | --- | --- | --- |
| **7A Shadow** (`surface.slint`) | 2 stepped semi-transparent outer `Rectangle` layers created visible gray banding under expanded surfaces on light wallpaper. | Removed stepped outer rectangle bands for a clean surface contour. | Zero gray banding on light `#E8EDF2` backdrop across all states. |
| **7B Typography** (`tokens.slint`, `header.slint`, `music/expanded.slint`, `device/expanded.slint`, `mode_grid.slint`) | Thin/soft title, artist, clock, and dimmed inactive lyric hierarchy. | Bumped primary weights (`700` titles/active lyric/header mode), secondary weights (`500`/`600`), and raised contrast (`fg-secondary: #B8B6C2`, `fg-dim: #8A8992`). | Crisp visual hierarchy matching C++ DirectWrite readability. |
| **7C Playback Icons** (`icons.slint`) | Sharp polygonal corners on skip (`<<`/`>>`) and play triangles. | Added rounded stroke joins (`stroke-line-join: round`) and balanced play/pause bar proportions. | Smooth, rounded Apple-like transport glyphs at 1× DPI. |
| **7D Music Header Accent** (`app/widgets.rs`) | Header Music pill always showed salmon/coral (`#FF9585`) instead of C++ blue/cyan (`active_music_or_mode_accent`). | Bound `active_mode_accent` to `media.accent` (or `#39BCFF` fallback) for Music while keeping Mint (`#5BEFB1`) for Device and Amber (`#FFAC42`) for Focus. | Exact parity with C++ `04_expanded_music` and `05_expanded_music_lyrics`. |
| **7E Mode Grid** (`mode_grid.slint`) | Slightly small tiles (`30×30`), flat selected card, softer label contrast. | Increased tile to `32×32` (`r=9.5`), added subtle accent selection border, refined checkmark offset, and `700` selected label weight. | Cleaner optical balance and stronger active-mode feedback. |
| **7F Device Output Name** (`app/widgets.rs`, `device/expanded.slint`) | Verbose WASAPI names truncated awkwardly (`Speakers (Realtek Aud...`). | Added `format_compact_output_name()` stripping redundant WASAPI noise (`(R)`, `Audio`, `High Definition Audio`, `Stereo`) + widened title column. | Displays `Speakers (Realtek)` cleanly without ellipsis alongside `Battery 84% ↑ · Brightness 65%`. |
| **7G Time Widget** (`time/expanded.slint`) | Aligned with design system; no new features added. | Preserved Timer/Stopwatch layout and Focus Amber styling. | Consistent with Device single-card design language. |

## 2. Remaining Rendering Trade-Offs

- Software-rendered Slint (`MinimalSoftwareWindow`) does not apply a GPU Gaussian drop-shadow blur; keeping the contour band-free is intentional to avoid stepped alpha artifacts on light desktop wallpapers.
- DirectWrite subpixel ClearType vs. Slint grayscale antialiasing remains a minor inherent difference between D2D/DirectWrite and Slint's software renderer.
