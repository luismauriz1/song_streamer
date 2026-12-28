// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo and redo for the schedule.

use crate::schedule::{Schedule, ScheduleEntry};

const MAX_STEPS: usize = 100;
/// Changes that follow each other faster than this are one step (typing a note).
const MERGE_SECS: f64 = 1.0;

#[derive(Default)]
pub struct History {
    current: Schedule,
    undo: Vec<Schedule>,
    redo: Vec<Schedule>,
    last_change: Option<f64>,
}

impl History {
    /// Another schedule was opened: nothing to undo.
    pub fn reset(&mut self, schedule: &Schedule) {
        *self = History {
            current: schedule.clone(),
            ..Default::default()
        };
    }

    /// Call regularly; notices every change of the schedule.
    pub fn track(&mut self, schedule: &Schedule, now: f64) {
        if schedule.items == self.current.items {
            return;
        }
        let old = std::mem::replace(&mut self.current, schedule.clone());
        if self.last_change.is_none_or(|t| now - t > MERGE_SECS) {
            self.undo.push(old);
            if self.undo.len() > MAX_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_change = Some(now);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> Option<Schedule> {
        let target = self.undo.pop()?;
        self.redo
            .push(std::mem::replace(&mut self.current, target.clone()));
        self.last_change = None;
        Some(target)
    }

    pub fn redo(&mut self) -> Option<Schedule> {
        let target = self.redo.pop()?;
        self.undo
            .push(std::mem::replace(&mut self.current, target.clone()));
        self.last_change = None;
        Some(target)
    }
}

/// Where the entry at `index` is after the list was replaced, so that the live picture stays.
pub fn follow(old: &[ScheduleEntry], new: &[ScheduleEntry], index: usize) -> Option<usize> {
    let entry = old.get(index)?;
    let nearest = |same: &dyn Fn(&ScheduleEntry) -> bool| {
        (0..new.len())
            .filter(|&i| same(&new[i]))
            .min_by_key(|i| i.abs_diff(index))
    };
    nearest(&|e| e == entry).or_else(|| nearest(&|e| e.item == entry.item))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::ScheduleItem;

    fn plan(titles: &[&str]) -> Schedule {
        Schedule {
            version: 1,
            items: titles
                .iter()
                .map(|t| {
                    ScheduleItem::Header {
                        title: t.to_string(),
                    }
                    .into()
                })
                .collect(),
        }
    }

    #[test]
    fn undo_redo_and_merging() {
        let mut h = History::default();
        h.reset(&plan(&["a"]));
        h.track(&plan(&["a"]), 0.0);
        assert!(!h.can_undo());
        h.track(&plan(&["a", "b"]), 10.0);
        // Typing: two quick changes are one step.
        h.track(&plan(&["a", "bc"]), 10.3);
        h.track(&plan(&["bc"]), 20.0);
        assert_eq!(h.undo(), Some(plan(&["a", "bc"])));
        assert_eq!(h.undo(), Some(plan(&["a"])));
        assert_eq!(h.undo(), None);
        assert_eq!(h.redo(), Some(plan(&["a", "bc"])));
        // A new change after undo ends the redo list.
        h.track(&plan(&["x"]), 30.0);
        assert!(!h.can_redo());
        assert_eq!(h.undo(), Some(plan(&["a", "bc"])));
    }

    #[test]
    fn live_entry_is_followed() {
        let old = plan(&["a", "b", "c"]).items;
        assert_eq!(follow(&old, &plan(&["b", "c"]).items, 1), Some(0));
        assert_eq!(follow(&old, &plan(&["a", "c"]).items, 1), None);
        let mut noted = plan(&["x", "b"]).items;
        noted[1].note = "leise".into();
        assert_eq!(follow(&old, &noted, 1), Some(1));
    }
}
