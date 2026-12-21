use std::{collections::VecDeque, ops::Range, sync::Arc};

pub const MAX_NOTE_BYTES: usize = 64 * 1024;
pub const MAX_CLIPBOARD_UNITS: usize = 16 * 1024;
pub const HISTORY_LIMIT: usize = 10;
pub const VISIBLE_CLIPBOARD_ROWS: usize = 3;
pub const NOTE_LINE_HEIGHT_DIP: f32 = 23.;

pub fn note_unwrapped_height(text: &str) -> f32 {
    NOTE_LINE_HEIGHT_DIP * (text.bytes().filter(|&byte| byte == b'\n').count() + 1) as f32
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotesTab {
    #[default]
    Note,
    Clipboard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteSave {
    #[default]
    Saved,
    Pending,
    Failed,
}

#[derive(Clone, PartialEq)]
pub struct ClipboardEntry {
    pub text: Arc<str>,
    pub captured_ms: u64,
}

#[derive(Clone, Default, PartialEq)]
pub struct ClipboardHistory {
    pub enabled: bool,
    entries: VecDeque<ClipboardEntry>,
    pub scroll: usize,
}

impl ClipboardHistory {
    pub fn record(&mut self, text: String, now_ms: u64) -> bool {
        if !self.enabled
            || text.trim().is_empty()
            || text.encode_utf16().count() > MAX_CLIPBOARD_UNITS
            || self.entries.front().is_some_and(|item| *item.text == text)
        {
            return false;
        }
        let duplicate = self.entries.iter().position(|item| *item.text == text);
        if let Some(i) = duplicate {
            self.entries.remove(i);
        }
        // Keep the same top entry when the user has scrolled away from the latest items.
        if self.scroll > 0 && duplicate.is_none_or(|i| i >= self.scroll) {
            self.scroll += 1;
        }
        self.entries.push_front(ClipboardEntry {
            text: text.into(),
            captured_ms: now_ms,
        });
        self.entries.truncate(HISTORY_LIMIT);
        self.scroll = self.scroll.min(self.max_scroll());
        true
    }

    pub fn visible(&self) -> impl Iterator<Item = &ClipboardEntry> {
        self.entries
            .iter()
            .skip(self.scroll)
            .take(VISIBLE_CLIPBOARD_ROWS)
    }

    pub fn max_scroll(&self) -> usize {
        self.entries.len().saturating_sub(VISIBLE_CLIPBOARD_ROWS)
    }

    pub fn scroll_by(&mut self, delta: i32) {
        self.scroll = self
            .scroll
            .saturating_add_signed(delta as isize)
            .min(self.max_scroll());
    }

    pub fn delete_visible(&mut self, row: u8) {
        if (row as usize) < VISIBLE_CLIPBOARD_ROWS {
            self.entries.remove(self.scroll + row as usize);
            self.scroll = self.scroll.min(self.max_scroll());
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.scroll = 0;
    }

    pub fn disable(&mut self) {
        self.enabled = false;
        self.clear();
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct NotesState {
    pub tab: NotesTab,
    pub text: Arc<str>,
    pub editing: bool,
    pub caret: usize,
    pub anchor: usize,
    /// Vertical offset in unscaled DIPs.
    pub scroll: f32,
    pub history: ClipboardHistory,
    pub save: NoteSave,
    pub clipboard_error: bool,
}

impl std::fmt::Debug for NotesState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NotesState")
            .field("tab", &self.tab)
            .field("editing", &self.editing)
            .field("save", &self.save)
            .field("history_enabled", &self.history.enabled)
            .finish_non_exhaustive()
    }
}

impl NotesState {
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn set_caret(&mut self, byte: usize, extend: bool) {
        let byte = self.text.floor_char_boundary(byte.min(self.text.len()));
        self.caret = byte;
        if !extend {
            self.anchor = byte;
        }
    }

    pub fn replace_selection(&mut self, text: &str) -> bool {
        let range = self.selection();
        let max_insert = MAX_NOTE_BYTES - (self.text.len() - range.len());
        let insert = &text[..text.floor_char_boundary(max_insert.min(text.len()))];
        if (insert.is_empty() && !text.is_empty()) || self.text[range.clone()] == *insert {
            return false;
        }
        let mut next = self.text.to_string();
        next.replace_range(range.clone(), insert);
        self.text = next.into();
        self.set_caret(range.start + insert.len(), false);
        self.save = NoteSave::Pending;
        true
    }

    pub fn clear_note(&mut self) -> bool {
        self.anchor = 0;
        self.caret = self.text.len();
        self.scroll = 0.;
        self.replace_selection("")
    }
}

/// Win32 clipboard newlines are conventionally CRLF. The draft uses LF.
pub fn normalize_note(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\0', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_edits_preserve_multiline_unicode_and_cap_at_a_character_boundary() {
        let mut notes = NotesState::default();
        assert!(notes.replace_selection(&normalize_note("Satu\r\n二😀\rثلاثة")));
        assert_eq!(&*notes.text, "Satu\n二😀\nثلاثة");
        let emoji = notes.text.find('😀').unwrap();
        notes.set_caret(emoji, false);
        notes.set_caret(emoji + '😀'.len_utf8(), true);
        assert!(notes.replace_selection("✨"));
        assert_eq!(&*notes.text, "Satu\n二✨\nثلاثة");
        assert!(notes.clear_note());
        assert!(notes.replace_selection(&"a".repeat(MAX_NOTE_BYTES - 1)));
        assert!(!notes.replace_selection("😀"));
        assert!(notes.replace_selection("b😀"));
        assert!(notes.text.ends_with('b'));
        assert_eq!(notes.text.len(), MAX_NOTE_BYTES);
    }

    #[test]
    fn clipboard_is_opt_in_bounded_deduplicated_and_cleared_on_disable() {
        let mut history = ClipboardHistory::default();
        assert!(!history.record("before opt-in".into(), 0));
        history.enabled = true;
        assert!(!history.record(" ".into(), 0));
        assert!(!history.record("x".repeat(MAX_CLIPBOARD_UNITS + 1), 0));
        for i in 0..12 {
            assert!(history.record(i.to_string(), i));
        }
        assert_eq!(history.entries.len(), HISTORY_LIMIT);
        assert!(history.record("5".into(), 12));
        assert!(!history.record("5".into(), 13));
        assert_eq!(
            history
                .entries
                .iter()
                .filter(|item| &*item.text == "5")
                .count(),
            1
        );
        history.scroll_by(2);
        let top = history.visible().next().unwrap().text.clone();
        assert!(history.record("new".into(), 14));
        assert_eq!(history.visible().next().unwrap().text, top);
        history.delete_visible(0);
        assert_ne!(history.visible().next().unwrap().text, top);
        history.clear();
        assert!(history.enabled);
        assert_eq!(history.visible().count(), 0);
        history.record("later".into(), 15);
        history.disable();
        assert!(!history.enabled);
        assert_eq!(history.scroll, 0);
        assert_eq!(history.visible().count(), 0);
    }
}
