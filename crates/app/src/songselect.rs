// SPDX-License-Identifier: GPL-3.0-or-later
//! Song import: SongBeamer `.sng` and SongSelect downloads (`.txt`, `.usr`),
//! from the file dialog, by drag & drop and automatically from the
//! Downloads folder.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use songstreamer_core::library::file_name_for_title;
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::{import, sng, songselect};

use crate::app::SongStreamerApp;

pub const SONGSELECT_URL: &str = "https://songselect.ccli.com";

/// File types the import accepts.
pub const IMPORT_EXTENSIONS: &[&str] = &[
    "sng", "txt", "usr", "cho", "chordpro", "chopro", "crd", "pro", "xml",
];

/// How often the Downloads folder is checked.
const POLL_EVERY: Duration = Duration::from_secs(2);

/// Watches the Downloads folder for new SongSelect files.
pub struct DownloadWatch {
    dir: Option<PathBuf>,
    /// Only files changed after this moment are imported, so old downloads
    /// are never picked up.
    since: SystemTime,
    seen: HashSet<PathBuf>,
    last_poll: Option<Instant>,
}

impl Default for DownloadWatch {
    fn default() -> Self {
        DownloadWatch {
            dir: std::env::var_os("SONGSTREAMER_DOWNLOAD_DIR")
                .map(PathBuf::from)
                .or_else(|| {
                    directories::UserDirs::new()
                        .and_then(|d| d.download_dir().map(Path::to_path_buf))
                }),
            since: SystemTime::now(),
            seen: HashSet::new(),
            last_poll: None,
        }
    }
}

impl DownloadWatch {
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// New, complete SongSelect files since the last call.
    fn poll(&mut self) -> Vec<PathBuf> {
        if self.last_poll.is_some_and(|t| t.elapsed() < POLL_EVERY) {
            return Vec::new();
        }
        self.last_poll = Some(Instant::now());
        let Some(dir) = &self.dir else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if self.seen.contains(&path) || !has_ext(&path, songselect::EXTENSIONS) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(modified) = meta.modified() else {
                continue;
            };
            if !meta.is_file() || modified < self.since {
                continue;
            }
            // Wait until the browser has finished writing the file.
            if modified.elapsed().unwrap_or_default() < Duration::from_secs(1) {
                continue;
            }
            self.seen.insert(path.clone());
            // Only real SongSelect files, never other text files.
            if meta.len() < 256 * 1024
                && let Ok(bytes) = std::fs::read(&path)
                && songselect::looks_like_songselect(&sng::decode(&bytes).0)
            {
                found.push(path);
            }
        }
        found.sort();
        found
    }
}

pub fn has_ext(path: &Path, exts: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Result of importing one file.
pub struct Imported {
    pub path: PathBuf,
    pub title: String,
    /// The song was already in the library (same CCLI number), nothing new saved.
    pub existing: bool,
}

impl SongStreamerApp {
    /// Import one `.sng`, `.txt` or `.usr` file into the songs folder.
    pub fn import_song_file(&mut self, file: &Path) -> Result<Imported, String> {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = self.settings.songs_dir();
        if has_ext(file, &["sng"]) {
            let target = dir.join(&name);
            if target != file {
                std::fs::copy(file, &target).map_err(|e| format!("{name}: {e}"))?;
            }
            let song = sng::load(&target).map_err(|e| e.to_string())?;
            let title = song.title_in(self.settings.main_language);
            self.library.upsert(song);
            return Ok(Imported {
                path: target,
                title,
                existing: false,
            });
        }

        let mut song = if has_ext(file, import::CHORDPRO_EXTENSIONS) {
            import::load_chordpro(file)
        } else if has_ext(file, &["xml"]) {
            import::load_openlyrics(file)
        } else {
            songselect::load(file)
        }
        .map_err(|e| format!("{name}: {e}"))?;
        // Same CCLI number already in the library: keep the existing song
        // (it may have been edited or translated).
        if let Some(ccli) = song.ccli()
            && let Some(entry) = self
                .library
                .entries
                .iter()
                .find(|e| e.song.ccli() == Some(ccli))
            && let Some(path) = entry.song.path.clone()
        {
            return Ok(Imported {
                title: entry.song.title_in(self.settings.main_language),
                path,
                existing: true,
            });
        }
        let file_name = file_name_for_title(&song.title());
        let stem = file_name.trim_end_matches(".sng").to_string();
        let mut target = dir.join(&file_name);
        let mut n = 2;
        while target.exists() {
            target = dir.join(format!("{stem} ({n}).sng"));
            n += 1;
        }
        sng::save(&song, &target).map_err(|e| e.to_string())?;
        song.path = Some(target.clone());
        let title = song.title_in(self.settings.main_language);
        self.library.upsert(song);
        Ok(Imported {
            path: target,
            title,
            existing: false,
        })
    }

    /// Import several files, optionally adding them to the schedule, and
    /// report the result in the status bar.
    pub fn import_song_files(&mut self, files: &[PathBuf], add_to_schedule: bool) {
        let mut new = Vec::new();
        let mut existing = Vec::new();
        let mut errors = Vec::new();
        for f in files {
            match self.import_song_file(f) {
                Ok(imp) => {
                    if add_to_schedule {
                        self.add_item(ScheduleItem::Song {
                            path: imp.path.clone(),
                            title: imp.title.clone(),
                        });
                    }
                    if imp.existing {
                        existing.push(imp.title);
                    } else {
                        new.push(imp.title);
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        self.rebuild_slides();
        let mut msg = Vec::new();
        match new.len() {
            0 => {}
            1 => msg.push(format!("Lied importiert: {}", new[0])),
            n => msg.push(format!("{n} Lieder importiert")),
        }
        if !existing.is_empty() {
            msg.push(format!("schon vorhanden: {}", existing.join(", ")));
        }
        if add_to_schedule && (!new.is_empty() || !existing.is_empty()) {
            msg.push("zum Ablauf hinzugefügt".into());
        }
        if !errors.is_empty() {
            msg.push(format!("Fehler: {}", errors.join("; ")));
        }
        if msg.is_empty() {
            msg.push("Nichts importiert".into());
        }
        self.status = msg.join(" · ");
    }

    /// Menu "Lieder importieren…".
    pub fn import_songs_dialog(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter(
                "Lieder (SongBeamer, SongSelect, ChordPro, OpenLyrics)",
                IMPORT_EXTENSIONS,
            )
            .pick_files()
        else {
            return;
        };
        self.import_song_files(&files, false);
    }

    pub fn open_songselect(&mut self, ctx: &egui::Context) {
        ctx.open_url(egui::OpenUrl::new_tab(SONGSELECT_URL));
        self.status = if self.settings.songselect_watch {
            "SongSelect geöffnet – dort „Herunterladen → Liedtext“ wählen, das Lied wird automatisch importiert.".into()
        } else {
            "SongSelect geöffnet – heruntergeladene Datei über Lieder → Importieren einlesen."
                .into()
        };
    }

    /// Called every frame: drag & drop and the Downloads folder.
    pub fn update_imports(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| p.is_absolute() && has_ext(p, IMPORT_EXTENSIONS))
                .collect()
        });
        if !dropped.is_empty() {
            // Dropped onto the window: the song is wanted right now.
            self.import_song_files(&dropped, true);
        }

        if self.settings.songselect_watch {
            let found = self.download_watch.poll();
            if !found.is_empty() {
                let add = self.settings.songselect_add_to_schedule;
                self.import_song_files(&found, add);
            }
            ctx.request_repaint_after(POLL_EVERY);
        }
    }
}
