use crate::model::{OverlayShape, OverlayVisualState, PanelScale};

pub const SCREEN_MARGIN_DIP: f32 = 12.0;
pub const NOTCH_SHOULDER_DIP: f32 = 10.0;
pub const CAPSULE_TOP_GAP_DIP: f32 = 8.0;
pub const MIN_BUTTON_TARGET_DIP: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkAreaDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl RectDip {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(self) -> f32 {
        self.y + self.height * 0.5
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && px >= self.x
            && px <= self.right()
            && py >= self.y
            && py <= self.bottom()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectPx {
    pub const ZERO: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    pub fn right(self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StateMetricsDip {
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub shoulder: f32,
    pub top_gap: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayGeometry {
    pub shape: OverlayShape,
    pub visual_state: OverlayVisualState,
    pub dpi_scale: f32,
    pub text_scale: f32,
    pub text_scale_x: f32,
    pub text_scale_y: f32,
    pub visible: bool,
    pub body_dip: RectDip,
    pub body_px: RectPx,
    pub surface_dip: RectDip,
    pub surface_px: RectPx,
    pub corner_radius_dip: f32,
    pub shoulder_dip: f32,
    pub top_gap_dip: f32,
    pub play_pause_rect_dip: RectDip,
    pub prev_rect_dip: RectDip,
    pub next_rect_dip: RectDip,
    pub seek_bar_rect_dip: RectDip,
    pub tab_music_rect_dip: RectDip,
    pub tab_time_rect_dip: RectDip,
    pub tab_device_rect_dip: RectDip,
    pub close_rect_dip: RectDip,
}

pub fn base_metrics_dip(
    shape: OverlayShape,
    state: OverlayVisualState,
    scale: PanelScale,
) -> StateMetricsDip {
    let f = scale.factor();
    let (w, h, r) = match (shape, state) {
        (_, OverlayVisualState::Hidden) => (0.0, 0.0, 0.0),
        (OverlayShape::Notch, OverlayVisualState::Idle) => (148.0, 44.0, 16.0),
        (OverlayShape::Notch, OverlayVisualState::CompactMusic) => (224.0, 50.0, 20.0),
        (OverlayShape::Notch, OverlayVisualState::Peek) => (252.0, 56.0, 20.0),
        (OverlayShape::Notch, OverlayVisualState::Expanded) => (380.0, 228.0, 26.0),
        (OverlayShape::Notch, OverlayVisualState::Hud) => (244.0, 48.0, 20.0),
        (OverlayShape::Capsule, OverlayVisualState::Idle) => (132.0, 38.0, 19.0),
        (OverlayShape::Capsule, OverlayVisualState::CompactMusic) => (210.0, 44.0, 22.0),
        (OverlayShape::Capsule, OverlayVisualState::Peek) => (236.0, 50.0, 25.0),
        (OverlayShape::Capsule, OverlayVisualState::Expanded) => (360.0, 212.0, 26.0),
        (OverlayShape::Capsule, OverlayVisualState::Hud) => (232.0, 44.0, 22.0),
    };

    StateMetricsDip {
        width: w * f,
        height: h * f,
        corner_radius: r * f,
        shoulder: match (shape, state) {
            (OverlayShape::Notch, OverlayVisualState::Hidden) => 0.0,
            (OverlayShape::Notch, _) => NOTCH_SHOULDER_DIP * f,
            (OverlayShape::Capsule, _) => 0.0,
        },
        top_gap: match (shape, state) {
            (OverlayShape::Capsule, OverlayVisualState::Hidden) => 0.0,
            (OverlayShape::Capsule, _) => CAPSULE_TOP_GAP_DIP,
            (OverlayShape::Notch, _) => 0.0,
        },
    }
}

pub fn max_surface_bounds_dip(
    shape: OverlayShape,
    scale: PanelScale,
    work_area: WorkAreaDip,
) -> RectDip {
    let expanded = base_metrics_dip(shape, OverlayVisualState::Expanded, scale);
    let shadow_pad = 12.0;
    let total_w = (expanded.width + expanded.shoulder * 2.0 + shadow_pad * 2.0)
        .min((work_area.width - SCREEN_MARGIN_DIP * 2.0).max(160.0));
    let total_h = expanded.height + expanded.top_gap + shadow_pad;
    let x = (work_area.x + (work_area.width - total_w) * 0.5)
        .clamp(work_area.x, work_area.x + work_area.width - total_w);
    RectDip {
        x,
        y: work_area.y,
        width: total_w,
        height: total_h,
    }
}

pub fn dip_to_px_rect(rect: RectDip, dpi_scale: f32) -> RectPx {
    let x0 = (rect.x * dpi_scale).round() as i32;
    let y0 = (rect.y * dpi_scale).round() as i32;
    let x1 = (rect.right() * dpi_scale).round() as i32;
    let y1 = (rect.bottom() * dpi_scale).round() as i32;
    RectPx {
        x: x0,
        y: y0,
        width: (x1 - x0).max(0),
        height: (y1 - y0).max(0),
    }
}

pub fn compute_overlay_geometry(
    shape: OverlayShape,
    state: OverlayVisualState,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    text_scale: f32,
) -> OverlayGeometry {
    let m = base_metrics_dip(shape, state, scale);
    compute_from_metrics(shape, state, m, scale, work_area, dpi_scale, text_scale)
}

#[allow(clippy::too_many_arguments)]
pub fn compute_interpolated_geometry(
    shape: OverlayShape,
    target_state: OverlayVisualState,
    from_metrics: StateMetricsDip,
    to_metrics: StateMetricsDip,
    t: f32,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    text_scale: f32,
) -> OverlayGeometry {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    let blended = StateMetricsDip {
        width: lerp(from_metrics.width, to_metrics.width).max(0.0),
        height: lerp(from_metrics.height, to_metrics.height).max(0.0),
        corner_radius: lerp(from_metrics.corner_radius, to_metrics.corner_radius).max(0.0),
        shoulder: lerp(from_metrics.shoulder, to_metrics.shoulder).max(0.0),
        top_gap: lerp(from_metrics.top_gap, to_metrics.top_gap).max(0.0),
    };
    compute_from_metrics(
        shape,
        target_state,
        blended,
        scale,
        work_area,
        dpi_scale,
        text_scale,
    )
}

fn compute_from_metrics(
    shape: OverlayShape,
    state: OverlayVisualState,
    metrics: StateMetricsDip,
    scale: PanelScale,
    work_area: WorkAreaDip,
    dpi_scale: f32,
    text_scale: f32,
) -> OverlayGeometry {
    let max_surface = max_surface_bounds_dip(shape, scale, work_area);
    if metrics.width <= 1.0 || metrics.height <= 1.0 {
        return OverlayGeometry {
            shape,
            visual_state: OverlayVisualState::Hidden,
            dpi_scale,
            text_scale,
            text_scale_x: 1.0,
            text_scale_y: 1.0,
            visible: false,
            body_dip: RectDip::ZERO,
            body_px: RectPx::ZERO,
            surface_dip: max_surface,
            surface_px: dip_to_px_rect(max_surface, dpi_scale),
            corner_radius_dip: 0.0,
            shoulder_dip: 0.0,
            top_gap_dip: 0.0,
            play_pause_rect_dip: RectDip::ZERO,
            prev_rect_dip: RectDip::ZERO,
            next_rect_dip: RectDip::ZERO,
            seek_bar_rect_dip: RectDip::ZERO,
            tab_music_rect_dip: RectDip::ZERO,
            tab_time_rect_dip: RectDip::ZERO,
            tab_device_rect_dip: RectDip::ZERO,
            close_rect_dip: RectDip::ZERO,
        };
    }

    let max_body_w = (work_area.width - SCREEN_MARGIN_DIP * 2.0 - metrics.shoulder * 2.0).max(96.0);
    let body_w = metrics.width.min(max_body_w);
    let body_h = metrics
        .height
        .min((work_area.height - SCREEN_MARGIN_DIP).max(32.0));
    let body_x = (work_area.x + (work_area.width - body_w) * 0.5).clamp(
        work_area.x + SCREEN_MARGIN_DIP,
        work_area.x + work_area.width - SCREEN_MARGIN_DIP - body_w,
    );
    let body_y = work_area.y + metrics.top_gap;

    let body_dip = RectDip {
        x: body_x,
        y: body_y,
        width: body_w,
        height: body_h,
    };

    let (
        play_pause_rect_dip,
        prev_rect_dip,
        next_rect_dip,
        seek_bar_rect_dip,
        tab_music_rect_dip,
        tab_time_rect_dip,
        tab_device_rect_dip,
        close_rect_dip,
    ) = compute_controls(state, body_dip);

    OverlayGeometry {
        shape,
        visual_state: state,
        dpi_scale,
        text_scale,
        text_scale_x: 1.0,
        text_scale_y: 1.0,
        visible: true,
        body_dip,
        body_px: dip_to_px_rect(body_dip, dpi_scale),
        surface_dip: max_surface,
        surface_px: dip_to_px_rect(max_surface, dpi_scale),
        corner_radius_dip: metrics.corner_radius.min(body_h * 0.5),
        shoulder_dip: metrics.shoulder,
        top_gap_dip: metrics.top_gap,
        play_pause_rect_dip,
        prev_rect_dip,
        next_rect_dip,
        seek_bar_rect_dip,
        tab_music_rect_dip,
        tab_time_rect_dip,
        tab_device_rect_dip,
        close_rect_dip,
    }
}

fn compute_controls(
    state: OverlayVisualState,
    body: RectDip,
) -> (
    RectDip,
    RectDip,
    RectDip,
    RectDip,
    RectDip,
    RectDip,
    RectDip,
    RectDip,
) {
    match state {
        OverlayVisualState::CompactMusic | OverlayVisualState::Peek => {
            // Keep play/pause anchored horizontally at a predictable right offset so hover never pulls it away.
            let btn_size = MIN_BUTTON_TARGET_DIP.max(32.0);
            let right_pad = 12.0;
            let pp = RectDip {
                x: body.right() - right_pad - btn_size,
                y: body.y + (body.height - btn_size) * 0.5,
                width: btn_size,
                height: btn_size,
            };
            (
                pp,
                RectDip::ZERO,
                RectDip::ZERO,
                RectDip::ZERO,
                RectDip::ZERO,
                RectDip::ZERO,
                RectDip::ZERO,
                RectDip::ZERO,
            )
        }
        OverlayVisualState::Expanded => {
            let pad = 16.0;
            let tab_h = 32.0;
            let tab_y = body.y + 12.0;
            let tab_w = ((body.width - pad * 2.0 - 40.0) / 3.0).max(64.0);
            let tab_music = RectDip {
                x: body.x + pad,
                y: tab_y,
                width: tab_w,
                height: tab_h,
            };
            let tab_time = RectDip {
                x: tab_music.right() + 6.0,
                y: tab_y,
                width: tab_w,
                height: tab_h,
            };
            let tab_device = RectDip {
                x: tab_time.right() + 6.0,
                y: tab_y,
                width: tab_w,
                height: tab_h,
            };
            let close_btn = RectDip {
                x: body.right() - 12.0 - 32.0,
                y: tab_y,
                width: 32.0,
                height: 32.0,
            };

            let seek_y = body.bottom() - 82.0;
            let seek_bar = RectDip {
                x: body.x + 20.0,
                y: seek_y,
                width: (body.width - 40.0).max(60.0),
                height: 20.0,
            };

            let btn_y = body.bottom() - 52.0;
            let pp_size = 42.0;
            let pp = RectDip {
                x: body.center_x() - pp_size * 0.5,
                y: btn_y,
                width: pp_size,
                height: pp_size,
            };
            let side_size = 36.0;
            let prev = RectDip {
                x: pp.x - 16.0 - side_size,
                y: btn_y + (pp_size - side_size) * 0.5,
                width: side_size,
                height: side_size,
            };
            let next = RectDip {
                x: pp.right() + 16.0,
                y: btn_y + (pp_size - side_size) * 0.5,
                width: side_size,
                height: side_size,
            };

            (
                pp, prev, next, seek_bar, tab_music, tab_time, tab_device, close_btn,
            )
        }
        _ => (
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
            RectDip::ZERO,
        ),
    }
}
