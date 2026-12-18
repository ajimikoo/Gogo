# GogoIsland UI/UX Specification (Locked Baseline)

> **Status**: Locked (4/4 Explorations Verified)  
> **Target Audience**: Pelajar & mahasiswa Windows 10/11  
> **Visual Identity**: Apple-first Dynamic Island craft (#1) + **GogoIsland Laguna** mascot signature (#2)  
> **Implementation Target**: Pure Rust Native (`Windows.UI.Composition` + `D3D11` + `Direct2D` + `DirectWrite` + `Win32`)

---

## 1. Visual Tokens, Surfaces & Typography

### 1.1 Surface Skins (`SurfaceSkin`)
| Skin | Island Fill | Outer Border / Rim | Ambient Halo |
| :--- | :--- | :--- | :--- |
| **Apple OLED** (Default) | `#000000` (pure solid) | **None (`0px`)** | **None (removed)** |
| **Frosted Glass** | Dark translucent acrylic/mica | Subtle `0.75px` inner rim (`rgba(255,255,255,0.12)`) | None |
| **Warm Paper** (Light) | `#F7F6F2` | **None (`0px`)** | None |

### 1.2 Color & Iconography Rules
- **Brand Accent**: Locked to **Apple Blue (`#0A84FF`)** — no user-facing accent color picker.
- **Semantic Status Colors**: Green `#30D158` (Break / Charging / Active), Amber `#FF9F0A` (Focus / Battery <= 25%), Red `#FF453A` (Muted / Low Battery <= 15% / Decline).
- **Iconography (Zero AI-Slop Rule)**:
  - All HUD, peripheral, and audio icons **must** be **flat 2D solid SF-Symbol-grade vector silhouettes** rendered frameless directly on the island surface.
  - **Prohibited**: Translucent colored circles (`rgba(color, 0.18)`) wrapping thin wireframe outline strokes, and mixed semi-3D/gradient hardware illustrations.
  - Only app identity badges (e.g., Discord call) may use a solid-filled circular badge with a white glyph.

### 1.3 Typography Hierarchy (DirectWrite, `<= 5` Sizes)
- Font family: `Segoe UI Variable` / `Segoe UI`, tabular numerals (`tnum`) mandatory on all clocks, timers, and percentages.
- Fixed scale: `11px` (micro/meta), `12px` (body/lyrics/subtitles), `14px` (controls/buttons), `17px` (track title), `32px` (Pomodoro timer).
- Minimum muted contrast: `>= 4.5:1`. Zero monospace micro-labels.

### 1.4 Official Laguna Mascot Eyes (`assets/logo.svg`)
- Exact oval eye geometry with lower aqua wave highlight (`#A4F6FF` on dark skins, `#38BDF8` on light skins).
- Mood states: `idle` (periodic blink + subtle saccades), `hover` (perk-up), `music` (gentle groove), `focus` (amber tint), `break` (green tint), `sleepy` (DND active or Laptop/BT battery `<= 15%` and not charging).

---

## 2. Shell Geometry & Dual-Spring Motion

### 2.1 Island Shapes (`OverlayShape`)
- **Notch** (Default): Anchored to top screen edge (`y = 0`) with symmetric concave outer shoulders (`+28 DIP` ear width).
- **Capsule**: Floating pill with top offset and uniform corner radius.

### 2.2 Target Dimensions (Standard 100% Scale, Base Width + `28 DIP` for Notch)
| State | Base Width (DIP) | Height (DIP) | Corner Radius (DIP) |
| :--- | :--- | :--- | :--- |
| Compact (Clock / Idle) | `196` | `36` | `18` |
| Compact (Synced Lyrics) | Dynamic `186..=390` (measured text width + `64`) | `36` | `18` |
| HUD — Bar (Volume / Charge) | `318` | `44` | `22` |
| HUD — Status Pill (Mic / Caps Lock) | `264` | `44` | `22` |
| HUD — Bluetooth Connected | `304` | `50` | `24` |
| HUD — Low Battery (`<= 15%`) | `352` | `50` | `24` |
| HUD — Pomodoro Done | `376` | `52` | `24` |
| Expanded — Widget Picker | `384` | `156` | `28` |
| Expanded — Music (Lyrics OFF / No Lyrics / Lyrics ON) | `412` | `190` / `232` / `250` | `28` |
| Expanded — Pomodoro | `434` | `184` | `28` |
| Expanded — Device | `456` | `198` | `28` |

### 2.3 Dual-Spring Physics & Reduced Motion
- **Compact <-> Expanded (Hover / HUD)**: Velvety elastic spring (`k = 290, c = 23.0`) + header/body unfold stagger; width leads height slightly.
- **Widget Switching (Expanded Tabs)**: Calm critically-damped settle (`k = 225, c = 30.0`) with subtle directional `+-8 DIP` horizontal slide — zero bounce.
- **Reduced Motion**: When Windows Reduced Motion or `config.reduced_motion` is enabled, all morphs snap cleanly in `0 ms` with zero saccade/wave animations.

---

## 3. Compact Bar & Strict Priority Weight

- **Single Island Only**: Detached split-pill bubbles are strictly prohibited.
- **3-Slot Layout**:
  - **Left**: Laguna Mascot Eyes.
  - **Center**: `HH:MM` clock, OR automatic 1-line synced lyric whenever lyrics are toggled ON in Music (dynamic width `186..=390 DIP`, **no right-side waveform**).
  - **Right (Strict Priority)**: `Transient HUD` > `Pomodoro 16x16 DIP Mini Progress Ring (zero digits)` > `Music Waveform` > `Empty`.

---

## 4. Expanded Shell, Header & Widget Picker

### 4.1 Symmetric 3-Column Header
- **Left**: Frameless monochrome `[Settings Gear]` and `[Lock/Pin]` icons (**no heavy gray circular background** when active; locked state indicated via solid-filled lock body). Clicking `[Settings Gear]` opens/focuses the separate Native Settings Window.
- **Center**: Localized short date & clock (`Jum 18 · HH:MM`).
- **Right**: **1 single active widget button** (`[Music]`, `[Pomodoro]`, or `[Device]`) that toggles the **Widget Picker**.

### 4.2 Widget Picker & Drag-to-Reorder
- Displays the 3 core widgets as `42x42 DIP` Apple-style rounded app icons (`Music` crimson-rose, `Pomodoro` amber, `Device` blue) with labels underneath.
- **Click** switches to that widget.
- **Hold & Drag** floats the icon under the cursor with subtle velocity-based tilt while siblings glide sideways; persists `widget_order` to settings store and syncs 2-way with Settings -> Widget, footer dots, mouse wheel, and `1`/`2`/`3` hotkeys.

---

## 5. Core Widgets & Edge Cases

### 5.1 Music Widget (Frameless Apple Dynamic Island Style)
- **Layout**: Album art (`48x48 DIP`) + 2-line metadata only (`17px` bold title + `12px` artist; no 3rd app-name line, **no waveform** inside Expanded Music).
- **Scrubber**: Elapsed time, thin track with `9.5 DIP` circular thumb, total duration.
- **Transport Row**: `[Speaker/Mute]` far-left · tightly centered frameless `[Prev] [Play/Pause] [Next]` (no white circle behind Play/Pause) · icon-only `[Lyrics]` toggle far-right (default OFF; opens drawer at bottom).
- **Edge Cases**:
  - *No Media*: Frameless music-note glyph (no boxed container) + `"Tidak Ada Media"` + disabled transport.
  - *Long Title*: Smooth horizontal marquee with left/right edge fade masks.
  - *No Lyrics / Instrumental*: Clean centered message `"Lirik tidak tersedia untuk lagu ini"`.

### 5.2 Pomodoro Widget
- **Layout**: Left `100 DIP` Apple Watch-style smooth progress ring (focus/break icon inside, zero duplicate `%` text); Right `32px` tabular countdown, `15m / 25m / 45m` presets, 4-session indicator dots, and `Fokus / Play-Pause / Istirahat` controls.
- **Completion Notifications**: Reaching `00:00` triggers persistent HUD:
  - *Fokus Selesai*: Green solid check glyph + `"Sesi Fokus Selesai"` + `Lewati` / `Istirahat`.
  - *Istirahat Selesai*: Amber solid timer glyph + `"Istirahat Selesai"` + `Nanti` / `Mulai Fokus`.

### 5.3 Device Widget
- **Top Strip (Unified Non-Nested Panel)**:
  - **Slot 1 — Primary Laptop Battery (Read-Only)**: Circular battery ring + solid laptop glyph + `%` + green charging bolt when plugged in. Non-clickable (no hover lift or button affordance).
  - **Slots 2–3 — Connected Bluetooth Peripherals**: Headset / mouse battery rings with solid 2D icons.
  - **Partial Empty State**: When BT is off or no BT peripherals are connected, Slot 1 (Laptop battery) stays visible while Slots 2–3 collapse into a compact `"BT kosong / nonaktif"` message + `Sambungkan` button.
- **Sliders**:
  - **Volume**: Left icon is an interactive **Audio Output switcher** (cycles active WASAPI render endpoints, briefly flashing output name on the right).
  - **Brightness**: Standard tactile pill slider.
- **Quick Toggles (4)**: `Wi-Fi`, `BT`, `DND`, and `Mic` (toggles clearly between active `Mic` and red slashed `Muted`).

---

## 6. Contextual Windows & Bluetooth HUDs

All HUDs use flat 2D solid SF-Symbol glyphs (no translucent tinted circles) and auto-dismiss unless actionable:
1. **Volume / Brightness**: Frameless solid glyph + progress bar + `%` (`2.6s`).
2. **Charging**: Solid green bolt + `"Mengisi Daya"` + bar + `%` (`2.6s`).
3. **Bluetooth Connected**: Solid 2D headset/mouse glyph + device name + `"Terhubung · Bluetooth"` + right-side circular `24 DIP` battery ring & `%` (`3.0s`).
4. **Global Mic Mute / Unmute**: Solid green mic / red slashed mic + `"Mikrofon Aktif"` / `"Mikrofon Bisu"` + `"Semua aplikasi"` + solid right status pill (`Aktif` / `Muted`, `2.4s`).
5. **Caps Lock**: Solid keycap glyph + `"Caps Lock"` + `"Huruf kapital aktif"` / `"Huruf normal"` + `ON` / `OFF` pill (`2.2s`).
6. **Low Battery (`<= 15%`, unplugged)**: Solid red low-battery glyph + `"Baterai Lemah · 12%"` + `"Sambungkan pengisi daya"` + actionable red **`Hemat Daya`** pill button (persistent until acted on or dismissed).
7. **Pomodoro Done**: Actionable `Lewati` / `Istirahat` or `Nanti` / `Mulai Fokus` (persistent).

---

## 7. Fullscreen / Game / Video Behavior & Smart Peek

Controlled via `auto_hide_fullscreen: bool` (default `true`) and `fullscreen_style: FullscreenStyle` (`SmartPeek` | `TotalHide`):
- **`SmartPeek` (Default)**:
  - Island smoothly retracts upward off-screen, leaving only a razor-thin translucent top-edge handle (`48x3.5 DIP`, `opacity 0.42`).
  - **Push-to-Peek**: Moving the pointer into the top-center trigger zone (`240x24 DIP`) glides the island down into Compact mode; moving away retracts it after `~500 ms`.
  - **Urgent HUD Breakthrough**: Critical HUDs (Volume, Mic Mute, Low Battery, Pomodoro Done) briefly glide down over fullscreen and auto-retract when finished.
- **`TotalHide`**:
  - `0px` visual presence (hides both island and top-edge handle) for competitive gaming or screen recording.
  - Global shortcut **`Alt + G`** toggles manual peek on/off.

---

## 8. Separate Native Settings Window

Opens as a standalone Win32 dark-mode window (never rendered inside the island), organized into **4 Sidebar Tabs**:
1. **Tampilan**: Custom-drawn `Permukaan Island` selector (`Apple OLED`, `Frosted Glass`, `Warm Paper` with material dots — no legacy default Win32 combobox look) + `Bentuk` (`Notch` / `Capsule`).
2. **Widget**: Drag-to-reorder active widget list (`Music`, `Pomodoro`, `Device`) + `Lirik Music Default Terbuka` toggle (and opt-in online lyrics setting).
3. **Perilaku**: Dual-monitor target selector, `Kecepatan Hover Buka` (`100 / 170 / 280 ms`), `Sembunyikan saat Fullscreen` toggle + `Gaya saat Fullscreen` (`Smart Peek` / `Sembunyi Total`), and `Mulai saat Windows Menyala`.
4. **Tentang**: Official Laguna `logo.svg`, version, student-friendly description (*"Teman fokus & kontrol cepat di atas layar Windows untuk belajar dan produktivitas harian."*), and `Cek Update` — zero technical renderer/RAM/VRAM/CPU metrics.
