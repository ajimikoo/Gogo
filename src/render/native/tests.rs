use super::*;
use crate::ui::CoverImage;
use std::process::Command;
use windows::core::w;

#[test]
fn directwrite_measures_multilingual_labels() {
    // SAFETY: the factory and format outlive every synchronous measurement.
    unsafe {
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let format = write
            .CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                12.,
                w!("id-ID"),
            )
            .unwrap();
        for text in ["Pengatur waktu", "00:14.5", "日本語"] {
            let layout = write
                .CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &format, 320., 50.)
                .unwrap();
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).unwrap();
            assert!(m.width > 0. && m.width < 320. && m.lineCount == 1);
        }
    }
}

// Only run on a real Windows desktop. An absent device must fail this probe.
#[test]
#[ignore = "requires an interactive hardware desktop"]
fn desktop_rebuild_and_input() {
    crate::platform::win_util::set_dpi_awareness();
    if std::env::var_os("GOGO_TEST_RECEIVER").is_some() {
        return receiver();
    }
    let mut host = Host::new().unwrap();
    let hwnd = host.hwnd();
    let mut ui = UiState {
        body_x: 60.,
        body_y: 0.,
        body_w: 120.,
        body_h: 30.,
        shoulder: 10.,
        corner_radius: 11.,
        canvas_w: 240.,
        canvas_h: 80.,
        visible: true,
        visual_state: 2,
        reduced_motion: true,
        cover: Some(CoverImage {
            w: 4,
            h: 4,
            hash: 1,
            rgba8: [50, 90, 210, 255].repeat(16).into(),
        }),
        ..Default::default()
    };
    ui.layout.target_body_w = 120.;
    ui.layout.target_body_h = 30.;
    for dpi in [1.25, 1.5, 2., 1.] {
        host.set_canvas(240., 80., dpi).unwrap();
        host.apply(&ui);
        assert!(host.render_now_timed().presented);
        assert!(!host.render_now_timed().presented);
        assert_eq!(host.covers.len(), 1);
    }
    for _ in 0..3 {
        assert!(host.rebuild().unwrap());
        assert_eq!(host.covers.len(), 1);
        assert_eq!(host.state.as_ref(), Some(&ui));
    }
    for hash in 2..10 {
        ui.cover.as_mut().unwrap().hash = hash;
        host.apply(&ui);
        assert!(host.render_now_timed().presented);
        assert!(host.covers.len() <= 4);
    }
    host.set_position_px(120, 380);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "render::native::tests::desktop_rebuild_and_input",
        ])
        .env("GOGO_TEST_RECEIVER", "1")
        .spawn()
        .unwrap();
    // SAFETY: never inject pointer events into the desktop. Route messages
    // only after confirming the selected HWND belongs to our test child.
    unsafe {
        let start = Instant::now();
        let button = loop {
            if let Ok(h) = FindWindowW(w!("Button"), w!("GogoIsland R03 input probe")) {
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == child.id() {
                    break h;
                }
            }
            assert!(start.elapsed() < Duration::from_secs(4));
            std::thread::sleep(Duration::from_millis(25));
        };
        host.show_overlay();
        host.set_position_px(120, 380);

        for (x, y, want) in [
            (120, 15, hwnd),
            (58, 1, hwnd),
            (54, 9, button),
            (61, 29, button),
            (210, 12, button),
        ] {
            let target = WindowFromPoint(POINT {
                x: 120 + x,
                y: 380 + y,
            });
            assert_eq!(target, want, "point {x},{y}");
        }
        let target = WindowFromPoint(POINT { x: 330, y: 392 });
        assert_eq!(target, button);
        let pos = LPARAM(210 | (12 << 16));
        PostMessageW(Some(target), WM_LBUTTONDOWN, WPARAM(1), pos).unwrap();
        PostMessageW(Some(target), WM_LBUTTONUP, WPARAM(0), pos).unwrap();
        assert!(child.wait().unwrap().success());
        drop(host);
        assert!(!IsWindow(Some(hwnd)).as_bool());
    }
}
fn receiver() {
    // SAFETY: this isolated test process owns the standard checkbox for at most 8 seconds.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Button"),
            w!("GogoIsland R03 input probe"),
            WS_POPUP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            120,
            380,
            240,
            80,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let mut msg = MSG::default();
        let mut pressed = false;
        let start = Instant::now();
        while IsWindow(Some(hwnd)).as_bool() && start.elapsed() < Duration::from_secs(8) {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.hwnd == hwnd && msg.lParam == LPARAM(210 | (12 << 16)) {
                    if msg.message == WM_LBUTTONDOWN {
                        pressed = true;
                    }
                    if msg.message == WM_LBUTTONUP && pressed {
                        DestroyWindow(hwnd).unwrap();
                        return;
                    }
                }
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("receiver did not receive both messages")
    }
}
