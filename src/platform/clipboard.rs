use std::{mem::size_of, ptr, slice};

use windows::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::*,
            Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE},
            Ole::CF_UNICODETEXT,
        },
    },
};

struct Clipboard;

impl Clipboard {
    fn open(hwnd: HWND) -> Option<Self> {
        unsafe { OpenClipboard(Some(hwnd)).ok()? };
        Some(Self)
    }

    fn read_text(&self, max_units: usize) -> Option<String> {
        let text = ClipboardData::lock(CF_UNICODETEXT.0 as u32)?;
        let units = text.bytes / size_of::<u16>();
        // GlobalSize may include allocation padding. Never scan beyond the accepted text limit.
        let bounded = unsafe {
            slice::from_raw_parts(
                text.ptr.cast::<u16>(),
                units.min(max_units.saturating_add(1)),
            )
        };
        decode_utf16_bounded(bounded, max_units)
    }
}

fn decode_utf16_bounded(raw: &[u16], max_units: usize) -> Option<String> {
    let slice = &raw[..raw.len().min(max_units.saturating_add(1))];
    let mut end = match slice.iter().position(|&unit| unit == 0) {
        Some(pos) => pos.min(max_units),
        None => slice.len().min(max_units),
    };
    // Avoid splitting a UTF-16 surrogate pair when truncating at `max_units`.
    if end > 0 && (0xD800..=0xDBFF).contains(&slice[end - 1]) {
        let truncated = raw.len() > end && slice.get(end).copied() != Some(0);
        if truncated {
            end -= 1;
        }
    }
    String::from_utf16(&slice[..end]).ok()
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct ClipboardData {
    handle: HGLOBAL,
    ptr: *const std::ffi::c_void,
    bytes: usize,
}

impl ClipboardData {
    fn lock(format: u32) -> Option<Self> {
        unsafe {
            let handle = HGLOBAL(GetClipboardData(format).ok()?.0);
            let bytes = GlobalSize(handle);
            let ptr = GlobalLock(handle);
            if ptr.is_null() {
                return None;
            }
            Some(Self { handle, ptr, bytes })
        }
    }
}

impl Drop for ClipboardData {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.handle);
        }
    }
}

struct ClipboardFormats {
    exclude: u32,
    history: u32,
    cloud: u32,
}

impl ClipboardFormats {
    fn register() -> Option<Self> {
        unsafe {
            let formats = Self {
                exclude: RegisterClipboardFormatW(w!(
                    "ExcludeClipboardContentFromMonitorProcessing"
                )),
                history: RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                cloud: RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            };
            (formats.exclude != 0 && formats.history != 0 && formats.cloud != 0).then_some(formats)
        }
    }

    fn allows_capture(&self) -> bool {
        let present = |format| unsafe { IsClipboardFormatAvailable(format).is_ok() };
        let allows = |format| {
            !present(format)
                || ClipboardData::lock(format).is_some_and(|data| {
                    data.bytes >= size_of::<u32>()
                        && unsafe { data.ptr.cast::<u32>().read_unaligned() } == 1
                })
        };
        !present(self.exclude) && allows(self.history) && allows(self.cloud)
    }
}

pub struct ClipboardListener {
    hwnd: HWND,
    formats: ClipboardFormats,
    seen: u32,
}

impl ClipboardListener {
    pub fn start(hwnd: HWND) -> Option<Self> {
        let formats = ClipboardFormats::register()?;
        let seen = unsafe { GetClipboardSequenceNumber() };
        unsafe { AddClipboardFormatListener(hwnd).ok()? };
        Some(Self {
            hwnd,
            formats,
            seen,
        })
    }

    pub fn skip_current(&mut self) {
        self.seen = unsafe { GetClipboardSequenceNumber() };
    }

    pub fn read_update(&mut self, max_units: usize) -> Option<String> {
        let clipboard = Clipboard::open(self.hwnd)?;
        let sequence = unsafe { GetClipboardSequenceNumber() };
        if self.seen == sequence {
            return None;
        }
        self.seen = sequence;
        let owner = unsafe { GetClipboardOwner().ok() };
        if owner == Some(self.hwnd) || !self.formats.allows_capture() {
            return None;
        }
        let text = clipboard.read_text(max_units);
        // A delayed-rendering clipboard owner can advance the sequence during GetClipboardData.
        self.seen = unsafe { GetClipboardSequenceNumber() };
        text
    }
}

impl Drop for ClipboardListener {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
        }
    }
}

pub fn paste_text(hwnd: HWND, max_units: usize) -> Option<String> {
    Clipboard::open(hwnd)?.read_text(max_units)
}

struct ClipboardAllocation(HGLOBAL);

impl ClipboardAllocation {
    fn new<T: Copy>(data: &[T]) -> Option<Self> {
        unsafe {
            let memory = Self(GlobalAlloc(GMEM_MOVEABLE, size_of_val(data)).ok()?);
            let destination = GlobalLock(memory.0).cast::<T>();
            if destination.is_null() {
                return None;
            }
            ptr::copy_nonoverlapping(data.as_ptr(), destination, data.len());
            let _ = GlobalUnlock(memory.0);
            Some(memory)
        }
    }

    fn transfer(self, format: u32) -> Option<()> {
        unsafe { SetClipboardData(format, Some(HANDLE(self.0 .0))).ok()? };
        std::mem::forget(self);
        Some(())
    }
}

impl Drop for ClipboardAllocation {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}

pub fn copy_text(hwnd: HWND, text: &str) -> Option<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let contents = ClipboardAllocation::new(&text)?;
    let exclusion = ClipboardAllocation::new(&[1u32])?;
    let format = ClipboardFormats::register()?.exclude;
    let _clipboard = Clipboard::open(hwnd)?;
    unsafe { EmptyClipboard().ok()? };
    exclusion.transfer(format)?;
    contents.transfer(CF_UNICODETEXT.0 as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf16_bounded_truncates_cleanly_without_splitting_surrogates() {
        let plain: Vec<u16> = "abcdef".encode_utf16().collect();
        assert_eq!(decode_utf16_bounded(&plain, 4).as_deref(), Some("abcd"));

        let terminated: Vec<u16> = "hi\0ignored".encode_utf16().collect();
        assert_eq!(decode_utf16_bounded(&terminated, 8).as_deref(), Some("hi"));

        // "a😀b" encodes as ['a', 0xD83D, 0xDE00, 'b']. Limit 2 must drop the split high surrogate.
        let emoji: Vec<u16> = "a😀b".encode_utf16().collect();
        assert_eq!(emoji.len(), 4);
        assert_eq!(decode_utf16_bounded(&emoji, 2).as_deref(), Some("a"));
        assert_eq!(decode_utf16_bounded(&emoji, 3).as_deref(), Some("a😀"));
        assert_eq!(decode_utf16_bounded(&emoji, 4).as_deref(), Some("a😀b"));
    }
}
