# GogoIsland Production Features

## Shell & Interaction
- **Shapes**: Notch (top-edge concave shoulders) and Capsule (floating pill), configurable via tray menu or native Win32 Settings window.
- **Scales & DPI**: `Small`, `Standard`, and `Large` UI scales across `100%`–`200%` DPI and multi-monitor setups (including negative monitor coordinates).
- **Hover & Keyboard**: Immediate hover expand, grace-period hover collapse, Pin mode, Mode Grid (`M` / wheel / pill click), global summon hotkey, and `Escape` dismissal.
- **Fullscreen & Lock Awareness**: Automatically suppresses overlay during fullscreen apps, workstation lock, or display-off states.
- **Zero Focus Stealing**: Transparent corners, notch shoulders, and outside regions click through cleanly to underlying windows.

## Built-in Widgets
1. **Music & Media (`src/widgets/music.rs`)**:
   - Windows GSMTC real-time media playback integration + multi-session switching (`<` / `>`).
   - Cover art decoding with contrast-checked dynamic accent extraction.
   - Play/Pause, Previous, Next, interactive seek bar, and inline WASAPI volume control.
   - Local `.lrc` synced lyrics scan (`%USERPROFILE%\Music`) + explicit opt-in online lyrics (`lrclib.net` via WinHTTP with immediate cancellation).
2. **Focus / Time (`src/widgets/time.rs`)**:
   - Countdown/Pomodoro timer (`1`–`1439` min) and stopwatch that stay accurate while collapsed or across system sleep.
3. **Device (`src/widgets/device.rs`)**:
   - Real-time WASAPI audio volume/mute, DXVA2 monitor brightness, battery status, and transient HUD overlays.
4. **Localization**: Indonesian (`id`) and English (`en`) UI strings.
