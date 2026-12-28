// SPDX-License-Identifier: GPL-3.0-or-later
//! Main window panels: menu/toolbar, schedule + song search, slide grid, live area.

use egui::{Align, Color32, Layout, Panel, RichText, ScrollArea, Sense, Vec2, vec2};
use songstreamer_core::presentation::DisplayMode;
use songstreamer_core::schedule::{
    AUDIO_EXTENSIONS, ScheduleItem, VIDEO_EXTENSIONS, is_image_path, is_video_path,
};
use songstreamer_core::settings::OutputKind;

use crate::app::SongStreamerApp;
use crate::render::{fit_16_9, tile_border};
use crate::ui::dialogs::{BibleDialog, CameraDialog, SongEditor, TextDialog};
use songstreamer_core::documents::{DOCUMENT_EXTENSIONS, is_document_path};

const MANUAL_URL: &str = "https://github.com/luismauriz1/song_streamer/blob/main/docs/ANLEITUNG.md";
const LIVE_RED: Color32 = Color32::from_rgb(220, 50, 50);
const UPDATE_GREEN: Color32 = Color32::from_rgb(110, 200, 130);

enum ScheduleAction {
    Select(usize),
    GoLive(usize),
    Move(usize, usize),
    Remove(usize),
    Edit(usize),
}

impl SongStreamerApp {
    // ------------------------------------------------------------ top bar

    pub fn top_bar(&mut self, ui: &mut egui::Ui) {
        Panel::top("top_bar").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.menu_button("Datei", |ui| self.file_menu(ui));
                ui.menu_button("Einfügen", |ui| self.insert_menu(ui));
                ui.menu_button("Lieder", |ui| {
                    if ui.button("Neues Lied…").clicked() {
                        self.editor = Some(SongEditor::new_song());
                    }
                    if ui
                        .button("Lieder importieren (SongBeamer, SongSelect, ChordPro, OpenLyrics)…")
                        .clicked()
                    {
                        self.import_songs_dialog();
                    }
                    ui.separator();
                    if ui
                        .button("🌐 SongSelect öffnen")
                        .on_hover_text(
                            "Öffnet songselect.ccli.com im Browser. Dort mit dem CCLI-Konto anmelden, \
                             Lied suchen und den Liedtext herunterladen.",
                        )
                        .clicked()
                    {
                        let ctx = ui.ctx().clone();
                        self.open_songselect(&ctx);
                    }
                    let watched = self
                        .download_watch
                        .dir()
                        .map_or("kein Download-Ordner gefunden".into(), |d| {
                            format!("Beobachtet: {}", d.display())
                        });
                    ui.checkbox(
                        &mut self.settings.songselect_watch,
                        "SongSelect-Downloads automatisch importieren",
                    )
                    .on_hover_text(watched);
                    ui.add_enabled(
                        self.settings.songselect_watch,
                        egui::Checkbox::new(
                            &mut self.settings.songselect_add_to_schedule,
                            "… und gleich zum Ablauf hinzufügen",
                        ),
                    );
                    ui.separator();
                    if ui.button("Liederordner neu einlesen").clicked() {
                        self.rescan();
                    }
                });
                ui.menu_button("Ausgabe", |ui| {
                    self.sync_outputs();
                    for i in 0..self.settings.outputs.len() {
                        let cfg = &self.settings.outputs[i];
                        let label = format!(
                            "{} {}",
                            match cfg.kind {
                                OutputKind::Window => "📺",
                                OutputKind::Ndi => "📡",
                                OutputKind::Web => "🌐",
                            },
                            cfg.name
                        );
                        let mut open = self.outputs[i].open;
                        if ui.checkbox(&mut open, label).changed() {
                            self.set_output_open(i, open);
                        }
                    }
                    ui.separator();
                    if ui.button("Alle Ausgaben an").clicked() {
                        self.set_all_outputs(true);
                    }
                    if ui.button("Alle Ausgaben aus").clicked() {
                        self.set_all_outputs(false);
                    }
                    if ui.button("Vollbild an/aus (F11)").clicked() {
                        self.toggle_fullscreen();
                    }
                    ui.separator();
                    if ui.button("Ausgaben einrichten…").clicked() {
                        self.monitors = crate::monitors::list();
                        self.settings_open = true;
                        self.settings_tab_outputs = true;
                    }
                });
                ui.menu_button("Extras", |ui| {
                    if ui.button("Einstellungen…").clicked() {
                        self.settings_open = true;
                    }
                    if ui
                        .button("📖 Anleitung öffnen")
                        .on_hover_text("Öffnet die Bedienungsanleitung im Browser")
                        .clicked()
                    {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(MANUAL_URL));
                    }
                    if ui.button("Tastenkürzel…").clicked() {
                        self.help_open = true;
                    }
                    if ui.button("Liedbericht (CCLI / VG Musikedition)…").clicked() {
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
                });
                let about = if self.about.update_available() {
                    RichText::new("Über (Update verfügbar)").color(UPDATE_GREEN)
                } else {
                    RichText::new("Über")
                };
                if ui
                    .button(about)
                    .on_hover_text("Version, Projektseite und Updates")
                    .clicked()
                {
                    self.about.open = true;
                }
            });
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let any_open = self.any_output_open();
                let out_label = if any_open {
                    "📺 Ausgabe: AN"
                } else {
                    "📺 Ausgabe: AUS"
                };
                if ui
                    .selectable_label(any_open, out_label)
                    .on_hover_text(
                        "Alle Ausgaben (Beamer-Fenster und NDI) an/aus – einzeln im Menü „Ausgabe“",
                    )
                    .clicked()
                {
                    self.set_all_outputs(!any_open);
                }
                if ui
                    .selectable_label(self.any_window_fullscreen(), "⛶ Vollbild")
                    .on_hover_text("F11 – vorher Fenster auf den Beamer ziehen")
                    .clicked()
                {
                    self.toggle_fullscreen();
                }
                if ui
                    .selectable_label(self.stage.open, "🎤 Stage-Monitor")
                    .on_hover_text("Bühnenbildschirm für Band und Sprecher")
                    .clicked()
                {
                    self.stage.open = !self.stage.open;
                    self.stage.fullscreen = false;
                }
                ui.separator();
                self.mode_buttons(ui);
                if ui
                    .selectable_label(self.presentation.clock_overlay, "◷ Uhr")
                    .on_hover_text("U – Uhrzeit (und Datum) auf dem Beamer einblenden")
                    .clicked()
                {
                    self.presentation.clock_overlay = !self.presentation.clock_overlay;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (text, color) = match self.presentation.mode {
                        DisplayMode::Black => ("SCHWARZ", Color32::GRAY),
                        DisplayMode::BackgroundOnly => {
                            ("TEXT AUS", Color32::from_rgb(230, 160, 40))
                        }
                        DisplayMode::Logo => ("LOGO", Color32::from_rgb(90, 150, 255)),
                        DisplayMode::Normal if self.presentation.item.is_some() => {
                            ("● LIVE", LIVE_RED)
                        }
                        DisplayMode::Normal => ("bereit", Color32::GRAY),
                    };
                    ui.label(RichText::new(text).strong().color(color).size(16.0));
                });
            });
            ui.add_space(2.0);
        });
    }

    fn mode_buttons(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.presentation;
        for (mode, label, hint) in [
            (DisplayMode::Black, "■ Schwarz", "B – alles schwarz"),
            (
                DisplayMode::BackgroundOnly,
                "▭ Text aus",
                "T – nur Hintergrund",
            ),
            (DisplayMode::Logo, "★ Logo", "L – Logo/Begrüßung"),
        ] {
            if ui
                .selectable_label(p.mode == mode, label)
                .on_hover_text(hint)
                .clicked()
            {
                p.toggle(mode);
            }
        }
        if p.overlay.is_some() && ui.button("✖ Einblendung aus").clicked() {
            p.overlay = None;
        }
    }

    /// Menu "Einfügen": new items go behind the selected one.
    fn insert_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Bibel…").clicked() {
            self.bible_dialog = Some(BibleDialog::new(self.settings.bible.clone()));
        }
        if ui.button("Text…").clicked() {
            self.text_dialog = Some(TextDialog::new(false));
        }
        if ui.button("Bild…").clicked() {
            self.pick_image();
        }
        if ui
            .button("Diashow…")
            .on_hover_text("Mehrere Bilder als ein Element, auf Wunsch automatisch weiterschalten")
            .clicked()
            && let Some(paths) = self.pick_image_paths()
        {
            let title = format!("Diashow ({} Bilder)", paths.len());
            self.add_item(ScheduleItem::Slideshow {
                paths,
                title,
                seconds: 0,
            });
        }
        ui.separator();
        if ui
            .button("Video…")
            .on_hover_text("Videodatei; läuft, sobald sie live ist")
            .clicked()
            && let Some(path) = pick_file("Videos", VIDEO_EXTENSIONS)
        {
            let title = file_title(&path);
            self.add_item(ScheduleItem::Video {
                path,
                title,
                looped: false,
                muted: false,
                auto_next: false,
            });
        }
        if ui
                .button("Musik…")
                .on_hover_text("Musikdatei; startet, sobald sie live ist, und läuft beim Weiterschalten im Hintergrund weiter")
                .clicked()
                && let Some(path) = pick_file("Musik", AUDIO_EXTENSIONS)
            {
                let title = file_title(&path);
                self.add_item(ScheduleItem::Audio { path, title, looped: false });
            }
        ui.separator();
        if ui.button("Überschrift…").clicked() {
            self.text_dialog = Some(TextDialog::new(true));
        }
        if ui
            .button("PDF / PowerPoint…")
            .on_hover_text(
                "PDF, PowerPoint (.pptx/.ppt), Keynote oder Impress – jede Seite wird eine Folie",
            )
            .clicked()
            && let Some(path) = self.pick_document_path()
        {
            let title = file_title(&path);
            self.add_item(ScheduleItem::Document { path, title });
        }
        if ui
            .button("Kamera…")
            .on_hover_text("Webcam, Capture-Karte oder OBS Virtual Camera")
            .clicked()
        {
            self.camera_dialog = Some(CameraDialog::new(&mut self.cameras));
        }
        if ui
            .button("Countdown…")
            .on_hover_text("Zählt für die Gemeinde herunter, z. B. bis zum Beginn")
            .clicked()
        {
            self.countdown_dialog = Some(Default::default());
        }
        if ui
            .button("Eigene Folien…")
            .on_hover_text("Folien frei gestalten: Text, Formen und Bilder")
            .clicked()
        {
            self.designer = Some(crate::ui::designer::Designer::new());
        }
        if ui
            .button("Uhr")
            .on_hover_text("Große Uhr mit Datum, z. B. vor Gottesdienstbeginn")
            .clicked()
        {
            self.add_item(ScheduleItem::Clock {
                title: "Uhr".into(),
            });
        }
    }

    fn file_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button("Neuer Ablauf").clicked() {
            self.autosave_now();
            if self.schedule_dirty {
                self.confirm_new = true;
            } else {
                self.new_schedule();
            }
        }
        if ui.button("Ablauf öffnen…").clicked()
            && let Some(p) = rfd::FileDialog::new()
                .add_filter("Ablaufplan", &["ssplan", "col"])
                .set_directory(self.settings.plans_dir())
                .pick_file()
        {
            self.open_schedule(&p);
        }
        if ui.button("Ablauf aus ChurchTools…").clicked() {
            self.churchtools.open = true;
        }
        if ui.button("Ablauf speichern").clicked() {
            self.save_schedule(None);
        }
        if ui.button("Ablauf speichern unter…").clicked()
            && let Some(p) = rfd::FileDialog::new()
                .add_filter("SongStreamer-Ablauf", &["ssplan"])
                .set_directory(self.settings.plans_dir())
                .set_file_name("Gottesdienst.ssplan")
                .save_file()
        {
            self.save_schedule(Some(p));
        }
        if ui.button("SongBeamer-Ablauf importieren (.col)…").clicked()
            && let Some(p) = rfd::FileDialog::new()
                .add_filter("SongBeamer-Ablauf", &["col"])
                .pick_file()
        {
            self.open_schedule(&p);
        }
        ui.separator();
        ui.menu_button("Als PDF speichern", |ui| {
            if ui.button("Ablaufplan mit Notizen…").clicked() {
                self.export_schedule_pdf();
            }
            if ui.button("Liedblätter mit Akkorden…").clicked() {
                self.export_songs_pdf(true);
            }
            if ui.button("Liedblätter nur Text…").clicked() {
                self.export_songs_pdf(false);
            }
        });
        ui.separator();
        if ui.button("Beenden").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    pub fn new_schedule(&mut self) {
        self.schedule = Default::default();
        self.schedule_path = None;
        self.schedule_dirty = false;
        self.settings.last_schedule = None;
        self.presentation = Default::default();
        self.selected = None;
        self.rebuild_slides();
    }

    // ------------------------------------------------------------ status bar

    pub fn status_bar(&mut self, ui: &mut egui::Ui) {
        Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.weak(
                        "←/→ Folie · Strg+↑/↓ Element · 1–0 Folie 1–10 · R Refrain · B/T/L · Esc",
                    );
                });
            });
        });
    }

    // ------------------------------------------------------------ schedule + library

    pub fn schedule_panel(&mut self, ui: &mut egui::Ui) {
        Panel::left("left_panel")
            .resizable(true)
            .default_size(310.0)
            .min_size(240.0)
            .show(ui, |ui| {
                Panel::bottom("library_panel")
                    .resizable(true)
                    .default_size(380.0)
                    .min_size(150.0)
                    .show(ui, |ui| {
                        self.library_section(ui);
                    });
                self.schedule_section(ui);
            });
    }

    fn schedule_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading("Ablaufplan");
            if self.schedule_dirty {
                ui.weak("(geändert)");
            }
        });
        ui.separator();

        let mut action = None;
        let n = self.schedule.items.len();
        ScrollArea::vertical()
            .id_salt("schedule_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if n == 0 {
                    ui.weak("Noch leer. Lieder unten suchen und mit + hinzufügen, alles andere über das Menü „Einfügen“.");
                }
                for (i, item) in self.schedule.items.iter().enumerate() {
                    let is_live = self.presentation.item == Some(i);
                    let is_sel = self.selected == Some(i);
                    let error = self.slides.get(i).and_then(|r| r.as_ref().err());
                    let mut text = RichText::new(format!("{}  {}", item.icon(), item.title()));
                    if matches!(item.item, ScheduleItem::Header { .. }) {
                        text = text.strong().color(Color32::from_rgb(150, 190, 255));
                    }
                    match error {
                        Some(e) if e.pending => text = text.italics().color(Color32::GRAY),
                        Some(_) => text = text.color(Color32::LIGHT_RED),
                        None => {}
                    }
                    if is_live {
                        text = text.strong();
                    }
                    let resp = ui
                        .horizontal(|ui| {
                            ui.label(
                                RichText::new(if is_live { "●" } else { " " }).color(LIVE_RED),
                            );
                            ui.add(egui::Button::selectable(is_sel, text).truncate())
                        })
                        .inner;
                    let resp = match error {
                        Some(e) => resp.on_hover_text(&e.message),
                        None => resp,
                    };
                    if resp.clicked() {
                        action = Some(ScheduleAction::Select(i));
                    }
                    if resp.double_clicked() {
                        action = Some(ScheduleAction::GoLive(i));
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Live schalten").clicked() {
                            action = Some(ScheduleAction::GoLive(i));
                        }
                        if ui.button("Bearbeiten").clicked() {
                            action = Some(ScheduleAction::Edit(i));
                        }
                        if i > 0 && ui.button("Nach oben").clicked() {
                            action = Some(ScheduleAction::Move(i, i - 1));
                        }
                        if i + 1 < n && ui.button("Nach unten").clicked() {
                            action = Some(ScheduleAction::Move(i, i + 1));
                        }
                        if ui.button("Entfernen").clicked() {
                            action = Some(ScheduleAction::Remove(i));
                        }
                    });
                }
                if let Some(sel) = self.selected.filter(|s| *s < n) {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(sel > 0, egui::Button::new("⬆"))
                            .on_hover_text("Nach oben")
                            .clicked()
                        {
                            action = Some(ScheduleAction::Move(sel, sel - 1));
                        }
                        if ui
                            .add_enabled(sel + 1 < n, egui::Button::new("⬇"))
                            .on_hover_text("Nach unten")
                            .clicked()
                        {
                            action = Some(ScheduleAction::Move(sel, sel + 1));
                        }
                        if ui.button("Bearb.").on_hover_text("Bearbeiten").clicked() {
                            action = Some(ScheduleAction::Edit(sel));
                        }
                        if ui
                            .button("🗑")
                            .on_hover_text("Aus dem Ablauf entfernen")
                            .clicked()
                        {
                            action = Some(ScheduleAction::Remove(sel));
                        }
                    });
                }
            });

        match action {
            Some(ScheduleAction::Select(i)) => self.selected = Some(i),
            Some(ScheduleAction::GoLive(i)) => {
                if self.slides_of(i).is_empty() {
                    self.selected = Some(i);
                } else {
                    self.go_live(i, 0);
                }
            }
            Some(ScheduleAction::Move(a, b)) => self.move_item(a, b),
            Some(ScheduleAction::Remove(i)) => self.remove_item(i),
            Some(ScheduleAction::Edit(i)) => self.edit_item(i),
            None => {}
        }
    }

    pub fn edit_item(&mut self, i: usize) {
        self.selected = Some(i);
        match self.schedule.items.get(i).map(|e| e.item.clone()) {
            Some(ScheduleItem::Song { path, .. }) => {
                let song = self
                    .library
                    .get_by_path(&path)
                    .cloned()
                    .or_else(|| songstreamer_core::sng::load(&path).ok());
                match song {
                    Some(s) => self.editor = Some(SongEditor::from_song(s)),
                    None => self.status = format!("Lied nicht gefunden: {}", path.display()),
                }
            }
            Some(ScheduleItem::Text { title, body }) => {
                let mut d = TextDialog::new(false);
                d.title = title;
                d.body = body;
                d.edit_index = Some(i);
                self.text_dialog = Some(d);
            }
            Some(ScheduleItem::Header { title }) => {
                let mut d = TextDialog::new(true);
                d.title = title;
                d.edit_index = Some(i);
                self.text_dialog = Some(d);
            }
            Some(ScheduleItem::Bible {
                reference,
                bible,
                parallel,
            }) => {
                let mut d = BibleDialog::new(Some(bible));
                d.reference = reference;
                d.parallel = parallel;
                d.edit_index = Some(i);
                self.bible_dialog = Some(d);
            }
            Some(ScheduleItem::Document { .. }) => {
                if let Some(path) = self.pick_document_path() {
                    let title = file_title(&path);
                    *self.schedule.items[i] = ScheduleItem::Document { path, title };
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
            }
            Some(ScheduleItem::Camera { device, .. }) => {
                let mut d = CameraDialog::new(&mut self.cameras);
                d.device = Some(device);
                d.edit_index = Some(i);
                self.camera_dialog = Some(d);
            }
            Some(ScheduleItem::Slideshow { title, seconds, .. }) => {
                if let Some(paths) = self.pick_image_paths() {
                    *self.schedule.items[i] = ScheduleItem::Slideshow {
                        paths,
                        title,
                        seconds,
                    };
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
            }
            Some(ScheduleItem::Video {
                looped,
                muted,
                auto_next,
                ..
            }) => {
                if let Some(path) = pick_file("Videos", VIDEO_EXTENSIONS) {
                    let title = file_title(&path);
                    *self.schedule.items[i] = ScheduleItem::Video {
                        path,
                        title,
                        looped,
                        muted,
                        auto_next,
                    };
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
            }
            Some(ScheduleItem::Audio { looped, .. }) => {
                if let Some(path) = pick_file("Musik", AUDIO_EXTENSIONS) {
                    let title = file_title(&path);
                    *self.schedule.items[i] = ScheduleItem::Audio {
                        path,
                        title,
                        looped,
                    };
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
            }
            Some(ScheduleItem::Design { title, slides }) => {
                self.designer = Some(crate::ui::designer::Designer::edit(i, title, slides));
            }
            Some(ScheduleItem::Countdown {
                title,
                until,
                minutes,
                auto_next,
            }) => {
                self.countdown_dialog = Some(crate::ui::dialogs::CountdownDialog {
                    by_time: !until.is_empty(),
                    title,
                    until,
                    minutes: minutes.max(1),
                    auto_next,
                    edit_index: Some(i),
                });
            }
            Some(ScheduleItem::Clock { .. }) => {
                self.status = "Uhr-Darstellung: Extras → Einstellungen → Uhr".into();
            }
            Some(ScheduleItem::Image { .. }) => {
                if let Some(path) = self.pick_image_path() {
                    let title = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    *self.schedule.items[i] = ScheduleItem::Image { path, title };
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
            }
            None => {}
        }
    }

    fn pick_document_path(&self) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new()
            .add_filter("PDF und Präsentationen", DOCUMENT_EXTENSIONS)
            .pick_file()
            .filter(|p| is_document_path(p))
    }

    fn pick_image_path(&self) -> Option<std::path::PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Bilder", &["jpg", "jpeg", "png", "bmp", "gif", "webp"])
            .set_directory(self.settings.backgrounds_dir())
            .pick_file()
            .filter(|p| is_image_path(p))
    }

    fn pick_image_paths(&self) -> Option<Vec<std::path::PathBuf>> {
        let mut paths: Vec<_> = rfd::FileDialog::new()
            .add_filter("Bilder", &["jpg", "jpeg", "png", "bmp", "gif", "webp"])
            .set_directory(self.settings.backgrounds_dir())
            .pick_files()?
            .into_iter()
            .filter(|p| is_image_path(p))
            .collect();
        paths.sort();
        (!paths.is_empty()).then_some(paths)
    }

    fn pick_image(&mut self) {
        if let Some(path) = self.pick_image_path() {
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.add_item(ScheduleItem::Image { path, title });
        }
    }

    fn library_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.heading("Lieder");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("+ Neues Lied").clicked() {
                    self.editor = Some(SongEditor::new_song());
                }
            });
        });
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text("🔍 Titel oder Text suchen…")
                .desired_width(f32::INFINITY),
        );
        let hits = self.library.search(&self.search);
        ui.weak(format!(
            "{} von {} Liedern",
            hits.len(),
            self.library.entries.len()
        ));

        let mut add = None;
        let mut edit = None;
        let lang = self.settings.main_language;
        ScrollArea::vertical()
            .id_salt("library_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for idx in hits {
                    let entry = &self.library.entries[idx];
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text("Zum Ablauf hinzufügen")
                            .clicked()
                        {
                            add = Some(idx);
                        }
                        if ui
                            .small_button("Bearb.")
                            .on_hover_text("Bearbeiten")
                            .clicked()
                        {
                            edit = Some(idx);
                        }
                        let resp = ui
                            .add(
                                egui::Label::new(entry.song.title_in(lang))
                                    .truncate()
                                    .sense(Sense::click()),
                            )
                            .on_hover_ui(|ui| {
                                let preview: Vec<String> = entry
                                    .song
                                    .parts
                                    .first()
                                    .and_then(|p| p.slides.first())
                                    .map(|s| {
                                        entry
                                            .song
                                            .display_lines(s, self.settings.main_language)
                                            .primary
                                    })
                                    .unwrap_or_default();
                                ui.strong(entry.song.title_in(lang));
                                if entry.song.lang_count() >= 2 {
                                    ui.weak(entry.song.title_in(if lang == 1 { 2 } else { 1 }));
                                }
                                if let Some(a) = entry.song.author() {
                                    ui.weak(a);
                                }
                                ui.label(preview.join("\n"));
                                ui.weak("Doppelklick: zum Ablauf hinzufügen");
                            });
                        if resp.double_clicked() {
                            add = Some(idx);
                        }
                    });
                }
            });
        if let Some(idx) = add {
            let song = &self.library.entries[idx].song;
            if let Some(path) = song.path.clone() {
                let title = song.title_in(self.settings.main_language);
                self.add_item(ScheduleItem::Song { path, title });
            }
        }
        if let Some(idx) = edit {
            self.editor = Some(SongEditor::from_song(
                self.library.entries[idx].song.clone(),
            ));
        }
    }

    // ------------------------------------------------------------ slide grid

    pub fn slides_panel(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(sel) = self.selected.filter(|s| *s < self.schedule.items.len()) else {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.heading("Willkommen bei SongStreamer");
                    ui.add_space(8.0);
                    ui.label(
                        "1. Links unten ein Lied suchen und mit + in den Ablaufplan übernehmen.",
                    );
                    ui.label("2. Element im Ablaufplan anklicken – hier erscheinen seine Folien.");
                    ui.label("3. Folie anklicken = live. Weiter mit Pfeiltasten oder Leertaste.");
                    ui.label(
                        "4. „📺 Ausgabe“ öffnen, Fenster auf den Beamer ziehen, F11 für Vollbild.",
                    );
                });
                return;
            };
            let item = self.schedule.items[sel].item.clone();
            ui.horizontal(|ui| {
                ui.heading(format!("{}  {}", item.icon(), item.title()));
                if !matches!(item, ScheduleItem::Header { .. }) && ui.button("Bearbeiten").clicked()
                {
                    self.edit_item(sel);
                }
                if let ScheduleItem::Slideshow { seconds, .. } = &item {
                    let mut s = *seconds;
                    ui.label("Automatisch weiter alle");
                    if ui
                        .add(egui::DragValue::new(&mut s).range(0..=600).suffix(" s"))
                        .on_hover_text("0 = von Hand weiterschalten; sonst läuft die Diashow in Schleife")
                        .changed()
                        && let Some(ScheduleItem::Slideshow { seconds, .. }) =
                            self.schedule.items.get_mut(sel).map(|e| &mut e.item)
                    {
                        *seconds = s;
                        self.schedule_dirty = true;
                    }
                }
            });
            self.media_item_options(ui, sel);
            self.transpose_controls(ui, sel);
            self.entry_options(ui, sel);
            ui.separator();

            let slides = match self.slides.get(sel) {
                Some(Ok(s)) => s.clone(),
                Some(Err(e)) if e.pending => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(&e.message);
                    });
                    ui.weak("Präsentationen werden dafür in PDF umgewandelt; das kann bei großen Dateien etwas dauern.");
                    return;
                }
                Some(Err(e)) => {
                    let e = e.clone();
                    ui.colored_label(Color32::LIGHT_RED, &e.message);
                    if let ScheduleItem::Document { path, .. } = &item
                        && ui.button("Erneut versuchen").clicked()
                    {
                        self.docs.retry(path);
                        self.rebuild_slides();
                    }
                    return;
                }
                None => return,
            };
            if slides.is_empty() {
                ui.weak("Überschrift – keine Folien. Überschriften gliedern nur den Ablauf.");
                return;
            }

            ui.horizontal(|ui| {
                ui.weak("Kachelgröße");
                ui.add(egui::Slider::new(&mut self.tile_width, 140.0..=420.0).show_value(false));
            });
            let ctx = ui.ctx().clone();
            let tile_w = self.tile_width;
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        for (idx, slide) in slides.iter().enumerate() {
                            let size = Vec2::new(tile_w, tile_w * 9.0 / 16.0 + 22.0);
                            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let thumb = egui::Rect::from_min_size(
                                rect.min,
                                vec2(tile_w, tile_w * 9.0 / 16.0),
                            );
                            let painter = ui.painter().clone();
                            self.paint_slide(&ctx, &painter, thumb, Some(slide));
                            let live = self.presentation.item == Some(sel)
                                && self.presentation.slide == idx;
                            tile_border(&painter, thumb, live, resp.hovered());
                            painter.text(
                                egui::pos2(rect.left() + 2.0, thumb.bottom() + 4.0),
                                egui::Align2::LEFT_TOP,
                                format!("{}  {}", idx + 1, slide.label),
                                egui::FontId::proportional(13.0),
                                if live {
                                    LIVE_RED
                                } else {
                                    ui.visuals().text_color()
                                },
                            );
                            if resp.clicked() {
                                self.go_live(sel, idx);
                            }
                        }
                    });
                });
        });
    }

    // ------------------------------------------------------------ media

    /// Options of video and music items, shown above their slide.
    fn media_item_options(&mut self, ui: &mut egui::Ui, sel: usize) {
        let mut changed = false;
        match self.schedule.items.get_mut(sel).map(|e| &mut e.item) {
            Some(ScheduleItem::Video {
                looped,
                muted,
                auto_next,
                ..
            }) => {
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(looped, "Schleife").changed();
                    changed |= ui.checkbox(muted, "ohne Ton").changed();
                    changed |= ui
                        .add_enabled(!*looped, egui::Checkbox::new(auto_next, "danach weiter"))
                        .on_hover_text("Am Ende automatisch zur nächsten Folie")
                        .changed();
                });
                if !self.media.has_ffmpeg() {
                    ui.colored_label(Color32::from_rgb(230, 160, 40), crate::media::FFMPEG_HINT);
                }
            }
            Some(ScheduleItem::Audio { looped, .. }) => {
                changed |= ui.checkbox(looped, "Schleife").changed();
            }
            _ => {}
        }
        if changed {
            self.schedule_dirty = true;
            self.rebuild_slides();
        }
    }

    /// Player for the live video and the running music.
    fn media_controls(&mut self, ui: &mut egui::Ui) {
        use crate::media::format_time;
        let ctx = ui.ctx().clone();
        if let Some(e) = self
            .media
            .error
            .clone()
            .or(self.media.sound_error().map(str::to_string))
        {
            ui.colored_label(Color32::from_rgb(230, 120, 80), e);
        }
        let video = self
            .media
            .live()
            .map(|p| (p.position(), p.info.duration, p.is_paused(), p.ended()));
        let music = self.media.music.as_ref().map(|m| {
            (
                m.title.clone(),
                m.position().as_secs_f64(),
                m.duration.map(|d| d.as_secs_f64()),
                m.is_paused(),
            )
        });
        if video.is_none() && music.is_none() {
            return;
        }
        ui.add_space(6.0);
        let slider = |ui: &mut egui::Ui, pos: f64, dur: Option<f64>| -> Option<f64> {
            let Some(d) = dur else {
                ui.monospace(format_time(pos));
                return None;
            };
            let mut p = pos.min(d);
            ui.spacing_mut().slider_width = (ui.available_width() - 100.0).max(60.0);
            let r = ui.add(egui::Slider::new(&mut p, 0.0..=d).show_value(false));
            ui.monospace(format!("{} / {}", format_time(p), format_time(d)));
            // Jump when the handle is released or the bar was clicked.
            (r.drag_stopped() || r.clicked()).then_some(p)
        };
        if let Some((pos, dur, paused, ended)) = video {
            ui.horizontal(|ui| {
                ui.label("▶ Video");
                let icon = if paused { "Fortsetzen" } else { "Pause" };
                if ui
                    .add_enabled(!ended, egui::Button::new(icon))
                    .on_hover_text("P")
                    .clicked()
                {
                    self.media.toggle_live();
                }
                if ui.button("Von vorn").clicked() {
                    self.media.seek_live(&ctx, 0.0);
                }
            });
            ui.horizontal(|ui| {
                if let Some(t) = slider(ui, pos, dur) {
                    self.media.seek_live(&ctx, t);
                }
            });
        }
        if let Some((title, pos, dur, paused)) = music {
            ui.horizontal(|ui| {
                ui.label(format!("♫ {title}"));
                if ui
                    .button(if paused { "Fortsetzen" } else { "Pause" })
                    .clicked()
                    && let Some(m) = &self.media.music
                {
                    m.toggle();
                }
                if ui
                    .button("Ausblenden")
                    .on_hover_text("Musik langsam leiser und aus")
                    .clicked()
                {
                    self.media.stop_music();
                }
            });
            ui.horizontal(|ui| {
                if let Some(t) = slider(ui, pos, dur)
                    && let Some(m) = &self.media.music
                {
                    m.seek(t);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Lautstärke");
            let mut v = self.media.volume * 100.0;
            if ui
                .add(
                    egui::Slider::new(&mut v, 0.0..=100.0)
                        .suffix(" %")
                        .fixed_decimals(0),
                )
                .changed()
            {
                self.media.volume = v / 100.0;
            }
        });
    }

    // ------------------------------------------------------------ note, arrangement

    /// Settings every schedule entry can have.
    fn entry_options(&mut self, ui: &mut egui::Ui, sel: usize) {
        let arrangements: Vec<String> = match &self.schedule.items[sel].item {
            ScheduleItem::Song { path, .. } => self
                .library
                .get_by_path(path)
                .map(|s| s.arrangements().into_iter().map(|(n, _)| n).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let entry = &mut self.schedule.items[sel];
        let before = entry.clone();
        if !arrangements.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Arrangement");
                egui::ComboBox::from_id_salt("arrangement")
                    .selected_text(entry.arrangement.as_deref().unwrap_or("Standard"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut entry.arrangement, None, "Standard");
                        for a in &arrangements {
                            ui.selectable_value(&mut entry.arrangement, Some(a.clone()), a);
                        }
                    });
            });
        }
        if !self.settings.templates.is_empty() {
            ui.horizontal(|ui| {
                ui.label("Vorlage");
                egui::ComboBox::from_id_salt("entry_template")
                    .selected_text(entry.template.as_deref().unwrap_or("Standard"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut entry.template, None, "Standard");
                        for t in &self.settings.templates {
                            ui.selectable_value(&mut entry.template, Some(t.name.clone()), &t.name);
                        }
                    });
            });
        }
        ui.horizontal(|ui| {
            ui.label("Notiz");
            ui.add(
                egui::TextEdit::singleline(&mut entry.note)
                    .hint_text("nur für Technik, Bühne und Ausdruck")
                    .desired_width(f32::INFINITY),
            );
        });
        if *entry != before {
            let rebuild =
                entry.arrangement != before.arrangement || entry.template != before.template;
            self.schedule_dirty = true;
            if rebuild {
                self.rebuild_slides();
            }
        }
    }

    /// Change the background during the service, whatever slide is live.
    fn background_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Hintergrund");
            let name = self
                .live_background
                .as_deref()
                .map_or("wie geplant".into(), file_title);
            ui.menu_button(name, |ui| {
                if ui.button("wie geplant").clicked() {
                    self.live_background = None;
                }
                let mut files: Vec<_> = std::fs::read_dir(self.settings.backgrounds_dir())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        !p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                            && (is_image_path(p) || is_video_path(p))
                    })
                    .collect();
                files.sort();
                ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    for p in files {
                        if ui.button(file_title(&p)).clicked() {
                            self.live_background = Some(p);
                        }
                    }
                });
                ui.separator();
                if ui.button("Datei wählen…").clicked()
                    && let Some(p) = pick_file(
                        "Bilder und Videos",
                        crate::ui::dialogs::BACKGROUND_EXTENSIONS,
                    )
                {
                    self.live_background = Some(p);
                }
            });
        });
    }

    /// Pick a message template and fill in its fields.
    fn message_templates(&mut self, ui: &mut egui::Ui) {
        use songstreamer_core::messages;
        let list: Vec<String> = self
            .settings
            .messages
            .iter()
            .filter(|m| !m.trim().is_empty())
            .cloned()
            .collect();
        if list.is_empty() {
            return;
        }
        let mut changed = false;
        egui::ComboBox::from_id_salt("message_template")
            .selected_text(if self.message_template.is_empty() {
                "Vorlage wählen…"
            } else {
                &self.message_template
            })
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                for m in list {
                    if ui
                        .selectable_label(self.message_template == m, &m)
                        .clicked()
                    {
                        self.message_template = m;
                        self.message_values = messages::placeholders(&self.message_template)
                            .into_iter()
                            .map(|p| (p, String::new()))
                            .collect();
                        changed = true;
                    }
                }
            });
        for (name, value) in &mut self.message_values {
            ui.horizontal(|ui| {
                ui.label(name.as_str());
                changed |= ui
                    .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
                    .changed();
            });
        }
        if changed {
            self.overlay_input = messages::fill(&self.message_template, &self.message_values);
        }
    }

    // ------------------------------------------------------------ chords

    /// Key and transposition of the selected song (only for songs with chords).
    fn transpose_controls(&mut self, ui: &mut egui::Ui, sel: usize) {
        use songstreamer_core::chords;
        let Some(ScheduleItem::Song { path, .. }) = self.schedule.items.get(sel).map(|e| &e.item)
        else {
            return;
        };
        let Some(song) = self
            .library
            .get_by_path(path)
            .filter(|s| chords::has_chords(s))
        else {
            return;
        };
        let steps = song.transpose_steps();
        let mut new = steps;
        let key = chords::song_key(song).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label("Tonart");
            if ui.button("−").on_hover_text("Halbton tiefer").clicked() {
                new -= 1;
            }
            let flats = chords::key_uses_flats(&chords::transpose(&key, steps, false));
            ui.strong(chords::transpose(&key, steps, flats));
            if ui.button("+").on_hover_text("Halbton höher").clicked() {
                new += 1;
            }
            if steps != 0 {
                ui.weak(format!("({steps:+} Halbtöne, Original {key})"));
                if ui.button("Original").clicked() {
                    new = 0;
                }
            }
        });
        if new != steps {
            let mut song = song.clone();
            // 12 half tones are the same key again.
            let new = if new.abs() > 11 { 0 } else { new };
            if new == 0 {
                song.remove_header("Transpose");
            } else {
                song.set_header("Transpose", &new.to_string());
            }
            if let Some(p) = song.path.clone()
                && let Err(e) = songstreamer_core::sng::save(&song, &p)
            {
                self.status = format!("Tonart nicht gespeichert: {e}");
            }
            self.library.upsert(song);
            self.rebuild_slides();
        }
    }

    fn export_songs_pdf(&mut self, with_chords: bool) {
        let mut seen = Vec::new();
        let songs: Vec<_> = self
            .schedule
            .items
            .iter()
            .filter_map(|e| match &e.item {
                ScheduleItem::Song { path, .. } if !seen.contains(path) => {
                    seen.push(path.clone());
                    self.library.get_by_path(path)
                }
                _ => None,
            })
            .collect();
        if songs.is_empty() {
            self.status = "Im Ablauf ist noch kein Lied.".into();
            return;
        }
        let pdf =
            songstreamer_core::sheets::songs_pdf(&songs, self.settings.main_language, with_chords);
        self.save_pdf("Liedblätter.pdf", &pdf);
    }

    fn export_schedule_pdf(&mut self) {
        let title = self
            .schedule_path
            .as_ref()
            .map_or("Ablaufplan".into(), |p| file_title(p));
        let pdf = songstreamer_core::sheets::schedule_pdf(&title, &self.schedule.items);
        self.save_pdf(&format!("{title}.pdf"), &pdf);
    }

    fn save_pdf(&mut self, name: &str, data: &[u8]) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .set_directory(self.settings.plans_dir())
            .set_file_name(name)
            .save_file()
        {
            self.status = match std::fs::write(&path, data) {
                Ok(()) => format!("Gespeichert: {}", path.display()),
                Err(e) => format!("PDF: {e}"),
            };
        }
    }

    // ------------------------------------------------------------ stage controls

    fn stage_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Stage-Monitor").strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button(if self.stage.fullscreen {
                        "Vollbild aus"
                    } else {
                        "Vollbild"
                    })
                    .clicked()
                {
                    self.stage.toggle_fullscreen();
                }
                if ui
                    .small_button(if self.stage.open {
                        "Schließen"
                    } else {
                        "Öffnen"
                    })
                    .clicked()
                {
                    self.stage.open = !self.stage.open;
                    self.stage.fullscreen = false;
                }
            });
        });
        ui.collapsing("Anzeige", |ui| {
            let l = &mut self.settings.stage;
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut l.chords, "Akkorde");
                ui.checkbox(&mut l.next, "nächste Folie");
                ui.checkbox(&mut l.notes, "Notizen");
                ui.checkbox(&mut l.clock, "Uhr");
                ui.checkbox(&mut l.countdown, "Countdown");
            });
            ui.add(
                egui::Slider::new(&mut l.text_percent, 50..=200)
                    .suffix(" %")
                    .text("Schrift"),
            );
            ui.add_enabled(
                l.next,
                egui::Slider::new(&mut l.split_percent, 40..=85)
                    .suffix(" %")
                    .text("Breite Jetzt"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Countdown");
            ui.add_enabled(
                self.stage.remaining_secs().is_none(),
                egui::DragValue::new(&mut self.stage.countdown_minutes)
                    .range(1..=180)
                    .suffix(" min"),
            );
            if self.stage.is_running() {
                if ui.button("⏸").on_hover_text("Anhalten").clicked() {
                    self.stage.pause();
                }
            } else if ui
                .button("▶")
                .on_hover_text("Starten / fortsetzen")
                .clicked()
            {
                self.stage.start();
            }
            if ui
                .add_enabled(
                    self.stage.remaining_secs().is_some(),
                    egui::Button::new("↺"),
                )
                .on_hover_text("Zurücksetzen")
                .clicked()
            {
                self.stage.reset();
            }
            if let Some(secs) = self.stage.remaining_secs() {
                ui.label(
                    RichText::new(crate::stage::format_countdown(secs))
                        .monospace()
                        .strong()
                        .color(crate::stage::countdown_color(secs)),
                );
            }
        });
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.stage.message_input)
                .hint_text("Nachricht an die Bühne, z. B. „Noch 5 Minuten“")
                .desired_width(f32::INFINITY),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            if ui.button("Senden").clicked() || enter {
                self.stage.send_message();
            }
            if ui
                .add_enabled(self.stage.message.is_some(), egui::Button::new("Löschen"))
                .clicked()
            {
                self.stage.message = None;
            }
            if let Some(m) = &self.stage.message {
                ui.weak(format!("zeigt: {m}"));
            }
        });
    }

    // ------------------------------------------------------------ live panel

    pub fn live_panel(&mut self, ui: &mut egui::Ui) {
        Panel::right("live_panel")
            .resizable(true)
            .default_size(380.0)
            .min_size(280.0)
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("live_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.live_panel_contents(ui));
            });
    }

    fn live_panel_contents(&mut self, ui: &mut egui::Ui) {
        {
            let ctx = ui.ctx().clone();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Live").color(LIVE_RED));
                if let Some(s) = self.live_slide() {
                    ui.label(&s.label);
                }
            });
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), Sense::hover());
            let painter = ui.painter().clone();
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            self.paint_live(&ctx, &painter, fit_16_9(rect));
            tile_border(&painter, rect, self.presentation.item.is_some(), false);

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let counts = self.slide_counts();
                let adv = self.settings.auto_advance_item;
                let bw = (ui.available_width() - 8.0) / 2.0;
                if ui
                    .add_sized([bw, 32.0], egui::Button::new("◀ Zurück"))
                    .clicked()
                {
                    self.presentation.prev(&counts, adv);
                    self.selected = self.presentation.item.or(self.selected);
                }
                if ui
                    .add_sized([bw, 32.0], egui::Button::new("Weiter ▶"))
                    .clicked()
                {
                    self.presentation.next(&counts, adv);
                    self.selected = self.presentation.item.or(self.selected);
                }
            });

            self.media_controls(ui);
            self.background_controls(ui);

            ui.add_space(8.0);
            ui.label("Nächste Folie");
            let nw = w * 0.6;
            let (nrect, _) = ui.allocate_exact_size(vec2(nw, nw * 9.0 / 16.0), Sense::hover());
            let next = self.next_slide().cloned();
            match &next {
                Some(s) => {
                    self.paint_slide(&ctx, &painter, nrect, Some(s));
                    ui.weak(&s.label);
                }
                None => {
                    painter.rect_filled(nrect, 0.0, Color32::from_gray(25));
                    painter.text(
                        nrect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Ende",
                        egui::FontId::proportional(14.0),
                        Color32::GRAY,
                    );
                }
            }
            tile_border(&painter, nrect, false, false);

            ui.add_space(10.0);
            ui.separator();
            ui.label(RichText::new("Einblendung").strong());
            self.message_templates(ui);
            ui.add(
                egui::TextEdit::multiline(&mut self.overlay_input)
                    .hint_text("z. B. „Die Eltern von Max bitte in den Kinderraum“")
                    .desired_rows(2)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                if ui.button("▶ Einblenden").clicked() {
                    self.show_overlay();
                }
                ui.checkbox(&mut self.message_ticker, "Lauftext");
                if ui
                    .add_enabled(
                        self.presentation.overlay.is_some(),
                        egui::Button::new("✖ Ausblenden"),
                    )
                    .clicked()
                {
                    self.presentation.overlay = None;
                }
            });

            ui.add_space(10.0);
            ui.separator();
            self.stage_controls(ui);

            ui.add_space(10.0);
            ui.separator();
            for i in 0..self.outputs.len().min(self.settings.outputs.len()) {
                let rt = &self.outputs[i];
                let cfg = &self.settings.outputs[i];
                if let Some(err) = &rt.error {
                    ui.colored_label(
                        egui::Color32::from_rgb(230, 120, 80),
                        format!("{}: {err}", cfg.name),
                    );
                } else if rt.open && cfg.kind == OutputKind::Ndi {
                    let n = rt.ndi.as_ref().map_or(0, |s| s.connections());
                    ui.weak(format!("📡 NDI „{}“ sendet – {n} Empfänger", cfg.name));
                } else if rt.open && cfg.kind == OutputKind::Web && self.web_outputs.error.is_none()
                {
                    let url = crate::web_output::address(self.settings.web_output_port, i + 1);
                    ui.horizontal_wrapped(|ui| {
                        ui.weak(format!("🌐 {}:", cfg.name));
                        ui.hyperlink(url);
                    });
                }
            }
            if let Some(err) = &self.web_outputs.error {
                ui.colored_label(egui::Color32::from_rgb(230, 120, 80), err);
            }
            if !self.any_output_open() {
                ui.weak("Das Ausgabefenster ist geschlossen. Oben „📺 Ausgabe“ öffnen, auf den Beamer ziehen, dann F11 oder Doppelklick für Vollbild.");
            }
        }
    }
}

fn pick_file(name: &str, extensions: &[&str]) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .add_filter(name, extensions)
        .pick_file()
}

fn file_title(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
