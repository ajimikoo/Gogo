# GogoIsland Product Roadmap

## 1. Product Vision & Target Audience

GogoIsland is a lightweight, native Windows 10/11 (x64) Dynamic Island crafted for **Students (Pelajar)**, **University Students (Mahasiswa)**, and **Remote Workers (WFH / WFA)**.

- **Beautiful when noticed. Quiet when forgotten.** Always within peripheral reach without stealing window focus or cluttering the desktop.
- **Laguna craft & motion.** Apple HIG-inspired materials, frosted glass depth, and fluid spring physics rendered on the compositor thread.
- **Zero idle overhead.** `0` idle timer wakeups — the Win32 timer disarms completely when no deadline is active.
- **Privacy-first & local-first.** No accounts, no telemetry, no analytics, and no microphone audio capture.

| Persona | Core Daily Needs | GogoIsland Capabilities |
| :--- | :--- | :--- |
| **Students (Pelajar)** | Staying on top of homework, study blocks, and class schedules without desktop distractions. | Focus/Pomodoro presets, quick checklists, local timetable countdowns, quiet study music controls & lyrics. |
| **University Students (Mahasiswa)** | Balancing lectures, lab rooms, deadlines, research notes, and campus battery life. | Assignments & exam milestones, `.ics` class schedules, ephemeral scratchpad, battery/brightness/volume glances. |
| **Remote Workers (WFH / WFA)** | Navigating back-to-back calls, distributed timezones, rapid note capture, and deep-work boundaries. | Meeting countdowns & one-click links, privacy-first mic-mute indicator, world clock, DND context profiles. |

## 2. Shipped Foundations (R01–R05 & v0.3.4 Laguna)

### Platform & Architecture Milestones
- **R01–R04.3B**: Architecture evaluation, deterministic core state machine, spring motion engine, `Windows.UI.Composition` retained visual tree, and GPU/resource lifecycle hardening.
- **R05**: Permanent consolidation into a single pure **Rust Native** implementation at the repository root, removal of legacy C++20/Slint renderers, pure Win32 dark-mode Settings window (`src/ui/settings_window.rs`), and unified build/CI/release pipeline.

### Shipped Widgets & Core Features
- **Music & Media (`src/widgets/music.rs`)**: Real-time Windows GSMTC playback with multi-session switching, cover-art accent extraction, playback/seek/WASAPI volume controls, local `.lrc` synced lyrics, and opt-in online lyrics (`lrclib.net` via WinHTTP).
- **Focus / Time (`src/widgets/time.rs`)**: Countdown/Pomodoro timer (`1`–`1439` min) and stopwatch that stay accurate while collapsed or across system sleep.
- **Device (`src/widgets/device.rs`)**: Real-time WASAPI audio volume/mute, DXVA2 monitor brightness, battery status, and transient HUD overlays.
- **Shell & Reliability**: Notch and Capsule shapes, `Small`/`Standard`/`Large` scales across `100%`–`200%` DPI and multi-monitor setups, fullscreen/lock suppression, click-through transparency, and zero focus stealing.

### v0.3.4 Laguna Polish
- Seamless `LayerVisual` Notch and Capsule silhouettes.
- Real GPU Gaussian backdrop blur for **Frost Dark** and **Frost Light** materials with a uniform specular rim.
- Fluid weighted springs and spatial micro-scale content reveals.
- Non-resetting `DeadlineScheduler` hover dwell for predictable expand/collapse behavior.
- Built-in 24-hour update check and full Indonesian (`id`) / English (`en`) localization.

## 3. Phased Roadmap

### Phase 1 — Daily Flow & Quick Capture
High-impact everyday utilities valuable across all three personas.

1. **Quick Tasks / Mini Checklist**: Lightweight checklist in the expanded island with a compact remaining-count pill and local JSON persistence.
2. **Quick Scratchpad & Local Clipboard Snippets**: Ephemeral scratchpad notes and recent text snippets — strictly opt-in and stored locally only.
3. **Focus & Deep Work Presets**: One-tap `25/5`, `50/10`, and `90/20` session presets with gentle break/posture reminders and a daily focus counter.

### Phase 2 — Schedule, Classes & Meetings
Time-aware context without forcing a calendar app or browser tab to stay open.

4. **Today's Schedule (Classes & Meetings)**: Local `.ics` import alongside a manual timetable editor; shows next-class or next-meeting countdown, room number, or one-click meeting link.
5. **Deadlines & Milestones**: Assignments, exams, and sprint/project due dates with quiet, escalating compact indicators as deadlines approach.

### Phase 3 — WFH / WFA & Study Environment
Ambient workspace awareness built for hybrid work and long study sessions.

6. **Meeting & Focus Companion**: Privacy-first WASAPI system mic-mute toggle/indicator with **zero audio capture**, plus an *In a Meeting / DND* quiet mode.
7. **World Clock & Timezones**: Multi-timezone glance for distributed WFA/WFH teams and international submission deadlines.
8. **WFA System & Connectivity Glance**: Battery/power-plan summary, Wi-Fi/network status, and quick device toggles.

### Phase 4 — Profiles, Quiet Notifications & v1.0 Readiness
Cohesive mode switching and calm notification triage ahead of `1.0.0`.

9. **Context Profiles**: One-click switching between *Study*, *Work / WFH*, and *Chill* profiles to rearrange active widget order and toggle quiet-mode rules.
10. **Selective Notification Bridge**: Opt-in, quiet island summaries for chosen apps (e.g., Teams, Slack, LMS), automatically gated by Focus/DND state.

## 4. Architectural Guardrails (Non-Negotiable)

Every planned feature must comply with the accepted production architecture:

- **Pure Rust Native + `Windows.UI.Composition`**: No WebView2, Electron, Slint, Qt, .NET, or browser-based runtimes. No per-frame CPU shell rasterization during morphs.
- **Zero Telemetry & Zero Audio Capture**: No analytics, no tracking, and no microphone audio recording permissions or streams.
- **Zero Idle Polling Timers**: `DeadlineScheduler` must disarm the Win32 timer completely whenever no deadline is active.
