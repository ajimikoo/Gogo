//! Pure deterministic Quick Tasks / Mini Checklist domain model.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub const MAX_TASKS: usize = 20;
pub const MAX_TASK_TITLE_CHARS: usize = 80;
pub const VISIBLE_TASK_ROWS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskItem {
    pub id: u64,
    pub title: String,
    pub done: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskListState {
    pub items: Vec<TaskItem>,
    pub next_id: u64,
    #[serde(skip)]
    pub draft: String,
    #[serde(skip)]
    pub input_focused: bool,
    #[serde(skip)]
    pub scroll_offset: usize,
}

impl Default for TaskListState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            draft: String::new(),
            input_focused: false,
            scroll_offset: 0,
        }
    }
}

fn sanitize_title(raw: &str) -> String {
    raw.chars()
        .filter(|ch| *ch != '\r' && *ch != '\n')
        .collect::<String>()
        .trim()
        .chars()
        .take(MAX_TASK_TITLE_CHARS)
        .collect()
}

fn sanitize_draft(raw: &str) -> String {
    raw.chars()
        .filter(|ch| *ch != '\r' && *ch != '\n')
        .take(MAX_TASK_TITLE_CHARS)
        .collect()
}

impl TaskListState {
    pub fn remaining_count(&self) -> usize {
        self.items.iter().filter(|item| !item.done).count()
    }

    pub fn completed_count(&self) -> usize {
        self.items.iter().filter(|item| item.done).count()
    }

    pub fn total_count(&self) -> usize {
        self.items.len()
    }

    pub fn all_done(&self) -> bool {
        !self.items.is_empty() && self.remaining_count() == 0
    }

    pub fn progress_ratio(&self) -> f32 {
        let total = self.items.len();
        if total == 0 {
            0.0
        } else {
            self.completed_count() as f32 / total as f32
        }
    }

    pub(crate) fn max_scroll_offset(&self) -> usize {
        self.items.len().saturating_sub(VISIBLE_TASK_ROWS)
    }

    fn clamp_scroll(&mut self) {
        let max = self.max_scroll_offset();
        if self.scroll_offset > max {
            self.scroll_offset = max;
        }
    }

    /// Trims whitespace, rejects empty titles or lists already at `MAX_TASKS`,
    /// truncates safely on char boundaries to `MAX_TASK_TITLE_CHARS`, and inserts
    /// the new task at index 0 so it is immediately visible at the top.
    pub fn add_task(&mut self, title: &str) -> bool {
        if self.items.len() >= MAX_TASKS {
            return false;
        }
        let clean = sanitize_title(title);
        if clean.is_empty() {
            return false;
        }
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        self.items.insert(
            0,
            TaskItem {
                id,
                title: clean,
                done: false,
                due: None,
            },
        );
        self.scroll_offset = 0;
        true
    }

    pub fn save_task(&mut self, id: Option<u64>, title: &str, due: Option<i64>) -> bool {
        if let Some(id) = id {
            let title = sanitize_title(title);
            let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
                return false;
            };
            if title.is_empty() {
                return false;
            }
            item.title = title;
            item.due = due;
        } else {
            if !self.add_task(title) {
                return false;
            }
            self.items[0].due = due;
        }
        true
    }

    pub fn visible_ordered(&self) -> impl Iterator<Item = &TaskItem> {
        let mut items: Vec<_> = self.items.iter().collect();
        // Keep the persisted order within the undated and completed groups.
        items.sort_by_key(|task| {
            (
                task.done,
                !task.done && task.due.is_none(),
                if task.done { None } else { task.due },
            )
        });
        items
            .into_iter()
            .skip(self.scroll_offset.min(self.max_scroll_offset()))
            .take(VISIBLE_TASK_ROWS)
    }

    pub fn toggle_task(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.done = !item.done;
            true
        } else {
            false
        }
    }

    pub fn delete_task(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        if self.items.len() != before {
            self.clamp_scroll();
            true
        } else {
            false
        }
    }

    pub fn clear_completed(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|item| !item.done);
        if self.items.len() != before {
            self.clamp_scroll();
            true
        } else {
            false
        }
    }

    pub fn commit_draft(&mut self) -> bool {
        let draft = self.draft.clone();
        if self.add_task(&draft) {
            self.draft.clear();
            true
        } else {
            false
        }
    }

    pub fn push_draft_char(&mut self, ch: char) -> bool {
        if ch.is_control() || self.draft.chars().count() >= MAX_TASK_TITLE_CHARS {
            return false;
        }
        self.draft.push(ch);
        true
    }

    pub fn pop_draft_char(&mut self) -> bool {
        self.draft.pop().is_some()
    }

    pub fn set_draft(&mut self, s: String) {
        self.draft = sanitize_draft(&s);
    }

    pub fn scroll_by(&mut self, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        let max = self.max_scroll_offset();
        let next = if delta > 0 {
            self.scroll_offset.saturating_add(delta as usize).min(max)
        } else {
            self.scroll_offset
                .saturating_sub(delta.unsigned_abs() as usize)
        };
        if next != self.scroll_offset {
            self.scroll_offset = next;
            true
        } else {
            false
        }
    }

    pub fn visible_slice(&self) -> &[TaskItem] {
        let start = self.scroll_offset.min(self.max_scroll_offset());
        let end = (start + VISIBLE_TASK_ROWS).min(self.items.len());
        &self.items[start..end]
    }

    pub fn replace_items(&mut self, items: Vec<TaskItem>) {
        let mut max_id = 0u64;
        let mut clean_items = Vec::with_capacity(items.len().min(MAX_TASKS));
        for mut item in items {
            if clean_items.len() >= MAX_TASKS {
                break;
            }
            let title = sanitize_title(&item.title);
            if title.is_empty() {
                continue;
            }
            max_id = max_id.max(item.id);
            item.title = title;
            clean_items.push(item);
        }
        let mut seen = HashSet::with_capacity(clean_items.len());
        let mut next_id = max_id;
        for item in &mut clean_items {
            if item.id == 0 || !seen.insert(item.id) {
                let fresh = loop {
                    next_id = next_id.checked_add(1).unwrap_or(1);
                    if next_id != 0 && seen.insert(next_id) {
                        break next_id;
                    }
                };
                item.id = fresh;
            }
            max_id = max_id.max(item.id);
        }
        self.items = clean_items;
        self.next_id = if max_id == u64::MAX {
            (1..=u64::MAX)
                .find(|candidate| !seen.contains(candidate))
                .unwrap_or(1)
        } else {
            max_id + 1
        };
        self.clamp_scroll();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_is_empty_and_next_id_is_one() {
        let state = TaskListState::default();
        assert!(state.items.is_empty());
        assert_eq!(state.next_id, 1);
        assert_eq!(state.remaining_count(), 0);
        assert_eq!(state.completed_count(), 0);
        assert_eq!(state.total_count(), 0);
        assert!(!state.all_done());
        assert_eq!(state.progress_ratio(), 0.0);
        assert!(state.visible_slice().is_empty());
    }

    #[test]
    fn add_task_inserts_at_front_trims_and_resets_scroll() {
        let mut state = TaskListState::default();
        assert!(!state.add_task("   \t\n  "));
        assert!(state.add_task("  First task  "));
        assert!(state.add_task("Second task"));
        assert_eq!(state.items.len(), 2);
        assert_eq!(state.items[0].id, 2);
        assert_eq!(state.items[0].title, "Second task");
        assert_eq!(state.items[1].id, 1);
        assert_eq!(state.items[1].title, "First task");
        assert_eq!(state.next_id, 3);
        assert_eq!(state.scroll_offset, 0);
    }

    #[test]
    fn add_task_truncates_unicode_on_char_boundary_and_enforces_cap() {
        let mut state = TaskListState::default();
        let long_unicode: String = "é".repeat(MAX_TASK_TITLE_CHARS + 15);
        assert!(state.add_task(&long_unicode));
        assert_eq!(state.items[0].title.chars().count(), MAX_TASK_TITLE_CHARS);

        for i in 1..MAX_TASKS {
            assert!(state.add_task(&format!("Task {i}")));
        }
        assert_eq!(state.total_count(), MAX_TASKS);
        assert!(!state.add_task("Overflow task"));
        assert_eq!(state.total_count(), MAX_TASKS);
    }

    #[test]
    fn toggle_delete_and_clear_completed_update_counts_and_progress() {
        let mut state = TaskListState::default();
        state.add_task("One");
        state.add_task("Two");
        state.add_task("Three");

        assert!(!state.toggle_task(999));
        assert!(state.toggle_task(1));
        assert_eq!(state.completed_count(), 1);
        assert_eq!(state.remaining_count(), 2);
        assert!(!state.all_done());
        assert!((state.progress_ratio() - (1.0 / 3.0)).abs() < 1e-4);

        assert!(state.toggle_task(2));
        assert!(state.toggle_task(3));
        assert!(state.all_done());
        assert!((state.progress_ratio() - 1.0).abs() < 1e-4);

        assert!(state.delete_task(2));
        assert!(!state.delete_task(2));
        assert_eq!(state.total_count(), 2);
        assert!(state.all_done());

        assert!(state.clear_completed());
        assert!(!state.clear_completed());
        assert_eq!(state.total_count(), 0);
        assert!(!state.all_done());
    }

    #[test]
    fn draft_editing_and_commit_behave_cleanly() {
        let mut state = TaskListState::default();
        assert!(!state.push_draft_char('\n'));
        assert!(!state.push_draft_char('\x07'));
        assert!(state.push_draft_char('H'));
        assert!(state.push_draft_char('i'));
        assert!(state.pop_draft_char());
        assert_eq!(state.draft, "H");

        state.set_draft("Buy\r\nmilk".into());
        assert_eq!(state.draft, "Buymilk");

        let too_long = "a".repeat(MAX_TASK_TITLE_CHARS + 10);
        state.set_draft(too_long);
        assert_eq!(state.draft.chars().count(), MAX_TASK_TITLE_CHARS);
        assert!(!state.push_draft_char('z'));

        state.set_draft("  Read book ".into());
        assert!(state.commit_draft());
        assert!(state.draft.is_empty());
        assert_eq!(state.items[0].title, "Read book");

        state.set_draft("   ".into());
        assert!(!state.commit_draft());
        assert_eq!(state.draft, "   ");
    }

    #[test]
    fn scroll_and_visible_slice_clamp_safely() {
        let mut state = TaskListState::default();
        for i in 1..=6 {
            state.add_task(&format!("T{i}"));
        }
        assert_eq!(state.visible_slice().len(), VISIBLE_TASK_ROWS);
        assert_eq!(state.visible_slice()[0].title, "T6");

        assert!(!state.scroll_by(-1));
        assert!(!state.scroll_by(0));
        assert!(state.scroll_by(1));
        assert_eq!(state.visible_slice()[0].title, "T5");
        assert!(state.scroll_by(10));
        assert_eq!(state.scroll_offset, 2);
        assert_eq!(state.visible_slice()[0].title, "T4");
        assert_eq!(state.visible_slice()[3].title, "T1");
        assert!(!state.scroll_by(1));

        // Adding a new task resets scroll to show the new item at the top.
        assert!(state.add_task("T7"));
        assert_eq!(state.scroll_offset, 0);
        assert_eq!(state.visible_slice()[0].title, "T7");

        // Deleting down clamps scroll offset cleanly.
        assert!(state.scroll_by(10));
        let max_before = state.scroll_offset;
        assert!(state.delete_task(1));
        assert!(state.scroll_offset < max_before);
    }

    #[test]
    fn replace_items_sanitizes_caps_and_advances_next_id() {
        let mut state = TaskListState {
            scroll_offset: 10,
            ..Default::default()
        };
        let mut items = vec![
            TaskItem {
                id: 5,
                title: "  Keep me  ".into(),
                done: false,
                due: None,
            },
            TaskItem {
                id: 99,
                title: "   ".into(),
                done: true,
                due: None,
            },
            TaskItem {
                id: 12,
                title: "Also keep".into(),
                done: true,
                due: None,
            },
        ];
        for i in 0..25 {
            items.push(TaskItem {
                id: 20 + i,
                title: format!("Extra {i}"),
                done: false,
                due: None,
            });
        }
        state.replace_items(items);
        assert_eq!(state.items.len(), MAX_TASKS);
        assert_eq!(state.items[0].title, "Keep me");
        assert_eq!(state.items[1].title, "Also keep");
        assert!(state.next_id > 37);
        assert!(state.scroll_offset <= MAX_TASKS - VISIBLE_TASK_ROWS);
    }

    #[test]
    fn replace_items_deduplicates_ids_and_replaces_zero_without_collisions() {
        let mut dup_state = TaskListState::default();
        dup_state.replace_items(vec![
            TaskItem {
                id: 5,
                title: "First".into(),
                done: false,
                due: None,
            },
            TaskItem {
                id: 5,
                title: "Second".into(),
                done: false,
                due: None,
            },
        ]);
        let dup_ids: HashSet<u64> = dup_state.items.iter().map(|t| t.id).collect();
        assert_eq!(dup_ids.len(), 2);
        assert!(!dup_ids.contains(&0));
        assert_eq!(
            dup_state.next_id,
            dup_ids.iter().copied().max().unwrap() + 1
        );

        let mut zero_state = TaskListState::default();
        zero_state.replace_items(vec![
            TaskItem {
                id: 0,
                title: "Zero".into(),
                done: false,
                due: None,
            },
            TaskItem {
                id: 1,
                title: "One".into(),
                done: false,
                due: None,
            },
        ]);
        let zero_ids: HashSet<u64> = zero_state.items.iter().map(|t| t.id).collect();
        assert_eq!(zero_ids.len(), 2);
        assert!(!zero_ids.contains(&0));
        assert_eq!(
            zero_state.next_id,
            zero_ids.iter().copied().max().unwrap() + 1
        );
    }

    #[test]
    fn replace_items_avoids_u64_max_id_collision() {
        let mut state = TaskListState::default();
        state.replace_items(vec![
            TaskItem {
                id: u64::MAX,
                title: "Max".into(),
                done: false,
                due: None,
            },
            TaskItem {
                id: 1,
                title: "One".into(),
                done: false,
                due: None,
            },
            TaskItem {
                id: 2,
                title: "Two".into(),
                done: false,
                due: None,
            },
        ]);
        assert_eq!(state.next_id, 3);
        assert!(state.add_task("Three"));
        let ids: HashSet<u64> = state.items.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.contains(&3));
        assert!(ids.contains(&u64::MAX));
    }
}
