//! Modeless native dialogs for Today. Calendar I/O stays in the app's worker.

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
        Controls::{
            CheckDlgButton, IsDlgButtonChecked, BST_CHECKED, BST_UNCHECKED, EM_SETLIMITTEXT,
        },
        WindowsAndMessaging::*,
    },
};

const SAVE: i32 = IDOK.0;
const CLOSE: i32 = IDCANCEL.0;

pub enum Form {
    Task(Option<u64>, String, Option<i64>),
    Event(String, Option<Event>),
    Calendars { configured: bool, auto: bool },
}

pub enum Intent {
    SaveTask(Option<u64>, String, Option<i64>),
    DeleteTask(u64),
    SaveEvent(Event),
    DeleteEvent(String),
    SetUrl(String),
    AutoSync(bool),
    Sync,
    Import(PathBuf),
    ClearImported,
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
        Form::Calendars { .. } => 203,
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

pub fn update_calendar(configured: bool, auto: bool, status: Option<bool>, working: bool) {
    ACTIVE.with(|slot| {
        let state = slot.borrow();
        let Some(dialog) = state
            .as_ref()
            .filter(|d| matches!(d.form, Form::Calendars { .. }))
        else {
            return;
        };
        calendar_controls(dialog.hwnd, dialog.indonesian, configured, auto);
        let id = dialog.indonesian;
        let text = if working {
            tr(id, "Working…", "Memproses…")
        } else if status == Some(false) {
            tr(
                id,
                "Calendar change failed. Check the link or file.",
                "Perubahan gagal. Periksa tautan atau berkas.",
            )
        } else {
            policy_text(id)
        };
        set(dialog.hwnd, 302, text);
    });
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

fn policy_text(id: bool) -> &'static str {
    tr(
        id,
        "The private link is encrypted on this device. The subscription is read-only.",
        "Tautan privat dienkripsi di perangkat ini. Langganan hanya untuk dibaca.",
    )
}

fn calendar_controls(hwnd: HWND, id: bool, configured: bool, auto: bool) {
    set(
        hwnd,
        301,
        if configured {
            tr(
                id,
                "Private calendar link ••••••••",
                "Tautan kalender privat ••••••••",
            )
        } else {
            tr(
                id,
                "Private HTTPS or webcal calendar link",
                "Tautan kalender privat HTTPS atau webcal",
            )
        },
    );
    unsafe {
        let _ = CheckDlgButton(hwnd, 322, if auto { BST_CHECKED } else { BST_UNCHECKED });
    }
}

fn init(dialog: &Dialog) {
    let hwnd = dialog.hwnd;
    let id = dialog.indonesian;
    let remove = tr(id, "Delete", "Hapus");
    let cancel = tr(id, "Cancel", "Batal");
    set(hwnd, CLOSE, cancel);
    set(hwnd, SAVE, tr(id, "Save", "Simpan"));
    let title = match &dialog.form {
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
        Form::Calendars { configured, auto } => {
            calendar_controls(hwnd, id, *configured, *auto);
            set(hwnd, 302, policy_text(id));
            set(
                hwnd,
                321,
                tr(id, "Save / remove link", "Simpan / hapus tautan"),
            );
            set(
                hwnd,
                322,
                tr(
                    id,
                    "Sync every 30 min (otherwise manual)",
                    "Sinkron tiap 30 menit (atau manual)",
                ),
            );
            set(hwnd, 323, tr(id, "Sync now", "Sinkron sekarang"));
            set(hwnd, 324, tr(id, "Import .ics…", "Impor .ics…"));
            set(
                hwnd,
                325,
                tr(id, "Clear imported events", "Hapus acara impor"),
            );
            set(hwnd, CLOSE, tr(id, "Close", "Tutup"));
            tr(
                id,
                "Settings · Today · Calendars",
                "Pengaturan · Hari Ini · Kalender",
            )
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
            ACTIVE.with(|slot| {
                if let Some(dialog) = slot.borrow_mut().as_mut() {
                    dialog.hwnd = hwnd;
                    init(dialog);
                }
            });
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
            let command = (wparam.0 & 0xffff) as i32;
            if command == CLOSE {
                let _ = DestroyWindow(hwnd);
                return 1;
            }
            if command == 324 {
                let emit = ACTIVE.with(|slot| slot.borrow().as_ref().map(|d| d.emit));
                if let (Some(emit), Some(path)) = (emit, choose_ics(hwnd)) {
                    emit(Intent::Import(path));
                }
                return 1;
            }
            let close = ACTIVE.with(|slot| {
                let state = slot.borrow();
                let Some(dialog) = state.as_ref() else {
                    return false;
                };
                let (intent, close) = submit(dialog, command);
                if let Some(intent) = intent {
                    (dialog.emit)(intent);
                }
                close
            });
            if close {
                let _ = DestroyWindow(hwnd);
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
        (Form::Calendars { .. }, 321) => {
            let value = get(hwnd, 310);
            set(hwnd, 310, "");
            return (Some(Intent::SetUrl(value)), false);
        }
        (Form::Calendars { .. }, 322) => {
            return (
                Some(Intent::AutoSync(
                    unsafe { IsDlgButtonChecked(hwnd, 322) } == BST_CHECKED.0,
                )),
                false,
            )
        }
        (Form::Calendars { .. }, 323) => return (Some(Intent::Sync), false),
        (Form::Calendars { .. }, 325) => return (Some(Intent::ClearImported), false),
        _ => return (None, false),
    };
    (Some(result), true)
}

fn choose_ics(hwnd: HWND) -> Option<PathBuf> {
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
