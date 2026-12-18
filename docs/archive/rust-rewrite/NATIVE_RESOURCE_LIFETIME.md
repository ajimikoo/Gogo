# Native resource lifetime

The UI thread initializes WinRT STA and its current-thread dispatcher. The target closes before compositor shutdown. The queue receives ShutdownQueueAsync before the apartment guard uninitializes WinRT. Shutdown completion is not awaited. The HWND guard destroys the popup. Successful SetWindowRgn transfers region ownership to Windows.

Hardware D3D11 with BGRA support supplies the DXGI device used by D2D. No WARP retry is configured. Each successful [surface BeginDraw](https://learn.microsoft.com/en-us/windows/apps/develop/composition/composition-native-interop) pairs with EndDraw even on paint errors. The returned pixel offset is honored. Only audit capture maps staging textures.

A failed update triggers one rebuild of the graphics device and surface cache from retained state. Persistent failure logs a diagnostic. The app does not automatically replace a running target or detect removal while quiescent. Startup fallback applies to construction only. Three forced resource rebuilds passed locally. Physical device removal, sleep, lock and GPU switching remain unverified.

Run cargo test --locked --lib desktop_rebuild_and_input -- --ignored --nocapture on an interactive hardware desktop. This also checks cache limits, HWND teardown, DPI resize, WindowFromPoint and mouse messages delivered to an isolated receiver process.

## Sprint R04 Autonomous Recovery & Stress Lifetime Findings

- Graphics rebuild failures now schedule ShellTaskId::Recovery on the shared DeadlineScheduler with bounded exponential backoff (RecoveryController::next_retry_delay_ms), automatically cleared on recovery or shutdown.
- last_shell_contour is committed transactionally only after paint_shell_contour and all four content_clip insets succeed.
- Under 512-transition burst stress (stress512_native), Native peaked at 136.79 MiB Private Commit (99.78 MiB at end) and 3,597 handles (646 at end) due to DirectComposition deferred resource reclamation, compared to Slint's 7.83 MiB Private Commit and 173 handles.
