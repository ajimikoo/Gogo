# R04.3A compositor animation architecture

## Ownership and targets

A window owns one compositor, a device, a retained shell and a content pool. A state change computes an absolute target in physical pixels. The shell updates before region planning and content synchronization. No explicit commit, GPU fence, DWM flush or scoped completion batch is inserted into hover handling. The timing recorder still stops at the end of the complete render call. A shell property write alone would overstate responsiveness.

R04.2 bound geometry to a property set but animated each component separately. R04.3A stores six start and end coordinates and one normalized Progress. Thirteen persistent expressions interpolate the rounded rectangle, two shoulders and four content insets. Notch selection is discrete. On retarget the Rust track estimates the current pose using the same cubic Bézier, replaces endpoints, and starts one reusable scalar animation. Reduced motion writes the destination and stops the clock. The animated shell needs no application frame callback.

## Layers and reveals

Sprites, text surfaces, artwork and brushes have different lifetimes. Hidden sprites stay pooled. A returning sprite resets offset and size and can join a reveal. Unchanged destinations no longer restart moving tracks just because the sampled position is still changing.

Four persistent expression definitions read opacity from a shared property set. Each sync marks a channel occupied if any visible member survives. A free channel starts once for newly visible opaque members. A retained binding can be reused across hides. Mixed membership, a new opacity target or partial opacity uses a separate start from the reusable scalar template so surviving controls do not blink. A snap detaches the expression and writes the target directly. There is no per-transition callback list. Offset and size keep separate vector templates because shared artwork and text can retarget independently.

For a 240 ms expansion, shared elements start immediately. Header, primary and control reveals wait 84, 96 and 112 ms respectively. These delays avoid exposing the final coordinates of controls before the expanding clip reaches them. Other transitions use the normal group delays. Delay and duration are rewritten on each reuse. The curve is restrained ease-out. Retargeting samples position, with no transfer of the derivative or claim of spring velocity continuity.

## Accounting and failure boundaries

Construction allocates 13 shell expressions, four reveal expressions and four keyframe definitions. Benchmark counters reset after warmup. Animation creations count application factory calls. Animation starts count dynamic starts including layer bindings. Neither counts internal DWM allocations or the number currently running. The stage timer for content animation includes track sampling, stops, setters and starts. Dividing it by starts only estimates amortized cost.

Device replacement discards device-dependent surfaces, brushes, layers and region state. The compositor and its property sets remain alive. New sprites bind again when shown. A transient device-removed or device-reset result during initial device construction gets one immediate retry. Render-time failures use the existing rebuild and scheduled retry path. The cache limits remain 72 static surfaces, four uploaded covers, 64 brushes and 64 text formats. No process working-set trim or renderer fallback is used.

## API references

- [Microsoft relation-based animations and expression references](https://learn.microsoft.com/en-us/windows/apps/develop/composition/relation-animations)
- [Keyframe templates and timing](https://learn.microsoft.com/en-us/windows/uwp/composition/time-animations)
- [Direct2D and Direct3D interoperation](https://learn.microsoft.com/en-us/windows/win32/direct2d/direct2d-and-direct3d-interoperation-overview)
- [windows-rs message loop](https://github.com/microsoft/windows-rs/blob/master/crates/libs/window/src/window.rs)
