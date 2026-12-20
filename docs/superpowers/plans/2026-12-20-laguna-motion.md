# Laguna adaptive motion

- [x] Compare Activity First JS, Motion Lab and HIG with the native pipeline.
- [x] Capture JS reference positions and reproduce discrepancies in Rust.
- [x] Implement context selection and bounded analytical trajectories in core.
- [x] Share motion with compositor geometry, content, input and feedback.
- [x] Verify interruptions, deadlines, DPI, reduced motion and native presentation.
- [x] Run AGENTS.md commands and report evidence and limitations.

## Reference and evidence

Activity First defines the profiles in `selectMotion`, the base rates in
`render`, and the visibility gates in `animate`. The native implementation
samples a closed-form solution at absolute elapsed times. It resolves the
first overshoot collision analytically with a bounded search, so hitting
the limit does not depend on which display refresh sampled the peak.
Windows Composition interpolates the submitted samples. Retargeting uses
the predicted instantaneous state; compositor presentation can lag dispatch.

For the 116 → 412 DIP Signature fixture, `integrate` gives 330.48533 DIP
and 1664.80347 DIP/s at 100 ms. The first peak exceeds the destination by
0.87804 DIP and the model settles at 660 ms. The display-rate regression
allows one refresh interval between settlement and observation.

`--compositor-proof` checks calls during flight, while `--record-native`
captures the window with Windows Graphics Capture. Use the latter for
visual evidence: the proof can fall back to a Direct2D scene. WGC reception
times include delivery latency. A paced `--motion-benchmark` measures CPU
and first submission with synthetic inputs, not photon latency. The stress
probe submits accelerated state changes and counts resource operations;
it does not independently inspect every presented frame.

## Release verification

Version 0.3.4, 60.002 Hz, 125% desktop scale. Formatting, locked check,
Clippy with warnings denied, 217 regular tests, three hardware tests and
portable packaging passed. An earlier compositor proof failed once during
packaging; the isolated rerun and final suites passed. Cause unconfirmed.

The final stress run recorded 90 surface creations, 630 balanced D2D draws
and no device rebuilds. The idle probe observed no timer deliveries or
renders in five seconds. In 32 valid synthetic trials, first submission
had a median of 0.893 ms and a p95 of 3.444 ms. The first Music → Focus
sample reached 47.422 ms (44.320 ms elapsed before first geometry); the
second took 1.786 ms. This outlier remains unexplained.

Evidence is local to `artifacts/laguna/release-motion/`. The 12 WGC expansion
samples have 18.58 px mean absolute width error versus the normalized JS
trajectory at receive time. Replay rates change playback of the captured
frames. They do not constitute new display measurements. Multi-monitor
handoff, full DPI/refresh hardware coverage and pixel parity remain open.
