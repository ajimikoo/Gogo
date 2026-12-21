use super::*;
use crate::{
    core::today::{self, TodayComposer, TodayComposerError, TodayTab},
    platform::today_store::{self, CalendarStore},
    ui::today_dialog,
};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::PCWSTR;

const SYNC_INTERVAL_MS: u64 = 30 * 60 * 1000;
const MAX_IMPORTED_EVENTS: usize = 4096;

pub(super) struct Host {
    store: CalendarStore,
    send: Sender<JobResult>,
    receive: Receiver<JobResult>,
    subscription_generation: u64,
    import_generation: u64,
    syncing: bool,
    importing: bool,
    next_sync: Option<u64>,
    status: Option<bool>,
    feedback: CalendarFeedback,
    initialized: bool,
    previous_foreground: HWND,
    composer_focused: bool,
}

enum JobResult {
    Sync(u64, Option<Vec<today::Event>>),
    Import(u64, Option<Vec<today::Event>>),
}

impl Host {
    pub(super) fn new(enabled: bool) -> Self {
        let (send, receive) = mpsc::channel();
        Self {
            store: if enabled {
                CalendarStore::load()
            } else {
                CalendarStore::default()
            },
            send,
            receive,
            subscription_generation: 0,
            import_generation: 0,
            syncing: false,
            importing: false,
            next_sync: None,
            status: None,
            feedback: CalendarFeedback::None,
            initialized: enabled,
            previous_foreground: HWND::default(),
            composer_focused: false,
        }
    }

    fn save(&mut self, next: CalendarStore) -> bool {
        let ok = next.save();
        if ok {
            self.store = next;
        }
        ok
    }

    pub(super) fn project(&self, state: &mut AppState) {
        state.today_tab = self.store.tab;
        state.agenda_now = today::wall_now();
        let other: Vec<_> = self
            .store
            .subscribed
            .iter()
            .chain(&self.store.imported)
            .cloned()
            .collect();
        let agenda = today::upcoming_marked(&self.store.manual, &other, state.agenda_now);
        if state.agenda_scroll > 0 {
            if let Some(current) = state.visible_agenda().first() {
                if let Some(index) = agenda
                    .iter()
                    .position(|event| event.uid == current.uid && event.start == current.start)
                {
                    state.agenda_scroll = index;
                }
            }
        }
        state.agenda = agenda;
        state.agenda_scroll = state.agenda_scroll.min(state.agenda_max_scroll());
        state.calendar_syncing = self.syncing || self.importing;
        state.calendar_status = self.status;
        state.calendar_synced_at = self.store.synced_at;
    }

    pub(super) fn settings_state(&self) -> CalendarSettingsState {
        CalendarSettingsState {
            configured: self.store.has_subscription(),
            auto_sync: self.store.auto_sync,
            syncing: self.syncing,
            importing: self.importing,
            synced_at: self.store.synced_at,
            imported_count: self.store.imported.len(),
            feedback: self.feedback,
        }
    }
}

impl App {
    pub(super) fn scroll_today(&mut self, delta: i32) {
        let state = self.sm.state();
        if state.today_tab == TodayTab::Tasks {
            let tasks = &state.tasks;
            let next = tasks
                .scroll_offset
                .saturating_add_signed(delta as isize)
                .min(tasks.max_scroll_offset());
            if next != tasks.scroll_offset {
                self.invalidate_row_targets(|zone| {
                    matches!(zone, HitZone::TaskRow(_) | HitZone::TodayEdit(3..))
                });
                self.dispatch(TaskScrollDelta(delta));
            }
        } else {
            let offset = state
                .agenda_scroll
                .saturating_add_signed(delta as isize)
                .min(state.agenda_max_scroll());
            if offset != state.agenda_scroll {
                self.sm.state_mut().agenda_scroll = offset;
                self.invalidate_agenda_targets();
                self.redraw_today();
            }
        }
    }

    fn invalidate_agenda_targets(&mut self) {
        self.invalidate_row_targets(|zone| {
            matches!(zone, HitZone::TodayJoin | HitZone::TodayEdit(0..=2))
        });
    }

    pub(super) fn redraw_today(&mut self) {
        if self.sm.state().active_tab == PanelTab::Tasks && !self.sm.state().mode_grid_open {
            self.ui_content_dirty = true;
            self.draw();
        }
    }

    pub(super) fn focus_today_composer(&mut self) -> bool {
        if self.services.is_none() {
            return true;
        }
        unsafe {
            let previous = GetForegroundWindow();
            // The overlay remains WS_EX_NOACTIVATE; only inline input opts into focus.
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
                self.today.previous_foreground = previous;
            }
        }
        true
    }

    pub(super) fn restore_today_focus(&mut self) {
        self.today.composer_focused = false;
        let previous = std::mem::take(&mut self.today.previous_foreground);
        if self.services.is_none() || previous.0.is_null() {
            return;
        }
        unsafe {
            if GetForegroundWindow() == self.hwnd {
                let _ = SetFocus(None);
                if IsWindow(Some(previous)).as_bool() {
                    let _ = SetForegroundWindow(previous);
                }
            }
        }
    }

    pub(super) fn open_today_composer(&mut self, composer: TodayComposer) {
        self.pending_high_surrogate = None;
        self.sm.state_mut().today_composer = composer;
        self.focus = HitZone::Outside;
        self.today.composer_focused = self.focus_today_composer();
        self.refresh_today();
    }

    pub(super) fn close_today_composer(&mut self, restore_focus: bool) {
        if !self.sm.state().today_composer.is_open() {
            return;
        }
        self.pending_high_surrogate = None;
        self.today.composer_focused = false;
        self.sm.state_mut().today_composer = TodayComposer::None;
        self.focus = HitZone::Outside;
        if restore_focus {
            self.restore_today_focus();
        } else {
            self.today.previous_foreground = HWND::default();
        }
        self.refresh_today();
    }

    pub(super) fn today_composer_field_click(&mut self, index: u8) {
        if !self.sm.state().today_composer.is_open() {
            return;
        }
        self.pending_high_surrogate = None;
        let closed_picker = self.sm.state_mut().today_composer.close_picker();
        self.sm.state_mut().today_composer.set_active_field(index);
        self.focus = HitZone::Outside;
        self.today.composer_focused = self.focus_today_composer();
        if closed_picker {
            self.refresh_today();
        } else {
            self.redraw_today();
        }
    }

    pub(super) fn submit_today_composer(&mut self) -> bool {
        let composer = self.sm.state().today_composer.clone();
        match composer {
            TodayComposer::None => return false,
            TodayComposer::Task { id, title, due, .. } => {
                if id.is_none()
                    && self.sm.state().tasks.total_count() >= crate::core::tasks::MAX_TASKS
                {
                    self.sm
                        .state_mut()
                        .today_composer
                        .set_error(TodayComposerError::TaskLimitReached);
                    self.redraw_today();
                    return false;
                }
                let parsed = today::local_timestamp(&due);
                if title.trim().is_empty() || (!due.trim().is_empty() && parsed.is_none()) {
                    self.sm
                        .state_mut()
                        .today_composer
                        .set_error(TodayComposerError::InvalidInput);
                    self.redraw_today();
                    return false;
                }
                self.dispatch(TaskSave(id, title, parsed));
            }
            TodayComposer::Event {
                uid,
                title,
                start,
                end,
                location,
                link,
                ..
            } => {
                let Some(event) = today::Event::manual(uid, &title, &start, &end, &location, &link)
                else {
                    self.sm
                        .state_mut()
                        .today_composer
                        .set_error(TodayComposerError::InvalidInput);
                    self.redraw_today();
                    return false;
                };
                let mut next = self.today.store.clone();
                next.manual.retain(|old| old.uid != event.uid);
                next.manual.push(event);
                if self.today.initialized {
                    if !self.today.save(next) {
                        self.sm
                            .state_mut()
                            .today_composer
                            .set_error(TodayComposerError::SaveFailed);
                        self.redraw_today();
                        return false;
                    }
                } else {
                    self.today.store = next;
                }
            }
        }
        self.close_today_composer(true);
        true
    }

    pub(super) fn delete_today_composer(&mut self) -> bool {
        let composer = self.sm.state().today_composer.clone();
        match composer {
            TodayComposer::Task { id: Some(id), .. } => {
                self.dispatch(TaskDelete(id));
            }
            TodayComposer::Event {
                uid, editing: true, ..
            } => {
                let mut next = self.today.store.clone();
                next.manual.retain(|old| old.uid != uid);
                if self.today.initialized {
                    if !self.today.save(next) {
                        self.sm
                            .state_mut()
                            .today_composer
                            .set_error(TodayComposerError::SaveFailed);
                        self.redraw_today();
                        return false;
                    }
                } else {
                    self.today.store = next;
                }
            }
            _ => return false,
        }
        self.close_today_composer(true);
        true
    }

    pub(super) fn today_composer_key(&mut self, key: VIRTUAL_KEY) -> bool {
        if !self.sm.state().today_composer.is_open() {
            return false;
        }
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        match key {
            VK_ESCAPE => {
                if self.sm.state_mut().today_composer.close_picker() {
                    self.refresh_today();
                } else {
                    self.close_today_composer(true);
                }
            }
            VK_RETURN => {
                self.submit_today_composer();
            }
            VK_TAB => {
                self.pending_high_surrogate = None;
                self.sm.state_mut().today_composer.step_field(shift);
                self.redraw_today();
            }
            VK_A if ctrl && !alt => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.select_all() {
                    self.redraw_today();
                }
            }
            VK_BACK if ctrl && !alt => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.delete_word_back() {
                    self.redraw_today();
                }
            }
            VK_BACK => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.pop_char() {
                    self.redraw_today();
                }
            }
            VK_DELETE => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.delete_forward() {
                    self.redraw_today();
                }
            }
            VK_LEFT => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.move_left() {
                    self.redraw_today();
                }
            }
            VK_RIGHT => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.move_right() {
                    self.redraw_today();
                }
            }
            VK_HOME => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.move_home() {
                    self.redraw_today();
                }
            }
            VK_END => {
                self.pending_high_surrogate = None;
                if self.sm.state_mut().today_composer.move_end() {
                    self.redraw_today();
                }
            }
            VK_V if ctrl && !alt => {
                if let Some(text) = crate::platform::clipboard::paste_text(self.hwnd, 4096) {
                    if self.sm.state_mut().today_composer.paste(&text) {
                        self.redraw_today();
                    }
                }
            }
            _ => {}
        }
        true
    }

    pub(super) fn today_composer_char(&mut self, id: u32, code: usize) -> bool {
        if !self.sm.state().today_composer.is_open() {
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
        if let Some(ch) = character {
            if !ch.is_control() && self.sm.state_mut().today_composer.push_char(ch) {
                self.redraw_today();
            }
        }
        true
    }

    pub(super) fn activate_today(&mut self, zone: HitZone) -> bool {
        let state = self.sm.state();
        if state.active_tab != PanelTab::Tasks || state.mode_grid_open {
            return false;
        }
        let agenda = state.today_tab == TodayTab::Agenda;
        let composer = match zone {
            HitZone::TodayComposerField(index) => {
                self.today_composer_field_click(index);
                return true;
            }
            HitZone::TodayComposerSave => {
                self.submit_today_composer();
                return true;
            }
            HitZone::TodayComposerCancel => {
                self.close_today_composer(true);
                return true;
            }
            HitZone::TodayComposerDelete => {
                self.delete_today_composer();
                return true;
            }
            HitZone::TodayDueToday => {
                if self.sm.state_mut().today_composer.set_task_due_preset(0) {
                    self.refresh_today();
                }
                return true;
            }
            HitZone::TodayDueTomorrow => {
                if self.sm.state_mut().today_composer.set_task_due_preset(1) {
                    self.refresh_today();
                }
                return true;
            }
            HitZone::TodayDueClear => {
                if self.sm.state_mut().today_composer.clear_task_due() {
                    self.refresh_today();
                }
                return true;
            }
            HitZone::TodayPickerToggle(idx) => {
                let target = match idx {
                    0 | 1 => today::TodayPickerTarget::TaskDue,
                    2 | 3 => today::TodayPickerTarget::EventStart,
                    4 | 5 => today::TodayPickerTarget::EventEnd,
                    _ => return true,
                };
                if self.sm.state_mut().today_composer.toggle_picker(target) {
                    self.refresh_today();
                }
                return true;
            }
            HitZone::TodayCalPrevMonth => {
                if self.sm.state_mut().today_composer.step_picker_month(-1) {
                    self.redraw_today();
                }
                return true;
            }
            HitZone::TodayCalNextMonth => {
                if self.sm.state_mut().today_composer.step_picker_month(1) {
                    self.redraw_today();
                }
                return true;
            }
            HitZone::TodayCalDay(idx) => {
                if let Some(p) = self.sm.state().today_composer.picker() {
                    let cells = today::calendar_cells(p.view_year, p.view_month);
                    if let Some(&(y, m, d, _)) = cells.get(idx as usize) {
                        if self
                            .sm
                            .state_mut()
                            .today_composer
                            .select_picker_day(y, m, d)
                        {
                            self.redraw_today();
                        }
                    }
                }
                return true;
            }
            HitZone::TodayTimeStep(delta) => {
                if self
                    .sm
                    .state_mut()
                    .today_composer
                    .step_picker_minutes(i32::from(delta) * 15)
                {
                    self.redraw_today();
                }
                return true;
            }
            HitZone::TodayTimePreset(idx) => {
                if let Some(&(h, m, _)) = today::PICKER_TIME_PRESETS.get(idx as usize) {
                    if self.sm.state_mut().today_composer.set_picker_time(h, m) {
                        self.redraw_today();
                    }
                }
                return true;
            }
            HitZone::TodayAgenda | HitZone::TodayTasks => {
                self.task_wheel_accum = 0;
                let mut next = self.today.store.clone();
                next.tab = if zone == HitZone::TodayAgenda {
                    TodayTab::Agenda
                } else {
                    TodayTab::Tasks
                };
                if self.today.initialized {
                    let calendar_status = self.today.status;
                    self.today.save(next);
                    self.today.status = calendar_status;
                } else {
                    self.today.store = next;
                }
                self.focus = HitZone::Outside;
                self.refresh_today();
                return true;
            }
            HitZone::TodayRefresh => {
                if !self.today.store.has_subscription() {
                    self.open_settings_tab(SettingsTab::Today);
                    return true;
                }
                self.start_calendar_sync();
                self.sync_settings_window();
                self.refresh_today();
                return true;
            }
            HitZone::TodayCalendar => {
                self.open_settings_tab(SettingsTab::Today);
                return true;
            }
            HitZone::TodayJoin => {
                if let Some(event) = state
                    .visible_agenda()
                    .first()
                    .filter(|event| event.can_join(today::wall_now()))
                {
                    if let Some(url) = event.link.as_deref().and_then(today::meeting_url) {
                        let url: Vec<_> = url.encode_utf16().chain([0]).collect();
                        unsafe {
                            windows::Win32::UI::Shell::ShellExecuteW(
                                Some(self.hwnd),
                                w!("open"),
                                PCWSTR(url.as_ptr()),
                                PCWSTR::null(),
                                PCWSTR::null(),
                                SW_SHOWNORMAL,
                            );
                        }
                    }
                }
                return true;
            }
            HitZone::TodayAdd | HitZone::TodayEmptyAdd if agenda => {
                let n = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                TodayComposer::open_event(format!("manual:{n}"), None)
            }
            HitZone::TodayAdd | HitZone::TodayEmptyAdd => {
                TodayComposer::open_task(None, String::new(), None)
            }
            HitZone::TodayEdit(index @ 0..=2) => {
                let Some(event) = state
                    .visible_agenda()
                    .get(index as usize)
                    .filter(|event| event.editable)
                else {
                    return true;
                };
                let Some(manual) = self
                    .today
                    .store
                    .manual
                    .iter()
                    .find(|manual| manual.uid == event.uid)
                else {
                    return true;
                };
                TodayComposer::open_event(manual.uid.clone(), Some(manual))
            }
            HitZone::TodayEdit(index) => {
                let Some(task) = state.tasks.visible_ordered().nth(index as usize - 3) else {
                    return true;
                };
                TodayComposer::open_task(Some(task.id), task.title.clone(), task.due)
            }
            _ => return false,
        };
        self.open_today_composer(composer);
        true
    }

    pub(super) fn today_message(&mut self) {
        while let Ok(result) = self.today.receive.try_recv() {
            match result {
                JobResult::Sync(generation, events)
                    if generation == self.today.subscription_generation =>
                {
                    self.today.syncing = false;
                    if let Some(events) = events {
                        let mut next = self.today.store.clone();
                        next.subscribed = events;
                        next.synced_at = Some(today::wall_now());
                        if self.today.save(next) {
                            self.today.status = Some(true);
                            self.today.feedback = CalendarFeedback::Synced;
                        } else {
                            self.today.status = Some(false);
                            self.today.feedback = CalendarFeedback::SaveFailed;
                        }
                    } else {
                        self.today.status = Some(false);
                        self.today.feedback = CalendarFeedback::SyncFailed;
                    }
                    self.today.next_sync =
                        self.today.store.auto_sync.then(|| now() + SYNC_INTERVAL_MS);
                }
                JobResult::Import(generation, events)
                    if generation == self.today.import_generation =>
                {
                    self.today.importing = false;
                    if let Some(events) = events {
                        let wall = today::wall_now();
                        let count = events.len();
                        let mut next = self.today.store.clone();
                        let uids: std::collections::HashSet<_> =
                            events.iter().map(|event| event.uid.as_str()).collect();
                        next.imported.retain(|event| {
                            !uids.contains(event.uid.as_str()) && event.may_have_future(wall)
                        });
                        next.imported
                            .extend(events.into_iter().filter(|e| e.may_have_future(wall)));
                        if next.imported.len() > MAX_IMPORTED_EVENTS {
                            next.imported.truncate(MAX_IMPORTED_EVENTS);
                        }
                        if self.today.save(next) {
                            self.today.feedback = CalendarFeedback::Imported(count);
                        } else {
                            self.today.feedback = CalendarFeedback::SaveFailed;
                        }
                    } else {
                        self.today.feedback = CalendarFeedback::ImportFailed;
                    }
                }
                _ => {}
            }
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn set_calendar_url(&mut self, value: &str) {
        // Guard against accidental empty saves ever deleting an existing subscription.
        if value.trim().is_empty() {
            return;
        }
        let mut next = self.today.store.clone();
        if !next.set_subscription(value) {
            self.today.status = Some(false);
            self.today.feedback = CalendarFeedback::InvalidUrl;
        } else if self.today.save(next) {
            self.today.subscription_generation += 1;
            self.today.syncing = false;
            self.today.next_sync = None;
            self.today.feedback = CalendarFeedback::SavedLink;
            if self.today.store.auto_sync {
                self.start_calendar_sync();
            }
        } else {
            self.today.feedback = CalendarFeedback::SaveFailed;
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn remove_calendar_url(&mut self) {
        let mut next = self.today.store.clone();
        next.set_subscription("");
        if self.today.save(next) {
            self.today.subscription_generation += 1;
            self.today.syncing = false;
            self.today.next_sync = None;
            self.today.feedback = CalendarFeedback::RemovedLink;
        } else {
            self.today.feedback = CalendarFeedback::SaveFailed;
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn set_calendar_auto_sync(&mut self, auto: bool) {
        let mut next = self.today.store.clone();
        if auto && !next.has_subscription() {
            self.today.status = Some(false);
            self.today.feedback = CalendarFeedback::NeedLinkForAutoSync;
        } else {
            next.auto_sync = auto;
            if self.today.save(next) {
                self.today.next_sync = None;
                self.today.feedback = CalendarFeedback::None;
                if auto {
                    self.start_calendar_sync();
                }
            } else {
                self.today.feedback = CalendarFeedback::SaveFailed;
            }
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn import_calendar_from_dialog(&mut self) {
        if self.today.importing {
            return;
        }
        let owner = self
            .settings
            .as_ref()
            .map(SettingsHost::hwnd)
            .filter(|&hwnd| unsafe { IsWindowVisible(hwnd).as_bool() })
            .unwrap_or(self.hwnd);
        if let Some(path) = today_dialog::choose_ics(owner) {
            self.today.import_generation += 1;
            let generation = self.today.import_generation;
            let send = self.today.send.clone();
            self.today.importing = std::thread::Builder::new()
                .name("gogo-calendar-import".into())
                .spawn(move || {
                    let result = today_store::import(&path);
                    let _ = send.send(JobResult::Import(generation, result));
                    post(TODAY);
                })
                .is_ok();
            if !self.today.importing {
                self.today.status = Some(false);
                self.today.feedback = CalendarFeedback::ImportFailed;
            } else {
                self.today.feedback = CalendarFeedback::None;
            }
            self.sync_settings_window();
            self.refresh_today();
        }
    }

    pub(super) fn clear_imported_calendar_events(&mut self) {
        let mut next = self.today.store.clone();
        next.imported.clear();
        self.today.import_generation += 1;
        self.today.importing = false;
        if self.today.save(next) {
            self.today.feedback = CalendarFeedback::ClearedImported;
        } else {
            self.today.feedback = CalendarFeedback::SaveFailed;
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn start_calendar_sync(&mut self) {
        if self.today.syncing || !self.today.store.has_subscription() {
            return;
        }
        let store = self.today.store.clone();
        let send = self.today.send.clone();
        let generation = self.today.subscription_generation;
        self.today.next_sync = None;
        self.today.syncing = std::thread::Builder::new()
            .name("gogo-calendar-sync".into())
            .spawn(move || {
                let result = store.fetch();
                let _ = send.send(JobResult::Sync(generation, result));
                post(TODAY);
            })
            .is_ok();
        self.today.status = (!self.today.syncing).then_some(false);
        self.today.feedback = if self.today.syncing {
            CalendarFeedback::None
        } else {
            CalendarFeedback::SyncFailed
        };
        if !self.today.syncing && self.today.store.auto_sync {
            self.today.next_sync = Some(now() + SYNC_INTERVAL_MS);
        }
    }

    pub(super) fn resume_today(&mut self) {
        let s = self.sm.state();
        if s.tray_paused || s.session_locked || s.screen_off {
            return;
        }
        if self.today.store.auto_sync && self.today.store.has_subscription() {
            let interval_sec = (SYNC_INTERVAL_MS / 1000) as i64;
            let elapsed_sec = self
                .today
                .store
                .synced_at
                .map(|at| today::wall_now().saturating_sub(at));
            match elapsed_sec {
                Some(elapsed) if elapsed < interval_sec => {
                    let remain_ms = SYNC_INTERVAL_MS
                        .saturating_sub(elapsed.max(0) as u64 * 1000)
                        .max(1000);
                    self.today.next_sync = Some(now() + remain_ms);
                }
                _ => self.start_calendar_sync(),
            }
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn refresh_today(&mut self) {
        let state = self.sm.state();
        let previous = (state.visual_state == VisualState::Expanded
            && state.active_tab == PanelTab::Tasks
            && state.today_tab == TodayTab::Agenda
            && !state.mode_grid_open
            && !state.today_composer.is_open())
        .then(|| state.visible_agenda().to_vec());
        self.today.project(self.sm.state_mut());
        if previous
            .as_deref()
            .is_some_and(|events| events != self.sm.state().visible_agenda())
        {
            self.invalidate_agenda_targets();
        }
        self.ui_content_dirty = true;
        self.dispatch(TickTimers);
        if self.ui_content_dirty {
            self.draw();
        }
    }

    pub(super) fn today_deadline(&self, tick: u64) -> Option<u64> {
        let state = self.sm.state();
        if state.tray_paused || state.session_locked || state.screen_off {
            return None;
        }
        if state.visual_state == VisualState::Hidden {
            return None;
        }
        let compact = state.compact_today();
        let next_event = state.next_compact_event().or_else(|| state.agenda.first());
        let wall_ms = chrono::Utc::now().timestamp_millis();
        let wall = wall_ms.div_euclid(1000);
        let deadline =
            |at: i64| tick + at.saturating_mul(1000).saturating_sub(wall_ms).max(1) as u64;
        let boundary = state
            .agenda
            .iter()
            .filter_map(|event| {
                let join = (event.link.is_some() && !event.all_day)
                    .then_some(event.start - today::JOIN_WINDOW_SEC);
                [
                    Some(event.start),
                    Some(event.end),
                    Some(event.start - 86400),
                    join,
                ]
                .into_iter()
                .flatten()
                .filter(|&at| at > wall)
                .min()
                .map(deadline)
            })
            .min();
        let countdown_visible = (state.panel_open
            && state.active_tab == PanelTab::Tasks
            && !state.mode_grid_open
            && state.today_tab == TodayTab::Agenda)
            || matches!(
                compact,
                Some(
                    today::CompactToday::Join
                        | today::CompactToday::Agenda
                        | today::CompactToday::AgendaMusic
                        | today::CompactToday::AgendaBattery
                )
            );
        let countdown = next_event
            .filter(|event| countdown_visible && !event.all_day)
            .map(|event| {
                let at = if event.start > wall {
                    event.start
                } else {
                    event.end
                };
                let remaining = (at - wall).max(1);
                let unit = if remaining <= 3600 {
                    60
                } else if remaining <= 86400 {
                    3600
                } else {
                    86400
                };
                deadline(wall + (remaining - 1) % unit + 1)
            });
        let due_countdown = (compact == Some(today::CompactToday::Due))
            .then(|| {
                state
                    .tasks
                    .items
                    .iter()
                    .filter(|task| !task.done)
                    .filter_map(|task| task.due)
                    .filter(|&due| due > wall)
                    .min()
                    .map(|due| {
                        let remaining = (due - wall).max(1);
                        let unit = if remaining <= 3600 {
                            60
                        } else if remaining <= 86400 {
                            3600
                        } else {
                            86400
                        };
                        deadline(wall + (remaining - 1) % unit + 1)
                    })
            })
            .flatten();
        let due = state
            .tasks
            .items
            .iter()
            .filter(|task| !task.done)
            .filter_map(|task| task.due)
            .flat_map(|due| [due.saturating_sub(86400), due])
            .filter(|&at| at > wall)
            .min()
            .map(deadline);
        let future_horizon = (next_event.is_none()
            && self
                .today
                .store
                .events()
                .any(|event| event.may_have_future(wall)))
        .then(|| {
            // Re-expand distant recurring series at the next local date boundary.
            let local = chrono::Local::now();
            use chrono::{TimeZone, Timelike};
            let wait = local
                .date_naive()
                .succ_opt()
                .and_then(|date| date.and_hms_opt(0, 0, 0))
                .and_then(|date| chrono::Local.from_local_datetime(&date).earliest())
                .map_or(
                    i64::from(86400 - local.num_seconds_from_midnight()),
                    |date| date.timestamp() - wall,
                );
            deadline(wall + wait.max(1))
        });
        [boundary, countdown, due_countdown, future_horizon, due]
            .into_iter()
            .flatten()
            .min()
    }

    pub(super) fn calendar_sync_deadline(&self) -> Option<u64> {
        let s = self.sm.state();
        if s.tray_paused || s.session_locked || s.screen_off {
            return None;
        }
        self.today.next_sync
    }
}
