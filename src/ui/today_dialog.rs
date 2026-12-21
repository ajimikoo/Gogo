//! Modeless native dialogs for Today tasks and events.
//! Calendar settings live directly in the dark native Settings window.

use crate::core::today::{self, Event};
use std::{cell::RefCell, path::PathBuf};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::Dialogs::{
            GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        Controls::EM_SETLIMITTEXT,
        WindowsAndMessaging::*,
    },
};

const SAVE: i32 = IDOK.0;
const CLOSE: i32 = IDCANCEL.0;

#[derive(Clone)]
pub enum Form {
    Task(Option<u64>, String, Option<i64>),
    Event(String, Option<Event>),
}

pub enum Intent {
    SaveTask(Option<u64>, String, Option<i64>),
    DeleteTask(u64),
    SaveEvent(Event),
    DeleteEvent(String),
}

struct Dialog {
    hwnd: HWND,
    form: Form,
    indonesian: bool,
    emit: fn(Intent),
}

thread_local! {
    static ACTIVE: RefCell<Option<Dialog>> = const { RefCell::new(None) };
}

fn tr(id: bool, en: &'static str, indonesian: &'static str) -> &'static str {
    if id {
        indonesian
    } else {
        en
    }
}

pub fn open(owner: HWND, form: Form, indonesian: bool, emit: fn(Intent)) {
    close();
    let template = match &form {
        Form::Task(..) => 201,
        Form::Event(..) => 202,
    };
    ACTIVE.with(|slot| {
        slot.replace(Some(Dialog {
            hwnd: HWND::default(),
            form,
            indonesian,
            emit,
        }))
    });
    let hwnd = unsafe {
        CreateDialogParamW(
            GetModuleHandleW(None).ok().map(Into::into),
            PCWSTR(template as *const u16),
            Some(owner),
            Some(dialog_proc),
            LPARAM(0),
        )
    };
    if let Ok(hwnd) = hwnd {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    } else {
        ACTIVE.with(|slot| slot.replace(None));
    }
}

pub fn close() {
    let hwnd = ACTIVE.with(|slot| slot.borrow().as_ref().map(|dialog| dialog.hwnd));
    if let Some(hwnd) = hwnd {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn translate(msg: &MSG) -> bool {
    let hwnd = ACTIVE.with(|slot| slot.borrow().as_ref().map(|dialog| dialog.hwnd));
    hwnd.is_some_and(|hwnd| unsafe { IsDialogMessageW(hwnd, msg).as_bool() })
}

fn set(hwnd: HWND, id: i32, value: &str) {
    let value: Vec<_> = value.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = SetDlgItemTextW(hwnd, id, PCWSTR(value.as_ptr()));
    }
}

fn get(hwnd: HWND, id: i32) -> String {
    let mut buffer = [0; 4097];
    let len = unsafe { GetDlgItemTextW(hwnd, id, &mut buffer) };
    String::from_utf16_lossy(&buffer[..len as usize])
}

fn init(hwnd: HWND, form: &Form, id: bool) {
    let remove = tr(id, "Delete", "Hapus");
    let cancel = tr(id, "Cancel", "Batal");
    set(hwnd, CLOSE, cancel);
    set(hwnd, SAVE, tr(id, "Save", "Simpan"));
    let title = match form {
        Form::Task(task_id, title, due) => {
            set(hwnd, 301, tr(id, "&Task", "&Tugas"));
            set(hwnd, 302, tr(id, "&Due (optional)", "&Tenggat (opsional)"));
            set(
                hwnd,
                303,
                tr(
                    id,
                    "YYYY-MM-DD HH:MM or leave blank",
                    "YYYY-MM-DD HH:MM atau kosongkan",
                ),
            );
            set(hwnd, 310, title);
            if let Some(due) = due {
                set(hwnd, 311, &today::local_label(*due, "%Y-%m-%d %H:%M"));
            }
            delete_button(hwnd, task_id.is_some(), remove);
            if task_id.is_some() {
                tr(id, "Edit task", "Edit tugas")
            } else {
                tr(id, "New task", "Tugas baru")
            }
        }
        Form::Event(_, event) => {
            for (i, label) in [
                tr(id, "&Event", "&Acara"),
                tr(id, "&Start", "&Mulai"),
                tr(id, "&End", "&Selesai"),
                tr(id, "&Location (optional)", "&Lokasi (opsional)"),
                tr(id, "Meeting &link (optional)", "&Tautan rapat (opsional)"),
            ]
            .into_iter()
            .enumerate()
            {
                set(hwnd, 301 + i as i32, label);
            }
            set(
                hwnd,
                306,
                tr(
                    id,
                    "Dates use local time, YYYY-MM-DD HH:MM.",
                    "Gunakan waktu setempat, YYYY-MM-DD HH:MM.",
                ),
            );
            let fields = event.as_ref().map(Event::editor_fields).unwrap_or_else(|| {
                let start = (today::wall_now() / 60 + 1) * 60;
                [
                    String::new(),
                    today::local_label(start, "%Y-%m-%d %H:%M"),
                    today::local_label(start + 1800, "%Y-%m-%d %H:%M"),
                    String::new(),
                    String::new(),
                ]
            });
            for (i, value) in fields.iter().enumerate() {
                set(hwnd, 310 + i as i32, value);
            }
            delete_button(hwnd, event.is_some(), remove);
            if event.is_some() {
                tr(id, "Edit event", "Edit acara")
            } else {
                tr(id, "Quick event", "Acara cepat")
            }
        }
    };
    let title: Vec<_> = title.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
        for field in 310..=314 {
            if let Ok(edit) = GetDlgItem(Some(hwnd), field) {
                SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(4096)), None);
            }
        }
    }
}

fn delete_button(hwnd: HWND, visible: bool, text: &str) {
    set(hwnd, 320, text);
    if !visible {
        unsafe {
            if let Ok(button) = GetDlgItem(Some(hwnd), 320) {
                let _ = ShowWindow(button, SW_HIDE);
            }
        }
    }
}

unsafe extern "system" fn dialog_proc(hwnd: HWND, msg: u32, wparam: WPARAM, _: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            // Snapshot form metadata before calling Win32 control setters: SetDlgItemTextW
            // dispatches WM_COMMAND (EN_CHANGE) synchronously inside CreateDialogParamW.
            let init_state = ACTIVE.with(|slot| {
                let mut state = slot.borrow_mut();
                let dialog = state.as_mut()?;
                dialog.hwnd = hwnd;
                Some((dialog.form.clone(), dialog.indonesian))
            });
            if let Some((form, indonesian)) = init_state {
                init(hwnd, &form, indonesian);
            }
            1
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            1
        }
        WM_NCDESTROY => {
            ACTIVE.with(|slot| slot.replace(None));
            0
        }
        WM_COMMAND => {
            // Ignore edit notifications (EN_CHANGE, EN_UPDATE, focus changes, etc.).
            if (wparam.0 >> 16) != 0 {
                return 0;
            }
            let command = (wparam.0 & 0xffff) as i32;
            if command == CLOSE {
                let _ = DestroyWindow(hwnd);
                return 1;
            }
            let outcome = ACTIVE.with(|slot| {
                let state = slot.borrow();
                let dialog = state.as_ref()?;
                let (intent, close) = submit(dialog, command);
                Some((dialog.emit, intent, close))
            });
            if let Some((emit, intent, close)) = outcome {
                if let Some(intent) = intent {
                    emit(intent);
                }
                if close {
                    let _ = DestroyWindow(hwnd);
                }
            }
            1
        }
        _ => 0,
    }
}

fn submit(dialog: &Dialog, command: i32) -> (Option<Intent>, bool) {
    let hwnd = dialog.hwnd;
    let id = dialog.indonesian;
    let result = match (&dialog.form, command) {
        (Form::Task(task, ..), SAVE) => {
            let title = get(hwnd, 310);
            let due = get(hwnd, 311);
            let parsed = today::local_timestamp(&due);
            if title.trim().is_empty() || (!due.trim().is_empty() && parsed.is_none()) {
                set(
                    hwnd,
                    303,
                    tr(
                        id,
                        "Enter a task and a valid date or leave the date blank.",
                        "Isi judul dan tanggal yang valid atau kosongkan tanggal.",
                    ),
                );
                return (None, false);
            }
            Intent::SaveTask(*task, title, parsed)
        }
        (Form::Task(Some(task), ..), 320) => Intent::DeleteTask(*task),
        (Form::Event(uid, _), SAVE) => {
            let fields: [_; 5] = std::array::from_fn(|i| get(hwnd, 310 + i as i32));
            let Some(event) = Event::manual(
                uid.clone(),
                &fields[0],
                &fields[1],
                &fields[2],
                &fields[3],
                &fields[4],
            ) else {
                set(
                    hwnd,
                    306,
                    tr(
                        id,
                        "Check title, times and Meet, Zoom or Teams link.",
                        "Periksa judul, waktu, dan tautan Meet, Zoom, atau Teams.",
                    ),
                );
                return (None, false);
            };
            Intent::SaveEvent(event)
        }
        (Form::Event(uid, Some(_)), 320) => Intent::DeleteEvent(uid.clone()),
        _ => return (None, false),
    };
    (Some(result), true)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn ignore_intent(_: Intent) {}

    #[test]
    fn quick_event_and_task_dialogs_open_without_reentrant_borrow_panic() {
        for form in [
            Form::Event("test:1".into(), None),
            Form::Task(None, "Check".into(), None),
        ] {
            open(HWND::default(), form, false, ignore_intent);
            let exists =
                ACTIVE.with(|slot| slot.borrow().as_ref().is_some_and(|d| !d.hwnd.0.is_null()));
            // Resource templates may or may not be linked in the lib test binary;
            // either way, opening and closing must never panic with BorrowError.
            if exists {
                close();
                assert!(ACTIVE.with(|slot| slot.borrow().is_none()));
            }
        }
    }
}
