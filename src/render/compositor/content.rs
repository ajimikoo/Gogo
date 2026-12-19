//! Pooled retained shared-element content layer manager for the Windows Composition
//! renderer.
//!
//! Key R04.2 optimizations & correctness improvements over R04.1:
//! - **Pooled retained layer lifecycle**: Layers are retained in `layers: HashMap<ElementId, _>`
//!   and toggled via `SetIsVisible(false)` / `SetIsVisible(true)` instead of being destroyed
//!   and recreated across expand/collapse cycles. Eliminates recurring `CreateSpriteVisual`
//!   and `CreateDrawingSurface` overhead on first submit.
//! - **Shared bounded `BrushCache` + `SurfaceCache` + `TextFormatCache` + `CoverLru`**:
//!   Solid layers share `CompositionColorBrush`es; icons, pills, gradient tiles, and static
//!   labels hit the bounded `SurfaceCache` without allocating new surfaces or calling D2D.
//! - **Live in-flight `AnimTrack` reversal continuity**: Every layer tracks its active
//!   `Offset`, `Size`, and `Opacity` animation curves so mid-flight reversals retarget
//!   smoothly from the live sampled state rather than snapping from the old destination.
//! - **Coordinated reveal**: Newly shown layers use subtle staggered ease-out fades
//!   (`RevealGroup::delay_ms`) completely driven by the Windows Compositor.

use super::components::{
    paint_glyph_dc, paint_gradient_tile_dc, paint_pill_dc, paint_text_dc,
    upload_rgba_cover_surface, ElementId, Ink,
};
use super::counters::CounterBank;
use super::d2d::{BrushCache, CoverLru, SurfaceCache, TextFormatCache, MAX_SURFACE_CACHE};
use super::shell::eval_ease_out;
use super::widgets::{build_full_scene, mood, Mood};
use crate::ui::UiState;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use windows::UI::Color;
use windows::{
    core::{Result, HSTRING},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::Graphics::{Direct2D::ID2D1Factory1, DirectWrite::IDWriteFactory},
    UI::Composition::*,
};
use windows_numerics::{Vector2, Vector3};

const TICKS_PER_MS: i64 = 10_000;

#[derive(Clone, Copy, Debug)]
struct Vec3Track {
    from: Vector3,
    to: Vector3,
    start: Instant,
    duration_ms: u64,
}

impl Vec3Track {
    fn static_at(v: Vector3, now: Instant) -> Self {
        Self {
            from: v,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn is_in_flight(&self, now: Instant) -> bool {
        self.duration_ms > 0
            && (now.saturating_duration_since(self.start).as_millis() as u64) < self.duration_ms
    }

    fn sample(&self, now: Instant) -> Vector3 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        Vector3 {
            x: self.from.x + (self.to.x - self.from.x) * k,
            y: self.from.y + (self.to.y - self.from.y) * k,
            z: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Vec2Track {
    from: Vector2,
    to: Vector2,
    start: Instant,
    duration_ms: u64,
}

impl Vec2Track {
    fn static_at(v: Vector2, now: Instant) -> Self {
        Self {
            from: v,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn is_in_flight(&self, now: Instant) -> bool {
        self.duration_ms > 0
            && (now.saturating_duration_since(self.start).as_millis() as u64) < self.duration_ms
    }

    fn sample(&self, now: Instant) -> Vector2 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        Vector2 {
            x: self.from.x + (self.to.x - self.from.x) * k,
            y: self.from.y + (self.to.y - self.from.y) * k,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ScalarTrack {
    from: f32,
    to: f32,
    start: Instant,
    duration_ms: u64,
}

impl ScalarTrack {
    fn static_at(v: f32, now: Instant) -> Self {
        Self {
            from: v,
            to: v,
            start: now,
            duration_ms: 0,
        }
    }

    fn sample(&self, now: Instant) -> f32 {
        if self.duration_ms == 0 {
            return self.to;
        }
        let elapsed_ms = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0;
        let k = eval_ease_out(elapsed_ms / self.duration_ms as f32);
        self.from + (self.to - self.from) * k
    }
}

/// Only start a shared fade if it cannot restart an already visible member.
/// Mixed transitions (for example opening lyrics while chrome remains) can
/// still use an individual fade without interrupting the existing pulse.
#[derive(Clone, Copy, PartialEq)]
enum PulseState {
    Free,
    Occupied,
    Started,
}

struct Reveals {
    values: CompositionPropertySet,
    bindings: [ExpressionAnimation; 4],
    names: [HSTRING; 4],
    exit_binding: ExpressionAnimation,
    exit_name: HSTRING,
    opacity: HSTRING,
    fade: ScalarKeyFrameAnimation,
    easing: CubicBezierEasingFunction,
}

impl Reveals {
    fn new(c: &Compositor, counters: &CounterBank) -> Result<Self> {
        let values = c.CreatePropertySet()?;
        let names = ["Immediate", "Primary", "Controls", "Chrome"].map(HSTRING::from);
        let bind = |name: &HSTRING| -> Result<ExpressionAnimation> {
            values.InsertScalar(name, 1.)?;
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!(
                "pulse.{}",
                name.to_string_lossy()
            )))?;
            e.SetReferenceParameter(&HSTRING::from("pulse"), &values)?;
            Ok(e)
        };
        let bindings = [
            bind(&names[0])?,
            bind(&names[1])?,
            bind(&names[2])?,
            bind(&names[3])?,
        ];
        let exit_name = HSTRING::from("Exit");
        let exit_binding = bind(&exit_name)?;
        CounterBank::add(&counters.animation_creations, 6);
        Ok(Self {
            values,
            bindings,
            names,
            exit_binding,
            exit_name,
            opacity: HSTRING::from("Opacity"),
            fade: c.CreateScalarKeyFrameAnimation()?,
            easing: c.CreateCubicBezierEasingFunction(
                Vector2 { x: 0.22, y: 1. },
                Vector2 { x: 0.36, y: 1. },
            )?,
        })
    }

    fn prepare(&self, from: f32, to: f32, span: u64, delay: u64) -> Result<()> {
        self.fade.InsertKeyFrame(0., from)?;
        self.fade
            .InsertKeyFrameWithEasingFunction(1., to, &self.easing)?;
        let mut dur = self.fade.Duration()?;
        dur.duration = span as i64 * TICKS_PER_MS;
        self.fade.SetDuration(dur)?;
        dur.duration = delay as i64 * TICKS_PER_MS;
        self.fade.SetDelayTime(dur)?;
        self.fade
            .SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)
    }

    #[allow(clippy::too_many_arguments)]
    fn show(
        &self,
        sprite: &SpriteVisual,
        slot: &mut Option<usize>,
        pass: &mut [PulseState; 4],
        from: f32,
        to: f32,
        reveal: super::components::RevealGroup,
        newly_visible: bool,
        now: Instant,
        ms: u64,
        counters: &CounterBank,
    ) -> Result<ScalarTrack> {
        if ms == 0 {
            sprite.StopAnimation(&self.opacity)?;
            *slot = None;
            sprite.SetOpacity(to)?;
            return Ok(ScalarTrack::static_at(to, now));
        }
        use super::components::RevealGroup;
        let index = match reveal {
            RevealGroup::Shared => 0,
            RevealGroup::Primary => 1,
            RevealGroup::Controls => 2,
            RevealGroup::Chrome => 3,
        };
        // The outside controls need enough room inside the moving shell clip.
        let delay = if !newly_visible {
            0
        } else if ms == super::EXPAND_DURATION_MS {
            match reveal {
                RevealGroup::Shared => 0,
                RevealGroup::Chrome => 84,
                RevealGroup::Primary => 96,
                RevealGroup::Controls => 112,
            }
        } else {
            reveal.delay_ms().min(ms / 4)
        };
        let span = (ms - delay).min(160);
        if newly_visible && to == 1. && pass[index] != PulseState::Occupied {
            if pass[index] == PulseState::Free {
                self.prepare(0., 1., span, delay)?;
                self.values.StartAnimation(&self.names[index], &self.fade)?;
                CounterBank::inc(&counters.animation_starts);
                pass[index] = PulseState::Started;
            }
            if *slot != Some(index) {
                sprite.StartAnimation(&self.opacity, &self.bindings[index])?;
                CounterBank::inc(&counters.animation_starts);
                *slot = Some(index);
            }
        } else {
            *slot = None;
            self.prepare(from, to, span, delay)?;
            sprite.SetOpacity(to)?;
            sprite.StartAnimation(&self.opacity, &self.fade)?;
            CounterBank::inc(&counters.animation_starts);
        }
        Ok(ScalarTrack {
            from,
            to,
            start: now + std::time::Duration::from_millis(delay),
            duration_ms: span,
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn fade_out(
        &self,
        sprite: &SpriteVisual,
        slot: &mut Option<usize>,
        exit_pulse: &mut PulseState,
        from: f32,
        now: Instant,
        exit_ms: u64,
        counters: &CounterBank,
    ) -> Result<ScalarTrack> {
        if (from - 1.0).abs() <= 0.02 && *exit_pulse != PulseState::Occupied {
            if *exit_pulse == PulseState::Free {
                self.prepare(1.0, 0.0, exit_ms, 0)?;
                self.values.StartAnimation(&self.exit_name, &self.fade)?;
                CounterBank::inc(&counters.animation_starts);
                *exit_pulse = PulseState::Started;
            }
            if *slot != Some(4) {
                sprite.StartAnimation(&self.opacity, &self.exit_binding)?;
                CounterBank::inc(&counters.animation_starts);
                *slot = Some(4);
            }
        } else {
            *slot = None;
            self.prepare(from, 0.0, exit_ms, 0)?;
            sprite.SetOpacity(0.0)?;
            sprite.StartAnimation(&self.opacity, &self.fade)?;
            CounterBank::inc(&counters.animation_starts);
        }
        Ok(ScalarTrack {
            from,
            to: 0.0,
            start: now,
            duration_ms: exit_ms,
        })
    }
}

// The ring's geometry stays on the compositor between countdown ticks.
struct ProgressRing {
    arc: CompositionEllipseGeometry,
    brush: CompositionColorBrush,
    size: Vector2,
}
impl ProgressRing {
    fn new(c: &Compositor, sprite: &SpriteVisual, size: Vector2) -> Result<Self> {
        let host = c.CreateShapeVisual()?;
        host.SetSize(size)?;
        let center = Vector2 {
            x: size.x / 2.,
            y: size.y / 2.,
        };
        let radius = Vector2 {
            x: size.x * 0.455,
            y: size.y * 0.455,
        };
        host.SetCenterPoint(Vector3 {
            x: center.x,
            y: center.y,
            z: 0.,
        })?;
        host.SetRotationAngleInDegrees(-90.)?;
        let circle = |color: Color| -> Result<_> {
            let arc = c.CreateEllipseGeometry()?;
            arc.SetCenter(center)?;
            arc.SetRadius(radius)?;
            let shape = c.CreateSpriteShapeWithGeometry(&arc)?;
            let brush = c.CreateColorBrushWithColor(color)?;
            shape.SetStrokeBrush(&brush)?;
            shape.SetStrokeThickness(size.x * 0.06)?;
            shape.SetStrokeStartCap(CompositionStrokeCap::Round)?;
            shape.SetStrokeEndCap(CompositionStrokeCap::Round)?;
            host.Shapes()?.Append(&shape)?;
            Ok((arc, brush))
        };
        circle(Color {
            A: 54,
            R: 136,
            G: 136,
            B: 144,
        })?;
        let (arc, brush) = circle(Color::default())?;
        sprite.Children()?.RemoveAll()?;
        sprite.Children()?.InsertAtTop(&host)?;
        Ok(Self { arc, brush, size })
    }
    fn sync(&self, c: &Compositor, ui: &UiState) -> Result<()> {
        let (r, g, b, a) = if ui.break_mode {
            super::components::BATTERY_GREEN
        } else {
            super::components::FOCUS_AMBER
        };
        self.brush.SetColor(Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        let remaining_frac = (ui.timer_remaining_ms as f32
            / (ui.timer_minutes.max(1) as f32 * 60000.))
            .clamp(0., 1.);
        let property = HSTRING::from("TrimEnd");
        self.arc.StopAnimation(&property)?;
        self.arc.SetTrimEnd(remaining_frac)?;
        if ui.timer_running && !ui.reduced_motion && ui.timer_remaining_ms > 0 {
            let anim = c.CreateScalarKeyFrameAnimation()?;
            anim.InsertKeyFrame(0., remaining_frac)?;
            anim.InsertKeyFrameWithEasingFunction(1., 0., &c.CreateLinearEasingFunction()?)?;
            let mut duration = anim.Duration()?;
            duration.duration = ui.timer_remaining_ms as i64 * TICKS_PER_MS;
            anim.SetDuration(duration)?;
            self.arc.StartAnimation(&property, &anim)?;
        }
        Ok(())
    }
}

struct RetainedLayer {
    pulse: Option<usize>,
    sprite: SpriteVisual,
    visible: bool,
    exiting: bool,
    exit_end: Option<Instant>,
    owned_surface: Option<(
        CompositionDrawingSurface,
        CompositionSurfaceBrush,
        (i32, i32),
    )>,
    ink: Ink,
    px_dim: (i32, i32),
    dpi: f32,
    offset_track: Vec3Track,
    size_track: Vec2Track,
    opacity_track: ScalarTrack,
}

pub(super) struct ContentScene {
    ring: Option<ProgressRing>,
    reduced_motion: bool,
    previous_tab: Option<usize>,
    reveals: Reveals,
    offset: Vector3KeyFrameAnimation,
    size: Vector2KeyFrameAnimation,
    layers: HashMap<ElementId, RetainedLayer>,
    active_count: usize,
    brush_cache: BrushCache,
    surface_cache: SurfaceCache,
    cover_lru: CoverLru,
    text_formats: TextFormatCache,
}

impl ContentScene {
    pub(super) fn new(c: &Compositor, counters: &CounterBank) -> Result<Self> {
        CounterBank::add(&counters.animation_creations, 2);
        Ok(Self {
            ring: None,
            reduced_motion: false,
            previous_tab: None,
            reveals: Reveals::new(c, counters)?,
            offset: c.CreateVector3KeyFrameAnimation()?,
            size: c.CreateVector2KeyFrameAnimation()?,
            layers: HashMap::with_capacity(48),
            active_count: 0,
            brush_cache: BrushCache::new(),
            surface_cache: SurfaceCache::new(MAX_SURFACE_CACHE),
            cover_lru: CoverLru::new(),
            text_formats: TextFormatCache::new(),
        })
    }

    pub(super) fn clear(&mut self, container: &ContainerVisual) -> Result<()> {
        container.Children()?.RemoveAll()?;
        self.ring = None;
        self.layers.clear();
        self.active_count = 0;
        self.brush_cache.clear();
        self.surface_cache.clear();
        self.cover_lru.clear();
        self.text_formats.clear();
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn marquee_active(&self) -> bool {
        self.layers
            .get(&ElementId::TrackTitle)
            .is_some_and(|layer| layer.visible && !layer.exiting && layer.owned_surface.is_some())
    }
    pub(super) fn layer_count(&self) -> usize {
        self.active_count
    }

    pub(super) fn pooled_layer_count(&self) -> usize {
        self.layers.len()
    }

    pub(super) fn surface_cache_len(&self) -> usize {
        self.surface_cache.len()
    }

    pub(super) fn surface_cache_bytes(&self) -> usize {
        let volatile_bytes: usize = self
            .layers
            .values()
            .filter_map(|l| l.owned_surface.as_ref())
            .map(|(_, _, (w, h))| (*w as usize).saturating_mul(*h as usize).saturating_mul(4))
            .sum();
        self.surface_cache
            .estimated_bytes()
            .saturating_add(volatile_bytes)
    }

    pub(super) fn cover_lru_len(&self) -> usize {
        self.cover_lru.len()
    }

    pub(super) fn cover_lru_bytes(&self) -> usize {
        self.cover_lru.estimated_bytes()
    }

    /// Earliest remaining exit animation duration (ms) + 16 ms guard so
    /// `ShellTaskId::CompositorSettle` hides exiting layers cleanly with zero ghost layers.
    pub(super) fn pending_exit_delay_ms(&self) -> Option<u64> {
        let now = Instant::now();
        self.layers
            .values()
            .filter(|l| l.visible && l.exiting)
            .filter_map(|l| l.exit_end)
            .max()
            .map(|end| end.saturating_duration_since(now).as_millis() as u64 + 16)
    }

    /// Hides exiting layers whose coordinated fade-out has completed.
    pub(super) fn finish_exiting(&mut self, now: Instant, counters: &CounterBank) -> Result<bool> {
        let mut hid_any = false;
        for layer in self.layers.values_mut() {
            if layer.visible && layer.exiting && layer.exit_end.is_none_or(|end| now >= end) {
                if layer.pulse.is_none() {
                    let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                }
                layer.sprite.SetIsVisible(false)?;
                layer.visible = false;
                layer.exiting = false;
                layer.exit_end = None;
                layer.opacity_track = ScalarTrack::static_at(0.0, now);
                CounterBank::inc(&counters.layer_hides);
                hid_any = true;
            }
        }
        Ok(hid_any)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn sync(
        &mut self,
        c: &Compositor,
        container: &ContainerVisual,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        ui: &UiState,
        dpi: f32,
        animate_ms: u64,
        counters: &CounterBank,
    ) -> Result<bool> {
        let sync_t0 = Instant::now();
        CounterBank::inc(&counters.layer_sync_calls);

        let build_t0 = Instant::now();
        let motion_changed = self.reduced_motion != ui.reduced_motion;
        self.reduced_motion = ui.reduced_motion;
        let items = build_full_scene(ui);
        let tab = (ui.visual_state == crate::ui::view_model::visual_state::EXPANDED
            && !ui.mode_grid_open)
            .then(|| ui.grid_items.iter().position(|i| i.selected))
            .flatten();
        let slide = if animate_ms > 0 {
            tab.zip(self.previous_tab).map_or(0., |(new, old)| {
                (new as f32 - old as f32).signum() * if new == old { 0. } else { 8. * dpi }
            })
        } else {
            0.
        };
        self.previous_tab = tab;
        CounterBank::add(
            &counters.stage_scene_build_us,
            build_t0.elapsed().as_micros() as u64,
        );

        let now = Instant::now();
        let easing = (animate_ms > 0).then(|| self.reveals.easing.clone());
        let span_ticks = (animate_ms.max(1) as i64) * TICKS_PER_MS;

        let children = container.Children()?;
        let mut active_ids = HashSet::with_capacity(items.len());
        let mut any_changed = false;

        let mut pass = [PulseState::Free; 4];
        for item in &items {
            if let Some(index) = self
                .layers
                .get(&item.id)
                .filter(|l| l.visible && !l.exiting)
                .and_then(|l| l.pulse)
                .filter(|&idx| idx < 4)
            {
                pass[index] = PulseState::Occupied;
            }
        }
        for item in items {
            active_ids.insert(item.id);
            let (ox, oy, w_px, h_px) = super::components::canvas_rect(ui, item.rect, dpi);
            let px_dim = (w_px.round().max(1.0) as i32, h_px.round().max(1.0) as i32);
            // Snap settled text & glyph sprites to integer physical pixels so fractional DPI
            // (125%, 150%) renders 1:1 without bilinear resampling blur.
            let snap_px = !item.id.animates_size()
                && matches!(
                    item.ink,
                    Ink::Text { .. } | Ink::Glyph(_, _) | Ink::Pill { .. }
                );
            let target_off = Vector3 {
                x: if snap_px { ox.round() } else { ox },
                y: if snap_px { oy.round() } else { oy },
                z: 0.0,
            };
            let target_sz = Vector2 {
                x: if snap_px { px_dim.0 as f32 } else { w_px },
                y: if snap_px { px_dim.1 as f32 } else { h_px },
            };

            let tile = match item.id {
                ElementId::ModeGridIcon(i)
                | ElementId::ModeGridTile(i)
                | ElementId::ModeGridLabel(i) => Some(i as i32),
                _ => None,
            };
            let drag = ui.dragged_widget.filter(|(kind, _)| Some(*kind) == tile);
            if let Some(mut existing) = self.layers.remove(&item.id) {
                if tile.is_some() {
                    existing.sprite.SetCenterPoint(Vector3 {
                        x: w_px * 0.5,
                        y: h_px * 0.5,
                        z: 0.,
                    })?;
                    existing
                        .sprite
                        .SetRotationAngleInDegrees(drag.map_or(0., |(_, angle)| angle))?;
                    if drag.is_some() {
                        children.Remove(&existing.sprite)?;
                        children.InsertAtTop(&existing.sprite)?;
                    }
                }
                let was_exiting = existing.exiting;
                let was_hidden = !existing.visible;
                if was_exiting {
                    existing.exiting = false;
                    existing.exit_end = None;
                    any_changed = true;
                }
                if was_hidden {
                    existing.sprite.SetIsVisible(true)?;
                    existing.visible = true;
                    CounterBank::inc(&counters.layer_pool_reuses);
                    any_changed = true;
                }

                let ink_changed = ((motion_changed || was_hidden || was_exiting)
                    && item.id == ElementId::TrackTitle)
                    || existing.ink != item.ink
                    || (existing.dpi - dpi).abs() > 0.01;
                let size_repaint = !item.id.animates_size()
                    && !matches!(item.ink, Ink::Solid(_))
                    && existing.px_dim != px_dim;

                let is_lyric_swap = ink_changed
                    && !was_hidden
                    && !self.reduced_motion
                    && matches!(
                        item.id,
                        ElementId::LyricsPrev
                            | ElementId::LyricsActive
                            | ElementId::LyricsNext
                            | ElementId::CompactClock
                    )
                    && matches!(&item.ink, Ink::Text { text, .. } if text != ":" && !text.is_empty());

                if ink_changed || size_repaint {
                    self.apply_ink(
                        c,
                        graphics,
                        d2d_factory,
                        write,
                        &existing.sprite,
                        item.id,
                        &mut existing.owned_surface,
                        &item.ink,
                        px_dim,
                        dpi,
                        counters,
                    )?;
                    existing.ink = item.ink;
                    existing.px_dim = px_dim;
                    existing.dpi = dpi;
                    any_changed = true;
                    if is_lyric_swap {
                        // Smooth 170ms GPU fade + 3px upward slide matching laguna mockup #lyric animation.
                        existing.pulse = None;
                        self.reveals.prepare(0.0, item.opacity, 170, 0)?;
                        existing.sprite.SetOpacity(item.opacity)?;
                        existing
                            .sprite
                            .StartAnimation(&self.reveals.opacity, &self.reveals.fade)?;
                        existing.opacity_track = ScalarTrack {
                            from: 0.0,
                            to: item.opacity,
                            start: now,
                            duration_ms: 170,
                        };
                        let start_off = Vector3 {
                            x: target_off.x,
                            y: target_off.y + 3.0 * dpi,
                            z: 0.0,
                        };
                        let anim = &self.offset;
                        anim.InsertKeyFrame(0.0, start_off)?;
                        anim.InsertKeyFrameWithEasingFunction(
                            1.0,
                            target_off,
                            &self.reveals.easing,
                        )?;
                        let mut dur = anim.Duration()?;
                        dur.duration = 170 * TICKS_PER_MS;
                        anim.SetDuration(dur)?;
                        existing.sprite.SetOffset(target_off)?;
                        existing
                            .sprite
                            .StartAnimation(&HSTRING::from("Offset"), anim)?;
                        existing.offset_track = Vec3Track {
                            from: start_off,
                            to: target_off,
                            start: now,
                            duration_ms: 170,
                        };
                        CounterBank::add(&counters.animation_starts, 2);
                    }
                }

                let anim_t0 = Instant::now();
                let live_off = existing.offset_track.sample(now);
                let live_sz = existing.size_track.sample(now);
                let live_op = existing.opacity_track.sample(now);

                let moved = (existing.offset_track.to.x - target_off.x).abs() > 0.25
                    || (existing.offset_track.to.y - target_off.y).abs() > 0.25;
                if moved
                    || (animate_ms == 0 && existing.offset_track.is_in_flight(now))
                    || was_hidden
                {
                    if drag.is_none() && !was_hidden && item.id.is_shared() {
                        if let Some(ref ease) = easing {
                            if existing.offset_track.is_in_flight(now) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.offset;
                            anim.InsertKeyFrame(0.0, live_off)?;
                            anim.InsertKeyFrameWithEasingFunction(1.0, target_off, ease)?;
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetOffset(target_off)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Offset"), anim)?;
                            CounterBank::inc(&counters.animation_starts);
                            existing.offset_track = Vec3Track {
                                from: live_off,
                                to: target_off,
                                start: now,
                                duration_ms: animate_ms,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                            existing.sprite.SetOffset(target_off)?;
                            existing.offset_track = Vec3Track::static_at(target_off, now);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Offset"));
                        existing.sprite.SetOffset(target_off)?;
                        existing.offset_track = Vec3Track::static_at(target_off, now);
                    }
                    any_changed = true;
                }

                let resized = (existing.size_track.to.x - target_sz.x).abs() > 0.25
                    || (existing.size_track.to.y - target_sz.y).abs() > 0.25;
                if resized
                    || (animate_ms == 0 && existing.size_track.is_in_flight(now))
                    || was_hidden
                {
                    if !was_hidden && item.id.animates_size() {
                        if let Some(ref ease) = easing {
                            if existing.size_track.is_in_flight(now) {
                                CounterBank::inc(&counters.reversal_retargets);
                            }
                            let anim = &self.size;
                            anim.InsertKeyFrame(0.0, live_sz)?;
                            anim.InsertKeyFrameWithEasingFunction(1.0, target_sz, ease)?;
                            let mut dur = anim.Duration()?;
                            dur.duration = span_ticks;
                            anim.SetDuration(dur)?;
                            existing.sprite.SetSize(target_sz)?;
                            existing
                                .sprite
                                .StartAnimation(&HSTRING::from("Size"), anim)?;
                            CounterBank::inc(&counters.animation_starts);
                            existing.size_track = Vec2Track {
                                from: live_sz,
                                to: target_sz,
                                start: now,
                                duration_ms: animate_ms,
                            };
                        } else {
                            let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                            existing.sprite.SetSize(target_sz)?;
                            existing.size_track = Vec2Track::static_at(target_sz, now);
                        }
                    } else {
                        let _ = existing.sprite.StopAnimation(&HSTRING::from("Size"));
                        existing.sprite.SetSize(target_sz)?;
                        existing.size_track = Vec2Track::static_at(target_sz, now);
                    }
                    any_changed = true;
                }

                // Coordinated reveal when coming back from hidden pool or opacity changes
                let start_op = if was_hidden { 0.0 } else { live_op };
                if was_hidden
                    || (animate_ms == 0 && live_op != item.opacity)
                    || (existing.opacity_track.to - item.opacity).abs() > 0.01
                {
                    existing.opacity_track = self.reveals.show(
                        &existing.sprite,
                        &mut existing.pulse,
                        &mut pass,
                        start_op,
                        item.opacity,
                        item.reveal,
                        was_hidden,
                        now,
                        animate_ms,
                        counters,
                    )?;
                    any_changed = true;
                }
                CounterBank::add(
                    &counters.stage_anim_submit_us,
                    anim_t0.elapsed().as_micros() as u64,
                );

                self.layers.insert(item.id, existing);
            } else {
                // First-time creation for this ElementId: insert into pooled container.
                let sprite = c.CreateSpriteVisual()?;
                sprite.SetOffset(target_off)?;
                sprite.SetSize(target_sz)?;
                CounterBank::inc(&counters.layer_creations);

                let mut owned_surface = None;
                self.apply_ink(
                    c,
                    graphics,
                    d2d_factory,
                    write,
                    &sprite,
                    item.id,
                    &mut owned_surface,
                    &item.ink,
                    px_dim,
                    dpi,
                    counters,
                )?;
                children.InsertAtTop(&sprite)?;

                let anim_t0 = Instant::now();
                let mut pulse = None;
                let opacity_track = self.reveals.show(
                    &sprite,
                    &mut pulse,
                    &mut pass,
                    0.,
                    item.opacity,
                    item.reveal,
                    true,
                    now,
                    animate_ms,
                    counters,
                )?;
                CounterBank::add(
                    &counters.stage_anim_submit_us,
                    anim_t0.elapsed().as_micros() as u64,
                );

                self.layers.insert(
                    item.id,
                    RetainedLayer {
                        pulse,
                        sprite,
                        visible: true,
                        exiting: false,
                        exit_end: None,
                        owned_surface,
                        ink: item.ink,
                        px_dim,
                        dpi,
                        offset_track: Vec3Track::static_at(target_off, now),
                        size_track: Vec2Track::static_at(target_sz, now),
                        opacity_track,
                    },
                );
                any_changed = true;
            }
            if let Some(layer) = self.layers.get(&item.id) {
                let sprite = &layer.sprite;
                if item.id == ElementId::TimeRing {
                    if self.ring.as_ref().is_none_or(|r| r.size != target_sz) {
                        self.ring = Some(ProgressRing::new(c, sprite, target_sz)?);
                    }
                    if let Some(ring) = &self.ring {
                        ring.sync(c, ui)?;
                    }
                }
                if ui.reduced_motion {
                    sprite.StopAnimation(&HSTRING::from("Offset"))?;
                    sprite.SetOffset(target_off)?;
                }
                if slide != 0.
                    && !matches!(
                        item.id,
                        ElementId::HeaderSettingsIcon
                            | ElementId::HeaderPinIcon
                            | ElementId::HeaderDate
                            | ElementId::HeaderClock
                            | ElementId::HeaderModeDot(_)
                    )
                {
                    let anim = c.CreateVector3KeyFrameAnimation()?;
                    let linear = c.CreateLinearEasingFunction()?;
                    for i in 0..=40 {
                        let u = i as f32 / 40.;
                        anim.InsertKeyFrameWithEasingFunction(
                            u,
                            Vector3 {
                                x: target_off.x + slide * (1. - super::shell::spring_progress(u)),
                                ..target_off
                            },
                            &linear,
                        )?;
                    }
                    let mut span = anim.Duration()?;
                    span.duration = super::shell::SETTLE_MS as i64 * TICKS_PER_MS;
                    anim.SetDuration(span)?;
                    sprite.StartAnimation(&HSTRING::from("Offset"), &anim)?;
                }
                if matches!(
                    item.id,
                    ElementId::MascotEye(_) | ElementId::VisualizerBar(_)
                ) {
                    let scale = HSTRING::from("Scale");
                    sprite.StopAnimation(&scale)?;
                    sprite.SetScale(Vector3 {
                        x: 1.,
                        y: 1.,
                        z: 1.,
                    })?;
                    let gaze = HSTRING::from("AnchorPoint");
                    sprite.StopAnimation(&gaze)?;
                    sprite.SetAnchorPoint(Vector2::default())?;
                    if !ui.reduced_motion
                        && matches!(item.id, ElementId::MascotEye(_))
                        && mood(ui) == Mood::Idle
                    {
                        let glance = c.CreateVector2KeyFrameAnimation()?;
                        for (t, x) in [
                            (0., 0.),
                            (0.45, 0.),
                            (0.47, -0.12),
                            (0.56, -0.12),
                            (0.58, 0.),
                            (1., 0.),
                        ] {
                            glance.InsertKeyFrame(t, Vector2 { x, y: 0. })?;
                        }
                        let mut span = glance.Duration()?;
                        span.duration = 6800 * TICKS_PER_MS;
                        glance.SetDuration(span)?;
                        glance.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        sprite.StartAnimation(&gaze, &glance)?;
                    }
                    sprite.SetCenterPoint(Vector3 {
                        x: w_px / 2.,
                        y: h_px / 2.,
                        z: 0.,
                    })?;
                    if !ui.reduced_motion
                        && (!matches!(item.id, ElementId::VisualizerBar(_)) || ui.playing)
                    {
                        let anim = c.CreateVector3KeyFrameAnimation()?;
                        let mut span = anim.Duration()?;
                        if let ElementId::VisualizerBar(i) = item.id {
                            const WAVE_MS: [i64; 4] = [1150, 1380, 1020, 1260];
                            const WAVE_CURVES: [[(f32, f32); 5]; 4] = [
                                [
                                    (0.0, 0.44),
                                    (0.30, 0.96),
                                    (0.60, 0.36),
                                    (0.84, 0.72),
                                    (1.0, 0.44),
                                ],
                                [
                                    (0.0, 0.80),
                                    (0.28, 0.38),
                                    (0.58, 1.00),
                                    (0.82, 0.48),
                                    (1.0, 0.80),
                                ],
                                [
                                    (0.0, 0.56),
                                    (0.26, 1.00),
                                    (0.56, 0.40),
                                    (0.80, 0.84),
                                    (1.0, 0.56),
                                ],
                                [
                                    (0.0, 0.38),
                                    (0.34, 0.88),
                                    (0.66, 0.42),
                                    (0.86, 0.74),
                                    (1.0, 0.38),
                                ],
                            ];
                            let idx = (i as usize) % WAVE_MS.len();
                            span.duration = WAVE_MS[idx] * TICKS_PER_MS;
                            anim.SetDuration(span)?;
                            let smooth_ease = c.CreateCubicBezierEasingFunction(
                                Vector2 { x: 0.45, y: 0.0 },
                                Vector2 { x: 0.55, y: 1.0 },
                            )?;
                            for (t, y) in WAVE_CURVES[idx] {
                                anim.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector3 { x: 1., y, z: 1. },
                                    &smooth_ease,
                                )?;
                            }
                        } else {
                            span.duration = 4800 * TICKS_PER_MS;
                            anim.SetDuration(span)?;
                            let frames = [(0., 1.), (0.95, 1.), (0.975, 0.12), (1., 1.)];
                            for (t, y) in frames {
                                anim.InsertKeyFrame(t, Vector3 { x: 1., y, z: 1. })?;
                            }
                        }
                        anim.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                        sprite.StartAnimation(&scale, &anim)?;
                    }
                }
            }
        }
        // Coordinated exit for secondary layers on animated collapse/mode switch,
        // and immediate hide on reduced-motion/snap or once an exit fade finishes.
        let mut exit_pulse = if self.layers.values().any(|l| {
            l.visible && l.exiting && l.pulse == Some(4) && l.exit_end.is_some_and(|e| now < e)
        }) {
            PulseState::Occupied
        } else {
            PulseState::Free
        };
        let exit_ms = (animate_ms / 2).clamp(60, 95);
        for (&id, layer) in &mut self.layers {
            if !active_ids.contains(&id) && layer.visible {
                if id == ElementId::TrackTitle && !layer.exiting {
                    if let Some((_, brush, _)) = layer.owned_surface.as_ref() {
                        brush.StopAnimation(&HSTRING::from("Offset"))?;
                    }
                }
                if id == ElementId::TimeRing && !layer.exiting {
                    if let Some(ring) = &self.ring {
                        ring.arc.StopAnimation(&HSTRING::from("TrimEnd"))?;
                    }
                }
                if animate_ms == 0 || (layer.exiting && layer.exit_end.is_none_or(|e| now >= e)) {
                    if layer.pulse.is_none() {
                        let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                    }
                    layer.sprite.SetIsVisible(false)?;
                    layer.visible = false;
                    layer.exiting = false;
                    layer.exit_end = None;
                    layer.opacity_track = ScalarTrack::static_at(0.0, now);
                    CounterBank::inc(&counters.layer_hides);
                    any_changed = true;
                } else if !layer.exiting {
                    if matches!(id, ElementId::MascotEye(_)) && ui.hover && !ui.reduced_motion {
                        let perk = c.CreateVector3KeyFrameAnimation()?;
                        perk.InsertKeyFrame(
                            1.,
                            Vector3 {
                                x: 1.,
                                y: 1.16,
                                z: 1.,
                            },
                        )?;
                        let mut duration = perk.Duration()?;
                        duration.duration = 60 * TICKS_PER_MS;
                        perk.SetDuration(duration)?;
                        layer
                            .sprite
                            .StartAnimation(&HSTRING::from("Scale"), &perk)?;
                    }
                    let live_op = layer.opacity_track.sample(now);
                    if live_op <= 0.02 {
                        if layer.pulse.is_none() {
                            let _ = layer.sprite.StopAnimation(&self.reveals.opacity);
                        }
                        layer.sprite.SetIsVisible(false)?;
                        layer.visible = false;
                        layer.exiting = false;
                        layer.exit_end = None;
                        layer.opacity_track = ScalarTrack::static_at(0.0, now);
                        CounterBank::inc(&counters.layer_hides);
                    } else {
                        let anim_t0 = Instant::now();
                        layer.opacity_track = self.reveals.fade_out(
                            &layer.sprite,
                            &mut layer.pulse,
                            &mut exit_pulse,
                            live_op,
                            now,
                            exit_ms,
                            counters,
                        )?;
                        CounterBank::add(
                            &counters.stage_anim_submit_us,
                            anim_t0.elapsed().as_micros() as u64,
                        );
                        layer.exiting = true;
                        layer.exit_end = Some(now + std::time::Duration::from_millis(exit_ms));
                    }
                    any_changed = true;
                }
            }
        }

        self.active_count = active_ids.len();
        CounterBank::add(
            &counters.stage_content_sync_us,
            sync_t0.elapsed().as_micros() as u64,
        );
        Ok(any_changed)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ink(
        &mut self,
        c: &Compositor,
        graphics: &CompositionGraphicsDevice,
        d2d_factory: &ID2D1Factory1,
        write: &IDWriteFactory,
        sprite: &SpriteVisual,
        id: ElementId,
        owned_surface: &mut Option<(
            CompositionDrawingSurface,
            CompositionSurfaceBrush,
            (i32, i32),
        )>,
        ink: &Ink,
        px_dim: (i32, i32),
        dpi: f32,
        counters: &CounterBank,
    ) -> Result<()> {
        if id == ElementId::TimeRing {
            return Ok(());
        }
        match ink {
            Ink::Solid(rgba) => {
                let brush = self.brush_cache.get_or_create(c, *rgba, counters)?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Cover {
                image,
                accent,
                seed,
                radius,
            } => {
                if let Some(cov) = image.as_ref().filter(|cv| cv.is_valid()) {
                    // Cache by image and normalized corner radius. Use a square crop just
                    // large enough for the expanded cover, including when compact appears first.
                    let side = (108. * dpi).ceil().min(cov.w.min(cov.h) as f32).max(1.);
                    let r = side * radius * dpi / px_dim.0.max(1) as f32;
                    let key = {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        (cov.hash, side.to_bits(), r.to_bits()).hash(&mut h);
                        h.finish()
                    };
                    if let Some(brush) = self.cover_lru.get(key) {
                        sprite.SetBrush(&brush)?;
                        CounterBank::inc(&counters.surface_reuses);
                        crate::runtime::metrics::record_artwork_cache_hit();
                        return Ok(());
                    }
                    let surface = graphics.CreateDrawingSurface(
                        Size {
                            Width: side,
                            Height: side,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    CounterBank::inc(&counters.surface_creations);
                    upload_rgba_cover_surface(&surface, cov, d2d_factory, side, r, counters)?;
                    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                    brush.SetStretch(CompositionStretch::UniformToFill)?;
                    brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
                    sprite.SetBrush(&brush)?;
                    let cover_bytes = (side.ceil() as usize)
                        .saturating_mul(side.ceil() as usize)
                        .saturating_mul(4);
                    self.cover_lru.insert(key, surface, brush, cover_bytes);
                    crate::runtime::metrics::record_artwork_conversion();
                    return Ok(());
                }
                let key = ink.surface_cache_key(px_dim, dpi).expect("cover cache key");
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let r = *radius * dpi;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        super::capture::paint_cover_bitmap_dc(
                            dc,
                            d2d_factory,
                            ox,
                            oy,
                            w,
                            h,
                            &super::components::procedural_cover(*seed, *accent),
                            r,
                        )
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Pill {
                fill,
                radius,
                border,
                border_width,
            } => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let r = *radius * dpi;
                let bw = *border_width;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_pill_dc(dc, ox, oy, w, h, *fill, r, *border, bw, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::GradientTile {
                top,
                bottom,
                radius,
                border,
            } => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let r = *radius * dpi;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_gradient_tile_dc(dc, ox, oy, w, h, *top, *bottom, r, *border, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Text {
                text,
                size,
                weight,
                color,
                align,
                wrap,
            } => {
                let fmt =
                    self.text_formats
                        .get_or_create(write, *size * dpi, *weight, *align, *wrap)?;
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                if id == ElementId::TrackTitle {
                    *owned_surface = None;
                    let pad_left = 2.5 * dpi;
                    if !self.reduced_motion {
                        let mut metrics =
                            windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                        unsafe {
                            write
                                .CreateTextLayout(
                                    &text.encode_utf16().collect::<Vec<_>>(),
                                    &fmt,
                                    65536.,
                                    h,
                                )?
                                .GetMetrics(&mut metrics)?;
                        }
                        if metrics.width + pad_left > w {
                            let fade = (12. * dpi).min(w * 0.2);
                            let width = (metrics.width.ceil() + pad_left + fade).min(8192.);
                            let surface = graphics.CreateDrawingSurface(
                                Size {
                                    Width: width,
                                    Height: h,
                                },
                                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                                DirectXAlphaMode::Premultiplied,
                            )?;
                            CounterBank::inc(&counters.surface_creations);
                            super::d2d::with_surface_dc(&surface, counters, |dc, ox, oy| {
                                unsafe {
                                    dc.SetDpi(96., 96.);
                                    dc.Clear(None);
                                }
                                paint_text_dc(
                                    write,
                                    dc,
                                    ox + pad_left,
                                    oy,
                                    width - pad_left - fade,
                                    h,
                                    text,
                                    &fmt,
                                    *color,
                                )
                            })?;
                            let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                            brush.SetStretch(CompositionStretch::None)?;
                            brush.SetHorizontalAlignmentRatio(0.)?;
                            let mask = c.CreateLinearGradientBrush()?;
                            mask.SetStartPoint(Vector2::default())?;
                            mask.SetEndPoint(Vector2 { x: 1., y: 0. })?;
                            for (pos, alpha) in [(0., 255), (1. - fade / w, 255), (1., 0)] {
                                mask.ColorStops()?.Append(
                                    &c.CreateColorGradientStopWithOffsetAndColor(
                                        pos,
                                        Color {
                                            A: alpha,
                                            R: 255,
                                            G: 255,
                                            B: 255,
                                        },
                                    )?,
                                )?;
                            }
                            let clipped = c.CreateMaskBrush()?;
                            clipped.SetSource(&brush)?;
                            clipped.SetMask(&mask)?;
                            let scroll = c.CreateVector2KeyFrameAnimation()?;
                            let linear = c.CreateLinearEasingFunction()?;
                            let distance = (width - w).max(0.);
                            for (t, x) in [
                                (0., 0.),
                                (0.1, 0.),
                                (0.5, -distance),
                                (0.6, -distance),
                                (1., 0.),
                            ] {
                                scroll.InsertKeyFrameWithEasingFunction(
                                    t,
                                    Vector2 { x, y: 0. },
                                    &linear,
                                )?;
                            }
                            let mut span = scroll.Duration()?;
                            span.duration =
                                ((distance / dpi / 28. * 2500.).max(5500.) as i64) * TICKS_PER_MS;
                            scroll.SetDuration(span)?;
                            scroll.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                            brush.StartAnimation(&HSTRING::from("Offset"), &scroll)?;
                            sprite.SetBrush(&clipped)?;
                            *owned_surface = Some((surface, brush, (width as i32, px_dim.1)));
                            return Ok(());
                        }
                    }
                }
                // Two pre-rendered strips advance at wall-clock boundaries on the
                // compositor. No Win32 clock deadline is needed while compact.
                if let ElementId::ClockDigits(hour) = id {
                    let lt = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                    let (count, step, first) = if hour {
                        (24, 3600000i64, lt.wHour as i32)
                    } else {
                        (60, 60000i64, lt.wMinute as i32)
                    };
                    let elapsed = lt.wMilliseconds as i64
                        + 1000 * lt.wSecond as i64
                        + if hour { 60000 * lt.wMinute as i64 } else { 0 };
                    let surface = graphics.CreateDrawingSurface(
                        Size {
                            Width: w,
                            Height: h * count as f32,
                        },
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        DirectXAlphaMode::Premultiplied,
                    )?;
                    CounterBank::inc(&counters.surface_creations);
                    super::d2d::with_surface_dc(&surface, counters, |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96., 96.);
                            dc.Clear(None);
                        }
                        for i in 0..count {
                            paint_text_dc(
                                write,
                                dc,
                                ox,
                                oy + i as f32 * h,
                                w,
                                h,
                                &format!("{:02}", (first + i) % count),
                                &fmt,
                                *color,
                            )?;
                        }
                        Ok(())
                    })?;
                    let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                    brush.SetStretch(CompositionStretch::None)?;
                    brush.SetVerticalAlignmentRatio(0.)?;
                    let ticks = c.CreateVector2KeyFrameAnimation()?;
                    let hold = c.CreateStepEasingFunctionWithStepCount(1)?;
                    ticks.InsertKeyFrame(0., Vector2::default())?;
                    let period = step * count as i64;
                    for i in 1..=count {
                        let fraction = (step * i as i64 - elapsed) as f32 / period as f32;
                        ticks.InsertKeyFrameWithEasingFunction(
                            fraction,
                            Vector2 {
                                x: 0.,
                                y: -h * (i % count) as f32,
                            },
                            &hold,
                        )?;
                    }
                    let mut duration = ticks.Duration()?;
                    duration.duration = period * TICKS_PER_MS;
                    ticks.SetDuration(duration)?;
                    ticks.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
                    brush.StartAnimation(&HSTRING::from("Offset"), &ticks)?;
                    sprite.SetBrush(&brush)?;
                    *owned_surface = Some((surface, brush, px_dim));
                    return Ok(());
                }
                if id.is_volatile_text() {
                    let need_new = owned_surface
                        .as_ref()
                        .is_none_or(|(_, _, dim)| *dim != px_dim);
                    if need_new {
                        let surface = graphics.CreateDrawingSurface(
                            Size {
                                Width: w,
                                Height: h,
                            },
                            DirectXPixelFormat::B8G8R8A8UIntNormalized,
                            DirectXAlphaMode::Premultiplied,
                        )?;
                        CounterBank::inc(&counters.surface_creations);
                        let brush = c.CreateSurfaceBrushWithSurface(&surface)?;
                        brush.SetStretch(CompositionStretch::Fill)?;
                        brush.SetBitmapInterpolationMode(
                            CompositionBitmapInterpolationMode::Linear,
                        )?;
                        *owned_surface = Some((surface, brush, px_dim));
                    } else {
                        CounterBank::inc(&counters.surface_reuses);
                    }
                    if let Some((surface, brush, _)) = owned_surface.as_ref() {
                        super::d2d::with_surface_dc(surface, counters, |dc, ox, oy| {
                            unsafe {
                                dc.SetDpi(96.0, 96.0);
                                dc.Clear(None);
                            }
                            paint_text_dc(write, dc, ox, oy, w, h, text, &fmt, *color)
                        })?;
                        sprite.SetBrush(brush)?;
                    }
                    return Ok(());
                }
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let pad_left = if id == ElementId::TrackTitle {
                    2.5 * dpi
                } else {
                    0.0
                };
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_text_dc(
                            write,
                            dc,
                            ox + pad_left,
                            oy,
                            (w - pad_left).max(1.0),
                            h,
                            text,
                            &fmt,
                            *color,
                        )
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
            Ink::Glyph(kind, color) => {
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let w = px_dim.0.max(1) as f32;
                let h = px_dim.1.max(1) as f32;
                let brush = self.surface_cache.get_or_paint(
                    c,
                    graphics,
                    key,
                    px_dim,
                    counters,
                    |dc, ox, oy| {
                        unsafe {
                            dc.SetDpi(96.0, 96.0);
                            dc.Clear(None);
                        }
                        paint_glyph_dc(dc, d2d_factory, ox, oy, w, h, *kind, *color, dpi)
                    },
                )?;
                sprite.SetBrush(&brush)?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn vec3_track_samples_mid_flight_for_continuous_reversal() {
        let t0 = Instant::now() - Duration::from_millis(100);
        let tr = Vec3Track {
            from: Vector3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            to: Vector3 {
                x: 200.0,
                y: 100.0,
                z: 0.0,
            },
            start: t0,
            duration_ms: 240,
        };
        let now = Instant::now();
        assert!(tr.is_in_flight(now));
        let mid = tr.sample(now);
        assert!(mid.x > 10.0 && mid.x < 195.0, "mid.x={}", mid.x);
        assert!(mid.y > 5.0 && mid.y < 98.0, "mid.y={}", mid.y);
    }
}
