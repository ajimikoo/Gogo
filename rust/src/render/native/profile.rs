//! Scoped opt-in micro-profiler for native rendering operations (R04-B).
//!
//! Zero overhead when disabled (`GOGOISLAND_NATIVE_PROFILE` unset). When set to a
//! file path, records per-operation QPC durations in memory (zero synchronous I/O
//! in the hot path) and exports summary statistics on `Host::drop`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Op {
    ShellPaint = 0,
    ContentClip = 1,
    RegionApply = 2,
    UiStateClone = 3,
    SceneBuild = 4,
    SurfaceCreate = 5,
    LayerDraw = 6,
    AnimCreate = 7,
    LayerSyncTotal = 8,
}

const OP_COUNT: usize = 9;
const OP_NAMES: [&str; OP_COUNT] = [
    "shell_paint",
    "content_clip",
    "region_apply",
    "uistate_clone",
    "scene_build",
    "surface_create",
    "layer_draw",
    "anim_create",
    "layer_sync_total",
];

fn output_path() -> Option<&'static PathBuf> {
    static PATH: OnceLock<Option<PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        std::env::var_os("GOGOISLAND_NATIVE_PROFILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    })
    .as_ref()
}

#[inline]
pub(super) fn enabled() -> bool {
    output_path().is_some()
}

struct Bucket {
    samples_us: Vec<u64>,
    total_us: u64,
}

impl Bucket {
    fn new() -> Self {
        Self {
            samples_us: Vec::new(),
            total_us: 0,
        }
    }
}

thread_local! {
    static BUCKETS: RefCell<[Bucket; OP_COUNT]> = RefCell::new(std::array::from_fn(|_| Bucket::new()));
}

#[inline]
pub(super) fn start() -> Option<Instant> {
    enabled().then(Instant::now)
}

#[inline]
pub(super) fn finish(op: Op, t0: Option<Instant>) {
    let Some(t0) = t0 else { return };
    let us = t0.elapsed().as_micros() as u64;
    BUCKETS.with(|b| {
        let mut arr = b.borrow_mut();
        let bucket = &mut arr[op as usize];
        bucket.total_us = bucket.total_us.saturating_add(us);
        if bucket.samples_us.len() < 100_000 {
            bucket.samples_us.push(us);
        }
    });
}

fn percentile(sorted: &[u64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = (((sorted.len() - 1) as f64) * pct).round() as usize;
    sorted[idx.min(sorted.len() - 1)] as f64 / 1000.0
}

pub(super) fn flush_report() {
    let Some(path) = output_path() else { return };
    let mut lines = Vec::with_capacity(OP_COUNT + 4);
    let mut grand_total_us = 0u64;
    BUCKETS.with(|b| {
        let arr = b.borrow();
        for (i, bucket) in arr.iter().enumerate() {
            if i != Op::LayerSyncTotal as usize {
                grand_total_us = grand_total_us.saturating_add(bucket.total_us);
            }
        }
        lines.push(format!(
            "# Native Renderer Bottleneck Profile (sum_components={:.3} ms)",
            grand_total_us as f64 / 1000.0
        ));
        lines.push(
            "operation,count,total_ms,mean_ms,p50_ms,p95_ms,p99_ms,max_ms,pct_total".to_string(),
        );
        for (i, bucket) in arr.iter().enumerate() {
            let mut s = bucket.samples_us.clone();
            s.sort_unstable();
            let count = s.len();
            let total_ms = bucket.total_us as f64 / 1000.0;
            let mean_ms = if count > 0 {
                total_ms / count as f64
            } else {
                0.0
            };
            let pct = if grand_total_us > 0 && i != Op::LayerSyncTotal as usize {
                (bucket.total_us as f64 / grand_total_us as f64) * 100.0
            } else {
                0.0
            };
            lines.push(format!(
                "{},{},{:.3},{:.4},{:.4},{:.4},{:.4},{:.4},{:.1}",
                OP_NAMES[i],
                count,
                total_ms,
                mean_ms,
                percentile(&s, 0.50),
                percentile(&s, 0.95),
                percentile(&s, 0.99),
                s.last().copied().unwrap_or(0) as f64 / 1000.0,
                pct
            ));
        }
    });
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, lines.join("\n") + "\n");
}
