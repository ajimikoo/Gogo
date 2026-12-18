//! Pooled retained shared-element content layer manager for Sprint R04.2
//! (`--renderer compositor`).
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
use super::widgets::build_full_scene;
use crate::ui::UiState;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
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
        CounterBank::add(&counters.animation_creations, 5);
        Ok(Self {
            values,
            bindings,
            names,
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
}

struct RetainedLayer {
    pulse: Option<usize>,
    sprite: SpriteVisual,
    visible: bool,
    ink: Ink,
    px_dim: (i32, i32),
    dpi: f32,
    offset_track: Vec3Track,
    size_track: Vec2Track,
    opacity_track: ScalarTrack,
}

pub(super) struct ContentScene {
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
        self.layers.clear();
        self.active_count = 0;
        self.brush_cache.clear();
        self.surface_cache.clear();
        self.cover_lru.clear();
        self.text_formats.clear();
        Ok(())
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

    pub(super) fn cover_lru_len(&self) -> usize {
        self.cover_lru.len()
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
        let items = build_full_scene(ui);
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
                .filter(|l| l.visible)
                .and_then(|l| l.pulse)
            {
                pass[index] = PulseState::Occupied;
            }
        }
        for item in items {
            active_ids.insert(item.id);
            let (ox, oy, w_px, h_px) = super::components::canvas_rect(ui, item.rect, dpi);
            let target_off = Vector3 {
                x: ox,
                y: oy,
                z: 0.0,
            };
            let target_sz = Vector2 { x: w_px, y: h_px };
            let px_dim = (w_px.round() as i32, h_px.round() as i32);

            if let Some(mut existing) = self.layers.remove(&item.id) {
                let was_hidden = !existing.visible;
                if was_hidden {
                    existing.sprite.SetIsVisible(true)?;
                    existing.visible = true;
                    CounterBank::inc(&counters.layer_pool_reuses);
                    any_changed = true;
                }

                let ink_changed = existing.ink != item.ink || (existing.dpi - dpi).abs() > 0.01;
                let size_repaint = !item.id.animates_size()
                    && !matches!(item.ink, Ink::Solid(_))
                    && existing.px_dim != px_dim;

                if ink_changed || size_repaint {
                    self.apply_ink(
                        c,
                        graphics,
                        d2d_factory,
                        write,
                        &existing.sprite,
                        &item.ink,
                        px_dim,
                        dpi,
                        counters,
                    )?;
                    existing.ink = item.ink;
                    existing.px_dim = px_dim;
                    existing.dpi = dpi;
                    any_changed = true;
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
                    if !was_hidden && item.id.is_shared() {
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

                self.apply_ink(
                    c,
                    graphics,
                    d2d_factory,
                    write,
                    &sprite,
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
        }

        // Hide inactive pooled layers instead of destroying them.
        for (&id, layer) in &mut self.layers {
            if !active_ids.contains(&id) && layer.visible {
                if layer.pulse.is_none() {
                    layer.sprite.StopAnimation(&self.reveals.opacity)?;
                }
                layer.sprite.SetIsVisible(false)?;
                layer.visible = false;
                layer.opacity_track = ScalarTrack::static_at(0.0, now);
                CounterBank::inc(&counters.layer_hides);
                any_changed = true;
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
        ink: &Ink,
        px_dim: (i32, i32),
        dpi: f32,
        counters: &CounterBank,
    ) -> Result<()> {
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
                    self.cover_lru.insert(key, surface, brush);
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
                let key = ink.surface_cache_key(px_dim, dpi).unwrap_or(0);
                let fmt =
                    self.text_formats
                        .get_or_create(write, *size * dpi, *weight, *align, *wrap)?;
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
                        paint_text_dc(dc, ox, oy, w, h, text, &fmt, *color)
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
