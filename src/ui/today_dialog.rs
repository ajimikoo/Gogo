//! Native file picker helper for importing iCalendar (`.ics`) files.
//! Tasks and events are created/edited inline inside the expanded Today island.

use std::path::PathBuf;
use windows::core::{w, PWSTR};
use windows::Win32::{
    Foundation::HWND,
    UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    },
};

pub(crate) fn choose_ics(hwnd: HWND) -> Option<PathBuf> {
    let mut path = [0u16; 32768];
    let filter = w!("iCalendar (*.ics)\0*.ics\0\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter,
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog).as_bool() } {
        use std::os::windows::ffi::OsStringExt;
        Some(std::ffi::OsString::from_wide(&path[..path.iter().position(|&ch| ch == 0)?]).into())
    } else {
        None
    }
}
