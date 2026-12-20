# GogoIsland Product Roadmap

## 1. Product Vision & Target Audience

GogoIsland is a lightweight, native Windows 10/11 (x64) Dynamic Island crafted for **Everyday / General Windows Users (Pengguna Umum)**, **Students (Pelajar)**, **University Students (Mahasiswa)**, and **Remote Workers (WFH / WFA)**.

Its core promise is **measurable daily productivity**: cutting Alt-Tab context-switching, keeping focus unbroken, surfacing actionable info at a glance without opening full apps, and reducing everyday desktop friction.

- **Beautiful when noticed. Quiet when forgotten.** Always within peripheral reach without stealing window focus or cluttering the desktop.
- **Glance, act, stay in flow.** One-click micro-actions (media, volume, timers, notes, schedules, mic mute) replace repeated window switches and tray hunting.
- **Laguna craft & motion.** Apple HIG-inspired materials, frosted glass depth, and fluid spring physics rendered on the compositor thread.
- **Zero idle overhead.** `0` idle timer wakeups — the Win32 timer disarms completely when no deadline is active.
- **Privacy-first & local-first.** No accounts, no telemetry, no analytics, and no microphone audio capture.

| Persona | Core Daily Needs | Daily Productivity Value | GogoIsland Capabilities |
| :--- | :--- | :--- | :--- |
| **Everyday / General Windows Users (Pengguna Umum)** | Effortless media, sound, brightness, quick reminders, and clipboard access without cluttering the screen. | Cuts repetitive Alt-Tab and taskbar hunting; keeps routine controls one glance away. | Media/seek & volume controls, brightness/battery HUD, quick timers, scratchpad, clipboard snippets, daily checklists. |
| **Students (Pelajar)** | Staying on top of homework, study blocks, and class schedules without desktop distractions. | Protects study flow with visual timeboxing and single-glance schedules instead of opening browsers or apps. | Focus/Pomodoro presets, quick checklists, local timetable countdowns, quiet study music controls & lyrics. |
| **University Students (Mahasiswa)** | Balancing lectures, lab rooms, deadlines, research notes, and campus battery life. | Prevents missed classes/deadlines and eliminates app juggling across lectures, tabs, and notes. | Assignments & exam milestones, `.ics` class schedules, ephemeral scratchpad, battery/brightness/volume glances. |
| **Remote Workers (WFH / WFA)** | Navigating back-to-back calls, distributed timezones, rapid note capture, and deep-work boundaries. | Saves minutes per day in meeting transitions, keeps focus protected, and surfaces urgent info without notification sprawl. | Meeting countdowns & one-click links, privacy-first mic-mute indicator, world clock, DND context profiles. |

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
**Productivity goal:** Eliminate micro-interruptions from opening separate to-do, notepad, clipboard, or timer apps.

1. **Quick Tasks / Mini Checklist**: Lightweight checklist in the expanded island with a compact remaining-count pill and local JSON persistence.
   - *Productivity impact:* Keeps the next 1–3 actions visible without stealing screen space—helping general users tick off errands, students track homework, and remote workers clear daily priorities without losing flow.
2. **Quick Scratchpad & Local Clipboard Snippets**: Ephemeral scratchpad notes and recent text snippets — strictly opt-in and stored locally only.
   - *Productivity impact:* Cuts app-switching and re-copying friction when jotting quick ideas, pasting links/commands, or capturing lecture/call snippets on the fly.
3. **Focus & Deep Work Presets**: One-tap `25/5`, `50/10`, and `90/20` session presets with gentle break/posture reminders and a daily focus counter.
   - *Productivity impact:* Turns timeboxing into a single click with visible progress—sustaining unbroken study blocks for students and protected deep-work sprints for remote workers and everyday users.

### Phase 2 — Schedule, Classes & Meetings
**Productivity goal:** Surface time-critical context automatically so calendar apps and browser tabs can stay closed.

4. **Today's Schedule (Classes & Meetings)**: Local `.ics` import alongside a manual timetable editor; shows next-class or next-meeting countdown, room number, or one-click meeting link.
   - *Productivity impact:* Removes last-minute calendar checking and late joins—guiding general users through appointments, students to the right classroom/lab, and remote workers straight into calls with one click.
5. **Deadlines & Milestones**: Assignments, exams, and sprint/project due dates with quiet, escalating compact indicators as deadlines approach.
   - *Productivity impact:* Replaces noisy reminder popups with calm peripheral urgency—helping students avoid missed submissions, university students pace exams, and remote workers hit deliverables on time.

### Phase 3 — WFH / WFA & Study Environment
**Productivity goal:** Keep essential system and team awareness one glance away to reduce desktop friction on the move.

6. **Meeting & Focus Companion**: Privacy-first WASAPI system mic-mute toggle/indicator with **zero audio capture**, plus an *In a Meeting / DND* quiet mode.
   - *Productivity impact:* Eliminates fumbling for mute buttons across apps and cuts call-anxiety for remote workers, online-class students, and everyday voice/video users.
7. **World Clock & Timezones**: Multi-timezone glance for distributed WFA/WFH teams and international submission deadlines.
   - *Productivity impact:* Removes mental math and browser searches when scheduling calls across timezones or checking global deadlines and events.
8. **WFA System & Connectivity Glance**: Battery/power-plan summary, Wi-Fi/network status, and quick device toggles.
   - *Productivity impact:* Surfaces power and network health before drops interrupt a lecture, call, or gaming/browsing session—cutting trips into Windows Settings and the system tray.

### Phase 4 — Profiles, Quiet Notifications & v1.0 Readiness
**Productivity goal:** Compress workspace setup into one click and filter out low-value interruptions ahead of `1.0.0`.

9. **Context Profiles**: One-click switching between *Everyday*, *Study*, *Work / WFH*, and *Chill* profiles to rearrange active widget order and toggle quiet-mode rules.
   - *Productivity impact:* Lets any user reconfigure their island for the task at hand in a second—cutting setup friction between work, study, and personal time.
10. **Selective Notification Bridge**: Opt-in, quiet island summaries for chosen apps (e.g., Teams, Slack, LMS, messaging), automatically gated by Focus/DND state.
    - *Productivity impact:* Cuts notification-driven context-switching by letting general users, students, and remote workers triage only what matters—and silently ignore the rest during focus blocks.

## 4. Architectural Guardrails (Non-Negotiable)

Every planned feature must comply with the accepted production architecture:

- **Pure Rust Native + `Windows.UI.Composition`**: No WebView2, Electron, Slint, Qt, .NET, or browser-based runtimes. No per-frame CPU shell rasterization during morphs.
- **Zero Telemetry & Zero Audio Capture**: No analytics, no tracking, and no microphone audio recording permissions or streams.
- **Zero Idle Polling Timers**: `DeadlineScheduler` must disarm the Win32 timer completely whenever no deadline is active.
