#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod overlay_window;
mod renderer;
mod tray;
mod win_util;

use std::path::PathBuf;

use gogoisland_core::model::{AppConfig, OverlayShape, PanelScale, ResizeStrategy};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
use windows::core::PCWSTR;

use crate::{
    app::{AppOptions, OVERLAY_CLASS_NAME, run},
    win_util::{
        attach_parent_console_if_present, detect_windows_language, enable_per_monitor_dpi_v2,
        to_wide_null,
    },
};

fn parse_args() -> AppOptions {
    let mut config = AppConfig {
        language: detect_windows_language(),
        ..AppConfig::default()
    };
    let mut simulate_media = true;
    let mut snapshot_dir: Option<PathBuf> = None;
    let mut run_benchmark = false;
    let mut static_check_secs = 30u64;
    let mut run_click_test = false;
    let mut report_file: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--shape" => {
                if let Some(val) = args.next() {
                    config.shape = match val.as_str() {
                        "capsule" => OverlayShape::Capsule,
                        _ => OverlayShape::Notch,
                    };
                }
            }
            "--hide-when-idle" => config.hide_when_idle = true,
            "--no-media" => simulate_media = false,
            "--simulate-media" => simulate_media = true,
            "--reduced-motion" => config.reduced_motion = true,
            "--scale" => {
                if let Some(val) = args.next() {
                    config.scale = match val.as_str() {
                        "small" => PanelScale::Small,
                        "large" => PanelScale::Large,
                        _ => PanelScale::Standard,
                    };
                }
            }
            "--resize-strategy" => {
                if let Some(val) = args.next() {
                    config.resize_strategy = match val.as_str() {
                        "per-state" => ResizeStrategy::PerStateResize,
                        _ => ResizeStrategy::FixedMaxSurface,
                    };
                }
            }
            "--snapshot-dir" => {
                snapshot_dir = args.next().map(PathBuf::from);
            }
            "--benchmark" => run_benchmark = true,
            "--static-secs" => {
                if let Some(val) = args.next()
                    && let Ok(n) = val.parse()
                {
                    static_check_secs = n;
                }
            }
            "--click-test" => run_click_test = true,
            "--report-file" => {
                report_file = args.next().map(PathBuf::from);
            }
            _ => {}
        }
    }

    AppOptions {
        config,
        simulate_media,
        snapshot_dir,
        run_benchmark,
        static_check_secs,
        run_click_test,
        report_file,
    }
}

fn main() {
    attach_parent_console_if_present();
    enable_per_monitor_dpi_v2();

    let opts = parse_args();
    let automated_mode = opts.snapshot_dir.is_some() || opts.run_benchmark || opts.run_click_test;

    let _single_instance_guard = if !automated_mode {
        let mutex_name = to_wide_null("Local\\GogoIsland_SingleInstance_v1");
        let guard = unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let class_w = to_wide_null(OVERLAY_CLASS_NAME);
            let summon_w = to_wide_null("GogoIsland_SummonPanel");
            unsafe {
                if let Ok(existing) = FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null())
                    && !existing.0.is_null()
                {
                    let msg = RegisterWindowMessageW(PCWSTR(summon_w.as_ptr()));
                    let _ = PostMessageW(existing, msg, WPARAM(0), LPARAM(0));
                }
            }
            return;
        }
        guard.ok()
    } else {
        None
    };

    let report_path = opts.report_file.clone();
    match run(opts) {
        Ok(report) => {
            if !report.is_empty() {
                if let Some(path) = report_path {
                    let _ = std::fs::write(path, &report);
                }
                println!("{report}");
            }
        }
        Err(err) => {
            eprintln!("GogoIsland error: {err:?}");
            std::process::exit(1);
        }
    }
    let _ = HWND::default();
}
