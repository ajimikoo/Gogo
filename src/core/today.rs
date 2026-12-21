//! Calendar data and bounded iCalendar recurrence expansion.

use chrono::{DateTime, Datelike, Days, Local, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum TodayTab {
    #[default]
    Agenda,
    Tasks,
}

pub const TODAY_EVENT_MAX_FIELDS: u8 = 5;
pub const TODAY_TASK_MAX_FIELDS: u8 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TodayComposer {
    #[default]
    None,
    Task {
        id: Option<u64>,
        title: String,
        due: String,
        active_field: u8,
        error: Option<bool>,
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
        error: Option<bool>,
    },
}

impl TodayComposer {
    pub fn open_task(id: Option<u64>, title: String, due: Option<i64>) -> Self {
        Self::Task {
            id,
            title,
            due: due
                .map(|ts| local_label(ts, "%Y-%m-%d %H:%M"))
                .unwrap_or_default(),
            active_field: 0,
            error: None,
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
        Self::Event {
            uid,
            editing,
            title,
            start,
            end,
            location,
            link,
            active_field: 0,
            error: None,
        }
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

    pub fn has_error(&self) -> bool {
        matches!(
            self,
            Self::Task {
                error: Some(true),
                ..
            } | Self::Event {
                error: Some(true),
                ..
            }
        )
    }

    pub fn set_error(&mut self, value: bool) {
        match self {
            Self::None => {}
            Self::Task { error, .. } | Self::Event { error, .. } => {
                *error = value.then_some(true);
            }
        }
    }

    pub fn set_active_field(&mut self, index: u8) -> bool {
        let count = self.field_count();
        if count == 0 {
            return false;
        }
        let next = index.min(count - 1);
        match self {
            Self::None => false,
            Self::Task { active_field, .. } | Self::Event { active_field, .. } => {
                if *active_field == next {
                    false
                } else {
                    *active_field = next;
                    true
                }
            }
        }
    }

    pub fn step_field(&mut self, reverse: bool) -> bool {
        let count = self.field_count();
        if count == 0 {
            return false;
        }
        let cur = self.active_field().unwrap_or(0);
        let next = if reverse {
            (cur + count - 1) % count
        } else {
            (cur + 1) % count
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

    fn active_text_mut(&mut self) -> Option<(&mut String, usize)> {
        let idx = self.active_field()?;
        let limit = self.field_limit(idx);
        let slot = match (self, idx) {
            (Self::Task { title, .. }, 0) => title,
            (Self::Task { due, .. }, 1) => due,
            (Self::Event { title, .. }, 0) => title,
            (Self::Event { start, .. }, 1) => start,
            (Self::Event { end, .. }, 2) => end,
            (Self::Event { location, .. }, 3) => location,
            (Self::Event { link, .. }, 4) => link,
            _ => return None,
        };
        Some((slot, limit))
    }

    pub fn push_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let Some((text, limit)) = self.active_text_mut() else {
            return false;
        };
        if text.chars().count() >= limit {
            return false;
        }
        text.push(ch);
        self.set_error(false);
        true
    }

    pub fn pop_char(&mut self) -> bool {
        let Some((text, _)) = self.active_text_mut() else {
            return false;
        };
        let changed = text.pop().is_some();
        if changed {
            self.set_error(false);
        }
        changed
    }

    pub fn paste(&mut self, raw: &str) -> bool {
        let Some((text, limit)) = self.active_text_mut() else {
            return false;
        };
        let mut remaining = limit.saturating_sub(text.chars().count());
        let mut changed = false;
        for ch in raw.chars() {
            if remaining == 0 {
                break;
            }
            if ch.is_control() {
                continue;
            }
            text.push(ch);
            remaining -= 1;
            changed = true;
        }
        if changed {
            self.set_error(false);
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

    fn occurrences(&self, now: i64, through: i64, out: &mut Vec<Occurrence>) {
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
                });
            }
        };
        let Some(rule) = &self.rule else {
            emit(first, 0);
            return;
        };
        let start_weekday = self.start.civil.weekday().num_days_from_monday();
        let first_candidate = (now
            .saturating_sub(first)
            .saturating_sub(duration.min(31 * 86400))
            / 86400
            - 2)
        .max(0) as u64;
        let last_candidate = ((through - first) / 86400 + 2).max(0) as u64;
        let interval = rule.interval.max(1) as u64;
        let weekdays: Vec<_> = (0..7)
            .filter(|d| {
                if rule.days.is_empty() {
                    *d == start_weekday
                } else {
                    rule.days.contains(d)
                }
            })
            .map(u64::from)
            .collect();
        let per_week = weekdays.len() as u64;
        let skipped_first = weekdays
            .iter()
            .filter(|&&d| d <= start_weekday as u64)
            .count() as u64;
        if rule.count != Some(0) && rule.until.is_none_or(|until| first <= until) {
            emit(first, 0);
        }
        for days in first_candidate.max(1)..=last_candidate {
            let ordinal = if rule.weekly {
                let day = days + start_weekday as u64;
                let week = day / 7;
                if !week.is_multiple_of(interval) || !weekdays.contains(&(day % 7)) {
                    continue;
                }
                let day_count = weekdays.iter().filter(|&&d| d <= day % 7).count() as u64;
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
            event.occurrences(now, now + 8 * 86400, &mut out);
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
    let rest = url.strip_prefix("https://")?;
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
    let (host, path) = https_parts(url)?;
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
    (allowed && path.starts_with('/') && path.len() > 1).then_some(url)
}

fn parse_time(value: &str, params: &str, fallback: Zone) -> Option<CalendarTime> {
    let all_day = value.len() == 8;
    let zone = if value.ends_with('Z') {
        Zone::Utc
    } else if let Some(name) = params.split(';').find_map(|p| p.strip_prefix("TZID=")) {
        let name = name.trim_matches('"');
        Zone::Named(
            name.parse()
                .or_else(|_| name.trim_start_matches('/').parse())
                .ok()?,
        )
    } else {
        fallback
    };
    let civil = if all_day {
        chrono::NaiveDate::parse_from_str(value, "%Y%m%d")
            .ok()?
            .and_hms_opt(0, 0, 0)?
    } else {
        NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?
    };
    Some(CalendarTime {
        civil,
        zone,
        all_day,
    })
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
    let get = |key| parts.iter().find(|(k, _)| *k == key).map(|(_, v)| *v);
    let weekly = match get("FREQ")? {
        "DAILY" => false,
        "WEEKLY" => true,
        _ => return None,
    };
    let days = get("BYDAY")
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(|day| {
            ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
                .iter()
                .position(|&d| d == day)
        })
        .map(|d| d as u32)
        .collect();
    let until = get("UNTIL")
        .and_then(|value| parse_time(value, "", start.zone))
        .and_then(|end| {
            end.timestamp()
                .map(|ts| if end.all_day { ts + 86399 } else { ts })
        });
    Some(Rule {
        weekly,
        days,
        until,
        interval: get("INTERVAL")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1)
            .max(1),
        count: get("COUNT").and_then(|v| v.parse().ok()),
    })
}

pub const MAX_ICS_BYTES: usize = 2 * 1024 * 1024;

pub fn parse_ics(bytes: &[u8]) -> Option<Vec<Event>> {
    if bytes.len() > MAX_ICS_BYTES {
        return None;
    }
    let raw = std::str::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}');
    let mut lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        if let Some(continuation) = line.strip_prefix([' ', '\t']) {
            lines.last_mut()?.push_str(continuation);
        } else {
            lines.push(line.into());
        }
    }
    if !lines.first()?.eq_ignore_ascii_case("BEGIN:VCALENDAR")
        || !lines.last()?.eq_ignore_ascii_case("END:VCALENDAR")
    {
        return None;
    }
    let mut events = Vec::new();
    let mut record = None;
    let mut other_component = 0u32;
    for line in &lines {
        match line.as_str() {
            "BEGIN:VEVENT" => record = Some(Vec::new()),
            "END:VEVENT" => {
                if let Some(event) = record.take().and_then(|fields| parse_event(&fields)) {
                    events.push(event);
                    if events.len() >= 4096 {
                        break;
                    }
                }
            }
            _ => {
                if let Some(fields) = &mut record {
                    if line.starts_with("BEGIN:") {
                        other_component += 1;
                    } else if line.starts_with("END:") {
                        other_component = other_component.saturating_sub(1);
                    } else if other_component == 0 {
                        if let Some((key, value)) = line.split_once(':') {
                            let (key, params) = key.split_once(';').unwrap_or((key, ""));
                            fields.push((key, params, value));
                        }
                    }
                }
            }
        }
    }
    Some(events)
}

fn parse_event(fields: &[(&str, &str, &str)]) -> Option<Event> {
    let field = |key| {
        fields
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, p, v)| (*p, *v))
    };
    let value = |key| field(key).map(|(_, value)| value);
    if value("STATUS").is_some_and(|v| v.eq_ignore_ascii_case("CANCELLED"))
        || field("RECURRENCE-ID").is_some()
    {
        return None;
    }
    let (params, text) = field("DTSTART")?;
    let start = parse_time(text, params, Zone::Local)?;
    let end = field("DTEND").and_then(|(p, v)| parse_time(v, p, start.zone));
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
    .find_map(|text| {
        text.split_whitespace().find_map(|part| {
            meeting_url(part.trim_matches(['<', '>', '"', '(', ')'])).map(str::to_owned)
        })
    });
    let title = unescape(value("SUMMARY")?)
        .chars()
        .take(160)
        .collect::<String>();
    let uid = value("UID")?.trim();
    if title.trim().is_empty() || uid.is_empty() || uid.len() > 1024 {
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
        uid: uid.into(),
        title,
        location: unescape(value("LOCATION").unwrap_or_default())
            .chars()
            .take(160)
            .collect(),
        link,
        start,
        end,
        excluded,
        rule: value("RRULE").and_then(|v| parse_rule(v, start)),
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
        assert_eq!(task.active_field(), Some(0));
        assert!(task.push_char('H'));
        assert!(task.push_char('i'));
        assert!(task.pop_char());
        assert!(task.paste("ello\r\n!"));
        assert_eq!(task.field(0), Some("Hello!"));
        assert!(!task.push_char('\n'));
        task.set_error(true);
        assert!(task.has_error());
        assert!(task.step_field(false));
        assert_eq!(task.active_field(), Some(1));
        assert!(task.paste("2026-12-21 09:30"));
        assert!(!task.has_error());
        assert!(local_timestamp(task.field(1).unwrap()).is_some());
        assert!(task.step_field(false));
        assert_eq!(task.active_field(), Some(0));
        assert!(task.step_field(true));
        assert_eq!(task.active_field(), Some(1));

        let edit_task =
            TodayComposer::open_task(Some(7), "Old".into(), local_timestamp("2026-12-21 10:00"));
        assert!(edit_task.is_editing());
        assert_eq!(edit_task.field(1), Some("2026-12-21 10:00"));

        let mut event = TodayComposer::open_event("manual:42".into(), None);
        assert!(event.is_event() && !event.is_editing());
        assert_eq!(event.field_count(), 5);
        assert!(parse_local(event.field(1).unwrap()).is_some());
        assert!(parse_local(event.field(2).unwrap()).is_some());
        assert!(event.paste("Standup"));
        assert!(event.set_active_field(4));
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
            Self::TimerAgenda | Self::AgendaMusic => 168.,
            Self::AgendaBattery => 174.,
            Self::Join => 150.,
            Self::Agenda | Self::Due => 142.,
            Self::Tasks => 122.,
            Self::TasksMusic => 148.,
            Self::Done => 130.,
        }
    }
}
