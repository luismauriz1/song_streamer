// SPDX-License-Identifier: GPL-3.0-or-later
//! Song library: scans a folder for `.sng` files and offers full-text search.

use std::path::{Path, PathBuf};

use crate::sng;
use crate::song::Song;

pub struct LibraryEntry {
    pub song: Song,
    pub title_lower: String,
    pub text_lower: String,
}

#[derive(Default)]
pub struct Library {
    pub root: PathBuf,
    pub entries: Vec<LibraryEntry>,
    /// Files that could not be read, with the reason.
    pub errors: Vec<String>,
}

impl Library {
    pub fn scan(root: &Path) -> Library {
        let mut lib = Library {
            root: root.to_path_buf(),
            ..Default::default()
        };
        let mut files = Vec::new();
        collect_files(root, &mut files);
        for path in files {
            match sng::load(&path) {
                Ok(song) => lib.insert(song),
                Err(e) => lib.errors.push(e.to_string()),
            }
        }
        lib.sort();
        lib
    }

    fn sort(&mut self) {
        self.entries
            .sort_by(|a, b| a.title_lower.cmp(&b.title_lower));
    }

    fn insert(&mut self, song: Song) {
        self.entries.push(LibraryEntry {
            title_lower: song.title().to_lowercase(),
            text_lower: song.search_text(),
            song,
        });
    }

    /// Add or replace a song (matched by path) after editing.
    pub fn upsert(&mut self, song: Song) {
        if let Some(path) = &song.path {
            self.entries.retain(|e| e.song.path.as_ref() != Some(path));
        }
        self.insert(song);
        self.sort();
    }

    pub fn get_by_path(&self, path: &Path) -> Option<&Song> {
        self.entries
            .iter()
            .find(|e| e.song.path.as_deref() == Some(path))
            .map(|e| &e.song)
    }

    /// Find a song by file name only (used when importing schedules from other PCs).
    pub fn find_by_file_name(&self, file_name: &str) -> Option<&Song> {
        let wanted = file_name.to_lowercase();
        self.entries
            .iter()
            .find(|e| {
                e.song
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .is_some_and(|n| n.to_string_lossy().to_lowercase() == wanted)
            })
            .map(|e| &e.song)
    }

    /// Indices of matching entries. All words must occur; title hits come first.
    pub fn search(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        if words.is_empty() {
            return (0..self.entries.len()).collect();
        }
        let mut title_hits = Vec::new();
        let mut text_hits = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if words.iter().all(|w| e.title_lower.contains(w.as_str())) {
                title_hits.push(i);
            } else if words.iter().all(|w| e.text_lower.contains(w.as_str())) {
                text_hits.push(i);
            }
        }
        title_hits.extend(text_hits);
        title_hits
    }
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if is_hidden(&path) {
            continue;
        }
        if path.is_dir() {
            collect_files(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("sng"))
        {
            out.push(path);
        }
    }
}

/// Hidden files and macOS "._" resource-fork files (on FAT/exFAT drives) are skipped.
pub fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// A file name that is safe on all platforms, derived from a song title.
pub fn file_name_for_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.');
    if cleaned.is_empty() {
        "Neues Lied.sng".into()
    } else {
        format!("{cleaned}.sng")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib_with(songs: &[(&str, &str)]) -> Library {
        let mut lib = Library::default();
        for (title, text) in songs {
            lib.insert(sng::parse_str(&format!("#Title={title}\n---\n{text}\n")));
        }
        lib.sort();
        lib
    }

    #[test]
    fn search_prefers_title() {
        let lib = lib_with(&[("Anderes Lied", "Gnade über Gnade"), ("Gnade", "irgendwas")]);
        let hits = lib.search("gnade");
        assert_eq!(hits.len(), 2);
        assert_eq!(lib.entries[hits[0]].song.title(), "Gnade");
    }

    #[test]
    fn search_requires_all_words() {
        let lib = lib_with(&[("A", "Herr du bist gut"), ("B", "Herr")]);
        assert_eq!(lib.search("herr gut").len(), 1);
    }

    #[test]
    fn sanitises_file_names() {
        assert_eq!(file_name_for_title("A/B: C?"), "A_B_ C_.sng");
    }
}
