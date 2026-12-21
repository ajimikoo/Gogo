//! Native modal dialog. Only an explicit affirmative activation commits the reset.
use super::*;
use paint::{color, rect};
use windows::Win32::UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::GetFocus};

#[repr(C, align(4))]
struct Template {
    header: DLGTEMPLATE,
    // No menu, default dialog class, empty title.
    extra: [u16; 3],
}

struct Prompt<'a> {
    renderer: Renderer,
    light: bool,
    title: &'a str,
    detail: &'a str,
    cancel: &'a str,
    confirm: &'a str,
}

pub(super) unsafe fn confirm(owner: HWND, english: bool) -> bool {
    let (title, detail, cancel, reset) = if english {
        (
            "Reset settings?",
            "All your settings will return to their defaults.",
            "Cancel",
            "Reset",
        )
    } else {
        (
            "Atur ulang pengaturan?",
            "Semua pengaturan akan kembali ke nilai awal.",
            "Batal",
            "Atur ulang",
        )
    };
    confirm_action(owner, title, detail, cancel, reset)
}

pub(super) unsafe fn confirm_action(
    owner: HWND,
    title: &str,
    detail: &str,
    cancel: &str,
    confirm: &str,
) -> bool {
    run_dialog(owner, title, detail, cancel, confirm, Some(dialog))
}

unsafe fn run_dialog(
    owner: HWND,
    title: &str,
    detail: &str,
    cancel: &str,
    confirm: &str,
    proc: DLGPROC,
) -> bool {
    let Ok(renderer) = Renderer::new() else {
        return false;
    };
    let prompt = Prompt {
        renderer,
        light: theme::detect_windows_light_theme(),
        title,
        detail,
        cancel,
        confirm,
    };
    let template = Template {
        header: DLGTEMPLATE {
            style: (WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN).0 | DS_MODALFRAME as u32,
            cx: 220,
            cy: 90,
            ..Default::default()
        },
        extra: [0; 3],
    };
    DialogBoxIndirectParamW(
        Some(module_hinstance()),
        &template.header,
        Some(owner),
        proc,
        LPARAM(&prompt as *const _ as isize),
    ) == IDYES.0 as isize
}

unsafe fn layout(hwnd: HWND, center: RECT) {
    let dpi = GetDpiForWindow(hwnd);
    let px = |v: i32| (v * dpi as i32 + 48) / 96;
    let mut rc = RECT {
        right: px(380),
        bottom: px(148),
        ..Default::default()
    };
    let _ = AdjustWindowRectExForDpi(
        &mut rc,
        WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32),
        false,
        WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32),
        dpi,
    );
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    let _ = SetWindowPos(
        hwnd,
        None,
        (center.left + center.right - w) / 2,
        (center.top + center.bottom - h) / 2,
        w,
        h,
        flags,
    );
    for (id, x) in [(IDCANCEL, 156), (IDYES, 262)] {
        if let Ok(btn) = GetDlgItem(Some(hwnd), id.0) {
            let _ = SetWindowPos(btn, None, px(x), px(94), px(96), px(34), flags);
        }
    }
    let _ = RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_ALLCHILDREN);
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
        let p = &*(lp.0 as *const Prompt);
        let dark = i32::from(!p.light);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            4,
        );
        set_text(hwnd, p.title);
        for (id, label) in [(IDCANCEL, p.cancel), (IDYES, p.confirm)] {
            if CreateWindowExW(
                WINDOW_EX_STYLE(0),
                WC_BUTTONW,
                &HSTRING::from(label),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                0,
                0,
                Some(hwnd),
                Some(HMENU(id.0 as usize as *mut _)),
                Some(module_hinstance()),
                None,
            )
            .is_err()
            {
                let _ = EndDialog(hwnd, 0);
                return 1;
            }
        }
        let mut center = RECT::default();
        let _ = GetWindowRect(GetParent(hwnd).unwrap_or_default(), &mut center);
        layout(hwnd, center);
        let _ = SetFocus(GetDlgItem(Some(hwnd), IDCANCEL.0).ok());
        return 0;
    }
    let Some(p) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Prompt).as_ref() else {
        return 0;
    };
    match msg {
        WM_CLOSE => {
            let _ = EndDialog(hwnd, 0);
        }
        WM_COMMAND if wp.0 >> 16 == BN_CLICKED as usize => {
            let id = (wp.0 & 0xffff) as i32;
            let yes = GetDlgItem(Some(hwnd), IDYES.0).ok();
            let confirmed = yes.is_some_and(|btn| {
                (id == IDYES.0 && lp.0 == btn.0 as isize) || (id == IDOK.0 && GetFocus() == btn)
            });
            let _ = EndDialog(hwnd, if confirmed { IDYES.0 as isize } else { 0 });
        }
        WM_DPICHANGED => layout(hwnd, *(lp.0 as *const RECT)),
        WM_ERASEBKGND => return 1,
        WM_PAINT | WM_DRAWITEM => {
            let mut ps = PAINTSTRUCT::default();
            let mut rc = RECT::default();
            let item = if msg == WM_DRAWITEM {
                Some(&*(lp.0 as *const DRAWITEMSTRUCT))
            } else {
                None
            };
            let dc = if let Some(d) = item {
                rc = d.rcItem;
                d.hDC
            } else {
                let _ = GetClientRect(hwnd, &mut rc);
                BeginPaint(hwnd, &mut ps)
            };
            let r = &p.renderer;
            let pal = theme::SettingsPalette::for_light(p.light);
            let dpi = GetDpiForWindow(hwnd) as f32;
            let ok = r.dc.BindDC(dc, &rc).is_ok() && {
                r.dc.SetDpi(dpi, dpi);
                r.dc.BeginDraw();
                r.dc.Clear(Some(&color(pal.canvas)));
                if let Some(d) = item {
                    let reset = d.CtlID == IDYES.0 as u32;
                    let down = d.itemState.0 & ODS_SELECTED.0 != 0;
                    let bounds = rect(1., 1., 94., 32.);
                    r.fill(
                        bounds,
                        7.,
                        match (reset, down) {
                            (true, false) => pal.danger,
                            (true, true) => {
                                if p.light {
                                    0xb00010
                                } else {
                                    0xd94840
                                }
                            }
                            (false, false) => pal.btn_neutral_solid(),
                            _ => pal.btn_neutral_down_solid(),
                        },
                    );
                    r.text(
                        bounds,
                        if reset { p.confirm } else { p.cancel },
                        13.,
                        true,
                        if reset { 0xffffff } else { pal.text_primary },
                        true,
                    );
                    if d.itemState.0 & ODS_FOCUS.0 != 0
                        && SendMessageW(hwnd, WM_QUERYUISTATE, None, None).0 & 1 == 0
                    {
                        r.outline(bounds, 7., pal.accent);
                    }
                } else {
                    r.text(
                        rect(22., 16., 336., 26.),
                        p.title,
                        18.,
                        true,
                        pal.text_strong,
                        false,
                    );
                    r.body_top(rect(22., 46., 336., 40.), p.detail, pal.text_secondary);
                }
                r.dc.EndDraw(None, None).is_ok()
            };
            if item.is_none() {
                let _ = EndPaint(hwnd, &ps);
            }
            if !ok {
                let _ = EndDialog(hwnd, 0);
            }
        }
        _ => return 0,
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn auto_answer(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
        let result = dialog(hwnd, msg, wp, lp);
        if msg == WM_INITDIALOG {
            let p = &*(lp.0 as *const Prompt);
            if p.cancel == "Cancel" {
                let _ = PostMessageW(Some(hwnd), WM_COMMAND, WPARAM(IDOK.0 as usize), LPARAM(0));
            } else if let Ok(btn) = GetDlgItem(Some(hwnd), IDYES.0) {
                let _ = PostMessageW(Some(btn), BM_CLICK, WPARAM(0), LPARAM(0));
            }
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        result
    }

    #[test]
    fn default_action_cancels_and_explicit_reset_confirms() {
        let owner = SettingsHost::new(|_| {}).unwrap();
        unsafe {
            assert!(!run_dialog(
                owner.hwnd,
                "Reset settings?",
                "All your settings will return to their defaults.",
                "Cancel",
                "Reset",
                Some(auto_answer),
            ));
            assert!(run_dialog(
                owner.hwnd,
                "Atur ulang pengaturan?",
                "Semua pengaturan akan kembali ke nilai awal.",
                "Batal",
                "Atur ulang",
                Some(auto_answer),
            ));
        }
    }
}
