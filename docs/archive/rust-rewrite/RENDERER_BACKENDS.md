# Comparing overlays

Run powershell -ExecutionPolicy Bypass -File .\rust\build-comparison.ps1 from the repository root. The script uses target-r03 to avoid overwriting a running Cargo executable. Each build/rust-{slint,native} directory contains GogoIsland.exe and renderer.txt. Keep the pair together. Exit the running app before launching the other. Normal launches share settings and services. Audits bypass settings writes and service startup.

Selection precedence is --renderer slint|native|auto, adjacent renderer.txt, then Slint. Auto retries Slint on native construction failure. Explicit native reports errors. Redirect stderr to check renderer=. Both builds include Slint settings.

    Win32 input + services -> StateMachine -> WidgetRuntime + shared layout
                                            -> UiState + ShellMotionModel
                                                | Slint DIB -> layered HWND
                                                | D2D sprites -> DesktopWindowTarget

Use --click-test, --snapshot-dir PATH, --perf-audit FILE and --motion-benchmark --runs 30 --warmup-secs 2 --report-dir PATH separately. Run rust/measure-comparison.ps1 for one minute per scene per backend. Run --renderer native --record-native EMPTY_DIRECTORY for timestamped window PNGs. Recording is bounded to 128 MiB of buffered pixels.
