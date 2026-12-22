use super::*;
use crate::{
    core::notes::{normalize_note, NoteSave, NotesTab, MAX_CLIPBOARD_UNITS, MAX_NOTE_BYTES},
    platform::{clipboard, notes_store},
    ui::note_layout::{NoteLayout, LINE_HEIGHT},
};
use std::{path::PathBuf, sync::Arc};

#[derive(Default)]
pub(super) struct NotesHost {
    pub(super) path: Option<PathBuf>,
    pub(super) listener: Option<clipboard::ClipboardListener>,
    previous_foreground: HWND,
    dirty: bool,
    history_wheel: i32,
}

impl App {
    pub(super) fn resume_clipboard(&mut self) {
        if self.services.is_none() || !self.sm.state().config.clipboard_enabled {
            return;
        }
        if self.notes_host.listener.is_none() {
            self.notes_host.listener = clipboard::ClipboardListener::start(self.hwnd);
        }
        let notes = &mut self.sm.state_mut().notes;
        notes.history.enabled = self.notes_host.listener.is_some();
        notes.clipboard_error = !notes.history.enabled;
    }

    fn persist_clipboard_enabled(&mut self, enabled: bool) {
        self.sm.state_mut().config.clipboard_enabled = enabled;
        if let Some(sys) = &mut self.services {
            sys.writer.request_save(&self.sm.state().config);
        }
    }

    pub(super) fn redraw_notes(&mut self) {
        if self.sm.state().notes_visible() {
            self.ui_content_dirty = true;
            self.draw();
        }
    }

    pub(super) fn flush_note(&mut self) {
        self.arm_shell(ShellTaskId::SaveNote, None);
        if !self.notes_host.dirty || self.services.is_none() {
            return;
        }
        let notes = &mut self.sm.state_mut().notes;
        let saved = self
            .notes_host
            .path
            .as_deref()
            .is_some_and(|path| notes_store::save(path, &notes.text).is_ok());
        self.notes_host.dirty = !saved;
        notes.save = if saved {
            NoteSave::Saved
        } else {
            NoteSave::Failed
        };
    }

    fn note_mutated(&mut self) {
        self.notes_host.dirty = true;
        self.sm.state_mut().notes.clipboard_error = false;
        self.arm_shell(ShellTaskId::SaveNote, Some(now() + 300));
    }

    pub(super) fn note_focus_lost(&mut self) {
        self.notes_host.previous_foreground = HWND::default();
        self.stop_note_editor();
        self.redraw_notes();
    }

    pub(super) fn stop_note_editor(&mut self) {
        self.sm.state_mut().notes.editing = false;
        self.pending_high_surrogate = None;
        if self.pressed == HitZone::NoteEditor {
            self.pressed = HitZone::Outside;
            unsafe {
                if GetCapture() == self.hwnd {
                    let _ = ReleaseCapture();
                }
            }
        }
        self.flush_note();
        let previous = std::mem::take(&mut self.notes_host.previous_foreground);
        unsafe {
            if !previous.0.is_null() && GetForegroundWindow() == self.hwnd {
                let _ = SetFocus(None);
                if IsWindow(Some(previous)).as_bool() {
                    let _ = SetForegroundWindow(previous);
                }
            }
        }
    }

    fn begin_note_editor(&mut self) -> bool {
        if !self.sm.state().notes.editing {
            unsafe {
                let previous = GetForegroundWindow();
                // The overlay remains WS_EX_NOACTIVATE. Only an editor click opts into focus.
                let _ = SetForegroundWindow(self.hwnd);
                if GetForegroundWindow() != self.hwnd {
                    return false;
                }
                let _ = SetFocus(Some(self.hwnd));
                if GetFocus() != self.hwnd {
                    if previous != self.hwnd && IsWindow(Some(previous)).as_bool() {
                        let _ = SetForegroundWindow(previous);
                    }
                    return false;
                }
                if previous != self.hwnd {
                    self.notes_host.previous_foreground = previous;
                }
            }
            let notes = &mut self.sm.state_mut().notes;
            notes.editing = true;
            notes.clipboard_error = false;
        }
        true
    }

    pub(super) fn note_click(&mut self, g: &OverlayGeometry, x: f32, y: f32, extend: bool) {
        if !self.begin_note_editor() {
            return;
        }
        let notes = &mut self.sm.state_mut().notes;
        let r = g.notes.text;
        let f = g.ui_scale;
        if let Some(layout) = NoteLayout::open(&notes.text, r.width / f) {
            let viewport = r.height / f;
            notes.scroll = notes.scroll.min(layout.max_scroll(viewport));
            let y = ((y - r.y) / f).clamp(0., (viewport - 1.).max(0.));
            let x = (x - r.x) / f;
            let byte = layout.hit(x, y + notes.scroll);
            notes.set_caret(byte, extend);
        }
        self.redraw_notes();
    }

    pub(super) fn activate_notes(&mut self, zone: HitZone) -> bool {
        use HitZone::*;
        if !self.sm.state().notes_visible() {
            return false;
        }
        match zone {
            NoteEditor => {
                if self.begin_note_editor() {
                    self.reveal_note_caret(&self.geometry());
                }
            }
            NotesTab | ClipboardTab => {
                if self.sm.state().notes.editing {
                    self.stop_note_editor();
                }
                let notes = &mut self.sm.state_mut().notes;
                notes.tab = if zone == NotesTab {
                    crate::core::notes::NotesTab::Note
                } else {
                    crate::core::notes::NotesTab::Clipboard
                };
                notes.clipboard_error = false;
                self.notes_host.history_wheel = 0;
            }
            NoteTopAction if self.sm.state().notes.editing => {
                self.stop_note_editor();
            }
            NoteTopAction => {
                let text = self.sm.state().notes.text.replace('\n', "\r\n");
                if !text.is_empty() {
                    self.copy_notes_text(&text);
                }
            }
            NoteClear => {
                if self.sm.state_mut().notes.clear_note() {
                    self.note_mutated();
                    self.flush_note();
                }
            }
            ClipboardEnable => {
                if self.notes_host.listener.is_none() && self.services.is_some() {
                    self.notes_host.listener = clipboard::ClipboardListener::start(self.hwnd);
                }
                let enabled = self.notes_host.listener.is_some();
                let notes = &mut self.sm.state_mut().notes;
                notes.history.enabled = enabled;
                notes.clipboard_error = !enabled;
                if enabled {
                    self.persist_clipboard_enabled(true);
                }
            }
            ClipboardDisable => {
                self.notes_host.listener = None;
                let notes = &mut self.sm.state_mut().notes;
                notes.history.disable();
                notes.clipboard_error = false;
                self.focus = Outside;
                self.persist_clipboard_enabled(false);
            }
            ClipboardClear => {
                if let Some(listener) = &mut self.notes_host.listener {
                    listener.skip_current();
                }
                let notes = &mut self.sm.state_mut().notes;
                notes.history.clear();
                notes.clipboard_error = false;
                self.focus = Outside;
            }
            ClipboardRow(row) => {
                let text = self
                    .sm
                    .state()
                    .notes
                    .history
                    .visible()
                    .nth(row as usize)
                    .map(|entry| Arc::clone(&entry.text));
                if let Some(text) = text {
                    self.copy_notes_text(&text);
                }
            }
            ClipboardDelete(row) => {
                self.sm.state_mut().notes.history.delete_visible(row);
                self.sm.state_mut().hovered_zone = Outside;
                self.focus = Outside;
            }
            _ => return false,
        }
        self.redraw_notes();
        true
    }

    fn copy_notes_text(&mut self, text: &str) {
        self.sm.state_mut().notes.clipboard_error = clipboard::copy_text(self.hwnd, text).is_none();
    }

    pub(super) fn clipboard_updated(&mut self) {
        let Some(text) = self
            .notes_host
            .listener
            .as_mut()
            .and_then(|listener| listener.read_update(MAX_CLIPBOARD_UNITS))
        else {
            return;
        };
        if self.sm.state_mut().notes.history.record(text, now())
            && self.sm.state().notes.tab == NotesTab::Clipboard
        {
            self.invalidate_clipboard_hover();
            self.redraw_notes();
        }
    }

    fn invalidate_clipboard_hover(&mut self) {
        self.invalidate_row_targets(|z| {
            matches!(z, HitZone::ClipboardRow(_) | HitZone::ClipboardDelete(_))
        });
    }

    fn scroll_note(&mut self, g: &OverlayGeometry, delta: f32) {
        let notes = &mut self.sm.state_mut().notes;
        let text_height =
            crate::ui::note_layout::measured_height(&notes.text, g.notes.text.width / g.ui_scale);
        let max_scroll = (text_height - g.notes.text.height / g.ui_scale).max(0.);
        notes.scroll = (notes.scroll.min(max_scroll) + delta).clamp(0., max_scroll);
    }

    pub(super) fn page_notes(&mut self, up: bool, g: &OverlayGeometry) {
        let step = if up { -1 } else { 1 };
        match self.sm.state().notes.tab {
            NotesTab::Note => self.scroll_note(g, step as f32 * g.notes.text.height / g.ui_scale),
            NotesTab::Clipboard => {
                self.sm
                    .state_mut()
                    .notes
                    .history
                    .scroll_by(step * crate::core::notes::VISIBLE_CLIPBOARD_ROWS as i32);
                self.invalidate_clipboard_hover();
            }
        }
        self.redraw_notes();
    }

    pub(super) fn note_wheel(&mut self, zone: HitZone, delta: i32, g: &OverlayGeometry) -> bool {
        match zone {
            HitZone::NoteEditor => {
                self.scroll_note(g, -delta as f32 / 120. * LINE_HEIGHT * 3.);
            }
            HitZone::ClipboardList | HitZone::ClipboardRow(_) | HitZone::ClipboardDelete(_) => {
                let accum = &mut self.notes_host.history_wheel;
                if accum.signum() != delta.signum() {
                    *accum = 0;
                }
                *accum += delta;
                let steps = *accum / 120;
                *accum %= 120;
                if steps != 0 {
                    self.sm.state_mut().notes.history.scroll_by(-steps);
                    self.invalidate_clipboard_hover();
                }
            }
            _ => return false,
        }
        self.redraw_notes();
        true
    }

    fn reveal_note_caret(&mut self, g: &OverlayGeometry) {
        let notes = &mut self.sm.state_mut().notes;
        if let Some(layout) = NoteLayout::open(&notes.text, g.notes.text.width / g.ui_scale) {
            let viewport = g.notes.text.height / g.ui_scale;
            let (_, y) = layout.caret_point(notes.caret);
            notes.scroll = notes
                .scroll
                .clamp((y + LINE_HEIGHT - viewport).min(y), y)
                .clamp(0., layout.max_scroll(viewport));
        }
    }

    fn edit_note(&mut self, text: &str) {
        if self.sm.state_mut().notes.replace_selection(text) {
            self.note_mutated();
            self.reveal_note_caret(&self.geometry());
            self.redraw_notes();
        }
    }

    pub(super) fn note_key(&mut self, key: VIRTUAL_KEY, g: &OverlayGeometry) -> bool {
        if !self.sm.state().notes.editing {
            return false;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
        let ctrl = ctrl && !alt;
        match key {
            VK_ESCAPE => {
                self.stop_note_editor();
                self.redraw_notes();
            }
            VK_V if ctrl => {
                if let Some(text) = clipboard::paste_text(self.hwnd, MAX_NOTE_BYTES) {
                    self.edit_note(&normalize_note(&text));
                }
            }
            VK_C | VK_X if ctrl => {
                let notes = &self.sm.state().notes;
                let selected = notes.selection();
                if !selected.is_empty() {
                    let text = notes.text[selected].replace('\n', "\r\n");
                    self.copy_notes_text(&text);
                    if key == VK_X && !self.sm.state().notes.clipboard_error {
                        self.edit_note("");
                    }
                    self.redraw_notes();
                }
            }
            VK_A if ctrl => {
                let notes = &mut self.sm.state_mut().notes;
                notes.anchor = 0;
                notes.caret = notes.text.len();
                self.reveal_note_caret(g);
                self.redraw_notes();
            }
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT
            | VK_BACK | VK_DELETE => {
                let notes = &mut self.sm.state_mut().notes;
                let caret = notes.caret;
                let left = key == VK_LEFT || key == VK_BACK;
                let selection = notes.selection();
                let next = match key {
                    VK_LEFT | VK_RIGHT if !shift && !selection.is_empty() => {
                        if left {
                            selection.start
                        } else {
                            selection.end
                        }
                    }
                    VK_LEFT | VK_RIGHT | VK_BACK | VK_DELETE => {
                        adjacent_position(&notes.text, caret, left, ctrl)
                    }
                    VK_HOME if ctrl => 0,
                    VK_END if ctrl => notes.text.len(),
                    _ => {
                        let Some(layout) =
                            NoteLayout::open(&notes.text, g.notes.text.width / g.ui_scale)
                        else {
                            return true;
                        };
                        let (x, y) = layout.caret_point(caret);
                        let page = g.notes.text.height / g.ui_scale;
                        match key {
                            VK_HOME => layout.hit(-1., y + LINE_HEIGHT / 2.),
                            VK_END => {
                                let end = layout.hit(
                                    g.notes.text.width / g.ui_scale + 1.,
                                    y + LINE_HEIGHT / 2.,
                                );
                                if notes.text[..end].ends_with('\n') {
                                    end - 1
                                } else {
                                    end
                                }
                            }
                            VK_UP => layout.hit(x, (y - LINE_HEIGHT / 2.).max(0.)),
                            VK_DOWN => layout.hit(x, y + LINE_HEIGHT * 1.5),
                            VK_PRIOR => layout.hit(x, (y - page + LINE_HEIGHT / 2.).max(0.)),
                            _ => layout.hit(x, y + page + LINE_HEIGHT / 2.),
                        }
                    }
                };
                if matches!(key, VK_BACK | VK_DELETE) {
                    if selection.is_empty() {
                        notes.set_caret(next, true);
                    }
                    self.edit_note("");
                } else {
                    notes.set_caret(next, shift);
                    self.reveal_note_caret(g);
                    self.redraw_notes();
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn note_char(&mut self, id: u32, code: usize) -> bool {
        if !self.sm.state().notes.editing {
            return false;
        }
        let character = if id == WM_UNICHAR {
            self.pending_high_surrogate = None;
            u32::try_from(code).ok().and_then(char::from_u32)
        } else {
            let Ok(unit) = u16::try_from(code) else {
                return true;
            };
            if (0xd800..=0xdbff).contains(&unit) {
                self.pending_high_surrogate = Some(unit);
                return true;
            }
            let previous = self.pending_high_surrogate.take();
            if (0xdc00..=0xdfff).contains(&unit) {
                previous.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
            } else {
                char::from_u32(u32::from(unit))
            }
        };
        match character {
            Some('\r' | '\n') if unsafe { GetKeyState(VK_CONTROL.0 as i32) } >= 0 => {
                self.edit_note("\n")
            }
            Some(ch) if !ch.is_control() => self.edit_note(ch.encode_utf8(&mut [0; 4])),
            _ => {}
        }
        true
    }
}

fn adjacent_position(text: &str, byte: usize, left: bool, word: bool) -> usize {
    if left {
        let mut chars = text[..byte].char_indices().rev();
        if !word {
            return chars.next().map_or(0, |(pos, _)| pos);
        }
        chars
            .skip_while(|(_, c)| c.is_whitespace())
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(pos, c)| pos + c.len_utf8())
    } else {
        let mut chars = text[byte..].char_indices();
        if !word {
            return byte + chars.next().map_or(0, |(_, c)| c.len_utf8());
        }
        byte + chars
            .by_ref()
            .skip_while(|(_, c)| !c.is_whitespace())
            .find(|(_, c)| !c.is_whitespace())
            .map_or(text.len() - byte, |(pos, _)| pos)
    }
}
