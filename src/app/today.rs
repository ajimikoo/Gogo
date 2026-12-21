use super::*;
use crate::{
    core::today::{self, TodayTab},
    platform::today_store::{self, CalendarStore},
    ui::today_dialog::{self, Form, Intent},
};
use std::sync::mpsc::{self, Receiver, Sender};
use windows::core::PCWSTR;

const SYNC_INTERVAL_MS: u64 = 30 * 60 * 1000;

thread_local! {
    static INTENTS: RefCell<Vec<Intent>> = const { RefCell::new(Vec::new()) };
}

fn emit(intent: Intent) {
    INTENTS.with(|queue| queue.borrow_mut().push(intent));
    post(TODAY);
}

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
        }
    }

    fn save(&mut self, next: CalendarStore) -> bool {
        let ok = next.save();
        if ok {
            self.store = next;
        }
        self.status = Some(ok);
        ok
    }

    pub(super) fn project(&self, state: &mut AppState) {
        state.today_tab = self.store.tab;
        state.agenda_now = today::wall_now();
        state.agenda = today::upcoming(self.store.events(), state.agenda_now);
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
    pub(super) fn activate_today(&mut self, zone: HitZone) -> bool {
        let state = self.sm.state();
        if state.active_tab != PanelTab::Tasks || state.mode_grid_open {
            return false;
        }
        let id = state.config.language == Language::Id;
        let agenda = state.today_tab == TodayTab::Agenda;
        let form = match zone {
            HitZone::TodayAgenda | HitZone::TodayTasks => {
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
                    .agenda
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
                Form::Event(format!("manual:{n}"), None)
            }
            HitZone::TodayAdd | HitZone::TodayEmptyAdd => Form::Task(None, String::new(), None),
            HitZone::TodayEdit(index @ 0..=2) => {
                let Some(event) = state.agenda.get(index as usize) else {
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
                Form::Event(manual.uid.clone(), Some(manual.clone()))
            }
            HitZone::TodayEdit(index) => {
                let Some(task) = state.tasks.visible_ordered().nth(index as usize - 3) else {
                    return true;
                };
                Form::Task(Some(task.id), task.title.clone(), task.due)
            }
            _ => return false,
        };
        today_dialog::open(self.hwnd, form, id, emit);
        true
    }

    pub(super) fn today_message(&mut self) {
        for intent in INTENTS.with(|queue| std::mem::take(&mut *queue.borrow_mut())) {
            self.today_intent(intent);
        }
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
                            self.today.feedback = CalendarFeedback::Synced;
                        } else {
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
                        let count = events.len();
                        let mut next = self.today.store.clone();
                        let uids: std::collections::HashSet<_> =
                            events.iter().map(|event| event.uid.as_str()).collect();
                        next.imported
                            .retain(|event| !uids.contains(event.uid.as_str()));
                        next.imported.extend(events);
                        if self.today.save(next) {
                            self.today.feedback = CalendarFeedback::Imported(count);
                        } else {
                            self.today.feedback = CalendarFeedback::SaveFailed;
                        }
                    } else {
                        self.today.status = Some(false);
                        self.today.feedback = CalendarFeedback::ImportFailed;
                    }
                }
                _ => {}
            }
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    fn today_intent(&mut self, intent: Intent) {
        let mut next = self.today.store.clone();
        match intent {
            Intent::SaveTask(id, title, due) => {
                self.dispatch(TaskSave(id, title, due));
                return;
            }
            Intent::DeleteTask(id) => {
                self.dispatch(TaskDelete(id));
                return;
            }
            Intent::SaveEvent(event) => {
                next.manual.retain(|old| old.uid != event.uid);
                next.manual.push(event);
            }
            Intent::DeleteEvent(uid) => next.manual.retain(|old| old.uid != uid),
        }
        self.today.save(next);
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
        if self.today.store.auto_sync {
            self.start_calendar_sync();
        }
        self.sync_settings_window();
        self.refresh_today();
    }

    pub(super) fn refresh_today(&mut self) {
        let before = self.geometry();
        self.today.project(self.sm.state_mut());
        let after = self.geometry();
        if before.metrics.width != after.metrics.width {
            let s = self.sm.state();
            self.motion.retarget(
                &after.metrics,
                after.shape,
                after.visible,
                false,
                false,
                s.config.slow_motion,
                s.effective_reduced_motion(),
                now(),
            );
        }
        self.ui_content_dirty = true;
        self.dispatch(TickTimers);
        self.draw();
    }

    pub(super) fn today_deadline(&self, tick: u64) -> Option<u64> {
        let state = self.sm.state();
        let next_event = state.agenda.first();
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
        let countdown = next_event
            .filter(|event| {
                !event.all_day
                    && state.visual_state != VisualState::Hidden
                    && (event.start - wall <= 86400 || state.panel_open)
            })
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
        [boundary, countdown, future_horizon, due]
            .into_iter()
            .flatten()
            .min()
    }

    pub(super) fn calendar_sync_deadline(&self) -> Option<u64> {
        self.today.next_sync
    }
}
