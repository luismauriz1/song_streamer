// SPDX-License-Identifier: GPL-3.0-or-later
//! Dialog windows: song editor, bible passage, text/header, settings, help.

use std::path::PathBuf;

use egui::{Color32, ComboBox, Grid, RichText, ScrollArea, TextEdit};
use songstreamer_core::bible;
use songstreamer_core::library::file_name_for_title;
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::settings::{Corner, HAlign, Template, Theme, VAlign};
use songstreamer_core::sng;
use songstreamer_core::song::{SngEncoding, Song};

use crate::app::SongStreamerApp;

/// Pictures and videos can both be backgrounds.
pub const BACKGROUND_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "bmp", "gif", "webp", "mp4", "m4v", "mov", "mkv", "avi", "webm", "wmv",
];

#[derive(PartialEq)]
enum Action {
    None,
    Ok,
    Cancel,
}

// ------------------------------------------------------------------ song editor

pub struct SongEditor {
    original: Song,
    title: String,
    author: String,
    copyright: String,
    ccli: String,
    key: String,
    transpose: i32,
    verse_order: String,
    arrangements: String,
    two_languages: bool,
    background: String,
    body: String,
    error: Option<String>,
}

impl SongEditor {
    pub fn new_song() -> Self {
        let mut song = Song {
            encoding: SngEncoding::Utf8Bom,
            ..Default::default()
        };
        song.set_header("LangCount", "1");
        song.set_header("Title", "");
        let mut e = Self::from_song(song);
        e.body = "---\nStrophe 1\n\n---\nRefrain\n\n".into();
        e
    }

    pub fn from_song(song: Song) -> Self {
        let h = |k: &str| song.header(k).unwrap_or_default().to_string();
        SongEditor {
            title: h("Title"),
            author: h("Author"),
            copyright: h("(c)"),
            ccli: h("CCLI"),
            key: h("Key"),
            transpose: song.transpose_steps(),
            verse_order: h("VerseOrder"),
            arrangements: song
                .arrangements()
                .iter()
                .map(|(n, o)| format!("{n}: {}", o.join(", ")))
                .collect::<Vec<_>>()
                .join("\n"),
            two_languages: song.lang_count() >= 2,
            background: h("BackgroundImage"),
            body: sng::write_body(&song.parts),
            original: song,
            error: None,
        }
    }

    fn build(&self) -> Song {
        let mut song = self.original.clone();
        song.set_header("Title", self.title.trim());
        song.set_header("LangCount", if self.two_languages { "2" } else { "1" });
        song.set_optional_header("Author", &self.author);
        song.set_optional_header("(c)", &self.copyright);
        song.set_optional_header("CCLI", &self.ccli);
        song.set_optional_header("Key", &self.key);
        if self.transpose == 0 {
            song.remove_header("Transpose");
        } else {
            song.set_header("Transpose", &self.transpose.to_string());
        }
        song.set_optional_header("VerseOrder", &self.verse_order);
        song.set_arrangements(&self.arrangements);
        song.set_optional_header("BackgroundImage", &self.background);
        song.set_header("Editor", "SongStreamer");
        song.parts = sng::parse_body(&self.body);
        song
    }

    fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        let mut open = true;
        let heading = if self.original.path.is_some() {
            "Lied bearbeiten"
        } else {
            "Neues Lied"
        };
        egui::Window::new(heading)
            .open(&mut open)
            .default_size([720.0, 640.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                Grid::new("song_meta").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Titel");
                    ui.add(TextEdit::singleline(&mut self.title).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label("Autor");
                    ui.add(TextEdit::singleline(&mut self.author).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label("Copyright");
                    ui.add(TextEdit::singleline(&mut self.copyright).desired_width(f32::INFINITY));
                    ui.end_row();
                    ui.label("CCLI-Nr.");
                    ui.add(TextEdit::singleline(&mut self.ccli).desired_width(160.0));
                    ui.end_row();
                    ui.label("Tonart");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.key).desired_width(60.0));
                        ui.label("transponieren um");
                        ui.add(egui::DragValue::new(&mut self.transpose).range(-11..=11).suffix(" Halbtöne"));
                        ui.weak("Akkorde im Text vor die Silbe schreiben: [G]Text [D/F#]Text");
                    });
                    ui.end_row();
                    ui.label("Strophenfolge");
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.verse_order)
                                .hint_text("leer = Reihenfolge im Text")
                                .desired_width(ui.available_width() - 110.0),
                        );
                        if ui.button("aus Teilen").on_hover_text("Alle Teile in Textreihenfolge eintragen").clicked() {
                            self.verse_order = sng::parse_body(&self.body)
                                .iter()
                                .filter(|p| !p.label.is_empty())
                                .map(|p| p.label.clone())
                                .collect::<Vec<_>>()
                                .join(",");
                        }
                    });
                    ui.end_row();
                    ui.label("Arrangements");
                    ui.add(
                        TextEdit::multiline(&mut self.arrangements)
                            .hint_text("weitere Reihenfolgen, eine je Zeile, z. B.  Kurz: Strophe 1, Refrain")
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    ui.end_row();
                    ui.label("Hintergrund");
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.background)
                                .hint_text("optional, Bild oder Video")
                                .desired_width(ui.available_width() - 40.0),
                        );
                        if ui.button("…").clicked()
                            && let Some(p) = rfd::FileDialog::new()
                                .add_filter("Bilder", BACKGROUND_EXTENSIONS)
                                .pick_file()
                        {
                            self.background = p.display().to_string();
                        }
                    });
                    ui.end_row();
                    ui.label("Sprachen");
                    ui.checkbox(&mut self.two_languages, "zweisprachig (Zeilen mit „#1 “ / „#2 “ markieren, „#12“ = beide)");
                    ui.end_row();
                });
                ui.separator();
                ui.weak("„---“ = neuer Teil (erste Zeile: Name wie „Strophe 1“, „Refrain“, „Bridge“) · „--“ = neue Folie im selben Teil");
                let parts = sng::parse_body(&self.body);
                let summary: Vec<String> = parts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let name = if p.label.is_empty() { format!("Teil {}", i + 1) } else { p.label.clone() };
                        format!("{name} ({} Folie{})", p.slides.len(), if p.slides.len() == 1 { "" } else { "n" })
                    })
                    .collect();
                ui.weak(format!("Erkannt: {}", if summary.is_empty() { "–".into() } else { summary.join(" · ") }));

                let footer_h = 44.0;
                ScrollArea::vertical().max_height(ui.available_height() - footer_h).show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut self.body)
                            .code_editor()
                            .desired_rows(18)
                            .desired_width(f32::INFINITY),
                    );
                });
                if let Some(e) = &self.error {
                    ui.colored_label(Color32::LIGHT_RED, e);
                }
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("💾 Speichern").strong()).clicked() {
                        action = Action::Ok;
                    }
                    if ui.button("Abbrechen").clicked() {
                        action = Action::Cancel;
                    }
                });
            });
        if !open {
            action = Action::Cancel;
        }
        action
    }
}

// ------------------------------------------------------------------ bible

pub struct BibleDialog {
    pub bible: Option<PathBuf>,
    /// Second translation shown underneath.
    pub parallel: Option<PathBuf>,
    pub reference: String,
    pub edit_index: Option<usize>,
    /// Full-text search: words and the found verses (reference, text).
    pub search: String,
    pub results: Vec<(String, String)>,
}

impl BibleDialog {
    pub fn new(bible: Option<PathBuf>) -> Self {
        BibleDialog {
            bible,
            parallel: None,
            reference: String::new(),
            edit_index: None,
            search: String::new(),
            results: Vec::new(),
        }
    }
}

// ------------------------------------------------------------------ text / header

pub struct TextDialog {
    pub header_only: bool,
    pub title: String,
    pub body: String,
    pub edit_index: Option<usize>,
}

impl TextDialog {
    pub fn new(header_only: bool) -> Self {
        TextDialog {
            header_only,
            title: String::new(),
            body: String::new(),
            edit_index: None,
        }
    }

    fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        let mut open = true;
        let heading = if self.header_only {
            "Überschrift"
        } else {
            "Textfolien"
        };
        egui::Window::new(heading)
            .open(&mut open)
            .collapsible(false)
            .default_width(480.0)
            .show(ctx, |ui| {
                ui.label("Titel");
                let r = ui.add(TextEdit::singleline(&mut self.title).desired_width(f32::INFINITY));
                if self.title.is_empty() && self.body.is_empty() {
                    r.request_focus();
                }
                if !self.header_only {
                    ui.label("Text (Leerzeile = neue Folie)");
                    ui.add(
                        TextEdit::multiline(&mut self.body)
                            .desired_rows(10)
                            .desired_width(f32::INFINITY),
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.title.trim().is_empty(),
                            egui::Button::new("Übernehmen"),
                        )
                        .clicked()
                    {
                        action = Action::Ok;
                    }
                    if ui.button("Abbrechen").clicked() {
                        action = Action::Cancel;
                    }
                });
            });
        if !open {
            action = Action::Cancel;
        }
        action
    }

    fn item(&self) -> ScheduleItem {
        let title = self.title.trim().to_string();
        if self.header_only {
            ScheduleItem::Header { title }
        } else {
            ScheduleItem::Text {
                title,
                body: self.body.clone(),
            }
        }
    }
}

// ------------------------------------------------------------------ countdown

pub struct CountdownDialog {
    pub title: String,
    pub until: String,
    pub minutes: u32,
    pub by_time: bool,
    pub auto_next: bool,
    pub edit_index: Option<usize>,
}

impl Default for CountdownDialog {
    fn default() -> Self {
        CountdownDialog {
            title: "Der Gottesdienst beginnt in".into(),
            until: "10:00".into(),
            minutes: 5,
            by_time: true,
            auto_next: false,
            edit_index: None,
        }
    }
}

impl CountdownDialog {
    fn valid(&self) -> bool {
        !self.by_time || songstreamer_core::messages::seconds_until(&self.until, 0).is_some()
    }

    fn show(&mut self, ctx: &egui::Context) -> Action {
        let mut action = Action::None;
        let mut open = true;
        egui::Window::new("Countdown für die Gemeinde")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Text darüber");
                ui.add(TextEdit::singleline(&mut self.title).desired_width(320.0));
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.by_time, true, "bis Uhrzeit");
                    ui.add_enabled(
                        self.by_time,
                        TextEdit::singleline(&mut self.until).desired_width(60.0),
                    );
                    if !self.valid() {
                        ui.colored_label(Color32::LIGHT_RED, "z. B. 10:00");
                    }
                });
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.by_time, false, "Dauer ab Livegang");
                    ui.add_enabled(
                        !self.by_time,
                        egui::DragValue::new(&mut self.minutes)
                            .range(1..=180)
                            .suffix(" min"),
                    );
                });
                ui.checkbox(&mut self.auto_next, "bei 0 automatisch weiter");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.valid(), egui::Button::new("Übernehmen"))
                        .clicked()
                    {
                        action = Action::Ok;
                    }
                    if ui.button("Abbrechen").clicked() {
                        action = Action::Cancel;
                    }
                });
            });
        if !open {
            action = Action::Cancel;
        }
        action
    }
}

// ------------------------------------------------------------------ camera

pub struct CameraDialog {
    pub device: Option<String>,
    pub edit_index: Option<usize>,
}

impl CameraDialog {
    pub fn new(cameras: &mut crate::camera::CameraManager) -> Self {
        cameras.refresh_devices();
        // Preselect OBS Virtual Camera if present, otherwise the first device.
        let device = cameras
            .devices
            .iter()
            .find(|d| d.to_lowercase().contains("obs"))
            .or(cameras.devices.first())
            .cloned();
        CameraDialog {
            device,
            edit_index: None,
        }
    }
}

// ------------------------------------------------------------------ app integration

impl SongStreamerApp {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        self.designer_window(ctx);
        self.web_dialog_window(ctx);
        if let Some(mut editor) = self.editor.take() {
            match editor.show(ctx) {
                Action::Ok => match self.save_song(&editor) {
                    Ok(()) => {}
                    Err(e) => {
                        editor.error = Some(e);
                        self.editor = Some(editor);
                    }
                },
                Action::Cancel => {}
                Action::None => self.editor = Some(editor),
            }
        }

        if let Some(mut d) = self.text_dialog.take() {
            match d.show(ctx) {
                Action::Ok => {
                    let item = d.item();
                    match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                        Some(i) => {
                            *self.schedule.items[i] = item;
                            self.schedule_dirty = true;
                            self.rebuild_slides();
                        }
                        None => self.add_item(item),
                    }
                }
                Action::Cancel => {}
                Action::None => self.text_dialog = Some(d),
            }
        }

        if let Some(mut d) = self.countdown_dialog.take() {
            match d.show(ctx) {
                Action::Ok => {
                    let item = ScheduleItem::Countdown {
                        title: d.title.trim().to_string(),
                        until: if d.by_time {
                            d.until.trim().to_string()
                        } else {
                            String::new()
                        },
                        minutes: d.minutes,
                        auto_next: d.auto_next,
                    };
                    match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                        Some(i) => {
                            *self.schedule.items[i] = item;
                            self.schedule_dirty = true;
                            self.rebuild_slides();
                        }
                        None => self.add_item(item),
                    }
                }
                Action::Cancel => {}
                Action::None => self.countdown_dialog = Some(d),
            }
        }

        if let Some(mut d) = self.bible_dialog.take() {
            match self.bible_window(ctx, &mut d) {
                Action::Ok => {}
                Action::Cancel => {}
                Action::None => self.bible_dialog = Some(d),
            }
        }

        if let Some(mut d) = self.camera_dialog.take()
            && !self.camera_window(ctx, &mut d)
        {
            self.camera_dialog = Some(d);
        }

        if self.settings_open {
            self.settings_window(ctx);
        }
        if self.help_open {
            help_window(ctx, &mut self.help_open);
        }
        if self.confirm_new {
            egui::Window::new("Ungespeicherte Änderungen")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("Der aktuelle Ablaufplan wurde geändert. Änderungen verwerfen?");
                    ui.horizontal(|ui| {
                        if ui.button("Verwerfen").clicked() {
                            self.confirm_new = false;
                            self.new_schedule();
                        }
                        if ui.button("Speichern").clicked() {
                            self.confirm_new = false;
                            self.save_schedule(None);
                            if !self.schedule_dirty {
                                self.new_schedule();
                            }
                        }
                        if ui.button("Abbrechen").clicked() {
                            self.confirm_new = false;
                        }
                    });
                });
        }
    }

    fn save_song(&mut self, editor: &SongEditor) -> Result<(), String> {
        if editor.title.trim().is_empty() {
            return Err("Bitte einen Titel eingeben.".into());
        }
        let mut song = editor.build();
        if song.parts.is_empty() {
            return Err("Das Lied enthält noch keinen Text.".into());
        }
        let path = match &song.path {
            Some(p) => p.clone(),
            None => {
                let dir = self.settings.songs_dir();
                let mut path = dir.join(file_name_for_title(&editor.title));
                let mut n = 2;
                while path.exists() {
                    let stem = file_name_for_title(&editor.title)
                        .trim_end_matches(".sng")
                        .to_string();
                    path = dir.join(format!("{stem} ({n}).sng"));
                    n += 1;
                }
                path
            }
        };
        sng::save(&song, &path).map_err(|e| e.to_string())?;
        song.path = Some(path.clone());
        let title = song.title_in(self.settings.main_language);
        self.library.upsert(song);
        for item in &mut self.schedule.items {
            if let ScheduleItem::Song { path: p, title: t } = &mut item.item
                && *p == path
            {
                *t = title.clone();
            }
        }
        self.rebuild_slides();
        self.status = format!("Lied gespeichert: {}", path.display());
        Ok(())
    }

    fn bible_window(&mut self, ctx: &egui::Context, d: &mut BibleDialog) -> Action {
        let mut action = Action::None;
        let mut open = true;
        egui::Window::new("Bibelstelle").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            if self.bible_list.is_empty() {
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!(
                        "Keine Bibel gefunden. Zefania-XML-Dateien in {} legen und „Lieder → Liederordner neu einlesen“ wählen.",
                        self.settings.bibles_dir().display()
                    ),
                );
                return;
            }
            let current_name = d
                .bible
                .as_ref()
                .and_then(|p| self.bible_list.iter().find(|(bp, _)| bp == p))
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| "Bibel wählen".into());
            ComboBox::from_label("Übersetzung").selected_text(current_name).show_ui(ui, |ui| {
                for (p, name) in &self.bible_list {
                    ui.selectable_value(&mut d.bible, Some(p.clone()), name);
                }
            });
            let parallel_name = d
                .parallel
                .as_ref()
                .and_then(|p| self.bible_list.iter().find(|(bp, _)| bp == p))
                .map_or("keine".to_string(), |(_, n)| n.clone());
            ComboBox::from_label("Zweite Übersetzung").selected_text(parallel_name).show_ui(ui, |ui| {
                ui.selectable_value(&mut d.parallel, None, "keine");
                for (p, name) in &self.bible_list {
                    if Some(p) != d.bible.as_ref() {
                        ui.selectable_value(&mut d.parallel, Some(p.clone()), name);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let search = ui.add(
                    TextEdit::singleline(&mut d.search)
                        .hint_text("Stelle suchen über Wörter, z. B. „Hirte grüne Aue“")
                        .desired_width(360.0),
                );
                let go = ui.button("Suchen").clicked()
                    || (search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if go && let Some(Ok(b)) = d.bible.as_ref().map(|p| self.bibles.get(p)) {
                    d.results = b
                        .search(&d.search, 100)
                        .into_iter()
                        .map(|(book, v)| {
                            let r = bible::Reference {
                                book,
                                start_chapter: v.chapter,
                                start_verse: Some(v.verse),
                                end_chapter: v.chapter,
                                end_verse: Some(v.verse),
                            };
                            (r.label(), v.text)
                        })
                        .collect();
                    if d.results.is_empty() {
                        d.results.push((String::new(), "Nichts gefunden.".into()));
                    }
                }
            });
            if !d.results.is_empty() {
                ScrollArea::vertical().id_salt("bible_search").max_height(140.0).show(ui, |ui| {
                    for (label, text) in &d.results {
                        if label.is_empty() {
                            ui.weak(text);
                        } else if ui
                            .selectable_label(false, format!("{label}: {text}"))
                            .on_hover_text("Übernehmen")
                            .clicked()
                        {
                            d.reference = label.clone();
                        }
                    }
                });
            }
            ui.add_space(4.0);
            let resp = ui.add(
                TextEdit::singleline(&mut d.reference)
                    .hint_text("z. B. Joh 3,16-18 · Ps 23 · 1. Kor 13,4-7")
                    .desired_width(f32::INFINITY),
            );
            if d.reference.is_empty() && ui.memory(|m| m.focused().is_none()) {
                resp.request_focus();
            }

            // Live preview of what will be shown.
            let mut valid = None;
            if !d.reference.trim().is_empty() {
                match bible::parse_reference(&d.reference) {
                    Err(e) => {
                        ui.colored_label(Color32::LIGHT_RED, e.to_string());
                    }
                    Ok(r) => match d.bible.as_ref().map(|p| self.bibles.get(p)) {
                        None => {
                            ui.colored_label(Color32::LIGHT_RED, "Bitte eine Bibel wählen.");
                        }
                        Some(Err(e)) => {
                            ui.colored_label(Color32::LIGHT_RED, e.to_string());
                        }
                        Some(Ok(b)) => match b.lookup(&r) {
                            Err(e) => {
                                ui.colored_label(Color32::LIGHT_RED, e.to_string());
                            }
                            Ok(verses) => {
                                let slides = bible::split_into_slides(r.book, &verses, self.settings.bible_slide_chars);
                                ui.label(RichText::new(format!(
                                    "{} – {} Vers(e), {} Folie(n)",
                                    r.label(),
                                    verses.len(),
                                    slides.len()
                                ))
                                .strong());
                                ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                                    for v in verses.iter().take(30) {
                                        ui.label(format!("{} {}", v.verse, v.text));
                                    }
                                });
                                valid = Some(r.label());
                            }
                        },
                    },
                }
            }
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let label = if d.edit_index.is_some() { "Übernehmen" } else { "Zum Ablauf hinzufügen" };
                if (ui.add_enabled(valid.is_some(), egui::Button::new(label)).clicked() || (enter && valid.is_some()))
                    && let (Some(reference), Some(bible)) = (valid.clone(), d.bible.clone())
                {
                    let item = ScheduleItem::Bible {
                        reference,
                        bible: bible.clone(),
                        parallel: d.parallel.clone().filter(|p| *p != bible),
                    };
                    match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                        Some(i) => {
                            *self.schedule.items[i] = item;
                            self.schedule_dirty = true;
                            self.rebuild_slides();
                        }
                        None => self.add_item(item),
                    }
                    self.settings.bible = Some(bible);
                    action = Action::Ok;
                }
                if ui.button("Abbrechen").clicked() {
                    action = Action::Cancel;
                }
            });
        });
        if !open {
            action = Action::Cancel;
        }
        action
    }

    /// Returns true when the dialog is finished.
    fn camera_window(&mut self, ctx: &egui::Context, d: &mut CameraDialog) -> bool {
        let mut done = false;
        let mut open = true;
        egui::Window::new("Kamera einbinden").open(&mut open).collapsible(false).default_width(520.0).show(ctx, |ui| {
            ui.label("Webcams, Capture-Karten und virtuelle Kameras wie die OBS Virtual Camera.");
            if let Some(e) = &self.cameras.devices_error {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
            ui.horizontal(|ui| {
                ui.label("Gerät");
                let current = d.device.clone().unwrap_or_else(|| "keine Kamera gefunden".into());
                ComboBox::from_id_salt("camera_device").selected_text(current).width(300.0).show_ui(ui, |ui| {
                    for dev in &self.cameras.devices {
                        ui.selectable_value(&mut d.device, Some(dev.clone()), dev);
                    }
                });
                if ui.button("⟳").on_hover_text("Geräteliste neu einlesen").clicked() {
                    self.cameras.refresh_devices();
                }
            });
            // Live preview of the chosen device.
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, w * 9.0 / 16.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 4.0, Color32::BLACK);
            if let Some(dev) = &d.device {
                match (self.cameras.textures.get(dev), self.cameras.error(dev)) {
                    (_, Some(e)) => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::proportional(14.0), Color32::LIGHT_RED);
                    }
                    (Some(tex), None) => crate::render::paint_texture(ui.painter(), rect, tex, false),
                    (None, None) => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Kamera startet …", egui::FontId::proportional(14.0), Color32::GRAY);
                    }
                }
            }
            if self.cameras.devices.is_empty() {
                ui.weak("Keine Kamera gefunden. Für OBS: in OBS „Virtuelle Kamera starten“, dann ⟳ drücken. \
                         macOS fragt beim ersten Mal nach der Kamera-Erlaubnis.");
            }
            ui.horizontal(|ui| {
                let label = if d.edit_index.is_some() { "Übernehmen" } else { "Zum Ablauf hinzufügen" };
                if ui.add_enabled(d.device.is_some(), egui::Button::new(label)).clicked()
                    && let Some(device) = d.device.clone()
                {
                    let item = ScheduleItem::Camera { title: device.clone(), device };
                    match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                        Some(i) => {
                            *self.schedule.items[i] = item;
                            self.schedule_dirty = true;
                            self.rebuild_slides();
                        }
                        None => self.add_item(item),
                    }
                    done = true;
                }
                if ui.button("Abbrechen").clicked() {
                    done = true;
                }
            });
        });
        done || !open
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let before = self.settings.clone();
        egui::Window::new("Einstellungen")
            .open(&mut open)
            .vscroll(true)
            .max_height(ctx.content_rect().height() * 0.85)
            .collapsible(false)
            .default_width(460.0)
            .show(ctx, |ui| {
                self.outputs_settings(ui);
                ui.separator();
                self.remote_settings(ui);
                ui.separator();
                self.templates_settings(ui);

                ui.separator();
                ui.heading("Uhr");
                {
                    let t = &mut self.settings.theme;
                    Grid::new("clock_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Position");
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut t.clock_corner, Corner::TopLeft, "oben links");
                            ui.selectable_value(&mut t.clock_corner, Corner::TopRight, "oben rechts");
                            ui.selectable_value(&mut t.clock_corner, Corner::BottomLeft, "unten links");
                            ui.selectable_value(&mut t.clock_corner, Corner::BottomRight, "unten rechts");
                        });
                        ui.end_row();
                        ui.label("Größe");
                        ui.add(egui::Slider::new(&mut t.clock_size, 20.0..=120.0).suffix(" px @1080p"));
                        ui.end_row();
                        ui.label("Anzeigen");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut t.clock_show_date, "Datum");
                            ui.checkbox(&mut t.clock_seconds, "Sekunden");
                        });
                        ui.end_row();
                    });
                    ui.weak("Einblenden mit „◷ Uhr“ oben oder Taste U. „Einfügen → Uhr“ zeigt sie bildschirmfüllend.");
                }

                ui.separator();
                ui.heading("Einblendungen");
                ui.weak("Eine Vorlage je Zeile. Felder in geschweiften Klammern füllst du beim Einblenden aus.");
                let mut text = self.settings.messages.join("\n");
                if ui
                    .add(TextEdit::multiline(&mut text).desired_rows(4).desired_width(f32::INFINITY))
                    .changed()
                {
                    self.settings.messages = text.split('\n').map(str::to_string).collect();
                }
                ui.horizontal(|ui| {
                    ui.label("Automatisch ausblenden nach");
                    ui.add(
                        egui::DragValue::new(&mut self.settings.message_seconds)
                            .range(0..=600)
                            .suffix(" s"),
                    );
                    ui.weak("0 = von Hand");
                });

                ui.separator();
                ui.heading("Verhalten");
                ui.checkbox(
                    &mut self.settings.show_translation,
                    "Übersetzung zweisprachiger Lieder anzeigen",
                );
                ui.horizontal(|ui| {
                    ui.label("Haupttext zweisprachiger Lieder:");
                    ui.selectable_value(&mut self.settings.main_language, 1, "Sprache 1");
                    ui.selectable_value(&mut self.settings.main_language, 2, "Sprache 2");
                });
                ui.checkbox(
                    &mut self.settings.auto_advance_item,
                    "Am Ende eines Elements automatisch zum nächsten",
                );
                ui.horizontal(|ui| {
                    ui.label("Bibel: max. Zeichen pro Folie");
                    ui.add(
                        egui::DragValue::new(&mut self.settings.bible_slide_chars).range(80..=1200),
                    );
                });

                ui.separator();
                ui.heading("Dateien");
                ui.horizontal(|ui| {
                    ui.label("Datenordner:");
                    ui.monospace(self.settings.data_dir.display().to_string());
                });
                if ui.button("Datenordner ändern…").clicked()
                    && let Some(dir) = rfd::FileDialog::new()
                        .set_directory(&self.settings.data_dir)
                        .pick_folder()
                {
                    self.settings.data_dir = dir;
                    if let Some(msg) = crate::assets::ensure_data_dirs(&self.settings) {
                        self.status = msg;
                    }
                    self.rescan();
                }
                ui.horizontal(|ui| {
                    ui.label("Schriftart (TTF/OTF):");
                    let name = self
                        .settings
                        .custom_font
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map_or("Standard".into(), |n| n.to_string_lossy().into_owned());
                    ui.label(name);
                    if ui.button("Wählen…").clicked()
                        && let Some(p) = rfd::FileDialog::new()
                            .add_filter("Schrift", &["ttf", "otf"])
                            .pick_file()
                    {
                        self.settings.custom_font = Some(p);
                        self.status = "Neue Schriftart wird nach einem Neustart verwendet.".into();
                    }
                    if self.settings.custom_font.is_some() && ui.button("✖").clicked() {
                        self.settings.custom_font = None;
                        self.status = "Standardschrift wird nach einem Neustart verwendet.".into();
                    }
                });
            });
        if self.settings != before {
            if self.settings.show_translation != before.show_translation
                || self.settings.main_language != before.main_language
                || self.settings.bible_slide_chars != before.bible_slide_chars
            {
                self.rebuild_slides();
            }
            if self.settings.theme.background_image != before.theme.background_image
                || self.settings.theme.logo_image != before.theme.logo_image
            {
                self.textures.clear();
            }
        }
        if !open {
            self.settings_open = false;
            self.save_settings();
        }
    }
}

fn help_window(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("Tastenkürzel")
        .open(open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            Grid::new("keys")
                .num_columns(2)
                .striped(true)
                .spacing([20.0, 4.0])
                .show(ui, |ui| {
                    for (k, v) in [
                        (
                            "→  ↓  Bild↓  Leertaste",
                            "nächste Folie (am Ende: nächstes Element)",
                        ),
                        ("←  ↑  Bild↑", "vorherige Folie"),
                        ("Pos1 / Ende", "erste / letzte Folie des Elements"),
                        ("Strg/⌘ + ↓ / ↑", "nächstes / vorheriges Element"),
                        ("1 – 9, 0", "Folie 1–9, 0 = Folie 10"),
                        ("R oder C", "Refrain / Chorus (nächstes Vorkommen)"),
                        ("G", "Bridge"),
                        ("B", "Schwarz an/aus"),
                        ("T", "Text aus (nur Hintergrund) an/aus"),
                        ("L", "Logo an/aus"),
                        ("U", "Uhrzeit/Datum auf dem Beamer ein/aus"),
                        ("P", "Video oder Musik anhalten / fortsetzen"),
                        ("Esc", "alles normal, Einblendung aus"),
                        (
                            "F11 / Doppelklick",
                            "Vollbild des Fensters (Beamer oder Stage-Monitor)",
                        ),
                    ] {
                        ui.monospace(k);
                        ui.label(v);
                        ui.end_row();
                    }
                });
        });
}

impl SongStreamerApp {
    /// Settings section "Ausgaben": projector windows and NDI sources.
    fn outputs_settings(&mut self, ui: &mut egui::Ui) {
        use songstreamer_core::settings::{OutputConfig, OutputContent, OutputKind};
        let head = ui.heading("Ausgaben");
        if std::mem::take(&mut self.settings_tab_outputs) {
            head.scroll_to_me(Some(egui::Align::TOP));
        }
        ui.weak("Mehrere Beamer, Bildschirme und NDI-Quellen (z. B. für OBS) gleichzeitig. Jede Ausgabe öffnest du im Menü „Ausgabe“.");
        self.sync_outputs();
        let mut remove = None;
        let count = self.settings.outputs.len();
        for i in 0..count {
            let before = self.settings.outputs[i].clone();
            ui.group(|ui| {
                let o = &mut self.settings.outputs[i];
                Grid::new(("output_grid", i))
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Name");
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut o.name).desired_width(180.0));
                            if count > 1 && ui.button("Entfernen").clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.end_row();
                        ui.label("Art");
                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut o.kind,
                                OutputKind::Window,
                                "📺 Fenster / Beamer",
                            );
                            ui.selectable_value(&mut o.kind, OutputKind::Ndi, "📡 NDI");
                            ui.selectable_value(&mut o.kind, OutputKind::Web, "🌐 Webserver");
                        });
                        ui.end_row();
                        ui.label("Inhalt");
                        egui::ComboBox::from_id_salt(("output_content", i))
                            .selected_text(o.content.label())
                            .show_ui(ui, |ui| {
                                for c in OutputContent::ALL {
                                    ui.selectable_value(&mut o.content, c, c.label());
                                }
                            });
                        ui.end_row();
                        if o.content == OutputContent::Full {
                            ui.label("");
                            ui.checkbox(&mut o.hide_background_image, "Ohne Hintergrundbild")
                                .on_hover_text("Nur die Hintergrundfarbe statt Bild – „Nur Text, transparent“ lässt auch die Farbe weg");
                            ui.end_row();
                        }
                        if o.kind == OutputKind::Web {
                            ui.label("Adresse");
                            let url =
                                crate::web_output::address(self.settings.web_output_port, i + 1);
                            ui.horizontal(|ui| {
                                ui.hyperlink(&url);
                                if ui.small_button("Kopieren").clicked() {
                                    ui.ctx().copy_text(url.clone());
                                }
                                if !self.outputs[i].open {
                                    ui.weak("(ausgeschaltet)");
                                }
                            });
                            ui.end_row();
                        }
                        if o.kind.is_offscreen() {
                            ui.label("Auflösung");
                            egui::ComboBox::from_id_salt(("output_res", i))
                                .selected_text(format!("{} × {}", o.resolution[0], o.resolution[1]))
                                .show_ui(ui, |ui| {
                                    for r in [[1280, 720], [1920, 1080], [3840, 2160]] {
                                        ui.selectable_value(
                                            &mut o.resolution,
                                            r,
                                            format!("{} × {}", r[0], r[1]),
                                        );
                                    }
                                });
                            ui.end_row();
                        }
                        if o.kind == OutputKind::Window {
                            ui.label("Bildschirm");
                            let current = o
                                .monitor
                                .and_then(|m| self.monitors.get(m.wrapping_sub(1)))
                                .map_or_else(
                                    || match o.monitor {
                                        Some(m) => format!("Bildschirm {m} (nicht angeschlossen)"),
                                        None => "Wo das Fenster zuletzt war".to_string(),
                                    },
                                    |m| m.label.clone(),
                                );
                            egui::ComboBox::from_id_salt(("output_monitor", i))
                                .selected_text(current)
                                .width(300.0)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut o.monitor, None, "Wo das Fenster zuletzt war");
                                    for (n, m) in self.monitors.iter().enumerate() {
                                        ui.selectable_value(&mut o.monitor, Some(n + 1), &m.label);
                                    }
                                });
                            ui.end_row();
                            ui.label("");
                            ui.checkbox(&mut o.fullscreen, "Beim Einschalten Vollbild (ohne Fensterrahmen)");
                            ui.end_row();
                        }
                        if o.content == OutputContent::Stage {
                            ui.label("");
                            ui.weak("Countdown und Nachrichten steuerst du rechts unter „Stage-Monitor“.");
                            ui.end_row();
                            return;
                        }
                        ui.label("Ebenen");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut o.show_slide, "Folien");
                            ui.checkbox(&mut o.show_messages, "Einblendungen");
                            ui.checkbox(&mut o.show_clock, "Uhr");
                        });
                        ui.end_row();
                        if !self.settings.templates.is_empty() {
                            ui.label("Vorlage");
                            egui::ComboBox::from_id_salt(("output_template", i))
                                .selected_text(o.template.as_deref().unwrap_or("wie im Ablauf"))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut o.template, None, "wie im Ablauf");
                                    for t in &self.settings.templates {
                                        ui.selectable_value(&mut o.template, Some(t.name.clone()), &t.name);
                                    }
                                });
                            ui.end_row();
                        }
                        ui.label("Projektionsgröße");
                        ui.add(egui::Slider::new(&mut o.scale_percent, 50..=100).suffix(" %"));
                        ui.end_row();
                        ui.label("Verschieben");
                        ui.horizontal(|ui| {
                            ui.label("←→");
                            ui.add(
                                egui::DragValue::new(&mut o.offset_percent[0])
                                    .range(-50..=50)
                                    .suffix(" %"),
                            );
                            ui.label("↑↓");
                            ui.add(
                                egui::DragValue::new(&mut o.offset_percent[1])
                                    .range(-50..=50)
                                    .suffix(" %"),
                            );
                        });
                        ui.end_row();
                    });
            });
            let after = &self.settings.outputs[i];
            if after.kind != before.kind
                || after.name != before.name
                || after.resolution != before.resolution
                || after.monitor != before.monitor
            {
                // Recreate the window / NDI source with the new settings.
                let was_open = self.outputs[i].open;
                self.set_output_open(i, false);
                if was_open {
                    self.outputs[i].skip_frame = true;
                    self.set_output_open(i, true);
                }
            }
        }
        if let Some(i) = remove {
            self.set_output_open(i, false);
            self.settings.outputs.remove(i);
            self.outputs.remove(i);
        }
        if ui.button("+ Ausgabe hinzufügen").clicked() {
            let n = self.settings.outputs.len() + 1;
            self.settings.outputs.push(OutputConfig {
                name: format!("Ausgabe {n}"),
                ..OutputConfig::default()
            });
            self.sync_outputs();
        }
        if ui
            .button("+ Webserver (Beamerbild und Stage-Monitor)")
            .on_hover_text("Zwei Ausgaben als Webseiten, z. B. für Fernseher, Tablets oder OBS")
            .clicked()
        {
            self.add_web_outputs();
        }
        let has_web = (self.settings.outputs.iter()).any(|o| o.kind == OutputKind::Web);
        if has_web {
            ui.horizontal(|ui| {
                ui.label("Webserver: Port");
                ui.add(
                    egui::DragValue::new(&mut self.settings.web_output_port).range(1024..=65535),
                );
                ui.label("Passwort");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.web_output_password)
                        .password(true)
                        .hint_text("leer = ohne Passwort")
                        .desired_width(160.0),
                );
            });
            ui.weak("Im selben Netzwerk im Browser öffnen, nur zum Ansehen. Fragt der Browser nach einem Benutzernamen, ist er egal. Ton wird nicht übertragen.");
            if let Some(e) = &self.web_outputs.error {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
        }
        if ui
            .button("Bildschirme neu erkennen")
            .on_hover_text("Nach dem Anschließen oder Abziehen eines Beamers")
            .clicked()
        {
            self.monitors = crate::monitors::list();
        }
        match crate::ndi::runtime() {
            Ok(lib) => ui.weak(format!("NDI-Laufzeit gefunden: {}", lib.path.display())),
            Err(e) => ui.weak(e),
        };
    }

    /// Settings section "Livestream & Fernsteuerung".
    fn remote_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Livestream & Fernsteuerung");
        ui.horizontal(|ui| {
            ui.label("Textdatei für OBS:");
            let name = self
                .settings
                .text_file
                .as_ref()
                .map_or("aus".into(), |p| p.display().to_string());
            ui.monospace(name);
        });
        ui.horizontal(|ui| {
            if ui.button("Datei wählen…").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("Text", &["txt"])
                    .set_file_name("SongStreamer-Live.txt")
                    .save_file()
            {
                self.settings.text_file = Some(p);
            }
            if self.settings.text_file.is_some() && ui.button("Aus").clicked() {
                self.settings.text_file = None;
            }
        });
        ui.weak("Enthält immer den Text der Live-Folie – in OBS als „Text (GDI+/FreeType)“ mit „Aus Datei lesen“ einbinden.");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.osc_enabled, "OSC-Steuerung, UDP-Port");
            ui.add(egui::DragValue::new(&mut self.settings.osc_port).range(1024..=65535));
        });
        ui.checkbox(
            &mut self.settings.midi_enabled,
            "MIDI-Steuerung (alle MIDI-Eingänge)",
        );
        if let Some(status) = self.remote.status() {
            ui.weak(status);
        }
        ui.checkbox(
            &mut self.settings.usage_log,
            "Gezeigte Lieder für CCLI- und VG-Musikedition-Bericht aufzeichnen",
        );
        self.web_settings(ui);
    }

    /// Settings: speaker view in the browser (phone / tablet).
    fn web_settings(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.label(RichText::new("Referentenansicht auf Handy oder Tablet").strong());
        ui.weak("Eine Webseite im selben WLAN: aktuelle und nächste Folie, Uhr, Countdown, Nachrichten – und auf Wunsch Folien weiterschalten, Folien aus dem Ablauf wählen oder ein Foto vom Handy zeigen.");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.settings.web_enabled, "Einschalten, Port");
            ui.add(egui::DragValue::new(&mut self.settings.web_port).range(1024..=65535));
        });
        ui.horizontal(|ui| {
            ui.label("Passwort:");
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.web_password)
                    .password(true)
                    .hint_text("leer = ohne Passwort")
                    .desired_width(180.0),
            );
        });
        ui.checkbox(
            &mut self.settings.web_allow_control,
            "Darf steuern (weiterschalten, Folien wählen, Fotos zeigen)",
        );
        if let Some((port, e)) = &self.web.error {
            ui.colored_label(Color32::LIGHT_RED, format!("Port {port}: {e}"));
        }
        let url = self.web.server.as_ref().map(|s| s.url());
        if let Some(url) = url {
            ui.horizontal(|ui| {
                if let Some(tex) = self.web_qr(ui.ctx(), &url) {
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(egui::vec2(132.0, 132.0)));
                }
                ui.vertical(|ui| {
                    ui.label("Auf dem Handy öffnen (oder QR-Code scannen):");
                    ui.monospace(&url);
                    if ui.small_button("Adresse kopieren").clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    if self.settings.web_password.is_empty() {
                        ui.colored_label(
                            Color32::from_rgb(230, 170, 80),
                            "Ohne Passwort kann jeder im WLAN zusehen und steuern.",
                        );
                    }
                });
            });
        }
    }
}

/// All fields of a look. `id` 0 = standard look, otherwise a template.
fn theme_grid(ui: &mut egui::Ui, t: &mut Theme, id: usize, backgrounds: &std::path::Path) {
    Grid::new(("theme_grid", id))
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            ui.label("Hintergrundfarbe");
            ui.color_edit_button_srgb(&mut t.background_color);
            ui.end_row();
            ui.label("Hintergrund (Bild/Video)");
            ui.horizontal(|ui| {
                let name = t
                    .background_image
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map_or("keins".into(), |n| n.to_string_lossy().into_owned());
                ui.label(name);
                if ui.button("Wählen…").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Bilder", BACKGROUND_EXTENSIONS)
                        .set_directory(backgrounds)
                        .pick_file()
                {
                    t.background_image = Some(p);
                }
                if t.background_image.is_some() && ui.button("✖").clicked() {
                    t.background_image = None;
                }
            });
            ui.end_row();
            ui.label("Textfarbe");
            ui.color_edit_button_srgb(&mut t.text_color);
            ui.end_row();
            ui.label("Übersetzung");
            ui.color_edit_button_srgb(&mut t.translation_color);
            ui.end_row();
            ui.label("Schriftgröße");
            ui.add(egui::Slider::new(&mut t.font_size, 30.0..=140.0).suffix(" px @1080p"));
            ui.end_row();
            ui.label("Größe Übersetzung");
            ui.add(egui::Slider::new(&mut t.translation_scale, 0.4..=1.0));
            ui.end_row();
            ui.label("Rand");
            ui.add(egui::Slider::new(&mut t.margin, 0.0..=0.2));
            ui.end_row();
            ui.label("Ausrichtung");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut t.h_align, HAlign::Left, "links");
                ui.selectable_value(&mut t.h_align, HAlign::Center, "zentriert");
                ui.separator();
                ui.selectable_value(&mut t.v_align, VAlign::Top, "oben");
                ui.selectable_value(&mut t.v_align, VAlign::Center, "mitte");
                ui.selectable_value(&mut t.v_align, VAlign::Bottom, "unten");
            });
            ui.end_row();
            ui.label("Lesbarkeit");
            ui.horizontal(|ui| {
                ui.checkbox(&mut t.outline, "Kontur");
                ui.color_edit_button_srgb(&mut t.outline_color);
                ui.checkbox(&mut t.shadow, "Schatten");
            });
            ui.end_row();
            ui.label("Copyright-Zeile");
            ui.checkbox(&mut t.show_footer, "auf erster Folie anzeigen");
            ui.end_row();
            if id == 0 {
                ui.label("Überblendung");
                ui.add(egui::Slider::new(&mut t.transition_ms, 0..=1000).suffix(" ms"));
                ui.end_row();
            }
            ui.label("Logo-Text");
            ui.text_edit_singleline(&mut t.logo_text);
            ui.end_row();
            ui.label("Logo-Bild");
            ui.horizontal(|ui| {
                let name = t
                    .logo_image
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map_or("keins".into(), |n| n.to_string_lossy().into_owned());
                ui.label(name);
                if ui.button("Wählen…").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Bilder", &["jpg", "jpeg", "png", "bmp", "gif", "webp"])
                        .pick_file()
                {
                    t.logo_image = Some(p);
                }
                if t.logo_image.is_some() && ui.button("✖").clicked() {
                    t.logo_image = None;
                }
            });
            ui.end_row();
        });
}

impl SongStreamerApp {
    /// Settings section "Darstellung": the standard look and named templates.
    fn templates_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Darstellung");
        let n = self.settings.templates.len();
        self.edit_template = self.edit_template.filter(|i| *i < n);
        ui.horizontal(|ui| {
            ui.label("Bearbeiten:");
            let current = self
                .edit_template
                .map_or("Standard", |i| self.settings.templates[i].name.as_str());
            egui::ComboBox::from_id_salt("edit_template")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.edit_template, None, "Standard");
                    for (i, t) in self.settings.templates.iter().enumerate() {
                        ui.selectable_value(&mut self.edit_template, Some(i), &t.name);
                    }
                });
            if ui
                .button("+ Neue Vorlage")
                .on_hover_text("Kopie der angezeigten Darstellung")
                .clicked()
            {
                let theme = match self.edit_template {
                    Some(i) => self.settings.templates[i].theme.clone(),
                    None => self.settings.theme.clone(),
                };
                let name = (n + 1..)
                    .map(|k| format!("Vorlage {k}"))
                    .find(|name| self.settings.templates.iter().all(|t| t.name != *name))
                    .unwrap_or_default();
                self.settings.templates.push(Template { name, theme });
                self.edit_template = Some(n);
            }
        });
        let backgrounds = self.settings.backgrounds_dir();
        let Some(i) = self.edit_template else {
            ui.weak("Vorlagen wählst du je Element im Ablauf oder je Ausgabe.");
            theme_grid(ui, &mut self.settings.theme, 0, &backgrounds);
            return;
        };
        let old = self.settings.templates[i].name.clone();
        let mut name = old.clone();
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.add(TextEdit::singleline(&mut name).desired_width(180.0));
            remove = ui.button("Vorlage löschen").clicked();
        });
        let taken = self
            .settings
            .templates
            .iter()
            .enumerate()
            .any(|(k, t)| k != i && t.name == name);
        if name != old && !taken && !name.trim().is_empty() {
            self.settings.templates[i].name = name.clone();
            self.rename_template(&old, Some(name));
        }
        theme_grid(
            ui,
            &mut self.settings.templates[i].theme,
            i + 1,
            &backgrounds,
        );
        if remove {
            self.settings.templates.remove(i);
            self.edit_template = None;
            self.rename_template(&old, None);
        }
    }

    /// Keep schedule and outputs in step with a renamed or deleted template.
    fn rename_template(&mut self, old: &str, new: Option<String>) {
        for o in &mut self.settings.outputs {
            if o.template.as_deref() == Some(old) {
                o.template = new.clone();
            }
        }
        let mut changed = false;
        for e in &mut self.schedule.items {
            if e.template.as_deref() == Some(old) {
                e.template = new.clone();
                changed = true;
            }
        }
        if changed {
            self.schedule_dirty = true;
            self.rebuild_slides();
        }
    }
}
