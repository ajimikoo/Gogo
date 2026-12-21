//! Calendar data and bounded iCalendar recurrence expansion.

use chrono::{
    DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Timelike, Utc,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TodayTab {
    #[default]
    Agenda,
    Tasks,
}

pub const TODAY_EVENT_MAX_FIELDS: u8 = 5;
pub const TODAY_TASK_MAX_FIELDS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodayComposerError {
    InvalidInput,
    TaskLimitReached,
    SaveFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodayPickerTarget {
    TaskDue,
    EventStart,
    EventEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TodayPickerState {
    pub target: TodayPickerTarget,
    pub view_year: i32,
    pub view_month: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TodayComposer {
    #[default]
    None,
    Task {
        id: Option<u64>,
        title: String,
        due: String,
        active_field: u8,
        caret: usize,
        all_selected: bool,
        error: Option<TodayComposerError>,
        picker: Option<TodayPickerState>,
    },
    Event {
        uid: String,
        editing: bool,
        title: String,
        start: String,
        end: String,
        location: String,
        link: String,
        active_field: u8,
        caret: usize,
        all_selected: bool,
        error: Option<TodayComposerError>,
        picker: Option<TodayPickerState>,
    },
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut pos = idx.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let pos = clamp_char_boundary(s, idx);
    s[..pos].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let pos = clamp_char_boundary(s, idx);
    s[pos..]
        .chars()
        .next()
        .map_or(s.len(), |ch| pos + ch.len_utf8())
}

fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let pos = clamp_char_boundary(s, idx);
    let mut iter = s[..pos].char_indices().rev().peekable();
    while let Some(&(_, ch)) = iter.peek() {
        if ch.is_whitespace() {
            iter.next();
        } else {
            break;
        }
    }
    let mut start = 0;
    for (i, ch) in iter {
        if ch.is_whitespace() {
            break;
        }
        start = i;
    }
    start
}

fn normalize_composer_paste(raw: &str, existing_empty_or_space: bool) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut pending_space = false;
    let mut can_emit_space = !existing_empty_or_space;
    for ch in raw.chars() {
        if matches!(ch, '\r' | '\n' | '\t') {
            if can_emit_space {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        if pending_space {
            if ch == ' ' {
                continue;
            }
            if can_emit_space && !cleaned.ends_with(' ') {
                cleaned.push(' ');
            }
            pending_space = false;
        }
        if ch == ' ' && !can_emit_space {
            continue;
        }
        cleaned.push(ch);
        can_emit_space = ch != ' ';
    }
    cleaned
}

impl TodayComposer {
    pub fn open_task(id: Option<u64>, title: String, due: Option<i64>) -> Self {
        let caret = title.len();
        Self::Task {
            id,
            title,
            due: due
                .map(|ts| local_label(ts, "%Y-%m-%d %H:%M"))
                .unwrap_or_default(),
            active_field: 0,
            caret,
            all_selected: false,
            error: None,
            picker: None,
        }
    }

    pub fn open_event(uid: String, existing: Option<&Event>) -> Self {
        let editing = existing.is_some();
        let [title, start, end, location, link] =
            existing.map(Event::editor_fields).unwrap_or_else(|| {
                let start = (wall_now() / 60 + 1) * 60;
                [
                    String::new(),
                    local_label(start, "%Y-%m-%d %H:%M"),
                    local_label(start + 1800, "%Y-%m-%d %H:%M"),
                    String::new(),
                    String::new(),
                ]
            });
        let caret = title.len();
        Self::Event {
            uid,
            editing,
            title,
            start,
            end,
            location,
            link,
            active_field: 0,
            caret,
            all_selected: false,
            error: None,
            picker: None,
        }
    }

    pub fn picker(&self) -> Option<TodayPickerState> {
        match self {
            Self::None => None,
            Self::Task { picker, .. } | Self::Event { picker, .. } => *picker,
        }
    }

    pub fn is_picker_open(&self) -> bool {
        self.picker().is_some()
    }

    pub fn close_picker(&mut self) -> bool {
        match self {
            Self::None => false,
            Self::Task { picker, .. } | Self::Event { picker, .. } => picker.take().is_some(),
        }
    }

    fn parse_naive(value: &str) -> Option<NaiveDateTime> {
        NaiveDateTime::parse_from_str(value.trim(), "%Y-%m-%d %H:%M").ok()
    }

    fn format_naive(dt: NaiveDateTime) -> String {
        dt.format("%Y-%m-%d %H:%M").to_string()
    }

    fn default_task_due_naive() -> NaiveDateTime {
        let now = Local::now().naive_local();
        let mins = ((now.minute() / 15) + 1) * 15;
        now.date().and_hms_opt(now.hour(), 0, 0).unwrap_or(now)
            + TimeDelta::minutes(i64::from(mins))
    }

    pub fn toggle_picker(&mut self, target: TodayPickerTarget) -> bool {
        if self.picker().is_some_and(|p| p.target == target) {
            return self.close_picker();
        }
        let dt = match (self.is_task(), target) {
            (true, TodayPickerTarget::TaskDue) => {
                if let Self::Task { due, .. } = self {
                    if let Some(parsed) = Self::parse_naive(due) {
                        parsed
                    } else {
                        let def = Self::default_task_due_naive();
                        *due = Self::format_naive(def);
                        def
                    }
                } else {
                    return false;
                }
            }
            (false, TodayPickerTarget::EventStart) => {
                if let Self::Event { start, .. } = self {
                    Self::parse_naive(start).unwrap_or_else(Self::default_task_due_naive)
                } else {
                    return false;
                }
            }
            (false, TodayPickerTarget::EventEnd) => {
                if let Self::Event { end, .. } = self {
                    Self::parse_naive(end).unwrap_or_else(Self::default_task_due_naive)
                } else {
                    return false;
                }
            }
            _ => return false,
        };
        let next = TodayPickerState {
            target,
            view_year: dt.year(),
            view_month: dt.month(),
        };
        match self {
            Self::None => false,
            Self::Task { picker, error, .. } | Self::Event { picker, error, .. } => {
                *picker = Some(next);
                *error = None;
                true
            }
        }
    }

    pub fn set_task_due_preset(&mut self, days_offset: i64) -> bool {
        let Self::Task { due, error, .. } = self else {
            return false;
        };
        let now = Local::now().naive_local();
        let date = now.date() + TimeDelta::days(days_offset);
        let (hour, minute) = Self::parse_naive(due)
            .map(|dt| (dt.hour(), dt.minute()))
            .unwrap_or_else(|| {
                let def = Self::default_task_due_naive();
                if days_offset == 0 {
                    (def.hour(), def.minute())
                } else {
                    (14, 0)
                }
            });
        let Some(next_dt) = date.and_hms_opt(hour, minute, 0) else {
            return false;
        };
        *due = Self::format_naive(next_dt);
        *error = None;
        if let Self::Task {
            picker: Some(p), ..
        } = self
        {
            p.view_year = next_dt.year();
            p.view_month = next_dt.month();
        }
        true
    }

    pub fn clear_task_due(&mut self) -> bool {
        let Self::Task {
            due, picker, error, ..
        } = self
        else {
            return false;
        };
        let changed = !due.is_empty() || picker.is_some();
        due.clear();
        *picker = None;
        *error = None;
        changed
    }

    pub fn step_picker_month(&mut self, delta: i32) -> bool {
        let Some(p) = (match self {
            Self::None => None,
            Self::Task { picker, .. } | Self::Event { picker, .. } => picker.as_mut(),
        }) else {
            return false;
        };
        let total = p.view_year * 12 + (p.view_month as i32 - 1) + delta;
        let year = total.div_euclid(12).clamp(1970, 2100);
        let month = (total.rem_euclid(12) + 1) as u32;
        p.view_year = year;
        p.view_month = month;
        true
    }

    fn apply_target_dt(&mut self, next_dt: NaiveDateTime) -> bool {
        let Some(target) = self.picker().map(|p| p.target) else {
            return false;
        };
        match (self, target) {
            (
                Self::Task {
                    due, picker, error, ..
                },
                TodayPickerTarget::TaskDue,
            ) => {
                *due = Self::format_naive(next_dt);
                if let Some(p) = picker.as_mut() {
                    p.view_year = next_dt.year();
                    p.view_month = next_dt.month();
                }
                *error = None;
                true
            }
            (
                Self::Event {
                    start,
                    end,
                    picker,
                    error,
                    ..
                },
                TodayPickerTarget::EventStart,
            ) => {
                let prev_dur = Self::parse_naive(start)
                    .zip(Self::parse_naive(end))
                    .map(|(s, e)| (e - s).max(TimeDelta::minutes(30)))
                    .unwrap_or_else(|| TimeDelta::minutes(30));
                *start = Self::format_naive(next_dt);
                if Self::parse_naive(end).is_none_or(|e| e <= next_dt) {
                    *end = Self::format_naive(next_dt + prev_dur);
                }
                if let Some(p) = picker.as_mut() {
                    p.view_year = next_dt.year();
                    p.view_month = next_dt.month();
                }
                *error = None;
                true
            }
            (
                Self::Event {
                    start,
                    end,
                    picker,
                    error,
                    ..
                },
                TodayPickerTarget::EventEnd,
            ) => {
                let clamped = match Self::parse_naive(start) {
                    Some(s) if next_dt <= s => s + TimeDelta::minutes(15),
                    _ => next_dt,
                };
                *end = Self::format_naive(clamped);
                if let Some(p) = picker.as_mut() {
                    p.view_year = clamped.year();
                    p.view_month = clamped.month();
                }
                *error = None;
                true
            }
            _ => false,
        }
    }

    pub fn target_naive(&self, target: TodayPickerTarget) -> Option<NaiveDateTime> {
        match (self, target) {
            (Self::Task { due, .. }, TodayPickerTarget::TaskDue) => Self::parse_naive(due),
            (Self::Event { start, .. }, TodayPickerTarget::EventStart) => Self::parse_naive(start),
            (Self::Event { end, .. }, TodayPickerTarget::EventEnd) => Self::parse_naive(end),
            _ => None,
        }
    }

    pub fn select_picker_day(&mut self, year: i32, month: u32, day: u32) -> bool {
        let Some(target) = self.picker().map(|p| p.target) else {
            return false;
        };
        let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
            return false;
        };
        let (hour, minute) = self
            .target_naive(target)
            .map(|dt| (dt.hour(), dt.minute()))
            .unwrap_or((14, 0));
        let Some(next_dt) = date.and_hms_opt(hour, minute, 0) else {
            return false;
        };
        self.apply_target_dt(next_dt)
    }

    pub fn step_picker_minutes(&mut self, delta_min: i32) -> bool {
        let Some(target) = self.picker().map(|p| p.target) else {
            return false;
        };
        let current = self
            .target_naive(target)
            .unwrap_or_else(Self::default_task_due_naive);
        let next_dt = current + TimeDelta::minutes(i64::from(delta_min));
        self.apply_target_dt(next_dt)
    }

    pub fn set_picker_time(&mut self, hour: u32, minute: u32) -> bool {
        let Some(target) = self.picker().map(|p| p.target) else {
            return false;
        };
        let current = self
            .target_naive(target)
            .unwrap_or_else(Self::default_task_due_naive);
        let Some(next_dt) = current.date().and_hms_opt(hour, minute, 0) else {
            return false;
        };
        self.apply_target_dt(next_dt)
    }

    pub fn is_open(&self) -> bool {
        !matches!(self, Self::None)
    }

    pub fn is_task(&self) -> bool {
        matches!(self, Self::Task { .. })
    }

    pub fn is_event(&self) -> bool {
        matches!(self, Self::Event { .. })
    }

    pub fn is_editing(&self) -> bool {
        matches!(
            self,
            Self::Task { id: Some(_), .. } | Self::Event { editing: true, .. }
        )
    }

    pub fn field_count(&self) -> u8 {
        match self {
            Self::None => 0,
            Self::Task { .. } => TODAY_TASK_MAX_FIELDS,
            Self::Event { .. } => TODAY_EVENT_MAX_FIELDS,
        }
    }

    pub fn active_field(&self) -> Option<u8> {
        match self {
            Self::None => None,
            Self::Task { active_field, .. } | Self::Event { active_field, .. } => {
                Some(*active_field)
            }
        }
    }

    pub fn error(&self) -> Option<TodayComposerError> {
        match self {
            Self::None => None,
            Self::Task { error, .. } | Self::Event { error, .. } => *error,
        }
    }

    pub fn has_error(&self) -> bool {
        self.error().is_some()
    }

    pub fn set_error(&mut self, err: TodayComposerError) {
        match self {
            Self::None => {}
            Self::Task { error, .. } | Self::Event { error, .. } => {
                *error = Some(err);
            }
        }
    }

    pub fn clear_error(&mut self) {
        match self {
            Self::None => {}
            Self::Task { error, .. } | Self::Event { error, .. } => {
                *error = None;
            }
        }
    }

    pub fn has_unsaved_text(&self) -> bool {
        match self {
            Self::None => false,
            Self::Task { title, due, .. } => !title.trim().is_empty() || !due.trim().is_empty(),
            Self::Event {
                title,
                location,
                link,
                ..
            } => !title.trim().is_empty() || !location.trim().is_empty() || !link.trim().is_empty(),
        }
    }

    pub fn caret(&self) -> usize {
        let Some(idx) = self.active_field() else {
            return 0;
        };
        let raw_caret = match self {
            Self::None => 0,
            Self::Task { caret, .. } | Self::Event { caret, .. } => *caret,
        };
        self.field(idx)
            .map_or(0, |text| clamp_char_boundary(text, raw_caret))
    }

    pub fn all_selected(&self) -> bool {
        match self {
            Self::None => false,
            Self::Task { all_selected, .. } | Self::Event { all_selected, .. } => *all_selected,
        }
    }

    pub fn select_all(&mut self) -> bool {
        let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
            return false;
        };
        let (next_caret, next_sel) = if text.is_empty() {
            (0, false)
        } else {
            (text.len(), true)
        };
        let changed = *caret != next_caret || *all_selected != next_sel;
        *caret = next_caret;
        *all_selected = next_sel;
        changed
    }

    pub fn move_left(&mut self) -> bool {
        let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
            return false;
        };
        let (next_caret, next_sel) = if *all_selected {
            (0, false)
        } else {
            (prev_char_boundary(text, *caret), false)
        };
        let changed = *caret != next_caret || *all_selected != next_sel;
        *caret = next_caret;
        *all_selected = next_sel;
        changed
    }

    pub fn move_right(&mut self) -> bool {
        let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
            return false;
        };
        let (next_caret, next_sel) = if *all_selected {
            (text.len(), false)
        } else {
            (next_char_boundary(text, *caret), false)
        };
        let changed = *caret != next_caret || *all_selected != next_sel;
        *caret = next_caret;
        *all_selected = next_sel;
        changed
    }

    pub fn move_home(&mut self) -> bool {
        let Some((_, _, caret, all_selected)) = self.active_edit_mut() else {
            return false;
        };
        let changed = *caret != 0 || *all_selected;
        *all_selected = false;
        *caret = 0;
        changed
    }

    pub fn move_end(&mut self) -> bool {
        let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
            return false;
        };
        let end = text.len();
        let changed = *caret != end || *all_selected;
        *all_selected = false;
        *caret = end;
        changed
    }

    pub fn delete_forward(&mut self) -> bool {
        let changed = {
            let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
                return false;
            };
            if *all_selected {
                let was_non_empty = !text.is_empty();
                text.clear();
                *caret = 0;
                *all_selected = false;
                was_non_empty
            } else {
                let pos = clamp_char_boundary(text, *caret);
                *caret = pos;
                if pos < text.len() {
                    let end = next_char_boundary(text, pos);
                    text.drain(pos..end);
                    true
                } else {
                    false
                }
            }
        };
        if changed {
            self.clear_error();
        }
        changed
    }

    pub fn delete_word_back(&mut self) -> bool {
        let changed = {
            let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
                return false;
            };
            if *all_selected {
                let was_non_empty = !text.is_empty();
                text.clear();
                *caret = 0;
                *all_selected = false;
                was_non_empty
            } else {
                let pos = clamp_char_boundary(text, *caret);
                if pos > 0 {
                    let start = prev_word_boundary(text, pos);
                    text.drain(start..pos);
                    *caret = start;
                    true
                } else {
                    *caret = 0;
                    false
                }
            }
        };
        if changed {
            self.clear_error();
        }
        changed
    }

    pub fn set_active_field(&mut self, index: u8) -> bool {
        let count = self.field_count();
        if count == 0 {
            return false;
        }
        let next = index.min(count - 1);
        let next_len = self.field(next).map_or(0, str::len);
        match self {
            Self::None => false,
            Self::Task {
                active_field,
                caret,
                all_selected,
                ..
            }
            | Self::Event {
                active_field,
                caret,
                all_selected,
                ..
            } => {
                if *active_field == next {
                    false
                } else {
                    *active_field = next;
                    *caret = next_len;
                    *all_selected = false;
                    true
                }
            }
        }
    }

    pub fn step_field(&mut self, reverse: bool) -> bool {
        let fields: &[u8] = match self {
            Self::None => return false,
            Self::Task { .. } => &[0],
            Self::Event { .. } => &[0, 3, 4],
        };
        let cur = self.active_field().unwrap_or(0);
        let pos = fields.iter().position(|&f| f == cur).unwrap_or(0);
        let next = if reverse {
            fields[(pos + fields.len() - 1) % fields.len()]
        } else {
            fields[(pos + 1) % fields.len()]
        };
        self.set_active_field(next)
    }

    pub fn field(&self, index: u8) -> Option<&str> {
        match (self, index) {
            (Self::Task { title, .. }, 0) => Some(title),
            (Self::Task { due, .. }, 1) => Some(due),
            (Self::Event { title, .. }, 0) => Some(title),
            (Self::Event { start, .. }, 1) => Some(start),
            (Self::Event { end, .. }, 2) => Some(end),
            (Self::Event { location, .. }, 3) => Some(location),
            (Self::Event { link, .. }, 4) => Some(link),
            _ => None,
        }
    }

    fn field_limit(&self, index: u8) -> usize {
        match (self, index) {
            (Self::Task { .. }, 0) => super::tasks::MAX_TASK_TITLE_CHARS,
            (Self::Task { .. }, 1) => 32,
            (Self::Event { .. }, 0 | 3) => 160,
            (Self::Event { .. }, 1 | 2) => 32,
            (Self::Event { .. }, 4) => 4096,
            _ => 0,
        }
    }

    fn active_edit_mut(&mut self) -> Option<(usize, &mut String, &mut usize, &mut bool)> {
        let idx = self.active_field()?;
        let limit = self.field_limit(idx);
        let (slot, caret, all_selected) = match (self, idx) {
            (
                Self::Task {
                    title,
                    caret,
                    all_selected,
                    ..
                },
                0,
            ) => (title, caret, all_selected),
            (
                Self::Task {
                    due,
                    caret,
                    all_selected,
                    ..
                },
                1,
            ) => (due, caret, all_selected),
            (
                Self::Event {
                    title,
                    caret,
                    all_selected,
                    ..
                },
                0,
            ) => (title, caret, all_selected),
            (
                Self::Event {
                    start,
                    caret,
                    all_selected,
                    ..
                },
                1,
            ) => (start, caret, all_selected),
            (
                Self::Event {
                    end,
                    caret,
                    all_selected,
                    ..
                },
                2,
            ) => (end, caret, all_selected),
            (
                Self::Event {
                    location,
                    caret,
                    all_selected,
                    ..
                },
                3,
            ) => (location, caret, all_selected),
            (
                Self::Event {
                    link,
                    caret,
                    all_selected,
                    ..
                },
                4,
            ) => (link, caret, all_selected),
            _ => return None,
        };
        Some((limit, slot, caret, all_selected))
    }

    pub fn push_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let changed = {
            let Some((limit, text, caret, all_selected)) = self.active_edit_mut() else {
                return false;
            };
            if limit == 0 {
                return false;
            }
            if *all_selected {
                text.clear();
                *caret = 0;
                *all_selected = false;
            } else if text.chars().count() >= limit {
                return false;
            }
            let pos = clamp_char_boundary(text, *caret);
            text.insert(pos, ch);
            *caret = pos + ch.len_utf8();
            true
        };
        if changed {
            self.clear_error();
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        let changed = {
            let Some((_, text, caret, all_selected)) = self.active_edit_mut() else {
                return false;
            };
            if *all_selected {
                let was_non_empty = !text.is_empty();
                text.clear();
                *caret = 0;
                *all_selected = false;
                was_non_empty
            } else {
                let pos = clamp_char_boundary(text, *caret);
                if pos > 0 {
                    let start = prev_char_boundary(text, pos);
                    text.drain(start..pos);
                    *caret = start;
                    true
                } else {
                    *caret = 0;
                    false
                }
            }
        };
        if changed {
            self.clear_error();
        }
        changed
    }

    pub fn pop_char(&mut self) -> bool {
        self.backspace()
    }

    pub fn paste(&mut self, raw: &str) -> bool {
        let changed = {
            let Some((limit, text, caret, all_selected)) = self.active_edit_mut() else {
                return false;
            };
            let pos = if *all_selected {
                0
            } else {
                clamp_char_boundary(text, *caret)
            };
            let existing_empty_or_space = *all_selected || pos == 0 || text[..pos].ends_with(' ');
            let cleaned = normalize_composer_paste(raw, existing_empty_or_space);
            if cleaned.is_empty() {
                return false;
            }
            if *all_selected {
                text.clear();
                *caret = 0;
                *all_selected = false;
            }
            let remaining = limit.saturating_sub(text.chars().count());
            if remaining == 0 {
                return false;
            }
            let insert_text: String = cleaned.chars().take(remaining).collect();
            if insert_text.is_empty() {
                return false;
            }
            let insert_pos = clamp_char_boundary(text, *caret);
            text.insert_str(insert_pos, &insert_text);
            *caret = insert_pos + insert_text.len();
            true
        };
        if changed {
            self.clear_error();
        }
        changed
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub uid: String,
    pub title: String,
    pub location: String,
    pub link: Option<String>,
    start: CalendarTime,
    end: Option<CalendarTime>,
    rule: Option<Rule>,
    excluded: Vec<i64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct CalendarTime {
    civil: NaiveDateTime,
    zone: Zone,
    all_day: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
enum Zone {
    Local,
    Utc,
    Named(Tz),
}

impl CalendarTime {
    fn timestamp(self) -> Option<i64> {
        match self.zone {
            Zone::Local => Local
                .from_local_datetime(&self.civil)
                .earliest()
                .map(|d| d.timestamp()),
            Zone::Utc => Some(self.civil.and_utc().timestamp()),
            Zone::Named(zone) => zone
                .from_local_datetime(&self.civil)
                .earliest()
                .map(|d| d.timestamp()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Rule {
    weekly: bool,
    interval: u32,
    days: Vec<u32>,
    #[serde(default)]
    wkst: u32,
    until: Option<i64>,
    count: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    pub title: String,
    pub location: String,
    pub link: Option<String>,
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub editable: bool,
}

pub const JOIN_WINDOW_SEC: i64 = 300;

impl Occurrence {
    pub fn can_join(&self, now: i64) -> bool {
        self.link
            .as_deref()
            .is_some_and(|url| meeting_url(url).is_some())
            && !self.all_day
            && now >= self.start - JOIN_WINDOW_SEC
            && now < self.end
    }
}

pub fn wall_now() -> i64 {
    Utc::now().timestamp()
}

pub fn parse_local(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value.trim(), "%Y-%m-%d %H:%M").ok()
}

pub fn local_timestamp(value: &str) -> Option<i64> {
    Local
        .from_local_datetime(&parse_local(value)?)
        .earliest()
        .map(|d| d.timestamp())
}

pub fn local_label(timestamp: i64, format: &str) -> String {
    DateTime::from_timestamp(timestamp, 0)
        .map(|t| t.with_timezone(&Local).format(format).to_string())
        .unwrap_or_default()
}

impl Event {
    pub fn manual(
        uid: String,
        title: &str,
        start: &str,
        end: &str,
        location: &str,
        link: &str,
    ) -> Option<Self> {
        let time = |value| {
            Some(CalendarTime {
                civil: parse_local(value)?,
                zone: Zone::Local,
                all_day: false,
            })
        };
        let start = time(start)?;
        let end = time(end)?;
        let link = link.trim();
        if title.trim().is_empty()
            || end.timestamp()? <= start.timestamp()?
            || (!link.is_empty() && meeting_url(link).is_none())
        {
            return None;
        }
        Some(Self {
            uid,
            title: title.trim().chars().take(160).collect(),
            location: location.trim().chars().take(160).collect(),
            link: meeting_url(link).map(str::to_owned),
            start,
            end: Some(end),
            rule: None,
            excluded: Vec::new(),
        })
    }

    pub fn editor_fields(&self) -> [String; 5] {
        [
            self.title.clone(),
            self.start.civil.format("%Y-%m-%d %H:%M").to_string(),
            self.end
                .map(|end| end.civil.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default(),
            self.location.clone(),
            self.link.clone().unwrap_or_default(),
        ]
    }

    pub fn may_have_future(&self, now: i64) -> bool {
        let Some(first) = self.start.timestamp() else {
            return false;
        };
        let duration = self
            .end
            .and_then(CalendarTime::timestamp)
            .map_or(86400, |end| (end - first).max(1));
        let Some(rule) = &self.rule else {
            return first + duration > now;
        };
        let last_by_count = rule.count.map_or(i64::MAX, |count| {
            let stride = if rule.weekly || !rule.days.is_empty() {
                7
            } else {
                1
            } * i64::from(rule.interval)
                * 86400;
            first
                .saturating_add(stride.saturating_mul(i64::from(count.saturating_sub(1))))
                .saturating_add(86400)
        });
        rule.until
            .unwrap_or(i64::MAX)
            .min(last_by_count)
            .saturating_add(duration)
            > now
    }

    fn occurrences(&self, now: i64, through: i64, editable: bool, out: &mut Vec<Occurrence>) {
        let Some(first) = self.start.timestamp() else {
            return;
        };
        let duration = self
            .end
            .and_then(CalendarTime::timestamp)
            .map(|end| end - first)
            .unwrap_or(if self.start.all_day { 86400 } else { 1800 })
            .max(1);
        let mut emit = |start: i64, days: u64| {
            let end = self
                .end
                .filter(|end| self.start.all_day && end.all_day)
                .and_then(|end| {
                    Some(CalendarTime {
                        civil: end.civil.checked_add_days(Days::new(days))?,
                        ..end
                    })
                })
                .and_then(CalendarTime::timestamp)
                .unwrap_or(start + duration);
            if start < through && end > now && !self.excluded.contains(&start) {
                out.push(Occurrence {
                    uid: self.uid.clone(),
                    title: self.title.clone(),
                    location: self.location.clone(),
                    link: self.link.clone(),
                    start,
                    end,
                    all_day: self.start.all_day,
                    editable,
                });
            }
        };
        let Some(rule) = &self.rule else {
            emit(first, 0);
            return;
        };
        let start_weekday = self.start.civil.weekday().num_days_from_monday();
        let wkst = rule.wkst % 7;
        let rel = |d: u32| (d + 7 - wkst) % 7;
        let first_candidate =
            (now.saturating_sub(first).saturating_sub(duration) / 86400 - 2).max(0) as u64;
        let last_candidate = ((through - first) / 86400 + 2).max(0) as u64;
        let interval = rule.interval.max(1) as u64;
        let weekdays_rel: Vec<u64> = {
            let mut list: Vec<u64> = (0..7)
                .filter(|d| {
                    if rule.days.is_empty() {
                        *d == start_weekday
                    } else {
                        rule.days.contains(d)
                    }
                })
                .map(|d| u64::from(rel(d)))
                .collect();
            list.sort_unstable();
            list
        };
        let start_rel = u64::from(rel(start_weekday));
        let per_week = weekdays_rel.len() as u64;
        let skipped_first = weekdays_rel.iter().filter(|&&d| d <= start_rel).count() as u64;
        if rule.count != Some(0) && rule.until.is_none_or(|until| first <= until) {
            emit(first, 0);
        }
        for days in first_candidate.max(1)..=last_candidate {
            let ordinal = if rule.weekly {
                let day = days + start_rel;
                let week = day / 7;
                if !week.is_multiple_of(interval) || !weekdays_rel.contains(&(day % 7)) {
                    continue;
                }
                let day_count = weekdays_rel.iter().filter(|&&d| d <= day % 7).count() as u64;
                1 + (week / interval * per_week + day_count).saturating_sub(skipped_first)
            } else {
                if !days.is_multiple_of(interval) {
                    continue;
                }
                let step = days / interval;
                if rule.days.is_empty() {
                    1 + step
                } else {
                    let weekday = |n: u64| (u64::from(start_weekday) + (n * (interval % 7))) % 7;
                    let matches = |n| rule.days.contains(&(weekday(n) as u32));
                    if !matches(step) {
                        continue;
                    }
                    1 + step / 7 * (1..=7).filter(|&i| matches(i)).count() as u64
                        + (1..=step % 7).filter(|&i| matches(i)).count() as u64
                }
            };
            if rule.count.is_some_and(|count| ordinal > u64::from(count)) {
                break;
            }
            let Some(civil) = self.start.civil.checked_add_days(Days::new(days)) else {
                break;
            };
            let Some(start) = (CalendarTime {
                civil,
                ..self.start
            })
            .timestamp() else {
                continue;
            };
            if rule.until.is_some_and(|until| start > until) {
                break;
            }
            emit(start, days);
        }
    }
}

pub fn upcoming<'a>(sources: impl IntoIterator<Item = &'a Event>, now: i64) -> Vec<Occurrence> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for event in sources {
        if seen.insert(&event.uid) {
            event.occurrences(now, now + 8 * 86400, false, &mut out);
            if out.len() > 128 {
                out.sort_by_key(|event| (!event.can_join(now), event.start, event.end));
                out.truncate(64);
            }
        }
    }
    out.sort_by_key(|event| (!event.can_join(now), event.start, event.end));
    out.truncate(64);
    out
}

pub fn upcoming_marked(manual: &[Event], other: &[Event], now: i64) -> Vec<Occurrence> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (event, editable) in manual
        .iter()
        .map(|e| (e, true))
        .chain(other.iter().map(|e| (e, false)))
    {
        if seen.insert(&event.uid) {
            event.occurrences(now, now + 8 * 86400, editable, &mut out);
            if out.len() > 128 {
                out.sort_by_key(|event| (!event.can_join(now), event.start, event.end));
                out.truncate(64);
            }
        }
    }
    out.sort_by_key(|event| (!event.can_join(now), event.start, event.end));
    out.truncate(64);
    out
}

/// Accept only unambiguous HTTPS URLs. Used before a URL reaches WinHTTP or ShellExecute.
pub fn https_parts(url: &str) -> Option<(&str, &str)> {
    if url.len() > 4096
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '"'))
    {
        return None;
    }
    let prefix = url.get(..8)?;
    if !prefix.eq_ignore_ascii_case("https://") {
        return None;
    }
    let rest = &url[8..];
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(split);
    if host.is_empty()
        || host.split('.').any(|part| {
            part.is_empty()
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some((host, path))
}

pub fn meeting_url(url: &str) -> Option<&str> {
    let trimmed = url.trim_end_matches(['.', ',', ';', ':', '\'', '"', ']']);
    let (host, path) = https_parts(trimmed)?;
    let host = host.to_ascii_lowercase();
    let allowed = matches!(
        host.as_str(),
        "meet.google.com"
            | "zoom.us"
            | "zoomgov.com"
            | "teams.microsoft.com"
            | "teams.live.com"
            | "teams.cloud.microsoft"
    ) || host.ends_with(".zoom.us")
        || host.ends_with(".zoomgov.com");
    (allowed && path.starts_with('/') && path.len() > 1).then_some(trimmed)
}

fn extract_meeting_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let bytes = token.as_bytes();
        let mut idx = 0;
        while idx + 8 <= bytes.len() {
            if bytes[idx..idx + 8].eq_ignore_ascii_case(b"https://") && token.is_char_boundary(idx)
            {
                let candidate = token[idx..].trim_end_matches([
                    '<', '>', '"', '(', ')', '[', ']', '\'', '.', ',', ';', ':',
                ]);
                if let Some(valid) = meeting_url(candidate) {
                    return Some(valid.to_owned());
                }
            }
            idx += 1;
        }
    }
    None
}

fn windows_tz(name: &str) -> Option<Tz> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "utc" | "coordinated universal time" | "gmt" => Some(Tz::UTC),
        "se asia standard time" => Some(Tz::Asia__Bangkok),
        "eastern standard time" => Some(Tz::America__New_York),
        "us eastern standard time" => Some(Tz::America__Indiana__Indianapolis),
        "central standard time" => Some(Tz::America__Chicago),
        "mountain standard time" => Some(Tz::America__Denver),
        "us mountain standard time" => Some(Tz::America__Phoenix),
        "pacific standard time" => Some(Tz::America__Los_Angeles),
        "alaskan standard time" => Some(Tz::America__Anchorage),
        "hawaiian standard time" => Some(Tz::Pacific__Honolulu),
        "atlantic standard time" => Some(Tz::America__Halifax),
        "e. south america standard time" => Some(Tz::America__Sao_Paulo),
        "gmt standard time" => Some(Tz::Europe__London),
        "greenwich standard time" => Some(Tz::Atlantic__Reykjavik),
        "w. europe standard time" => Some(Tz::Europe__Berlin),
        "romance standard time" => Some(Tz::Europe__Paris),
        "central european standard time" => Some(Tz::Europe__Warsaw),
        "central europe standard time" => Some(Tz::Europe__Budapest),
        "e. europe standard time" => Some(Tz::Europe__Chisinau),
        "fle standard time" => Some(Tz::Europe__Kyiv),
        "russian standard time" => Some(Tz::Europe__Moscow),
        "arab standard time" => Some(Tz::Asia__Riyadh),
        "arabian standard time" => Some(Tz::Asia__Dubai),
        "israel standard time" => Some(Tz::Asia__Jerusalem),
        "south africa standard time" => Some(Tz::Africa__Johannesburg),
        "w. central africa standard time" => Some(Tz::Africa__Lagos),
        "india standard time" => Some(Tz::Asia__Kolkata),
        "singapore standard time" | "malay peninsula standard time" => Some(Tz::Asia__Singapore),
        "china standard time" => Some(Tz::Asia__Shanghai),
        "taipei standard time" => Some(Tz::Asia__Taipei),
        "tokyo standard time" => Some(Tz::Asia__Tokyo),
        "korea standard time" => Some(Tz::Asia__Seoul),
        "north asia standard time" => Some(Tz::Asia__Krasnoyarsk),
        "w. australia standard time" => Some(Tz::Australia__Perth),
        "aus eastern standard time" => Some(Tz::Australia__Sydney),
        "new zealand standard time" => Some(Tz::Pacific__Auckland),
        "dateline standard time" => Some(Tz::Etc__GMTPlus12),
        _ => None,
    }
}

fn resolve_tz(raw: &str) -> Option<Tz> {
    let cleaned = raw.trim().trim_matches('"').trim_start_matches('/');
    if cleaned.is_empty() {
        return None;
    }
    if let Ok(tz) = cleaned.parse::<Tz>() {
        return Some(tz);
    }
    if let Some(tz) = windows_tz(cleaned) {
        return Some(tz);
    }
    // Strip vendor prefixes such as `/mozilla.org/20050126_1/America/New_York`.
    let mut rest = cleaned;
    while let Some((_, tail)) = rest.split_once('/') {
        let tail = tail.trim_start_matches('/');
        if let Ok(tz) = tail.parse::<Tz>() {
            return Some(tz);
        }
        if let Some(tz) = windows_tz(tail) {
            return Some(tz);
        }
        rest = tail;
    }
    None
}

fn parse_time(value: &str, params: &str, fallback: Zone) -> Option<CalendarTime> {
    let value = value.trim();
    let all_day = value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit());
    let zone = if value.ends_with(['Z', 'z']) {
        Zone::Utc
    } else if let Some(name) = params.split(';').find_map(|p| {
        let p = p.trim();
        p.get(..5)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("TZID="))
            .then(|| &p[5..])
    }) {
        Zone::Named(resolve_tz(name)?)
    } else {
        fallback
    };
    let civil = if all_day {
        chrono::NaiveDate::parse_from_str(value, "%Y%m%d")
            .ok()?
            .and_hms_opt(0, 0, 0)?
    } else {
        NaiveDateTime::parse_from_str(value.trim_end_matches(['Z', 'z']), "%Y%m%dT%H%M%S").ok()?
    };
    Some(CalendarTime {
        civil,
        zone,
        all_day,
    })
}

fn parse_weekday(value: &str) -> Option<u32> {
    let upper = value.trim().to_ascii_uppercase();
    ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
        .iter()
        .position(|&d| d == upper)
        .map(|d| d as u32)
}

fn parse_duration_secs(value: &str) -> Option<i64> {
    let s = value.trim().to_ascii_uppercase();
    let s = s.strip_prefix('+').unwrap_or(&s);
    if s.starts_with('-') {
        return None;
    }
    let s = s.strip_prefix('P')?;
    let (date_part, time_part) = match s.split_once('T') {
        Some((d, t)) => (d, t),
        None => (s, ""),
    };
    let mut total: i64 = 0;
    let mut any = false;
    let mut num = String::new();
    for ch in date_part.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else {
            let n: i64 = num.parse().ok()?;
            num.clear();
            let mult = match ch {
                'W' => 7 * 86400,
                'D' => 86400,
                _ => return None,
            };
            total = total.checked_add(n.checked_mul(mult)?)?;
            any = true;
        }
    }
    if !num.is_empty() {
        return None;
    }
    for ch in time_part.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else {
            let n: i64 = num.parse().ok()?;
            num.clear();
            let mult = match ch {
                'H' => 3600,
                'M' => 60,
                'S' => 1,
                _ => return None,
            };
            total = total.checked_add(n.checked_mul(mult)?)?;
            any = true;
        }
    }
    if !num.is_empty() || !any || total <= 0 {
        return None;
    }
    Some(total)
}

fn unescape(value: &str) -> String {
    let mut chars = value.chars();
    let mut out = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => out.push(match chars.next() {
                Some('n' | 'N') => ' ',
                Some(escaped) => escaped,
                None => '\\',
            }),
            c if !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

fn parse_rule(value: &str, start: CalendarTime) -> Option<Rule> {
    let parts: Vec<_> = value
        .split(';')
        .filter_map(|part| part.split_once('='))
        .collect();
    let get = |key: &str| {
        parts
            .iter()
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(key))
            .map(|(_, v)| v.trim())
    };
    let weekly = match get("FREQ")?.to_ascii_uppercase().as_str() {
        "DAILY" => false,
        "WEEKLY" => true,
        _ => return None,
    };
    let days = get("BYDAY")
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(parse_weekday)
        .collect();
    let wkst = get("WKST").and_then(parse_weekday).unwrap_or(0);
    let until = get("UNTIL")
        .and_then(|value| parse_time(value, "", start.zone))
        .and_then(|end| {
            end.timestamp()
                .map(|ts| if end.all_day { ts + 86399 } else { ts })
        });
    Some(Rule {
        weekly,
        days,
        wkst,
        until,
        interval: get("INTERVAL")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1)
            .max(1),
        count: get("COUNT").and_then(|v| v.parse().ok()),
    })
}

pub const MAX_ICS_BYTES: usize = 2 * 1024 * 1024;

fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub fn parse_ics(bytes: &[u8]) -> Option<Vec<Event>> {
    if bytes.len() > MAX_ICS_BYTES {
        return None;
    }
    let raw = std::str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}');
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(continuation) = line.strip_prefix([' ', '\t']) {
            lines.last_mut()?.push_str(continuation);
        } else {
            lines.push(line.into());
        }
    }
    if !lines
        .first()?
        .trim()
        .eq_ignore_ascii_case("BEGIN:VCALENDAR")
        || !lines.last()?.trim().eq_ignore_ascii_case("END:VCALENDAR")
    {
        return None;
    }
    let mut events = Vec::new();
    let mut excluded_by_uid: HashMap<String, Vec<i64>> = HashMap::new();
    let mut overrides: HashMap<(String, i64), (i64, Option<Event>)> = HashMap::new();
    let mut record = None;
    let mut other_component = 0u32;
    for line in &lines {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            record = Some(Vec::new());
            other_component = 0;
        } else if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            other_component = 0;
            if let Some(fields) = record.take() {
                match parse_vevent(&fields) {
                    ParsedVEvent::Base(event) => {
                        if events.len() < 4096 {
                            events.push(event);
                        }
                    }
                    ParsedVEvent::Override {
                        base_uid,
                        recurrence_ts,
                        sequence,
                        replacement,
                    } => {
                        let list = excluded_by_uid.entry(base_uid.clone()).or_default();
                        if !list.contains(&recurrence_ts) {
                            list.push(recurrence_ts);
                        }
                        let key = (base_uid, recurrence_ts);
                        let should_replace = overrides
                            .get(&key)
                            .is_none_or(|(prev_seq, _)| sequence >= *prev_seq);
                        if should_replace {
                            overrides.insert(key, (sequence, replacement));
                        }
                    }
                    ParsedVEvent::Skip => {}
                }
            }
        } else if let Some(fields) = &mut record {
            if starts_with_ignore_ascii_case(trimmed, "BEGIN:") {
                other_component += 1;
            } else if starts_with_ignore_ascii_case(trimmed, "END:") {
                other_component = other_component.saturating_sub(1);
            } else if other_component == 0 {
                if let Some((key, value)) = line.split_once(':') {
                    let (key, params) = key.split_once(';').unwrap_or((key, ""));
                    fields.push((key, params, value));
                }
            }
        }
    }
    if !excluded_by_uid.is_empty() {
        for event in &mut events {
            if let Some(extra) = excluded_by_uid.get(&event.uid) {
                for &ts in extra {
                    if !event.excluded.contains(&ts) {
                        event.excluded.push(ts);
                    }
                }
            }
        }
    }
    for (_, (_, replacement)) in overrides {
        if events.len() >= 4096 {
            break;
        }
        if let Some(event) = replacement {
            events.push(event);
        }
    }
    Some(events)
}

enum ParsedVEvent {
    Base(Event),
    Override {
        base_uid: String,
        recurrence_ts: i64,
        sequence: i64,
        replacement: Option<Event>,
    },
    Skip,
}

fn parse_vevent(fields: &[(&str, &str, &str)]) -> ParsedVEvent {
    let field = |key| {
        fields
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, p, v)| (*p, *v))
    };
    let value = |key| field(key).map(|(_, value)| value);
    let cancelled = value("STATUS").is_some_and(|v| v.trim().eq_ignore_ascii_case("CANCELLED"));
    let sequence = value("SEQUENCE")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let rec_id = field("RECURRENCE-ID");
    if let Some((rec_params, rec_value)) = rec_id {
        let Some(base_uid) = value("UID")
            .map(str::trim)
            .filter(|u| !u.is_empty() && u.len() <= 1024)
        else {
            return ParsedVEvent::Skip;
        };
        let fallback_zone = field("DTSTART")
            .and_then(|(p, v)| parse_time(v, p, Zone::Local))
            .map_or(Zone::Local, |dt| dt.zone);
        let Some(recurrence_ts) =
            parse_time(rec_value, rec_params, fallback_zone).and_then(CalendarTime::timestamp)
        else {
            return ParsedVEvent::Skip;
        };
        let replacement = if cancelled {
            None
        } else {
            parse_event_body(fields, format!("{base_uid}#rec:{recurrence_ts}"), false)
        };
        return ParsedVEvent::Override {
            base_uid: base_uid.into(),
            recurrence_ts,
            sequence,
            replacement,
        };
    }
    if cancelled {
        return ParsedVEvent::Skip;
    }
    let Some(uid) = value("UID")
        .map(str::trim)
        .filter(|u| !u.is_empty() && u.len() <= 1024)
    else {
        return ParsedVEvent::Skip;
    };
    match parse_event_body(fields, uid.into(), true) {
        Some(event) => ParsedVEvent::Base(event),
        None => ParsedVEvent::Skip,
    }
}

fn parse_event_body(
    fields: &[(&str, &str, &str)],
    uid: String,
    include_rule: bool,
) -> Option<Event> {
    let field = |key| {
        fields
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, p, v)| (*p, *v))
    };
    let value = |key| field(key).map(|(_, value)| value);
    let (params, text) = field("DTSTART")?;
    let start = parse_time(text, params, Zone::Local)?;
    let end = field("DTEND")
        .and_then(|(p, v)| parse_time(v, p, start.zone))
        .or_else(|| {
            let secs = parse_duration_secs(value("DURATION")?)?;
            let delta = TimeDelta::try_seconds(secs)?;
            let all_day = start.all_day && secs % 86400 == 0;
            Some(CalendarTime {
                civil: start.civil.checked_add_signed(delta)?,
                zone: start.zone,
                all_day,
            })
        });
    let link = [
        "URL",
        "CONFERENCE",
        "X-GOOGLE-CONFERENCE",
        "LOCATION",
        "DESCRIPTION",
    ]
    .into_iter()
    .filter_map(value)
    .map(unescape)
    .find_map(|text| extract_meeting_url(&text));
    let title = unescape(value("SUMMARY")?)
        .chars()
        .take(160)
        .collect::<String>();
    if title.trim().is_empty() {
        return None;
    }
    let excluded = fields
        .iter()
        .filter(|(name, _, _)| name.eq_ignore_ascii_case("EXDATE"))
        .flat_map(|(_, params, values)| {
            values
                .split(',')
                .filter_map(|v| parse_time(v, params, start.zone))
        })
        .filter_map(CalendarTime::timestamp)
        .collect();
    Some(Event {
        uid,
        title,
        location: unescape(value("LOCATION").unwrap_or_default())
            .chars()
            .take(160)
            .collect(),
        link,
        start,
        end,
        excluded,
        rule: if include_rule {
            value("RRULE").and_then(|v| parse_rule(v, start))
        } else {
            None
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekly_dst_count_exdate_fold_and_uid_dedup() {
        let events = parse_ics(b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:one\r\nDTSTART;TZID=America/New_York:20260302T090000\r\nDTEND;TZID=America/New_York:20260302T093000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4\r\nEXDATE;TZID=America/New_York:20260304T090000\r\nSUMMARY:Planning\\, with\r\n  review\r\nDESCRIPTION:Meet https://meet.google.com/abc-defg-hij\r\nEND:VEVENT\r\nEND:VCALENDAR").unwrap();
        let day = |s| DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let values = upcoming(events.iter().chain(&events), day("2026-03-05T00:00:00Z"));
        assert_eq!(values.len(), 2);
        assert_eq!(values[0].start, day("2026-03-09T13:00:00Z"));
        assert_eq!(values[0].title, "Planning, with review");
        assert!(!values[0].can_join(values[0].start - 301));
        assert!(values[0].can_join(values[0].start - 300));
        assert!(!values[0].can_join(values[0].end));
    }

    #[test]
    fn daily_all_day_and_until() {
        let events = parse_ics(b"BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:one\nDTSTART;VALUE=DATE:20260302\nDTEND;VALUE=DATE:20260303\nRRULE:FREQ=DAILY;UNTIL=20260304\nEXDATE;VALUE=DATE:20260303\nSUMMARY:All day\nEND:VEVENT\nEND:VCALENDAR").unwrap();
        let values = upcoming(&events, local_timestamp("2026-03-01 00:00").unwrap());
        assert_eq!(values.len(), 2);
        assert!(values
            .iter()
            .all(|event| event.all_day && !event.can_join(event.start)));
    }

    #[test]
    fn meeting_host_checks_reject_lookalikes_credentials_and_downgrade() {
        for url in [
            "https://meet.google.com.evil.test/x",
            "https://meet.google.com@evil.test/x",
            "https://evil.test\\meet.google.com/x",
            "http://meet.google.com/x",
            "https://zoom.us/\nx",
        ] {
            assert!(meeting_url(url).is_none(), "{url}");
        }
        assert!(meeting_url("https://us02web.zoom.us/j/123?pwd=abc").is_some());
        assert!(meeting_url("https://teams.microsoft.com/l/meetup-join/123").is_some());
    }

    #[test]
    fn inline_composer_typing_tabbing_paste_and_validation() {
        let mut task = TodayComposer::open_task(None, String::new(), None);
        assert!(task.is_open() && task.is_task() && !task.is_editing());
        assert!(!task.has_unsaved_text());
        assert_eq!(task.active_field(), Some(0));
        assert!(task.push_char('H'));
        assert!(task.push_char('i'));
        assert!(task.pop_char());
        assert!(task.paste("ello\r\n!"));
        assert_eq!(task.field(0), Some("Hello !"));
        assert!(task.has_unsaved_text());
        assert!(!task.push_char('\n'));
        task.set_error(TodayComposerError::InvalidInput);
        assert!(task.has_error());
        assert_eq!(task.error(), Some(TodayComposerError::InvalidInput));
        // Task composer has 1 text input (title) + inline date/time picker.
        assert!(!task.step_field(false));
        assert_eq!(task.active_field(), Some(0));
        assert!(task.toggle_picker(TodayPickerTarget::TaskDue));
        assert!(!task.has_error());
        assert_eq!(task.error(), None);
        assert!(task.select_picker_day(2026, 12, 21));
        assert!(task.set_picker_time(9, 30));
        assert_eq!(task.field(1), Some("2026-12-21 09:30"));
        assert!(local_timestamp(task.field(1).unwrap()).is_some());

        let edit_task =
            TodayComposer::open_task(Some(7), "Old".into(), local_timestamp("2026-12-21 10:00"));
        assert!(edit_task.is_editing());
        assert_eq!(edit_task.field(1), Some("2026-12-21 10:00"));

        let mut event = TodayComposer::open_event("manual:42".into(), None);
        assert!(event.is_event() && !event.is_editing());
        assert!(!event.has_unsaved_text());
        assert_eq!(event.field_count(), 5);
        assert!(parse_local(event.field(1).unwrap()).is_some());
        assert!(parse_local(event.field(2).unwrap()).is_some());
        assert!(event.paste("Standup"));
        assert!(event.has_unsaved_text());
        // Event tabbing cycles text fields 0 -> 3 -> 4 -> 0.
        assert!(event.step_field(false));
        assert_eq!(event.active_field(), Some(3));
        assert!(event.step_field(false));
        assert_eq!(event.active_field(), Some(4));
        assert!(event.paste("https://meet.google.com/abc-defg-hij"));
        let created = Event::manual(
            "manual:42".into(),
            event.field(0).unwrap(),
            event.field(1).unwrap(),
            event.field(2).unwrap(),
            event.field(3).unwrap(),
            event.field(4).unwrap(),
        )
        .expect("valid manual event");
        assert_eq!(created.title, "Standup");
        let edit_event = TodayComposer::open_event("manual:42".into(), Some(&created));
        assert!(edit_event.is_editing());
        assert_eq!(edit_event.field(0), Some("Standup"));
        assert_eq!(
            edit_event.field(4),
            Some("https://meet.google.com/abc-defg-hij")
        );
    }

    #[test]
    fn ics_handles_trailing_blanks_lowercase_keywords_and_resets_nested_depth() {
        let raw = b"\r\n\r\nbegin:vcalendar\r\n\
begin:vevent\r\n\
UID:nested-1\r\n\
DTSTART:20260302T090000z\r\n\
DTEND:20260302T093000z\r\n\
SUMMARY:With alarm\r\n\
begin:valarm\r\n\
ACTION:DISPLAY\r\n\
DESCRIPTION:ignored\r\n\
end:valarm\r\n\
end:vevent\r\n\
BEGIN:VEVENT\r\n\
UID:nested-2\r\n\
DTSTART:20260302T100000Z\r\n\
DURATION:PT45M\r\n\
SUMMARY:After unclosed\r\n\
END:VEVENT\r\n\
end:vcalendar\r\n\r\n   \r\n";
        let events = parse_ics(raw).expect("valid ICS with blanks and lowercase");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].title, "With alarm");
        assert_eq!(events[1].title, "After unclosed");
        let occ = upcoming(
            &events,
            DateTime::parse_from_rfc3339("2026-03-02T08:00:00Z")
                .unwrap()
                .timestamp(),
        );
        assert_eq!(occ.len(), 2);
        assert_eq!(occ[1].end - occ[1].start, 45 * 60);
    }

    #[test]
    fn parse_time_supports_windows_and_vendor_prefixed_tzids() {
        let raw = b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:win-tz\r\n\
DTSTART;tzid=\"SE Asia Standard Time\":20260302T160000\r\n\
DURATION:PT1H\r\n\
SUMMARY:Bangkok sync\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:moz-tz\r\n\
DTSTART;TZID=/mozilla.org/20050126_1/America/New_York:20260302T090000\r\n\
DTEND;TZID=/mozilla.org/20050126_1/America/New_York:20260302T093000\r\n\
SUMMARY:NYC sync\r\n\
END:VEVENT\r\n\
END:VCALENDAR";
        let events = parse_ics(raw).expect("Windows and vendor TZIDs should parse");
        assert_eq!(events.len(), 2);
        let bkk = DateTime::parse_from_rfc3339("2026-03-02T09:00:00Z")
            .unwrap()
            .timestamp();
        let nyc = DateTime::parse_from_rfc3339("2026-03-02T14:00:00Z")
            .unwrap()
            .timestamp();
        let occ = upcoming(&events, bkk - 60);
        assert_eq!(occ[0].start, bkk);
        assert_eq!(occ[0].end, bkk + 3600);
        assert_eq!(occ[1].start, nyc);
        assert_eq!(occ[1].end, nyc + 1800);
    }

    #[test]
    fn recurrence_id_overrides_and_cancels_single_instance() {
        let raw = b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:series-1\r\n\
DTSTART:20260302T090000Z\r\n\
DURATION:PT30M\r\n\
RRULE:FREQ=DAILY;COUNT=4\r\n\
SUMMARY:Daily standup\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:series-1\r\n\
RECURRENCE-ID:20260303T090000Z\r\n\
DTSTART:20260303T110000Z\r\n\
DURATION:PT45M\r\n\
SUMMARY:Moved standup\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:series-1\r\n\
RECURRENCE-ID:20260304T090000Z\r\n\
STATUS:CANCELLED\r\n\
END:VEVENT\r\n\
END:VCALENDAR";
        let events = parse_ics(raw).expect("series with overrides");
        let ts = |s| DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let occ = upcoming(&events, ts("2026-03-01T00:00:00Z"));
        assert_eq!(occ.len(), 3);
        assert_eq!(occ[0].start, ts("2026-03-02T09:00:00Z"));
        assert_eq!(occ[0].title, "Daily standup");
        assert_eq!(occ[1].start, ts("2026-03-03T11:00:00Z"));
        assert_eq!(occ[1].end, ts("2026-03-03T11:45:00Z"));
        assert_eq!(occ[1].title, "Moved standup");
        assert_eq!(occ[2].start, ts("2026-03-05T09:00:00Z"));
        assert_eq!(occ[2].title, "Daily standup");
    }

    #[test]
    fn rrule_honors_wkst_and_lowercase_keys_and_duration_without_31d_clamp() {
        let raw = b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:wkst-su\r\n\
DTSTART:20260301T090000Z\r\n\
DURATION:PT1H\r\n\
RRULE:freq=weekly;interval=2;byday=su,mo;wkst=su;count=4\r\n\
SUMMARY:Biweekly\r\n\
END:VEVENT\r\n\
END:VCALENDAR";
        let events = parse_ics(raw).expect("valid wkst rule");
        let ts = |s| DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let occ = upcoming(&events, ts("2026-03-01T00:00:00Z"));
        assert_eq!(occ.len(), 2);
        assert_eq!(occ[0].start, ts("2026-03-01T09:00:00Z"));
        assert_eq!(occ[1].start, ts("2026-03-02T09:00:00Z"));
        let later = upcoming(&events, ts("2026-03-14T00:00:00Z"));
        assert_eq!(later.len(), 2);
        assert_eq!(later[0].start, ts("2026-03-15T09:00:00Z"));
        assert_eq!(later[1].start, ts("2026-03-16T09:00:00Z"));

        // Long-running active recurring event (>31 days duration) must still appear.
        let long = parse_ics(
            b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:long-dur\r\n\
DTSTART:20260101T000000Z\r\n\
DURATION:P60D\r\n\
RRULE:FREQ=WEEKLY;COUNT=2\r\n\
SUMMARY:Long sprint\r\n\
END:VEVENT\r\n\
END:VCALENDAR",
        )
        .unwrap();
        let active = upcoming(&long, ts("2026-02-15T00:00:00Z"));
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].start, ts("2026-01-01T00:00:00Z"));
    }

    #[test]
    fn meeting_url_handles_case_punctuation_and_attached_prefix() {
        assert_eq!(
            meeting_url("HTTPS://meet.google.com/abc-defg-hij.,;:'\"]"),
            Some("HTTPS://meet.google.com/abc-defg-hij")
        );
        assert_eq!(
            extract_meeting_url("Join:https://us02web.zoom.us/j/12345.").as_deref(),
            Some("https://us02web.zoom.us/j/12345")
        );
        let events = parse_ics(
            b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:prefixed-url\r\n\
DTSTART:20260302T090000Z\r\n\
DURATION:PT30M\r\n\
SUMMARY:Call\r\n\
DESCRIPTION:Join:HTTPS://meet.google.com/abc-defg-hij.\r\n\
END:VEVENT\r\n\
END:VCALENDAR",
        )
        .unwrap();
        assert_eq!(
            events[0].link.as_deref(),
            Some("HTTPS://meet.google.com/abc-defg-hij")
        );
    }

    #[test]
    fn upcoming_marked_only_marks_manual_events_editable() {
        let manual = vec![Event::manual(
            "manual:1".into(),
            "Mine",
            "2026-03-02 10:00",
            "2026-03-02 10:30",
            "",
            "",
        )
        .unwrap()];
        let other = parse_ics(
            b"BEGIN:VCALENDAR\r\n\
BEGIN:VEVENT\r\n\
UID:manual:spoofed\r\n\
DTSTART:20260302T110000Z\r\n\
DURATION:PT30M\r\n\
SUMMARY:External\r\n\
END:VEVENT\r\n\
END:VCALENDAR",
        )
        .unwrap();
        let occ = upcoming_marked(
            &manual,
            &other,
            DateTime::parse_from_rfc3339("2026-03-01T00:00:00Z")
                .unwrap()
                .timestamp(),
        );
        assert_eq!(occ.len(), 2);
        assert!(occ.iter().find(|o| o.uid == "manual:1").unwrap().editable);
        assert!(
            !occ.iter()
                .find(|o| o.uid == "manual:spoofed")
                .unwrap()
                .editable
        );
    }

    #[test]
    fn composer_caret_select_all_delete_and_paste_normalization() {
        let mut c = TodayComposer::open_task(None, "alpha beta".into(), None);
        assert_eq!(c.caret(), 10);
        assert!(!c.all_selected());

        c.move_home();
        assert_eq!(c.caret(), 0);
        assert!(c.push_char('X'));
        assert_eq!(c.field(0), Some("Xalpha beta"));
        assert_eq!(c.caret(), 1);
        c.delete_forward();
        assert_eq!(c.field(0), Some("Xlpha beta"));
        c.move_right();
        c.backspace();
        assert_eq!(c.field(0), Some("Xpha beta"));

        c.move_end();
        c.delete_word_back();
        assert_eq!(c.field(0), Some("Xpha "));
        c.delete_word_back();
        assert_eq!(c.field(0), Some(""));

        assert!(c.paste("hello\r\n\r\n\tworld"));
        assert_eq!(c.field(0), Some("hello world"));

        c.select_all();
        assert!(c.all_selected());
        // Control-only paste must not wipe selected text.
        assert!(!c.paste("\r\n\t"));
        assert_eq!(c.field(0), Some("hello world"));
        assert!(c.all_selected());

        assert!(c.paste("replaced"));
        assert_eq!(c.field(0), Some("replaced"));
        assert!(!c.all_selected());
        assert_eq!(c.caret(), 8);

        // Switching field resets caret to end and clears selection.
        c.select_all();
        assert!(c.set_active_field(1));
        assert!(!c.all_selected());
        assert_eq!(c.caret(), 0);

        // Unicode char boundary safety.
        assert!(c.set_active_field(0));
        c.select_all();
        assert!(c.paste("héllo"));
        c.move_left();
        c.move_left();
        c.move_left();
        c.move_left();
        assert_eq!(c.caret(), 1); // right before 'é' (2 bytes)
        c.delete_forward();
        assert_eq!(c.field(0), Some("hllo"));
        assert!(c.backspace());
        assert_eq!(c.field(0), Some("llo"));
        c.select_all();
        assert!(c.backspace());
        assert_eq!(c.field(0), Some(""));
    }

    #[test]
    fn inline_date_time_picker_updates_task_and_event_deterministically() {
        let mut task = TodayComposer::open_task(None, "Ship picker".into(), None);
        assert!(!task.is_picker_open());
        assert!(task.set_task_due_preset(1));
        assert!(!task.field(1).unwrap().is_empty());

        assert!(task.toggle_picker(TodayPickerTarget::TaskDue));
        assert!(task.is_picker_open());
        assert!(task.select_picker_day(2026, 12, 25));
        assert!(task.set_picker_time(18, 0));
        assert_eq!(task.field(1), Some("2026-12-25 18:00"));
        assert!(task.step_picker_minutes(15));
        assert_eq!(task.field(1), Some("2026-12-25 18:15"));
        assert!(task.step_picker_month(1));
        assert_eq!(task.picker().unwrap().view_year, 2027);
        assert_eq!(task.picker().unwrap().view_month, 1);
        assert!(task.clear_task_due());
        assert_eq!(task.field(1), Some(""));
        assert!(!task.is_picker_open());

        let base = Event::manual(
            "manual:9".into(),
            "Standup",
            "2026-12-21 10:00",
            "2026-12-21 10:30",
            "",
            "",
        )
        .unwrap();
        let mut ev = TodayComposer::open_event("manual:9".into(), Some(&base));
        assert!(ev.toggle_picker(TodayPickerTarget::EventStart));
        assert!(ev.select_picker_day(2027, 1, 10));
        assert_eq!(ev.field(1), Some("2027-01-10 10:00"));
        assert_eq!(ev.field(2), Some("2027-01-10 10:30"));
        assert!(ev.set_picker_time(14, 0));
        assert_eq!(ev.field(1), Some("2027-01-10 14:00"));
        assert_eq!(ev.field(2), Some("2027-01-10 14:30"));
        // Moving End before Start clamps to Start + 15m
        assert!(ev.toggle_picker(TodayPickerTarget::EventEnd));
        assert!(ev.set_picker_time(9, 0));
        assert_eq!(ev.field(2), Some("2027-01-10 14:15"));

        // December 2026 starts on Tuesday (offset 1 from Monday)
        let cells = calendar_cells(2026, 12);
        assert_eq!(cells[0], (2026, 11, 30, false));
        assert_eq!(cells[1], (2026, 12, 1, true));
        assert_eq!(cells[31], (2026, 12, 31, true));
    }
}

/// Quick time preset chips shown in the inline Date & Time picker.
pub const PICKER_TIME_PRESETS: [(u32, u32, &str); 4] = [
    (9, 0, "09:00"),
    (14, 0, "14:00"),
    (18, 0, "18:00"),
    (23, 59, "23:59"),
];

/// Returns 42 Monday-first calendar cells `(year, month, day, in_current_month)` for `year`/`month`.
pub fn calendar_cells(year: i32, month: u32) -> [(i32, u32, u32, bool); 42] {
    let first = NaiveDate::from_ymd_opt(year, month.clamp(1, 12), 1)
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let lead = first.weekday().num_days_from_monday() as i64;
    let start = first - TimeDelta::days(lead);
    std::array::from_fn(|i| {
        let d = start + TimeDelta::days(i as i64);
        (d.year(), d.month(), d.day(), d.month() == first.month())
    })
}

pub fn month_year_label(year: i32, month: u32, indonesian: bool) -> String {
    let names_en = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let names_id = [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ];
    let idx = month.clamp(1, 12) as usize - 1;
    let name = if indonesian {
        names_id[idx]
    } else {
        names_en[idx]
    };
    format!("{name} {year}")
}

pub fn weekday_headers(indonesian: bool) -> [&'static str; 7] {
    if indonesian {
        ["Sn", "Sl", "Rb", "Km", "Jm", "Sb", "Mg"]
    } else {
        ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
    }
}

pub fn chip_date_label(raw: &str, with_year: bool, indonesian: bool) -> String {
    let Some(dt) = NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M").ok() else {
        return if indonesian {
            "Pilih tgl ▾".into()
        } else {
            "Pick date ▾".into()
        };
    };
    let months_en = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let months_id = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    let days_en = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let days_id = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
    let mon = if indonesian {
        months_id[dt.month0() as usize]
    } else {
        months_en[dt.month0() as usize]
    };
    if with_year {
        format!("{} {} {}", dt.day(), mon, dt.year())
    } else {
        let wd = dt.weekday().num_days_from_monday() as usize;
        let day_name = if indonesian { days_id[wd] } else { days_en[wd] };
        format!("{day_name}, {} {mon}", dt.day())
    }
}

pub fn chip_time_label(raw: &str) -> String {
    NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M")
        .map(|dt| format!("{:02}:{:02}", dt.hour(), dt.minute()))
        .unwrap_or_else(|_| "14:00".into())
}

/// A compact activity can share one secondary slot if focus, music or battery is active.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompactToday {
    TimerAgenda,
    Join,
    Agenda,
    AgendaMusic,
    AgendaBattery,
    Due,
    Tasks,
    TasksMusic,
    Done,
}

impl CompactToday {
    pub fn width(self) -> f32 {
        match self {
            Self::TimerAgenda => 190.,
            Self::AgendaMusic => 208.,
            Self::AgendaBattery => 216.,
            Self::Join => 196.,
            Self::Agenda => 186.,
            Self::Due => 200.,
            Self::Tasks | Self::TasksMusic | Self::Done => 174.,
        }
    }
}
