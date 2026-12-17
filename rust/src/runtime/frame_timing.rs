//! High-resolution monotonic frame timing instrumentation (R02-B).
//!
//! Opt-in, zero-network, allocation-free on the hot path (preallocated buffers),
//! and strictly separates CPU processing / submission timing from compositor
//! presentation evidence (`DwmGetCompositionTimingInfo`).

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};

static TIMING_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(enabled: bool) {
    TIMING_ENABLED.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn is_enabled() -> bool {
    TIMING_ENABLED.load(Ordering::Relaxed)
}

/// Active display refresh and DWM compositor timing metadata.
#[derive(Clone, Debug, Serialize)]
pub struct DisplayTimingInfo {
    pub refresh_hz: f64,
    pub period_ms: f64,
    pub source: &'static str,
    pub dwm_composition_timing_available: bool,
    pub dwm_cframe_displayed: Option<u64>,
    pub monitor_device: String,
    pub dpi_scale: f32,
}

impl Default for DisplayTimingInfo {
    fn default() -> Self {
        Self {
            refresh_hz: 60.0,
            period_ms: 1000.0 / 60.0,
            source: "fallback_60hz",
            dwm_composition_timing_available: false,
            dwm_cframe_displayed: None,
            monitor_device: String::new(),
            dpi_scale: 1.0,
        }
    }
}

/// Query real display refresh timing via DWM (`DwmGetCompositionTimingInfo`) first,
/// falling back to `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)`, then 60 Hz.
///
/// Supports fractional refresh rates (e.g., 59.94 Hz = 60000 / 1001).
pub fn query_display_timing(monitor_device: &str, dpi_scale: f32) -> DisplayTimingInfo {
    let mut dwm_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut dwm_info) }.is_ok() {
        let num = dwm_info.rateRefresh.uiNumerator as f64;
        let den = dwm_info.rateRefresh.uiDenominator as f64;
        if num > 0.0 && den > 0.0 {
            let hz = num / den;
            if (20.0..=500.0).contains(&hz) {
                return DisplayTimingInfo {
                    refresh_hz: hz,
                    period_ms: 1000.0 / hz,
                    source: "dwm_composition_timing",
                    dwm_composition_timing_available: true,
                    dwm_cframe_displayed: Some(dwm_info.cFrameDisplayed),
                    monitor_device: monitor_device.to_string(),
                    dpi_scale,
                };
            }
        }
    }

    // Fallback to GDI EnumDisplaySettingsW for the active monitor device.
    let mut dm = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let wide: Vec<u16> = if monitor_device.is_empty() {
        Vec::new()
    } else {
        monitor_device
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    };
    let dev_ptr = if wide.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR(wide.as_ptr())
    };
    if unsafe { EnumDisplaySettingsW(dev_ptr, ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
        let freq = dm.dmDisplayFrequency as f64;
        if (20.0..=500.0).contains(&freq) {
            return DisplayTimingInfo {
                refresh_hz: freq,
                period_ms: 1000.0 / freq,
                source: "gdi_enum_display_settings",
                dwm_composition_timing_available: false,
                dwm_cframe_displayed: None,
                monitor_device: monitor_device.to_string(),
                dpi_scale,
            };
        }
    }

    DisplayTimingInfo {
        monitor_device: monitor_device.to_string(),
        dpi_scale,
        ..DisplayTimingInfo::default()
    }
}

/// Snapshot of DWM's desktop-wide displayed frame counter when available.
/// Note: `cFrameDisplayed` is compositor-wide, NOT per-window layered FPS.
pub fn query_dwm_cframe_displayed() -> Option<u64> {
    let mut dwm_info = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    if unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut dwm_info) }.is_ok() {
        Some(dwm_info.cFrameDisplayed)
    } else {
        None
    }
}

/// Per-frame timing sample captured inside a motion benchmark run.
#[derive(Clone, Debug, Serialize)]
pub struct FrameTimingSample {
    pub scenario: String,
    pub run_idx: u32,
    pub frame_idx: u32,
    pub ts_us: u64,
    pub frame_interval_us: u64,
    pub geometry_us: u64,
    pub snapshot_us: u64,
    pub apply_us: u64,
    pub raster_us: u64,
    pub present_us: u64,
    pub total_cpu_us: u64,
    pub rendered: bool,
    pub presented: bool,
    pub fast_path_morph: bool,
    pub dwm_cframe_displayed: Option<u64>,
}

/// Per-transition latency & convergence sample.
#[derive(Clone, Debug, Serialize)]
pub struct TransitionLatencySample {
    pub scenario: String,
    pub run_idx: u32,
    pub input_to_dispatch_us: u64,
    pub input_to_target_us: u64,
    pub input_to_first_geometry_us: u64,
    pub input_to_first_submit_us: u64,
    pub animation_duration_ms: f64,
    pub frames_submitted: u32,
    pub missed_opportunities: u32,
    pub long_frames: u32,
    pub settled: bool,
}

/// Statistical distribution computed from sorted samples (microseconds or ms).
#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct DistributionStats {
    pub count: usize,
    pub min: f64,
    pub mean: f64,
    pub std_dev: f64,
    pub p50: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

impl DistributionStats {
    pub fn from_values(values: &[f64]) -> Self {
        if values.is_empty() {
            return Self::default();
        }
        let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
        if sorted.is_empty() {
            return Self::default();
        }
        sorted.sort_by(|a, b| a.total_cmp(b));
        let n = sorted.len();
        let sum: f64 = sorted.iter().sum();
        let mean = sum / n as f64;
        let var = sorted
            .iter()
            .map(|v| {
                let d = v - mean;
                d * d
            })
            .sum::<f64>()
            / n as f64;
        Self {
            count: n,
            min: sorted[0],
            mean,
            std_dev: var.sqrt(),
            p50: percentile_sorted(&sorted, 0.50),
            p90: percentile_sorted(&sorted, 0.90),
            p95: percentile_sorted(&sorted, 0.95),
            p99: percentile_sorted(&sorted, 0.99),
            max: sorted[n - 1],
        }
    }
}

fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    debug_assert!(!sorted.is_empty());
    let clamped = p.clamp(0.0, 1.0);
    let idx = ((sorted.len() - 1) as f64 * clamped).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[derive(Clone, Debug, Serialize)]
pub struct ScenarioSummary {
    pub scenario: String,
    pub runs: usize,
    pub total_frames: usize,
    pub total_rendered: usize,
    pub total_presented: usize,
    pub fast_path_morph_frames: usize,
    pub missed_opportunities: u64,
    pub long_frames: u64,
    pub input_to_dispatch_ms: DistributionStats,
    pub input_to_first_geometry_ms: DistributionStats,
    pub input_to_first_submit_ms: DistributionStats,
    pub total_cpu_ms: DistributionStats,
    pub geometry_ms: DistributionStats,
    pub snapshot_ms: DistributionStats,
    pub apply_ms: DistributionStats,
    pub raster_ms: DistributionStats,
    pub present_ms: DistributionStats,
    pub frame_interval_ms: DistributionStats,
    pub animation_duration_ms: DistributionStats,
}

#[derive(Clone, Debug, Serialize)]
pub struct MotionBenchmarkReport {
    pub display: DisplayTimingInfo,
    pub runs_per_scenario: u32,
    pub warmup_secs: u64,
    pub measurement_notes: Vec<String>,
    pub overall_cpu_ms: DistributionStats,
    pub overall_raster_ms: DistributionStats,
    pub overall_present_ms: DistributionStats,
    pub overall_input_to_first_submit_ms: DistributionStats,
    pub scenarios: Vec<ScenarioSummary>,
}

/// Preallocated buffer for collecting motion benchmark samples without hot-path I/O.
pub struct FrameTimingRecorder {
    frames: Vec<FrameTimingSample>,
    transitions: Vec<TransitionLatencySample>,
}

impl FrameTimingRecorder {
    pub fn with_capacity(frame_cap: usize, transition_cap: usize) -> Self {
        Self {
            frames: Vec::with_capacity(frame_cap),
            transitions: Vec::with_capacity(transition_cap),
        }
    }

    pub fn push_frame(&mut self, sample: FrameTimingSample) {
        self.frames.push(sample);
    }

    pub fn push_transition(&mut self, sample: TransitionLatencySample) {
        self.transitions.push(sample);
    }

    pub fn frames(&self) -> &[FrameTimingSample] {
        &self.frames
    }

    pub fn transitions(&self) -> &[TransitionLatencySample] {
        &self.transitions
    }

    pub fn build_report(
        &self,
        display: DisplayTimingInfo,
        runs_per_scenario: u32,
        warmup_secs: u64,
    ) -> MotionBenchmarkReport {
        let mut scenario_names: Vec<String> = Vec::new();
        for t in &self.transitions {
            if !scenario_names.contains(&t.scenario) {
                scenario_names.push(t.scenario.clone());
            }
        }
        for f in &self.frames {
            if !scenario_names.contains(&f.scenario) {
                scenario_names.push(f.scenario.clone());
            }
        }

        let mut scenarios = Vec::with_capacity(scenario_names.len());
        for name in scenario_names {
            let s_frames: Vec<&FrameTimingSample> =
                self.frames.iter().filter(|f| f.scenario == name).collect();
            let s_trans: Vec<&TransitionLatencySample> = self
                .transitions
                .iter()
                .filter(|t| t.scenario == name)
                .collect();

            let to_ms = |us: u64| us as f64 / 1000.0;
            let cpu: Vec<f64> = s_frames.iter().map(|f| to_ms(f.total_cpu_us)).collect();
            let geom: Vec<f64> = s_frames.iter().map(|f| to_ms(f.geometry_us)).collect();
            let snap: Vec<f64> = s_frames.iter().map(|f| to_ms(f.snapshot_us)).collect();
            let apply: Vec<f64> = s_frames.iter().map(|f| to_ms(f.apply_us)).collect();
            let raster: Vec<f64> = s_frames.iter().map(|f| to_ms(f.raster_us)).collect();
            let present: Vec<f64> = s_frames.iter().map(|f| to_ms(f.present_us)).collect();
            let intervals: Vec<f64> = s_frames
                .iter()
                .filter(|f| f.frame_interval_us > 0)
                .map(|f| to_ms(f.frame_interval_us))
                .collect();

            let dispatch: Vec<f64> = s_trans
                .iter()
                .map(|t| to_ms(t.input_to_dispatch_us))
                .collect();
            let first_geom: Vec<f64> = s_trans
                .iter()
                .map(|t| to_ms(t.input_to_first_geometry_us))
                .collect();
            let first_submit: Vec<f64> = s_trans
                .iter()
                .map(|t| to_ms(t.input_to_first_submit_us))
                .collect();
            let anim_dur: Vec<f64> = s_trans.iter().map(|t| t.animation_duration_ms).collect();

            scenarios.push(ScenarioSummary {
                scenario: name,
                runs: s_trans.len(),
                total_frames: s_frames.len(),
                total_rendered: s_frames.iter().filter(|f| f.rendered).count(),
                total_presented: s_frames.iter().filter(|f| f.presented).count(),
                fast_path_morph_frames: s_frames.iter().filter(|f| f.fast_path_morph).count(),
                missed_opportunities: s_trans.iter().map(|t| t.missed_opportunities as u64).sum(),
                long_frames: s_trans.iter().map(|t| t.long_frames as u64).sum(),
                input_to_dispatch_ms: DistributionStats::from_values(&dispatch),
                input_to_first_geometry_ms: DistributionStats::from_values(&first_geom),
                input_to_first_submit_ms: DistributionStats::from_values(&first_submit),
                total_cpu_ms: DistributionStats::from_values(&cpu),
                geometry_ms: DistributionStats::from_values(&geom),
                snapshot_ms: DistributionStats::from_values(&snap),
                apply_ms: DistributionStats::from_values(&apply),
                raster_ms: DistributionStats::from_values(&raster),
                present_ms: DistributionStats::from_values(&present),
                frame_interval_ms: DistributionStats::from_values(&intervals),
                animation_duration_ms: DistributionStats::from_values(&anim_dur),
            });
        }

        let all_cpu: Vec<f64> = self
            .frames
            .iter()
            .map(|f| f.total_cpu_us as f64 / 1000.0)
            .collect();
        let all_raster: Vec<f64> = self
            .frames
            .iter()
            .map(|f| f.raster_us as f64 / 1000.0)
            .collect();
        let all_present: Vec<f64> = self
            .frames
            .iter()
            .map(|f| f.present_us as f64 / 1000.0)
            .collect();
        let all_submit: Vec<f64> = self
            .transitions
            .iter()
            .map(|t| t.input_to_first_submit_us as f64 / 1000.0)
            .collect();

        MotionBenchmarkReport {
            display,
            runs_per_scenario,
            warmup_secs,
            measurement_notes: vec![
                "CPU frame times measure QPC-timed geometry + snapshot + Slint apply + software raster + UpdateLayeredWindow submission.".into(),
                "UpdateLayeredWindow submission latency is NOT end-to-end display photons-on-screen latency.".into(),
                "DWM cFrameDisplayed (when available) is compositor-wide and not per-layered-window displayed FPS.".into(),
                "No user media metadata is logged; synthetic deterministic fixtures are used.".into(),
            ],
            overall_cpu_ms: DistributionStats::from_values(&all_cpu),
            overall_raster_ms: DistributionStats::from_values(&all_raster),
            overall_present_ms: DistributionStats::from_values(&all_present),
            overall_input_to_first_submit_ms: DistributionStats::from_values(&all_submit),
            scenarios,
        }
    }

    /// Export raw CSV traces, JSON summary, and human-readable text report.
    pub fn write_reports(
        &self,
        report: &MotionBenchmarkReport,
        out_dir: &Path,
    ) -> Result<(), String> {
        fs::create_dir_all(out_dir).map_err(|e| format!("create_dir_all failed: {e}"))?;

        let mut csv = String::with_capacity(self.frames.len() * 96 + 256);
        csv.push_str("scenario,run_idx,frame_idx,ts_us,frame_interval_us,geometry_us,snapshot_us,apply_us,raster_us,present_us,total_cpu_us,rendered,presented,fast_path_morph,dwm_cframe_displayed\n");
        for f in &self.frames {
            let dwm = f
                .dwm_cframe_displayed
                .map_or_else(String::new, |v| v.to_string());
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                f.scenario,
                f.run_idx,
                f.frame_idx,
                f.ts_us,
                f.frame_interval_us,
                f.geometry_us,
                f.snapshot_us,
                f.apply_us,
                f.raster_us,
                f.present_us,
                f.total_cpu_us,
                f.rendered,
                f.presented,
                f.fast_path_morph,
                dwm
            ));
        }
        fs::write(out_dir.join("frames.csv"), csv).map_err(|e| format!("write frames.csv: {e}"))?;

        let mut tcsv = String::with_capacity(self.transitions.len() * 96 + 256);
        tcsv.push_str("scenario,run_idx,input_to_dispatch_us,input_to_target_us,input_to_first_geometry_us,input_to_first_submit_us,animation_duration_ms,frames_submitted,missed_opportunities,long_frames,settled\n");
        for t in &self.transitions {
            tcsv.push_str(&format!(
                "{},{},{},{},{},{},{:.3},{},{},{},{}\n",
                t.scenario,
                t.run_idx,
                t.input_to_dispatch_us,
                t.input_to_target_us,
                t.input_to_first_geometry_us,
                t.input_to_first_submit_us,
                t.animation_duration_ms,
                t.frames_submitted,
                t.missed_opportunities,
                t.long_frames,
                t.settled
            ));
        }
        fs::write(out_dir.join("transitions.csv"), tcsv)
            .map_err(|e| format!("write transitions.csv: {e}"))?;

        let json = serde_json::to_string_pretty(report)
            .map_err(|e| format!("serialize summary.json: {e}"))?;
        fs::write(out_dir.join("summary.json"), json)
            .map_err(|e| format!("write summary.json: {e}"))?;

        let mut txt = String::new();
        txt.push_str(&format!(
            "display_hz={:.3} period_ms={:.4} source={} dpi_scale={:.2} dwm_timing={}\n",
            report.display.refresh_hz,
            report.display.period_ms,
            report.display.source,
            report.display.dpi_scale,
            report.display.dwm_composition_timing_available
        ));
        txt.push_str(&format!(
            "overall_cpu_ms: p50={:.3} p90={:.3} p95={:.3} p99={:.3} max={:.3} mean={:.3} (n={})\n",
            report.overall_cpu_ms.p50,
            report.overall_cpu_ms.p90,
            report.overall_cpu_ms.p95,
            report.overall_cpu_ms.p99,
            report.overall_cpu_ms.max,
            report.overall_cpu_ms.mean,
            report.overall_cpu_ms.count
        ));
        txt.push_str(&format!(
            "overall_raster_ms: p50={:.3} p95={:.3} p99={:.3} max={:.3}\n",
            report.overall_raster_ms.p50,
            report.overall_raster_ms.p95,
            report.overall_raster_ms.p99,
            report.overall_raster_ms.max
        ));
        txt.push_str(&format!(
            "overall_present_ms: p50={:.3} p95={:.3} p99={:.3} max={:.3}\n",
            report.overall_present_ms.p50,
            report.overall_present_ms.p95,
            report.overall_present_ms.p99,
            report.overall_present_ms.max
        ));
        txt.push_str(&format!(
            "overall_input_to_first_submit_ms: p50={:.3} p95={:.3} p99={:.3} max={:.3}\n\n",
            report.overall_input_to_first_submit_ms.p50,
            report.overall_input_to_first_submit_ms.p95,
            report.overall_input_to_first_submit_ms.p99,
            report.overall_input_to_first_submit_ms.max
        ));
        for s in &report.scenarios {
            txt.push_str(&format!(
                "{}: runs={} frames={} presented={} fast_morph={} cpu_p50={:.3}ms cpu_p95={:.3}ms cpu_p99={:.3}ms raster_p95={:.3}ms present_p95={:.3}ms submit_p95={:.3}ms dur_p50={:.1}ms missed={} long={}\n",
                s.scenario,
                s.runs,
                s.total_frames,
                s.total_presented,
                s.fast_path_morph_frames,
                s.total_cpu_ms.p50,
                s.total_cpu_ms.p95,
                s.total_cpu_ms.p99,
                s.raster_ms.p95,
                s.present_ms.p95,
                s.input_to_first_submit_ms.p95,
                s.animation_duration_ms.p50,
                s.missed_opportunities,
                s.long_frames
            ));
        }
        fs::write(out_dir.join("summary.txt"), &txt)
            .map_err(|e| format!("write summary.txt: {e}"))?;
        print!("{txt}");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribution_stats_computes_exact_percentiles_and_spread() {
        let vals: Vec<f64> = (1..=100).map(|v| v as f64).collect();
        let stats = DistributionStats::from_values(&vals);
        assert_eq!(stats.count, 100);
        assert_eq!(stats.min, 1.0);
        assert_eq!(stats.max, 100.0);
        assert!((stats.mean - 50.5).abs() < 1e-6);
        assert!(stats.p50 >= 50.0 && stats.p50 <= 51.0);
        assert!(stats.p90 >= 90.0 && stats.p90 <= 91.0);
        assert!(stats.p95 >= 95.0 && stats.p95 <= 96.0);
        assert!(stats.p99 >= 99.0 && stats.p99 <= 100.0);
        assert!(stats.std_dev > 28.0 && stats.std_dev < 29.5);
    }

    #[test]
    fn query_display_timing_returns_sane_refresh_rate() {
        let info = query_display_timing("", 1.0);
        assert!(info.refresh_hz >= 20.0 && info.refresh_hz <= 500.0);
        assert!((info.period_ms - 1000.0 / info.refresh_hz).abs() < 1e-6);
    }
}
