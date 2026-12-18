# GogoIsland Product Roadmap

## Product Vision

GogoIsland is a lightweight, native Windows Dynamic Island utility for students and university students:
- **Beautiful when noticed. Quiet when forgotten.**
- Smooth Apple macOS/iOS-inspired motion with immediate hover response.
- Minimal idle CPU (`0` idle timer wakeups) and efficient memory usage.
- Modular architecture built to scale to 20–30 student productivity widgets.

## Completed Foundations

- **Sprint R01–R04.3B**: Architecture evaluation, motion engine, Windows.UI.Composition renderer, resource lifecycle hardening.
- **Sprint R05 (Current)**: Permanent Rust Native consolidation at repository root, removal of C++20/Slint/legacy native renderers, pure Win32 Settings window, unified build/CI/release pipeline, and regression suite.

## Planned Student Productivity Widgets (Post-R05)

1. **Class Schedules**: Next-class countdown, room/building glance, quick compact indicator.
2. **Assignments & Academic Calendar**: Upcoming deadlines, exam reminders, syllabus milestones.
3. **Focus & Pomodoro Enhancements**: Study session presets, break reminders, distraction-free mode.
4. **Tasks & Quick Capture**: Lightweight checklist accessible directly from the expanded island.
5. **Notifications & Clipboard**: Quiet, non-intrusive toast integration and recent clipboard snippets.
6. **Device Monitoring Enhancements**: Battery health, thermal/network glance, and quick toggles.
