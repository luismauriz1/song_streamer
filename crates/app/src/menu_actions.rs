// SPDX-License-Identifier: GPL-3.0-or-later
//! What the menu commands do.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use egui::{Event, Key, Modifiers, ViewportCommand};
use songstreamer_core::bible::Bible;
use songstreamer_core::schedule::{AUDIO_EXTENSIONS, ScheduleItem, VIDEO_EXTENSIONS};
use songstreamer_core::{history, package};

use crate::app::SongStreamerApp;
use crate::menu::Action;
use crate::ui::dialogs::{BibleDialog, CameraDialog, SongEditor, TextDialog};
use crate::ui::panels::{file_title, pick_file};

const MANUAL_URL: &str = "https://github.com/luismauriz1/song_streamer/blob/main/docs/ANLEITUNG.md";

/// Result of packing or unpacking in the background (videos can be large).
pub enum PackageDone {
    Exported(PathBuf, Vec<PathBuf>),
    /// The unpacked schedule was saved here.
    Imported(PathBuf),
    Failed(String),
}

impl SongStreamerApp {
    pub fn run_menu_action(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::NewSong => self.editor = Some(SongEditor::new_song()),
            Action::NewPlan => {
                self.autosave_now();
                if self.schedule_dirty {
                    self.confirm_new = true;
                } else {
                    self.new_schedule();
                }
            }
            Action::OpenPlan => {
                if let Some(p) = self.pick_schedule() {
                    self.open_schedule(&p);
                }
            }
            Action::OpenRecent(p) => {
                if p.exists() {
                    self.open_schedule(&p);
                } else {
                    self.status = format!("Diesen Ablauf gibt es nicht mehr: {}", p.display());
                    self.settings.recent_schedules.retain(|r| *r != p);
                }
            }
            Action::ClearRecent => self.settings.recent_schedules.clear(),
            Action::SavePlan => self.save_schedule(None),
            Action::SavePlanAs => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("SongStreamer-Ablauf", &["ssplan"])
                    .set_directory(self.settings.plans_dir())
                    .set_file_name("Gottesdienst.ssplan")
                    .save_file()
                {
                    self.save_schedule(Some(p));
                }
            }
            Action::AppendPlan => self.append_schedule(),
            Action::ImportCol => {
                if let Some(p) = pick_file("SongBeamer-Ablauf", &["col"]) {
                    self.open_schedule(&p);
                }
            }
            Action::ImportPackage => self.import_package(ctx),
            Action::ExportPackage => self.export_package(ctx),
            Action::ChurchTools => self.churchtools.open = true,
            Action::ImportSongs => self.import_songs_dialog(),
            Action::ImportBibles => self.import_bibles(),
            Action::OpenSongSelect => self.open_songselect(ctx),
            Action::ToggleSongSelectWatch => {
                self.settings.songselect_watch = !self.settings.songselect_watch;
            }
            Action::ToggleSongSelectAdd => {
                self.settings.songselect_add_to_schedule =
                    !self.settings.songselect_add_to_schedule;
            }
            Action::RescanSongs => self.rescan(),
            Action::UsageReport => {
                use chrono::Datelike;
                let now = chrono::Local::now();
                // Default: the quarter that just ended.
                let q = (now.month0() / 3) as u8;
                self.report = Some(if q == 0 {
                    (now.year() - 1, 4)
                } else {
                    (now.year(), q)
                });
            }
            Action::PdfPlan => {
                let (name, pdf) = self.schedule_pdf();
                self.save_pdf(&name, &pdf);
            }
            Action::PdfSongs { chords } => {
                if let Some(pdf) = self.songs_pdf(chords) {
                    self.save_pdf("Liedblätter.pdf", &pdf);
                }
            }
            Action::PrintPlan => {
                let (_, pdf) = self.schedule_pdf();
                self.print_pdf("Ablaufplan", &pdf);
            }
            Action::PrintSongs { chords } => {
                if let Some(pdf) = self.songs_pdf(chords) {
                    self.print_pdf("Liedblätter", &pdf);
                }
            }
            Action::Quit => {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, ViewportCommand::Close);
            }

            Action::Undo | Action::Redo => self.undo_redo(ctx, action == Action::Redo),
            Action::Cut => ctx.send_viewport_cmd(ViewportCommand::RequestCut),
            Action::Copy => ctx.send_viewport_cmd(ViewportCommand::RequestCopy),
            Action::Paste => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Action::EditItem => {
                if let Some(i) = self.selected {
                    self.edit_item(i);
                }
            }
            Action::DuplicateItem => {
                if let Some(entry) = self.selected.and_then(|i| self.schedule.items.get(i)) {
                    self.add_item(entry.clone());
                }
            }
            Action::MoveUp => {
                if let Some(i) = self.selected.filter(|i| *i > 0) {
                    self.move_item(i, i - 1);
                }
            }
            Action::MoveDown => {
                if let Some(i) = self.selected {
                    self.move_item(i, i + 1);
                }
            }
            Action::RemoveItem => {
                if let Some(i) = self.selected {
                    self.remove_item(i);
                }
            }

            Action::FindSong => self.focus_search = true,
            Action::InsertBible => {
                self.bible_dialog = Some(BibleDialog::new(self.settings.bible.clone()));
            }
            Action::InsertText => self.text_dialog = Some(TextDialog::new(false)),
            Action::InsertHeader => self.text_dialog = Some(TextDialog::new(true)),
            Action::InsertImage => self.pick_image(),
            Action::InsertSlideshow => {
                if let Some(paths) = self.pick_image_paths() {
                    let title = format!("Diashow ({} Bilder)", paths.len());
                    self.add_item(ScheduleItem::Slideshow {
                        paths,
                        title,
                        seconds: 0,
                    });
                }
            }
            Action::InsertVideo => {
                if let Some(path) = pick_file("Videos", VIDEO_EXTENSIONS) {
                    let title = file_title(&path);
                    self.add_item(ScheduleItem::Video {
                        path,
                        title,
                        looped: false,
                        muted: false,
                        auto_next: false,
                    });
                }
            }
            Action::InsertMusic => {
                if let Some(path) = pick_file("Musik", AUDIO_EXTENSIONS) {
                    let title = file_title(&path);
                    self.add_item(ScheduleItem::Audio {
                        path,
                        title,
                        looped: false,
                    });
                }
            }
            Action::InsertDocument => {
                if let Some(path) = self.pick_document_path() {
                    let title = file_title(&path);
                    self.add_item(ScheduleItem::Document { path, title });
                }
            }
            Action::InsertCamera => {
                self.camera_dialog = Some(CameraDialog::new(&mut self.cameras));
            }
            Action::InsertWeb => self.web_dialog = Some(Default::default()),
            Action::InsertCountdown => self.countdown_dialog = Some(Default::default()),
            Action::InsertDesign => {
                self.designer = Some(crate::ui::designer::Designer::new());
            }
            Action::InsertClock => self.add_item(ScheduleItem::Clock {
                title: "Uhr".into(),
            }),

            Action::Show(command) => self.apply_remote(command),
            Action::ToggleStage => {
                self.stage.open = !self.stage.open;
                self.stage.fullscreen = false;
            }

            Action::ToggleOutput(i) => {
                if let Some(rt) = self.outputs.get(i) {
                    let open = !rt.open;
                    self.set_output_open(i, open);
                }
            }
            Action::AllOutputs(on) => self.set_all_outputs(on),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::OutputSettings => {
                self.monitors = crate::monitors::list();
                self.settings_open = true;
                self.settings_tab_outputs = true;
            }

            Action::Settings => self.settings_open = true,
            Action::Manual => ctx.open_url(egui::OpenUrl::new_tab(MANUAL_URL)),
            Action::Keys => self.help_open = true,
            Action::CheckUpdates => {
                self.about.open = true;
                self.check_for_updates(ctx);
            }
            Action::About => self.about.open = true,
        }
    }

    fn undo_redo(&mut self, ctx: &egui::Context, redo: bool) {
        if ctx.egui_wants_keyboard_input() {
            // The menu bar took the key away from the text field: hand it on.
            let modifiers = Modifiers {
                shift: redo,
                mac_cmd: cfg!(target_os = "macos"),
                ctrl: !cfg!(target_os = "macos"),
                command: true,
                alt: false,
            };
            ctx.input_mut(|i| {
                i.events.push(Event::Key {
                    key: Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            });
            return;
        }
        if self.editing() {
            return;
        }
        let step = if redo {
            self.history.redo()
        } else {
            self.history.undo()
        };
        let Some(new) = step else { return };
        let old = std::mem::replace(&mut self.schedule, new);
        // The live picture stays as long as its item still exists.
        let follow = |i| history::follow(&old.items, &self.schedule.items, i);
        self.presentation.item = self.presentation.item.and_then(follow);
        self.selected = self.selected.and_then(follow);
        self.schedule_dirty = true;
        self.rebuild_slides();
        self.status = if redo {
            "Änderung am Ablauf wiederholt"
        } else {
            "Änderung am Ablauf rückgängig gemacht"
        }
        .into();
    }

    fn pick_schedule(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Ablaufplan", &["ssplan", "col"])
            .set_directory(self.settings.plans_dir())
            .pick_file()
    }

    /// Add the items of another schedule at the end.
    fn append_schedule(&mut self) {
        let Some(path) = self.pick_schedule() else {
            return;
        };
        match self.read_schedule(&path) {
            Ok(other) => {
                self.status = format!("{} Elemente angehängt", other.items.len());
                self.schedule.items.extend(other.items);
                self.schedule_dirty = true;
                self.rebuild_slides();
            }
            Err(e) => self.status = format!("Ablaufplan konnte nicht geladen werden: {e}"),
        }
    }

    fn import_bibles(&mut self) {
        let Some(files) = rfd::FileDialog::new()
            .add_filter("Bibel (Zefania XML)", &["xml"])
            .pick_files()
        else {
            return;
        };
        let dir = self.settings.bibles_dir();
        let (mut added, mut problems) = (0, Vec::new());
        for file in &files {
            let name = file.file_name().unwrap_or_default();
            let target = dir.join(name);
            let result = if target.exists() {
                Err("schon vorhanden".to_string())
            } else {
                Bible::load(file)
                    .map_err(|e| e.to_string())
                    .and_then(|_| std::fs::copy(file, &target).map_err(|e| e.to_string()))
            };
            match result {
                Ok(_) => added += 1,
                Err(e) => problems.push(format!("{}: {e}", name.to_string_lossy())),
            }
        }
        if added > 0 {
            self.rescan();
            if self.settings.bible.is_none() {
                self.settings.bible = self.bible_list.first().map(|(p, _)| p.clone());
            }
        }
        self.status = match added {
            1 => "1 Bibel importiert".to_string(),
            n => format!("{n} Bibeln importiert"),
        };
        if !problems.is_empty() {
            self.status += &format!(" · {}", problems.join("; "));
        }
    }

    fn export_package(&mut self, ctx: &egui::Context) {
        let name = self
            .schedule_path
            .as_deref()
            .map_or("Ablauf".into(), file_title);
        let Some(target) = rfd::FileDialog::new()
            .add_filter("SongStreamer-Paket", &[package::EXTENSION])
            .set_file_name(format!("{name}.{}", package::EXTENSION))
            .save_file()
        else {
            return;
        };
        let schedule = self.schedule.clone();
        self.status = "Paket wird geschrieben …".into();
        self.package_job = Some(in_background(ctx, move || {
            package::export(&schedule, &target)
                .map(|missing| PackageDone::Exported(target, missing))
                .map_err(|e| e.to_string())
        }));
    }

    fn import_package(&mut self, ctx: &egui::Context) {
        let Some(file) = pick_file("SongStreamer-Paket", &[package::EXTENSION]) else {
            return;
        };
        self.open_package(ctx, file);
    }

    pub fn open_package(&mut self, ctx: &egui::Context, file: PathBuf) {
        let songs = self.settings.songs_dir();
        let plans = self.settings.plans_dir();
        let media = self.settings.data_dir.join("Medien");
        self.status = "Paket wird eingelesen …".into();
        self.package_job = Some(in_background(ctx, move || {
            unpack(&file, &songs, &plans, &media).map(PackageDone::Imported)
        }));
    }

    /// Finish a package job from the background.
    pub fn poll_package(&mut self) {
        let Some(rx) = &self.package_job else { return };
        let done = match rx.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => PackageDone::Failed("unerwartet abgebrochen".into()),
        };
        // An open editing window belongs to the current schedule: wait until it is closed.
        if matches!(done, PackageDone::Imported(_)) && self.editing() {
            let (tx, rx) = channel();
            let _ = tx.send(done);
            self.package_job = Some(rx);
            return;
        }
        self.package_job = None;
        match done {
            PackageDone::Exported(path, missing) => {
                self.status = format!("Paket gespeichert: {}", path.display());
                if !missing.is_empty() {
                    self.status += &format!(
                        " · {} Dateien fehlen, z. B. {}",
                        missing.len(),
                        missing[0].display()
                    );
                }
            }
            PackageDone::Imported(plan) => {
                self.rescan();
                self.open_schedule(&plan);
            }
            PackageDone::Failed(e) => self.status = format!("Paket: {e}"),
        }
    }

    /// Open the PDF in the system's viewer; that one has the page setup and print dialog.
    fn print_pdf(&mut self, name: &str, pdf: &[u8]) {
        let path = std::env::temp_dir().join(format!("SongStreamer {name}.pdf"));
        let result = std::fs::write(&path, pdf).and_then(|()| open_with_system(&path));
        self.status = match result {
            Ok(()) => format!("{name} ist geöffnet – dort drucken"),
            Err(e) => format!("Drucken: {e}"),
        };
    }
}

fn in_background(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<PackageDone, String> + Send + 'static,
) -> Receiver<PackageDone> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(work().unwrap_or_else(PackageDone::Failed));
        ctx.request_repaint();
    });
    rx
}

/// Unpack and save the schedule under a free name; existing files are never replaced.
fn unpack(file: &Path, songs: &Path, plans: &Path, media: &Path) -> Result<PathBuf, String> {
    let stem = file_title(file);
    let (plan, media) = (1..)
        .map(|n| match n {
            1 => stem.clone(),
            n => format!("{stem} ({n})"),
        })
        .map(|name| -> (PathBuf, PathBuf) {
            (plans.join(format!("{name}.ssplan")), media.join(name))
        })
        .find(|(p, m)| !p.exists() && !m.exists())
        .ok_or("kein freier Name")?;
    let schedule = package::import(file, songs, &media).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(plans).map_err(|e| e.to_string())?;
    schedule.save(&plan).map_err(|e| e.to_string())?;
    Ok(plan)
}

fn open_with_system(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
}
