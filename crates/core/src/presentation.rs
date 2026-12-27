// SPDX-License-Identifier: GPL-3.0-or-later
//! Live state: which item and slide are on the projector, and in which mode.

use crate::slides::SlideContent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayMode {
    #[default]
    Normal,
    /// Everything black.
    Black,
    /// Background only, text hidden.
    BackgroundOnly,
    /// Logo / welcome screen.
    Logo,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Presentation {
    /// Live schedule item, `None` before the first slide was shown.
    pub item: Option<usize>,
    pub slide: usize,
    pub mode: DisplayMode,
    /// Short message shown at the bottom ("Einblendung").
    pub overlay: Option<String>,
    /// The message scrolls through the picture instead of standing still.
    pub overlay_ticker: bool,
    /// Clock (and date) shown in a corner of the output.
    pub clock_overlay: bool,
}

/// Which part a jump key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKey {
    Verse(u32),
    Chorus,
    Bridge,
}

impl Presentation {
    pub fn go_to(&mut self, item: usize, slide: usize) {
        self.item = Some(item);
        self.slide = slide;
        if self.mode == DisplayMode::Logo {
            self.mode = DisplayMode::Normal;
        }
    }

    /// Next slide. `counts[i]` = number of slides of item `i`.
    /// Returns false when there is nothing further.
    pub fn next(&mut self, counts: &[usize], advance_items: bool) -> bool {
        let Some(item) = self.item else {
            return self
                .first_presentable(counts, 0)
                .map(|i| self.go_to(i, 0))
                .is_some();
        };
        if self.slide + 1 < counts.get(item).copied().unwrap_or(0) {
            self.go_to(item, self.slide + 1);
            return true;
        }
        if advance_items {
            return self.next_item(counts);
        }
        false
    }

    pub fn prev(&mut self, counts: &[usize], advance_items: bool) -> bool {
        let Some(item) = self.item else { return false };
        if self.slide > 0 {
            self.go_to(item, self.slide - 1);
            return true;
        }
        if advance_items
            && let Some(j) = (0..item)
                .rev()
                .find(|&j| counts.get(j).copied().unwrap_or(0) > 0)
        {
            self.go_to(j, counts[j] - 1);
            return true;
        }
        false
    }

    pub fn next_item(&mut self, counts: &[usize]) -> bool {
        let start = self.item.map_or(0, |i| i + 1);
        match self.first_presentable(counts, start) {
            Some(j) => {
                self.go_to(j, 0);
                true
            }
            None => false,
        }
    }

    pub fn prev_item(&mut self, counts: &[usize]) -> bool {
        let Some(item) = self.item else { return false };
        match (0..item)
            .rev()
            .find(|&j| counts.get(j).copied().unwrap_or(0) > 0)
        {
            Some(j) => {
                self.go_to(j, 0);
                true
            }
            None => false,
        }
    }

    fn first_presentable(&self, counts: &[usize], from: usize) -> Option<usize> {
        (from..counts.len()).find(|&j| counts[j] > 0)
    }

    /// SongBeamer-style number keys: key `1`–`9` = slide 1–9, key `0` = slide 10.
    /// Returns false if the item has no such slide.
    pub fn go_to_slide_key(&mut self, item: usize, key: u8, counts: &[usize]) -> bool {
        let index = if key == 0 { 9 } else { usize::from(key) - 1 };
        if index < counts.get(item).copied().unwrap_or(0) {
            self.go_to(item, index);
            true
        } else {
            false
        }
    }

    pub fn toggle(&mut self, mode: DisplayMode) {
        self.mode = if self.mode == mode {
            DisplayMode::Normal
        } else {
            mode
        };
    }

    /// Jump to a song part. Searches forward from the current slide (wrapping),
    /// so pressing "R" repeatedly finds the next chorus.
    pub fn jump_to_part(&mut self, slides: &[SlideContent], key: PartKey) -> bool {
        let Some(item) = self.item else { return false };
        let matches = |s: &SlideContent, idx: usize| -> bool {
            let label = s.part.to_lowercase();
            let first_of_part =
                idx == 0 || slides[idx - 1].part != s.part || slides[idx - 1].label == s.label;
            if !first_of_part {
                return false;
            }
            match key {
                PartKey::Chorus => label.starts_with("refrain") || label.starts_with("chorus"),
                PartKey::Bridge => label.starts_with("bridge") || label.starts_with("brücke"),
                PartKey::Verse(n) => {
                    let is_verse = ["strophe", "verse", "vers"]
                        .iter()
                        .any(|p| label.starts_with(p));
                    let num: String = label.chars().filter(|c| c.is_ascii_digit()).collect();
                    is_verse && num.parse::<u32>().ok() == Some(n)
                }
            }
        };
        let len = slides.len();
        let found = (1..=len)
            .map(|off| (self.slide + off) % len)
            .find(|&idx| matches(&slides[idx], idx));
        // Songs without labels: digit n = n-th part.
        let found = found.or_else(|| match key {
            PartKey::Verse(n) if slides.iter().all(|s| s.part.is_empty()) => {
                ((n as usize) <= len).then(|| n as usize - 1)
            }
            _ => None,
        });
        match found {
            Some(idx) => {
                self.go_to(item, idx);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slides::SlideKind;

    fn slide(part: &str, label: &str) -> SlideContent {
        SlideContent {
            label: label.into(),
            part: part.into(),
            kind: SlideKind::Text {
                primary: vec![],
                translation: vec![],
            },
            ..Default::default()
        }
    }

    #[test]
    fn navigates_across_items_and_skips_headers() {
        let counts = [2, 0, 1];
        let mut p = Presentation::default();
        assert!(p.next(&counts, true));
        assert_eq!((p.item, p.slide), (Some(0), 0));
        p.next(&counts, true);
        assert_eq!((p.item, p.slide), (Some(0), 1));
        p.next(&counts, true);
        assert_eq!((p.item, p.slide), (Some(2), 0));
        assert!(!p.next(&counts, true));
        p.prev(&counts, true);
        assert_eq!((p.item, p.slide), (Some(0), 1));
        assert!(!p.next(&counts, false));
    }

    #[test]
    fn number_keys_jump_to_slides() {
        let counts = [12, 3];
        let mut p = Presentation::default();
        assert!(p.go_to_slide_key(0, 1, &counts));
        assert_eq!((p.item, p.slide), (Some(0), 0));
        assert!(p.go_to_slide_key(0, 0, &counts));
        assert_eq!(p.slide, 9);
        assert!(p.go_to_slide_key(1, 3, &counts));
        assert_eq!((p.item, p.slide), (Some(1), 2));
        // Slide 4 does not exist in item 1: nothing changes.
        assert!(!p.go_to_slide_key(1, 4, &counts));
        assert_eq!((p.item, p.slide), (Some(1), 2));
        assert!(!p.go_to_slide_key(1, 0, &counts));
    }

    #[test]
    fn modes_toggle() {
        let mut p = Presentation::default();
        p.toggle(DisplayMode::Black);
        assert_eq!(p.mode, DisplayMode::Black);
        p.toggle(DisplayMode::Black);
        assert_eq!(p.mode, DisplayMode::Normal);
    }

    #[test]
    fn jumps_to_parts() {
        let slides = vec![
            slide("Strophe 1", "Strophe 1"),
            slide("Refrain", "Refrain"),
            slide("Strophe 2", "Strophe 2 (1/2)"),
            slide("Strophe 2", "Strophe 2 (2/2)"),
            slide("Refrain", "Refrain"),
        ];
        let mut p = Presentation::default();
        p.go_to(0, 0);
        assert!(p.jump_to_part(&slides, PartKey::Verse(2)));
        assert_eq!(p.slide, 2);
        assert!(p.jump_to_part(&slides, PartKey::Chorus));
        assert_eq!(p.slide, 4);
        assert!(p.jump_to_part(&slides, PartKey::Chorus));
        assert_eq!(p.slide, 1);
        assert!(!p.jump_to_part(&slides, PartKey::Bridge));
    }
}
