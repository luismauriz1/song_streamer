// SPDX-License-Identifier: GPL-3.0-or-later
//! Song data model.

use std::path::PathBuf;

/// Text encoding of a `.sng` file, kept so files are saved the way they were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SngEncoding {
    #[default]
    Utf8Bom,
    Utf8,
    Windows1252,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Song {
    pub path: Option<PathBuf>,
    /// All `#Key=Value` header lines in original order (keys without `#`).
    pub headers: Vec<(String, String)>,
    pub parts: Vec<SongPart>,
    pub encoding: SngEncoding,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongPart {
    /// Part name such as "Strophe 1" or "Refrain". Empty if the file gave none.
    pub label: String,
    pub slides: Vec<SongSlide>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongSlide {
    /// Raw lines including language markers (`#1 `, `#2 `, `#12 `) and formatting tags.
    pub lines: Vec<String>,
    /// Original separator line before this slide if it was not a plain `--` (e.g. `--A`).
    pub separator: Option<String>,
    /// Part name repeated at the top of this slide in the file (kept for lossless saving).
    pub repeated_label: Option<String>,
}

/// One slide split into languages, with formatting tags removed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayLines {
    pub primary: Vec<String>,
    pub translation: Vec<String>,
}

impl Song {
    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }

    pub fn set_header(&mut self, key: &str, value: &str) {
        if let Some(entry) = self
            .headers
            .iter_mut()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
        {
            entry.1 = value.to_string();
        } else {
            self.headers.push((key.to_string(), value.to_string()));
        }
    }

    pub fn remove_header(&mut self, key: &str) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
    }

    /// Header that is only stored when non-empty.
    pub fn set_optional_header(&mut self, key: &str, value: &str) {
        if value.trim().is_empty() {
            self.remove_header(key);
        } else {
            self.set_header(key, value.trim());
        }
    }

    pub fn title(&self) -> String {
        match self.header("Title") {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => self
                .path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Unbenannt".into()),
        }
    }

    pub fn author(&self) -> Option<&str> {
        self.header("Author").filter(|s| !s.trim().is_empty())
    }

    pub fn copyright(&self) -> Option<&str> {
        self.header("(c)").filter(|s| !s.trim().is_empty())
    }

    pub fn ccli(&self) -> Option<&str> {
        self.header("CCLI").filter(|s| !s.trim().is_empty())
    }

    pub fn lang_count(&self) -> usize {
        self.header("LangCount")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1usize)
            .max(1)
    }

    /// Verse order from the header. Empty means "file order".
    pub fn verse_order(&self) -> Vec<String> {
        self.header("VerseOrder")
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Named alternative orders, stored as `#Arrangement=Name:Vers 1,Refrain`.
    pub fn arrangements(&self) -> Vec<(String, Vec<String>)> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("Arrangement"))
            .filter_map(|(_, v)| parse_arrangement(v))
            .collect()
    }

    /// Replace all arrangements; `text` has one `Name: Vers 1, Refrain` per line.
    pub fn set_arrangements(&mut self, text: &str) {
        self.remove_header("Arrangement");
        for (name, order) in text.lines().filter_map(parse_arrangement) {
            self.headers
                .push(("Arrangement".into(), format!("{name}:{}", order.join(","))));
        }
    }

    /// Parts in presentation order. Unknown names in the verse order are skipped;
    /// without a verse order the parts are used in file order.
    pub fn ordered_parts(&self) -> Vec<&SongPart> {
        self.parts_for(None)
    }

    /// Parts in the order of the named arrangement (or the standard order).
    pub fn parts_for(&self, arrangement: Option<&str>) -> Vec<&SongPart> {
        let order = arrangement
            .and_then(|a| self.arrangements().into_iter().find(|(n, _)| n == a))
            .map_or_else(|| self.verse_order(), |(_, o)| o);
        if order.is_empty() {
            return self.parts.iter().collect();
        }
        let resolved: Vec<&SongPart> = order
            .iter()
            .filter_map(|name| {
                self.parts
                    .iter()
                    .find(|p| p.label.eq_ignore_ascii_case(name))
            })
            .collect();
        if resolved.is_empty() {
            self.parts.iter().collect()
        } else {
            resolved
        }
    }

    /// All visible text in one lowercase string, used by the search index.
    pub fn search_text(&self) -> String {
        let mut s = self.title().to_lowercase();
        if let Some(t2) = self.header("TitleLang2") {
            s.push(' ');
            s.push_str(&t2.to_lowercase());
        }
        for part in &self.parts {
            for slide in &part.slides {
                for line in &slide.lines {
                    s.push(' ');
                    let text = strip_tags(&line[language_prefix(line).0.len()..]);
                    s.push_str(&crate::chords::strip(&text).to_lowercase());
                }
            }
        }
        s
    }

    /// Title in the given language (1-based); falls back to the main title.
    pub fn title_in(&self, lang: u8) -> String {
        if lang >= 2
            && let Some(t) = self
                .header(&format!("TitleLang{lang}"))
                .filter(|t| !t.trim().is_empty())
        {
            return t.trim().to_string();
        }
        self.title()
    }

    /// Lines of a slide split into languages; `main_lang` (1-based) becomes the primary text.
    pub fn display_lines(&self, slide: &SongSlide, main_lang: u8) -> DisplayLines {
        split_languages(&slide.lines, self.lang_count(), main_lang)
    }

    /// Half tones the chords of this song are transposed by.
    pub fn transpose_steps(&self) -> i32 {
        self.header("Transpose")
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(0)
            .clamp(-11, 11)
    }

    /// Main-language lines with their (transposed) chords as `[G]text`;
    /// empty if the slide has no chords.
    pub fn chord_lines(&self, slide: &SongSlide, main_lang: u8) -> Vec<String> {
        use crate::chords;
        if !slide.lines.iter().any(|l| l.contains('[')) {
            return Vec::new();
        }
        let steps = self.transpose_steps();
        let flats = chords::song_key(self)
            .map(|k| chords::transpose(&k, steps, false))
            .is_some_and(|k| chords::key_uses_flats(&k));
        let lines = split_languages_with(&slide.lines, self.lang_count(), main_lang, |l| {
            chords::transpose_line(&strip_tags(l), steps, flats)
        })
        .primary;
        if lines.iter().any(|l| !chords::split_line(l).1.is_empty()) {
            lines
        } else {
            Vec::new()
        }
    }
}

fn parse_arrangement(line: &str) -> Option<(String, Vec<String>)> {
    let (name, order) = line.split_once(':')?;
    let order: Vec<String> = order
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    (!name.trim().is_empty() && !order.is_empty()).then(|| (name.trim().to_string(), order))
}

/// Language marker of a line: returns (prefix incl. trailing space, language digits).
/// SongBeamer writes `#1 text`, `#2 text` and `#12` (both languages); `##2 text` is accepted too.
pub(crate) fn language_prefix(line: &str) -> (&str, &str) {
    let hashes = if line.starts_with("##") {
        2
    } else if line.starts_with('#') {
        1
    } else {
        0
    };
    if hashes == 0 {
        return ("", "");
    }
    let rest = &line[hashes..];
    let digits_len = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 || digits_len > 3 {
        return ("", "");
    }
    let after = &rest[digits_len..];
    if !(after.is_empty() || after.starts_with(' ')) {
        return ("", "");
    }
    let end = hashes + digits_len + usize::from(after.starts_with(' '));
    (&line[..end], &rest[..digits_len])
}

/// Split slide lines into main text and translation.
/// `main_lang` (1-based) selects which language is the main text. Supports language markers
/// (`#1`/`#2`/`#12`) and, for files without markers, the older alternating-line layout.
pub fn split_languages(lines: &[String], lang_count: usize, main_lang: u8) -> DisplayLines {
    split_languages_with(lines, lang_count, main_lang, |l| {
        crate::chords::strip(&strip_tags(l))
    })
}

fn split_languages_with(
    lines: &[String],
    lang_count: usize,
    main_lang: u8,
    clean: impl Fn(&str) -> String,
) -> DisplayLines {
    let mut out = DisplayLines::default();
    let main = char::from(b'0' + main_lang.clamp(1, 9));
    let has_markers = lines.iter().any(|l| !language_prefix(l).0.is_empty());
    if has_markers {
        for line in lines {
            let (prefix, langs) = language_prefix(line);
            let langs = if langs.is_empty() { "1" } else { langs };
            let text = clean(&line[prefix.len()..]);
            if langs.contains(main) {
                out.primary.push(text.clone());
            }
            if langs.chars().any(|c| c != main) {
                out.translation.push(text);
            }
        }
    } else if lang_count >= 2 {
        let main_idx = (main_lang.max(1) as usize - 1) % lang_count;
        for (i, line) in lines.iter().enumerate() {
            if i % lang_count == main_idx {
                out.primary.push(clean(line));
            } else {
                out.translation.push(clean(line));
            }
        }
    } else {
        out.primary = lines.iter().map(|l| clean(l)).collect();
    }
    // Lines shared by both languages (e.g. empty `#12` spacer) should not leave stray gaps.
    trim_empty(&mut out.primary);
    trim_empty(&mut out.translation);
    out
}

fn trim_empty(v: &mut Vec<String>) {
    while v.last().is_some_and(|l| l.trim().is_empty()) {
        v.pop();
    }
    while v.first().is_some_and(|l| l.trim().is_empty()) {
        v.remove(0);
    }
}

/// Remove `<…>` formatting tags (e.g. `<b>`, `<color=red>`) for display.
pub fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('>') {
            Some(end)
                if end > 0
                    && end < 40
                    && !after[..end].contains('<')
                    && !after.starts_with(' ') =>
            {
                rest = &after[end + 1..];
            }
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tags() {
        assert_eq!(strip_tags("<b>Hallo</b> Welt"), "Hallo Welt");
        assert_eq!(strip_tags("a < b"), "a < b");
        assert_eq!(strip_tags("<color=#ff0000>rot</color>"), "rot");
    }

    #[test]
    fn splits_prefixed_translation() {
        let lines = vec!["Hallo".to_string(), "##2 Hello".to_string()];
        let d = split_languages(&lines, 2, 1);
        assert_eq!(d.primary, vec!["Hallo"]);
        assert_eq!(d.translation, vec!["Hello"]);
    }

    #[test]
    fn splits_alternating_translation() {
        let lines: Vec<String> = ["A", "a", "B", "b"].iter().map(|s| s.to_string()).collect();
        let d = split_languages(&lines, 2, 1);
        assert_eq!(d.primary, vec!["A", "B"]);
        assert_eq!(d.translation, vec!["a", "b"]);
        let d = split_languages(&lines, 2, 2);
        assert_eq!(d.primary, vec!["a", "b"]);
    }

    #[test]
    fn splits_songbeamer_markers_and_swaps_main_language() {
        let lines: Vec<String> = ["#1 Come", "#2 Komm", "#12", "#1 Go", "#2 Geh"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let d = split_languages(&lines, 2, 1);
        assert_eq!(d.primary, vec!["Come", "", "Go"]);
        assert_eq!(d.translation, vec!["Komm", "", "Geh"]);
        let d = split_languages(&lines, 2, 2);
        assert_eq!(d.primary, vec!["Komm", "", "Geh"]);
        assert_eq!(d.translation, vec!["Come", "", "Go"]);
        assert_eq!(language_prefix("#1x"), ("", ""));
        assert_eq!(language_prefix("#12"), ("#12", "12"));
    }

    #[test]
    fn verse_order_resolves_parts() {
        let mut song = Song::default();
        song.headers.push((
            "VerseOrder".into(),
            "Refrain, Strophe 1, Refrain, Gibtsnicht".into(),
        ));
        song.parts.push(SongPart {
            label: "Strophe 1".into(),
            slides: vec![],
        });
        song.parts.push(SongPart {
            label: "Refrain".into(),
            slides: vec![],
        });
        let labels: Vec<_> = song
            .ordered_parts()
            .iter()
            .map(|p| p.label.clone())
            .collect();
        assert_eq!(labels, vec!["Refrain", "Strophe 1", "Refrain"]);
    }
}
