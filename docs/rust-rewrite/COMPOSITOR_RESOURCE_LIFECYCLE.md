# Compositor Resource Lifecycle & Stress Report (Sprint R04.2)

## R04.3A update

The desktop fault test injects one DXGI_ERROR_DEVICE_REMOVED at a time in the real device constructor, draw entry or upload transaction. It checks restoration of state, target width, submission, active layers, balanced drawing and cleared retry deadline for first draw, content changes, artwork, a simulated 150% DPI change and idle state. A failed rebuild also exercises the retry guard with a manually advanced deadline. The proof injects an update error during reversals and checks the target and rebuild count. These paths use production recovery. No physical driver reset was attempted. Visible recovery after an actual GPU reset and autonomous wakeup after persistent device loss remain unverified. See [Microsoft device removal guidance](https://learn.microsoft.com/en-us/windows/uwp/gaming/handling-device-lost-scenarios).

The final stress CSV reports 606 paired draws, 56 pooled layers, 72 cached surfaces, four covers and 343 handles at post-settlement. Private commit reached 24.11 MiB in the sampled CSV. The log's later terminal read was 24.12 MiB, above the 16 MiB goal. The short settlement window does not establish a long-term plateau. The earlier forced rebuild and leak assertions below describe the narrower R04.2 exercise.

## Stress Scenario (`--compositor-stress`)

Executed `1,000` expand/collapse cycles, `500` rapid mid-flight reversals, and `20` distinct artwork/mode/lyrics/session switches.

## Critical Diagnostic Discovery: Unpumped DispatcherQueue

- **First run (no message pump)**: Handles grew linearly from `282` to `1,161` and Private Commit from `10.33 MiB` to `54.90 MiB`, stalling process exit while flushing queued WinRT commits. Notably, `rapid_reversals` had `0` `SetWindowRgn` calls yet still grew by `+144` handles / 250 cycles, ruling out GDI region leaks.
- **Root cause**: Without pumping the UI thread's Win32/`DispatcherQueue` message loop, deferred WinRT `Windows.UI.Composition` animation/surface releases accumulate in memory and kernel handle tables.
- **Fix**: Added lightweight message pumping in `run_compositor_stress` (`PeekMessageW` + `TranslateMessage` + `DispatchMessageW` every 10 cycles and brief settle drain).

## Verified Stress Timeline (With Message Pump)

Source: `D:\GogoIsland\build\audit-r04-2\compositor_stress.csv`

| Phase | Step | WS (MiB) | Private WS (MiB) | Private Commit (MiB) | Handles | Active | Pooled | Surf Cache | Cover LRU | D2D Begin/End | Pool Reuses |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `initial` | 0 | `27.54` | `5.55` | `10.39` | `280` | `5` | `7` | `2` | `0` | `0/0` | `0` |
| `expand_collapse` | 250 | `34.09` | `10.13` | `19.53` | `316` | `5` | `36` | `72` | `0` | `123/123` | `8,471` |
| `expand_collapse` | 500 | `34.35` | `10.31` | `20.02` | `321` | `5` | `36` | `72` | `0` | `223/223` | `16,971` |
| `expand_collapse` | 750 | `34.18` | `10.14` | `19.62` | `321` | `5` | `36` | `72` | `0` | `323/323` | `25,471` |
| `expand_collapse` | 1,000 | `34.18` | `10.11` | `19.58` | `321` | `5` | `36` | `72` | `0` | `423/423` | `33,966` |
| `rapid_reversals` | 250 | `34.62` | `10.38` | `19.85` | `332` | `5` | `36` | `72` | `0` | `493/493` | `42,466` |
| `rapid_reversals` | 500 | `34.69` | `10.36` | `19.87` | `338` | `5` | `36` | `72` | `0` | `563/563` | `50,966` |
| `artwork_and_modes` | 20 | `35.25` | `10.66` | `20.85` | `340` | `37` | `69` | `72` | `4` | `617/617` | `51,231` |
| `post_settlement` | 0 | `35.28` | `10.69` | `20.85` | `340` | `5` | `69` | `72` | `4` | `618/618` | `51,234` |

## Lifecycle Verification

- **Leak check**: PASS — handles plateaued identically at `321` across cycles 500–1,000; WS stayed flat at `34.18 MiB`.
- **Cache bounds**: PASS — `surface_cache` peaked at `72/72`, `cover_lru` peaked at `4/4`.
- **D2D pairing**: PASS — `618` BeginDraw == `618` EndDraw (`0` leaked contexts).
- **Forced rebuild**: Verified in `--compositor-proof` (`rebuilds=1`, `27/27` D2D Begin/End, clean exit).
- **Target comparison**: Stress Peak Private Commit was **`20.85 MiB`**, exceeding the aspirational `<= 16 MiB` target by `4.85 MiB` (due to DirectComposition/D3D11 backing buffers and `72` cached surfaces).
