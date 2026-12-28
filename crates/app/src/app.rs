// SPDX-License-Identifier: GPL-3.0-or-later
//! Application state, keyboard handling, cross-fade and the projector window.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Key, ViewportBuilder, ViewportCommand, ViewportId};
use songstreamer_core::bible::scan_bibles;
use songstreamer_core::library::Library;
use songstreamer_core::presentation::{DisplayMode, PartKey, Presentation};
use songstreamer_core::schedule::{Schedule, ScheduleEntry, ScheduleItem, is_video_path};
use songstreamer_core::settings::{OutputContent, Settings};
use songstreamer_core::slides::{self, BibleCache, SlideContent, SlideKind, Sources};

use crate::camera::CameraManager;
use crate::docs::DocumentWorker;
use crate::render::{ClockText, Look, Renderer, Scene};
use crate::textures::TextureCache;
use crate::ui::dialogs::{BibleDialog, CameraDialog, SongEditor, TextDialog};

/// Why an item has no slides: a real error, or still being prepared (documents).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemError {
    pub message: String,
    pub pending: bool,
}

pub struct SongStreamerApp {
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub library: Library,
    pub bibles: BibleCache,
    pub bible_list: Vec<(PathBuf, String)>,

    pub schedule: Schedule,
    pub schedule_path: Option<PathBuf>,
    pub schedule_dirty: bool,
    pub history: songstreamer_core::history::History,
    /// Put the cursor into the song search in the next frame.
    pub focus_search: bool,
    pub package_job: Option<std::sync::mpsc::Receiver<crate::menu_actions::PackageDone>>,
    #[cfg(target_os = "macos")]
    pub mac_menu: crate::menu::MacMenu,
    /// When to save the changed schedule automatically.
    autosave_at: Option<std::time::Instant>,
    /// File that was already copied to the backups since it was opened.
    backed_up: Option<PathBuf>,
    /// Slides per schedule item (or an error message), rebuilt on every change.
    pub slides: Vec<Result<Vec<SlideContent>, ItemError>>,
    ctx: egui::Context,
    pub docs: DocumentWorker,
    pub cameras: CameraManager,
    pub browser: crate::browser::Browser,
    pub web_dialog: Option<crate::ui::webpage::WebDialog>,
    pub web_panel: crate::ui::webpage::WebPanel,
    pub media: crate::media::Media,
    /// Live position whose music has been started.
    pub music_started: Option<(usize, usize)>,
    pub camera_dialog: Option<CameraDialog>,
    pub clock: ClockText,
    /// Live position and start of the running countdown slide.
    countdown_live: Option<((usize, usize), std::time::Instant)>,
    /// Shown message and the time it appeared.
    overlay_shown: Option<(String, f64)>,
    pub message_template: String,
    pub message_values: Vec<(String, String)>,
    pub message_ticker: bool,
    pub churchtools: crate::churchtools::ChurchToolsDialog,
    pub about: crate::about::About,
    pub countdown_dialog: Option<crate::ui::dialogs::CountdownDialog>,
    /// Item shown in the slide grid.
    pub selected: Option<usize>,

    pub presentation: Presentation,
    current_scene: Scene,
    previous_scene: Option<(Scene, f64)>,
    pub textures: TextureCache,

    /// Run-time state per configured output (windows and NDI sources).
    pub outputs: Vec<crate::outputs::OutputRuntime>,
    /// Connected screens (refreshed when the output settings are opened).
    pub monitors: Vec<crate::monitors::Monitor>,
    /// GPU access for window-less outputs (NDI).
    pub render_state: Option<eframe::egui_wgpu::RenderState>,

    pub search: String,
    pub overlay_input: String,
    pub editor: Option<SongEditor>,
    pub designer: Option<crate::ui::designer::Designer>,
    /// Background picture or video chosen during the service (None = as planned).
    pub live_background: Option<PathBuf>,
    /// Template being edited in the settings (None = standard look).
    pub edit_template: Option<usize>,
    pub bible_dialog: Option<BibleDialog>,
    pub text_dialog: Option<TextDialog>,
    pub settings_open: bool,
    /// Remote control (OSC, MIDI).
    pub remote: crate::remote::Remote,
    /// Speaker view in the browser.
    pub web: crate::webview::WebView,
    pub web_outputs: crate::web_output::WebOutputs,
    /// Last text written to the OBS text file.
    pub last_text_file: Option<String>,
    /// Song file last recorded in the usage log.
    pub last_logged: Option<PathBuf>,
    /// Open report dialog: (year, quarter).
    pub report: Option<(i32, u8)>,
    /// Live position and the time it went live (for automatic slideshows).
    pub slideshow_clock: ((Option<usize>, usize), f64),
    pub download_watch: crate::songselect::DownloadWatch,
    /// Open the settings window scrolled to the outputs section.
    pub settings_tab_outputs: bool,
    pub help_open: bool,
    pub confirm_new: bool,
    pub tile_width: f32,
    window_title: String,
    pub status: String,
    pub(crate) devshot: Option<crate::devshot::DevShot>,
    pub stage: crate::stage::Stage,
}

impl SongStreamerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (settings_path, mut settings, load_error) = load_settings();
        if settings.data_dir.as_os_str().is_empty() {
            settings.data_dir = default_data_dir();
        }
        let first_run_msg = crate::assets::ensure_data_dirs(&settings);

        crate::fonts::apply(&cc.egui_ctx, settings.custom_font.as_deref());
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let cache_root = directories::ProjectDirs::from("de", "SongStreamer", "SongStreamer")
            .map(|d| d.cache_dir().join("documents"))
            .unwrap_or_else(|| std::env::temp_dir().join("songstreamer-documents"));

        let mut app = SongStreamerApp {
            ctx: cc.egui_ctx.clone(),
            browser: crate::browser::Browser::new(cache_root.with_file_name("browser")),
            web_dialog: None,
            web_panel: Default::default(),
            docs: DocumentWorker::new(cache_root),
            cameras: CameraManager::default(),
            media: Default::default(),
            music_started: None,
            camera_dialog: None,
            clock: ClockText::now(settings.theme.clock_seconds),
            countdown_live: None,
            overlay_shown: None,
            message_template: String::new(),
            message_values: Vec::new(),
            message_ticker: false,
            churchtools: Default::default(),
            about: Default::default(),
            countdown_dialog: None,
            library: Library::scan(&settings.songs_dir()),
            bible_list: scan_bibles(&settings.bibles_dir()),
            settings,
            settings_path,
            bibles: BibleCache::default(),
            schedule: Schedule::default(),
            schedule_path: None,
            schedule_dirty: false,
            history: Default::default(),
            focus_search: false,
            package_job: None,
            #[cfg(target_os = "macos")]
            mac_menu: Default::default(),
            autosave_at: None,
            backed_up: None,
            slides: Vec::new(),
            selected: None,
            presentation: Presentation::default(),
            current_scene: Scene::default(),
            previous_scene: None,
            textures: TextureCache::default(),
            outputs: Vec::new(),
            monitors: crate::monitors::list(),
            render_state: cc.wgpu_render_state.clone(),
            search: String::new(),
            overlay_input: String::new(),
            editor: None,
            designer: None,
            live_background: None,
            edit_template: None,
            bible_dialog: None,
            text_dialog: None,
            settings_open: false,
            remote: crate::remote::Remote::default(),
            web: crate::webview::WebView::default(),
            web_outputs: Default::default(),
            last_text_file: None,
            last_logged: None,
            report: None,
            slideshow_clock: ((None, 0), 0.0),
            download_watch: Default::default(),
            settings_tab_outputs: false,
            help_open: false,
            confirm_new: false,
            tile_width: 220.0,
            window_title: String::new(),
            status: String::new(),
            devshot: crate::devshot::DevShot::from_env(),
            stage: crate::stage::Stage::default(),
        };
        app.sync_outputs();
        if app.settings.bible.is_none() {
            app.settings.bible = app.bible_list.first().map(|(p, _)| p.clone());
        }
        if let Some(last) = app.settings.last_schedule.clone()
            && last.exists()
        {
            app.open_schedule(&last);
        }
        app.status = load_error
            .or(first_run_msg)
            .unwrap_or_else(|| app.library_status());
        app.rebuild_slides();
        if app.devshot.is_some() {
            app.build_demo();
        }
        if app.about.open || (app.devshot.is_none() && app.settings.update_check) {
            app.check_for_updates(&cc.egui_ctx);
        }
        app
    }

    /// Demo schedule for the screenshot developer mode.
    fn build_demo(&mut self) {
        self.new_schedule();
        self.schedule.items.push(
            ScheduleItem::Header {
                title: "Ankommen".into(),
            }
            .into(),
        );
        let songs: Vec<_> = self
            .library
            .entries
            .iter()
            .filter_map(|e| {
                Some((
                    e.song.path.clone()?,
                    e.song.title_in(self.settings.main_language),
                ))
            })
            .collect();
        for (path, title) in songs {
            self.schedule
                .items
                .push(ScheduleItem::Song { path, title }.into());
        }
        if let Some(bible) = self.settings.bible.clone() {
            self.schedule.items.push(
                ScheduleItem::Bible {
                    reference: "Psalm 23".into(),
                    bible,
                    parallel: std::env::var_os("SONGSTREAMER_DEMO_PARALLEL").map(PathBuf::from),
                }
                .into(),
            );
        }
        self.schedule.items.push(
            ScheduleItem::Text {
                title: "Abkündigungen".into(),
                body: "Herzlich willkommen!\n\nNächsten Sonntag: Gemeindefest".into(),
            }
            .into(),
        );
        self.schedule.items.push(
            ScheduleItem::Clock {
                title: "Uhr".into(),
            }
            .into(),
        );
        if let Some(doc) = std::env::var_os("SONGSTREAMER_DEMO_DOC") {
            let path = PathBuf::from(doc);
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.schedule
                .items
                .push(ScheduleItem::Document { path, title }.into());
        }
        // SONGSTREAMER_DEMO_PLAN=file.ssplan: show this schedule instead.
        if let Some(plan) = std::env::var_os("SONGSTREAMER_DEMO_PLAN") {
            match Schedule::load(Path::new(&plan)) {
                Ok(p) => self.schedule = p,
                Err(e) => eprintln!("SONGSTREAMER_DEMO_PLAN: {e}"),
            }
        }
        if let Some(bg) = std::env::var_os("SONGSTREAMER_DEMO_BACKGROUND") {
            self.settings.theme.background_image = Some(PathBuf::from(bg));
        }
        self.presentation.clock_overlay = std::env::var_os("SONGSTREAMER_DEMO_CLOCK").is_some();
        self.rebuild_slides();
        let target = std::env::var("SONGSTREAMER_DEMO_ITEM")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2);
        let slide = std::env::var("SONGSTREAMER_DEMO_SLIDE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        self.go_live(target, slide);
        self.presentation.overlay = std::env::var("SONGSTREAMER_DEMO_OVERLAY").ok();
        self.presentation.overlay_ticker = std::env::var_os("SONGSTREAMER_DEMO_TICKER").is_some();
        if let Some(sel) = std::env::var("SONGSTREAMER_DEMO_SELECT")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            self.selected = Some(sel);
        }
        self.sync_outputs();
        // SONGSTREAMER_DEMO_OUTPUT=stage: first output shows the stage view, fullscreen on
        // screen 1 (tests screen placement and the stage content).
        if std::env::var("SONGSTREAMER_DEMO_OUTPUT").as_deref() == Ok("stage") {
            let o = &mut self.settings.outputs[0];
            o.content = OutputContent::Stage;
            o.monitor = Some(1);
            o.fullscreen = true;
        }
        self.outputs[0].open = false;
        self.set_output_open(0, true);
        // SONGSTREAMER_DEMO_WEB=1: projector and stage view as web pages.
        if std::env::var_os("SONGSTREAMER_DEMO_WEB").is_some() {
            self.add_web_outputs();
        }
        // SONGSTREAMER_DEMO_NDI=full|text|lower: extra NDI outputs for testing.
        if let Ok(kinds) = std::env::var("SONGSTREAMER_DEMO_NDI") {
            use songstreamer_core::settings::{OutputConfig, OutputKind};
            self.settings.outputs.truncate(1);
            self.outputs.truncate(1);
            for k in kinds.split(',') {
                let content = match k {
                    "text" => OutputContent::TextOnly,
                    "lower" => OutputContent::LowerThird,
                    _ => OutputContent::Full,
                };
                self.settings.outputs.push(OutputConfig {
                    name: format!("SongStreamer {k}"),
                    kind: OutputKind::Ndi,
                    content,
                    hide_background_image: k == "plain",
                    resolution: [1280, 720],
                    ..OutputConfig::default()
                });
            }
            self.sync_outputs();
            for rt in self.outputs.iter_mut().skip(1) {
                rt.open = true;
            }
        }
        // SONGSTREAMER_DEMO_OPEN=name: open this window (pictures for the manual).
        match std::env::var("SONGSTREAMER_DEMO_OPEN").as_deref() {
            Ok("designer") => {
                if let Some(ScheduleItem::Design { title, slides }) = self
                    .selected
                    .and_then(|i| self.schedule.items.get(i))
                    .map(|e| &e.item)
                {
                    self.designer = Some(crate::ui::designer::Designer::edit(
                        self.selected.unwrap_or(0),
                        title.clone(),
                        slides.clone(),
                    ));
                }
            }
            Ok("settings") => self.settings_open = true,
            Ok("outputs") => {
                self.settings_open = true;
                self.settings_tab_outputs = true;
            }
            Ok("bible") => {
                self.bible_dialog = Some(BibleDialog::new(self.settings.bible.clone()));
            }
            Ok("song") => {
                if let Some(ScheduleItem::Song { .. }) =
                    self.schedule.items.get(target).map(|e| &e.item)
                {
                    self.edit_item(target);
                }
            }
            Ok("churchtools") => self.churchtools.open = true,
            Ok("about") => self.about.open = true,
            Ok("package") => {
                // Demo: open the package given in SONGSTREAMER_DEMO_PACKAGE.
                if let Some(p) = std::env::var_os("SONGSTREAMER_DEMO_PACKAGE") {
                    let ctx = self.ctx.clone();
                    self.open_package(&ctx, p.into());
                }
            }
            _ => {}
        }
        if std::env::var_os("SONGSTREAMER_DEMO_STAGE").is_some() {
            self.stage.open = true;
            self.stage.countdown_minutes = 5;
            self.stage.start();
            self.stage.message = Some("Noch einmal den Refrain!".into());
        }
    }

    pub fn library_status(&self) -> String {
        let mut s = format!("{} Lieder geladen", self.library.entries.len());
        if !self.library.errors.is_empty() {
            s.push_str(&format!(
                ", {} Dateien fehlerhaft: {}",
                self.library.errors.len(),
                self.library.errors[0]
            ));
        }
        s
    }

    pub fn rescan(&mut self) {
        self.library = Library::scan(&self.settings.songs_dir());
        self.bible_list = scan_bibles(&self.settings.bibles_dir());
        self.bibles = BibleCache::default();
        self.textures.clear();
        self.rebuild_slides();
        self.status = self.library_status();
    }

    /// Rebuild all slides after the schedule, library or settings changed.
    pub fn rebuild_slides(&mut self) {
        let mut src = Sources {
            library: &self.library,
            bibles: &mut self.bibles,
            settings: &self.settings,
            cache_dir: self.docs.cache_root(),
        };
        let results: Vec<_> = self
            .schedule
            .items
            .iter()
            .map(|item| slides::build(item, &mut src))
            .collect();
        let mut slides = Vec::with_capacity(results.len());
        for (item, result) in self.schedule.items.iter().zip(results) {
            slides.push(match result {
                Ok(s) => Ok(s),
                Err(songstreamer_core::CoreError::Pending(msg)) => {
                    // Documents are prepared in the background; show their error once known.
                    let path = match &item.item {
                        ScheduleItem::Document { path, .. } => Some(path.clone()),
                        _ => None,
                    };
                    match path.as_ref().and_then(|p| self.docs.errors.get(p)) {
                        Some(e) => Err(ItemError {
                            message: e.clone(),
                            pending: false,
                        }),
                        None => {
                            if let Some(p) = &path {
                                self.docs.ensure(&self.ctx, p);
                            }
                            Err(ItemError {
                                message: msg,
                                pending: true,
                            })
                        }
                    }
                }
                Err(e) => Err(ItemError {
                    message: e.to_string(),
                    pending: false,
                }),
            });
        }
        self.slides = slides;
        // Keep live position valid.
        if let Some(i) = self.presentation.item {
            match self.slides.get(i) {
                Some(Ok(s)) if self.presentation.slide < s.len() => {}
                Some(Ok(s)) if !s.is_empty() => self.presentation.slide = s.len() - 1,
                _ => self.presentation.item = None,
            }
        }
        if self
            .selected
            .is_some_and(|s| s >= self.schedule.items.len())
        {
            self.selected = None;
        }
    }

    pub fn slide_counts(&self) -> Vec<usize> {
        self.slides
            .iter()
            .map(|s| s.as_ref().map_or(0, |v| v.len()))
            .collect()
    }

    pub fn slides_of(&self, item: usize) -> &[SlideContent] {
        match self.slides.get(item) {
            Some(Ok(v)) => v,
            _ => &[],
        }
    }

    pub fn live_slide(&self) -> Option<&SlideContent> {
        let item = self.presentation.item?;
        self.slides_of(item).get(self.presentation.slide)
    }

    /// The slide after the live one (possibly in the next item).
    pub fn next_slide(&self) -> Option<&SlideContent> {
        let mut p = self.presentation.clone();
        if p.next(&self.slide_counts(), self.settings.auto_advance_item) {
            self.slides_of(p.item?).get(p.slide)
        } else {
            None
        }
    }

    pub fn go_live(&mut self, item: usize, slide: usize) {
        self.presentation.go_to(item, slide);
        self.selected = Some(item);
    }

    pub fn add_item(&mut self, item: impl Into<ScheduleEntry>) {
        let pos = self.selected.map_or(self.schedule.items.len(), |s| s + 1);
        self.schedule.items.insert(pos, item.into());
        if let Some(live) = self.presentation.item
            && live >= pos
        {
            self.presentation.item = Some(live + 1);
        }
        self.selected = Some(pos);
        self.schedule_dirty = true;
        self.rebuild_slides();
    }

    pub fn remove_item(&mut self, index: usize) {
        if index >= self.schedule.items.len() {
            return;
        }
        self.schedule.items.remove(index);
        match self.presentation.item {
            Some(l) if l == index => self.presentation.item = None,
            Some(l) if l > index => self.presentation.item = Some(l - 1),
            _ => {}
        }
        self.selected = if self.schedule.items.is_empty() {
            None
        } else {
            Some(index.min(self.schedule.items.len() - 1))
        };
        self.schedule_dirty = true;
        self.rebuild_slides();
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if to >= self.schedule.items.len() {
            return;
        }
        self.schedule.move_item(from, to);
        let remap = |i: usize| {
            if i == from {
                to
            } else if from < to && i > from && i <= to {
                i - 1
            } else if from > to && i >= to && i < from {
                i + 1
            } else {
                i
            }
        };
        self.presentation.item = self.presentation.item.map(remap);
        self.selected = self.selected.map(remap);
        self.schedule_dirty = true;
        self.rebuild_slides();
    }

    /// Read a schedule file of SongStreamer or SongBeamer.
    pub fn read_schedule(&self, path: &Path) -> Result<Schedule, String> {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("col"))
        {
            std::fs::read(path)
                .map(|bytes| {
                    let (text, _) = songstreamer_core::sng::decode(&bytes);
                    songstreamer_core::schedule::import_col(&text, &self.library)
                })
                .map_err(|e| e.to_string())
        } else {
            Schedule::load(path).map_err(|e| e.to_string())
        }
    }

    pub fn open_schedule(&mut self, path: &Path) {
        self.autosave_now();
        if self.schedule_dirty {
            self.status =
                "Der aktuelle Ablauf ließ sich nicht sichern. Bitte zuerst speichern.".into();
            return;
        }
        self.backed_up = None;
        match self.read_schedule(path) {
            Ok(s) => {
                self.schedule = s;
                self.history.reset(&self.schedule);
                self.presentation = Presentation::default();
                self.selected = None;
                let is_own = path.extension().is_some_and(|e| e == "ssplan");
                self.schedule_path = is_own.then(|| path.to_path_buf());
                if is_own {
                    self.settings.remember_schedule(path);
                }
                self.schedule_dirty = !is_own;
                self.status = format!("Ablaufplan geladen: {}", path.display());
                self.rebuild_slides();
            }
            Err(e) => self.status = format!("Ablaufplan konnte nicht geladen werden: {e}"),
        }
    }

    pub fn save_schedule(&mut self, path: Option<PathBuf>) {
        let path = match path.or_else(|| self.schedule_path.clone()) {
            Some(p) => p,
            None => match rfd::FileDialog::new()
                .add_filter("SongStreamer-Ablauf", &["ssplan"])
                .set_directory(self.settings.plans_dir())
                .set_file_name("Gottesdienst.ssplan")
                .save_file()
            {
                Some(p) => p,
                None => return,
            },
        };
        match self.schedule.save(&path) {
            Ok(()) => {
                self.schedule_dirty = false;
                self.backed_up = Some(path.clone());
                self.schedule_path = Some(path.clone());
                self.settings.remember_schedule(&path);
                self.save_settings();
                self.status = format!("Gespeichert: {}", path.display());
            }
            Err(e) => self.status = format!("Speichern fehlgeschlagen: {e}"),
        }
    }

    /// Save a changed schedule about a second after the change.
    fn autosave(&mut self, ctx: &egui::Context) {
        if !self.schedule_dirty {
            self.autosave_at = None;
            return;
        }
        let now = std::time::Instant::now();
        let at = *self
            .autosave_at
            .get_or_insert(now + std::time::Duration::from_secs(1));
        if now < at {
            ctx.request_repaint_after(at - now);
            return;
        }
        self.autosave_now();
        // Still changed = the disk refused; try again later.
        self.autosave_at = self
            .schedule_dirty
            .then(|| now + std::time::Duration::from_secs(30));
    }

    /// Save the schedule now if it has changes. A schedule without a file gets one in the
    /// "Plans" folder.
    pub fn autosave_now(&mut self) {
        if !self.schedule_dirty || self.devshot.is_some() {
            return;
        }
        if self.schedule_path.is_none() && self.schedule.items.is_empty() {
            self.schedule_dirty = false;
            return;
        }
        let now = chrono::Local::now();
        let plans = self.settings.plans_dir();
        let path = self.schedule_path.clone().unwrap_or_else(|| {
            songstreamer_core::autosave::new_plan_path(&plans, &now.format("%Y-%m-%d").to_string())
        });
        let result = std::fs::create_dir_all(&plans)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                if self.backed_up.as_ref() != Some(&path) {
                    songstreamer_core::autosave::backup(
                        &plans,
                        &path,
                        &now.format("%Y-%m-%d %H-%M-%S").to_string(),
                    )
                    .map_err(|e| e.to_string())?;
                }
                self.schedule.save(&path).map_err(|e| e.to_string())
            });
        match result {
            Ok(()) => {
                self.schedule_dirty = false;
                self.backed_up = Some(path.clone());
                if self.schedule_path.is_none() {
                    self.status = format!("Automatisch gesichert: {}", path.display());
                }
                self.schedule_path = Some(path.clone());
                if self.settings.last_schedule.as_ref() != Some(&path) {
                    self.settings.remember_schedule(&path);
                    self.save_settings();
                }
            }
            Err(e) => self.status = format!("Automatisches Sichern fehlgeschlagen: {e}"),
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.status = format!("Einstellungen nicht gespeichert: {e}");
        }
    }

    pub fn show_overlay(&mut self) {
        let text = self.overlay_input.trim();
        self.presentation.overlay = (!text.is_empty()).then(|| text.to_string());
        self.presentation.overlay_ticker = self.message_ticker;
    }

    /// Run the live countdown; go on when it is over, if the item asks for it.
    fn update_countdown(&mut self) {
        let live = match (self.live_slide().map(|s| &s.kind), self.presentation.item) {
            (Some(SlideKind::Countdown { until, minutes }), Some(i)) => {
                Some(((i, self.presentation.slide), until.clone(), *minutes))
            }
            _ => None,
        };
        let Some((pos, until, minutes)) = live else {
            self.countdown_live = None;
            return;
        };
        let start = match self.countdown_live {
            Some((p, t)) if p == pos => t,
            _ => {
                let t = std::time::Instant::now();
                self.countdown_live = Some((pos, t));
                t
            }
        };
        self.clock.live_secs = start.elapsed().as_secs() as i64;
        if self.clock.countdown(&until, minutes) == 0
            && matches!(
                self.schedule.items.get(pos.0).map(|e| &e.item),
                Some(ScheduleItem::Countdown {
                    auto_next: true,
                    ..
                })
            )
        {
            self.apply_remote(crate::remote::Command::Next);
        }
    }

    /// Remember when the message appeared (for the ticker) and hide it in time.
    fn update_overlay(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        match &self.presentation.overlay {
            None => self.overlay_shown = None,
            Some(text) => {
                if self.overlay_shown.as_ref().is_none_or(|(t, _)| t != text) {
                    self.overlay_shown = Some((text.clone(), now));
                }
                let shown = now - self.overlay_shown.as_ref().map_or(now, |(_, t)| *t);
                let limit = f64::from(self.settings.message_seconds);
                if limit > 0.0 && shown >= limit {
                    self.presentation.overlay = None;
                    ctx.request_repaint();
                } else if self.presentation.overlay_ticker {
                    ctx.request_repaint();
                } else if limit > 0.0 {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                        (limit - shown).max(0.05),
                    ));
                }
            }
        }
    }

    // ---------------------------------------------------------------- keyboard

    pub fn handle_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input()
            || self.web_panel.focused
            || self.editor.is_some()
            || self.designer.is_some()
        {
            return;
        }
        let counts = self.slide_counts();
        let advance = self.settings.auto_advance_item;
        let (
            next,
            prev,
            first,
            last,
            next_item,
            prev_item,
            toggles,
            digit,
            chorus,
            bridge,
            esc,
            f11,
        ) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                !cmd && (i.key_pressed(Key::ArrowRight)
                    || i.key_pressed(Key::ArrowDown)
                    || i.key_pressed(Key::PageDown)
                    || i.key_pressed(Key::Space)),
                !cmd && (i.key_pressed(Key::ArrowLeft)
                    || i.key_pressed(Key::ArrowUp)
                    || i.key_pressed(Key::PageUp)),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                cmd && i.key_pressed(Key::ArrowDown),
                cmd && i.key_pressed(Key::ArrowUp),
                (
                    !cmd && i.key_pressed(Key::B),
                    !cmd && i.key_pressed(Key::T),
                    !cmd && i.key_pressed(Key::L),
                ),
                [
                    Key::Num0,
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                    Key::Num7,
                    Key::Num8,
                    Key::Num9,
                ]
                .iter()
                .position(|k| !cmd && i.key_pressed(*k)),
                !cmd && (i.key_pressed(Key::R) || i.key_pressed(Key::C)),
                !cmd && i.key_pressed(Key::G),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::F11),
            )
        });

        let p = &mut self.presentation;
        if next {
            p.next(&counts, advance);
        }
        if prev {
            p.prev(&counts, advance);
        }
        if let Some(item) = p.item {
            if first {
                p.go_to(item, 0);
            }
            if last {
                p.go_to(item, counts[item].saturating_sub(1));
            }
        }
        if next_item {
            p.next_item(&counts);
        }
        if prev_item {
            p.prev_item(&counts);
        }
        if toggles.0 {
            p.toggle(DisplayMode::Black);
        }
        if toggles.1 {
            p.toggle(DisplayMode::BackgroundOnly);
        }
        if toggles.2 {
            p.toggle(DisplayMode::Logo);
        }
        if let Some(item) = p.item {
            let slides = match self.slides.get(item) {
                Some(Ok(v)) => v.as_slice(),
                _ => &[],
            };
            if chorus {
                p.jump_to_part(slides, PartKey::Chorus);
            }
            if bridge {
                p.jump_to_part(slides, PartKey::Bridge);
            }
        }
        // Number keys: slide 1–10 of the live item, or of the selected one if nothing is live.
        if let Some(key) = digit
            && let Some(item) = p.item.or(self.selected)
        {
            p.go_to_slide_key(item, key as u8, &counts);
        }
        if ctx.input(|i| !i.modifiers.command && i.key_pressed(Key::U)) {
            p.clock_overlay = !p.clock_overlay;
        }
        if ctx.input(|i| !i.modifiers.command && i.key_pressed(Key::P)) {
            self.play_pause();
        }
        let p = &mut self.presentation;
        if esc {
            p.mode = DisplayMode::Normal;
            p.overlay = None;
        }
        if f11 {
            let vid = ctx.viewport_id();
            if vid == stage_viewport_id() {
                self.stage.toggle_fullscreen();
            } else if let Some(i) =
                (0..self.outputs.len()).find(|&i| crate::outputs::output_viewport_id(i) == vid)
            {
                self.toggle_output_fullscreen(i);
            } else {
                self.toggle_fullscreen();
            }
        }
        if next || prev || next_item || prev_item || digit.is_some() || chorus || bridge {
            self.selected = self.presentation.item.or(self.selected);
        }
    }

    // ---------------------------------------------------------------- scene / cross-fade

    fn update_scene(&mut self, ctx: &egui::Context) {
        let scene = Scene {
            slide: self.live_slide().cloned(),
            mode: self.presentation.mode,
        };
        if scene != self.current_scene {
            let now = ctx.input(|i| i.time);
            let old = std::mem::replace(&mut self.current_scene, scene);
            self.previous_scene = (self.settings.theme.transition_ms > 0).then_some((old, now));
        }
        if let Some((_, start)) = &self.previous_scene {
            let t = self.fade_progress(ctx, *start);
            if t >= 1.0 {
                self.previous_scene = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    fn fade_progress(&self, ctx: &egui::Context, start: f64) -> f32 {
        let dur = self.settings.theme.transition_ms.max(1) as f64 / 1000.0;
        (((ctx.input(|i| i.time) - start) / dur) as f32).clamp(0.0, 1.0)
    }

    /// Paint the live output (with cross-fade and overlay) into `rect`.
    pub fn paint_live(&mut self, ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
        self.paint_live_as(ctx, painter, rect, Look::default());
    }

    /// Paint the live output as a given output kind shows it.
    pub fn paint_live_as(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        look: Look<'_>,
    ) {
        let fade = self
            .previous_scene
            .as_ref()
            .map(|(s, start)| (s.clone(), self.fade_progress(ctx, *start)));
        let mut r = Renderer {
            ctx,
            settings: &self.settings,
            theme: &self.settings.theme,
            look,
            live_background: self.live_background.as_deref(),
            textures: &mut self.textures,
            media: &mut self.media,
            clock: &self.clock,
            cameras: &self.cameras.textures,
            pages: &self.browser.textures,
        };
        match fade {
            Some((old, t)) => {
                r.paint_scene(painter, rect, &old, 1.0);
                r.paint_scene(painter, rect, &self.current_scene, t);
            }
            None => r.paint_scene(painter, rect, &self.current_scene, 1.0),
        }
        if look.messages
            && self.presentation.mode != DisplayMode::Black
            && let Some(text) = &self.presentation.overlay
        {
            if self.presentation.overlay_ticker {
                let start = self.overlay_shown.as_ref().map_or(0.0, |(_, t)| *t);
                r.paint_ticker(painter, rect, text, ctx.input(|i| i.time) - start);
            } else {
                r.paint_overlay(painter, rect, text);
            }
        }
        if look.clock
            && self.presentation.clock_overlay
            && self.presentation.mode != DisplayMode::Black
        {
            r.theme = self.settings.theme_for(look.template);
            r.paint_clock_overlay(painter, rect);
        }
    }

    /// Paint any slide (thumbnails, "next" preview) without fade or overlay.
    pub fn paint_slide(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        slide: Option<&SlideContent>,
    ) {
        let scene = Scene {
            slide: slide.cloned(),
            mode: DisplayMode::Normal,
        };
        Renderer {
            ctx,
            settings: &self.settings,
            theme: &self.settings.theme,
            look: Look::default(),
            live_background: None,
            textures: &mut self.textures,
            media: &mut self.media,
            clock: &self.clock,
            cameras: &self.cameras.textures,
            pages: &self.browser.textures,
        }
        .paint_scene(painter, rect, &scene, 1.0);
    }
}

impl SongStreamerApp {
    /// Is a clock visible anywhere (overlay, or a clock slide live / selected)?
    fn clock_visible(&self) -> bool {
        let moves = |s: &SlideContent| match &s.kind {
            SlideKind::Clock | SlideKind::Countdown { .. } => true,
            SlideKind::Design(d) => d.has_clock(),
            _ => false,
        };
        let is_clock = |s: Option<&SlideContent>| s.is_some_and(moves);
        self.presentation.clock_overlay
            || self.designer.is_some()
            || is_clock(self.live_slide())
            || self
                .selected
                .is_some_and(|i| self.slides_of(i).iter().any(moves))
    }

    /// Run exactly the cameras that are live, next, or shown in the slide grid.
    /// Play what is live: videos, music items and moving backgrounds.
    fn update_media(&mut self, ctx: &egui::Context) {
        let pos = self.presentation.item.map(|i| (i, self.presentation.slide));
        let live = self.live_slide().cloned();
        let video = match (&live, pos) {
            (
                Some(SlideContent {
                    kind:
                        SlideKind::Video {
                            path,
                            looped,
                            muted,
                        },
                    ..
                }),
                Some(key),
            ) => Some(crate::media::LiveVideo {
                key,
                path: path.clone(),
                looped: *looped,
                muted: *muted,
            }),
            _ => None,
        };
        if pos != self.music_started {
            self.music_started = pos;
            if let Some(SlideContent {
                kind: SlideKind::Audio { path, looped },
                label,
                ..
            }) = &live
            {
                self.media.play_music(path, label, *looped);
            }
        }
        let mut backgrounds = HashSet::new();
        if video.is_none() {
            if let Some(SlideContent {
                kind: SlideKind::Design(d),
                ..
            }) = &live
            {
                backgrounds.extend(d.background_image.clone());
            }
            if let Some(p) = &self.live_background {
                backgrounds.insert(p.clone());
            } else if let Some(p) = live.as_ref().and_then(|s| s.background.clone()) {
                backgrounds.insert(p);
            } else {
                // The live preview and every open output may use another template.
                let of_slide = live.as_ref().and_then(|s| s.template.as_deref());
                let of_outputs = self
                    .settings
                    .outputs
                    .iter()
                    .zip(&self.outputs)
                    .filter(|(_, rt)| rt.open)
                    .filter_map(|(o, _)| o.template.as_deref());
                for t in std::iter::once(None).chain(of_outputs.map(Some)) {
                    let theme = self.settings.theme_for(t.or(of_slide));
                    backgrounds.extend(theme.background_image.clone());
                }
            }
            backgrounds.retain(|p| is_video_path(p));
        }
        let fading = self.previous_scene.is_some();
        let ended = self.media.update(ctx, video, &backgrounds, fading);
        if ended
            && let Some((item, _)) = pos
            && let Some(ScheduleItem::Video {
                auto_next: true, ..
            }) = self.schedule.items.get(item).map(|e| &e.item)
        {
            self.apply_remote(crate::remote::Command::Next);
        }
    }

    /// Web pages are open while they are live or selected (to prepare them).
    fn update_pages(&mut self, ctx: &egui::Context) {
        let url = |s: Option<&SlideContent>| match s.map(|s| &s.kind) {
            Some(SlideKind::Web(u)) => Some(u.clone()),
            _ => None,
        };
        let live = url(self.live_slide());
        let selected = self.selected.and_then(|i| url(self.slides_of(i).first()));
        if selected.is_none() {
            self.web_panel.focused = false;
        }
        let wanted: HashSet<String> = live.iter().chain(&selected).cloned().collect();
        self.browser.update(ctx, &wanted, live.as_deref());
    }

    /// Key P: the video on a live web page, otherwise the live video or music.
    pub fn play_pause(&mut self) {
        if let Some(SlideKind::Web(url)) = self.live_slide().map(|s| &s.kind) {
            self.browser.send(url, crate::browser::Input::PlayPause);
        } else {
            self.media.toggle_live();
        }
    }

    fn update_cameras(&mut self, ctx: &egui::Context) {
        let mut wanted = HashSet::new();
        if let Some(d) = self.camera_dialog.as_ref().and_then(|d| d.device.clone()) {
            wanted.insert(d);
        }
        let mut add = |s: Option<&SlideContent>| {
            if let Some(SlideContent {
                kind: SlideKind::Camera(d),
                ..
            }) = s
            {
                wanted.insert(d.clone());
            }
        };
        add(self.live_slide());
        add(self.next_slide());
        if let Some(i) = self.selected {
            for s in self.slides_of(i) {
                add(Some(s));
            }
        }
        self.cameras.update(ctx, &wanted);
    }
}

pub fn stage_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("songstreamer-stage")
}

impl SongStreamerApp {
    /// Title of the live item, shown on the stage monitor.
    pub fn live_item_title(&self) -> String {
        self.presentation
            .item
            .and_then(|i| self.schedule.items.get(i))
            .map(|it| it.title())
            .unwrap_or_default()
    }

    /// What the stage monitor shows (also used by outputs with content "Stage-Monitor").
    pub fn stage_view(&self) -> crate::stage::StageView<'_> {
        crate::stage::StageView {
            current: self.live_slide(),
            next: self.next_slide(),
            item_title: self.live_item_title(),
            mode: self.presentation.mode,
            overlay_on_output: self.presentation.overlay.is_some(),
            message: self.stage.message.as_deref(),
            countdown: self.stage.remaining_secs(),
            clock: chrono::Local::now().format("%H:%M").to_string(),
            layout: &self.settings.stage,
            note: self
                .presentation
                .item
                .and_then(|i| self.schedule.items.get(i))
                .map_or("", |e| e.note.as_str()),
        }
    }

    fn show_stage(&mut self, ctx: &egui::Context) {
        if !self.stage.open {
            return;
        }
        let mut builder = ViewportBuilder::default()
            .with_title("SongStreamer – Stage-Monitor")
            .with_inner_size([960.0, 540.0]);
        if let Some([x, y, w, h]) = self.settings.stage_rect {
            builder = builder.with_position([x, y]).with_inner_size([w, h]);
        }
        ctx.show_viewport_immediate(stage_viewport_id(), builder, |ui, _class| {
            let sctx = ui.ctx().clone();
            if let Some(d) = self.devshot.as_mut().filter(|d| d.stage_pending) {
                d.stage_pending = false;
                sctx.send_viewport_cmd(d.callback("stage.png"));
            }
            if let Some(fs) = self.stage.fullscreen_cmd.take() {
                sctx.send_viewport_cmd(ViewportCommand::Fullscreen(fs));
                sctx.send_viewport_cmd(ViewportCommand::CursorVisible(!fs));
            }
            let (close, outer, inner) = sctx.input(|i| {
                let v = i.viewport();
                (v.close_requested(), v.outer_rect, v.inner_rect)
            });
            if close {
                self.stage.open = false;
                self.stage.fullscreen = false;
            }
            if !self.stage.fullscreen
                && let (Some(o), Some(inner)) = (outer, inner)
            {
                self.settings.stage_rect = Some([o.min.x, o.min.y, inner.width(), inner.height()]);
            }
            self.handle_keys(&sctx);

            let view = self.stage_view();
            let rect = ui.max_rect();
            crate::stage::paint_stage(ui.painter(), rect, &view);
            let resp = ui.interact(rect, ui.scope_id().with("stage-area"), egui::Sense::click());
            if resp.double_clicked() {
                self.stage.toggle_fullscreen();
            }
        });
    }
}

impl eframe::App for SongStreamerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(d) = &mut self.devshot {
            d.tick(&ctx);
        }
        self.clock = ClockText::now(self.settings.theme.clock_seconds);
        self.update_countdown();
        self.update_overlay(&ctx);
        if self.docs.poll() {
            self.rebuild_slides();
        }
        self.update_cameras(&ctx);
        self.update_pages(&ctx);
        self.update_media(&ctx);
        self.sync_outputs();
        self.offscreen_render(&ctx);
        self.update_remote(&ctx);
        self.update_web(&ctx);
        self.update_imports(&ctx);
        self.advance_slideshow(&ctx);
        self.handle_keys(&ctx);
        self.update_scene(&ctx);
        self.update_text_file();
        self.log_usage();

        self.poll_package();
        if !self.editing() {
            let now = ctx.input(|i| i.time);
            self.history.track(&self.schedule, now);
        }
        self.update_system_menu(&ctx);

        self.top_bar(ui);
        self.status_bar(ui);
        self.schedule_panel(ui);
        self.live_panel(ui);
        self.slides_panel(ui);
        self.dialogs(&ctx);
        self.churchtools_window(&ctx);
        self.about_window(&ctx);
        self.autosave(&ctx);
        self.report_window(&ctx);

        self.offscreen_paint(&ctx);
        self.show_output_windows(&ctx);
        self.show_stage(&ctx);
        let stage_output = self
            .outputs
            .iter()
            .zip(&self.settings.outputs)
            .any(|(rt, c)| rt.open && c.content == OutputContent::Stage);
        if self.stage.open || stage_output || self.stage.is_running() || self.clock_visible() {
            // Clock and countdown tick every second.
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let title = format!(
            "SongStreamer – {}{}",
            self.schedule_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map_or("Neuer Ablauf".into(), |s| s.to_string_lossy().into_owned()),
            if self.schedule_dirty { " *" } else { "" }
        );
        if title != self.window_title {
            self.window_title = title.clone();
            ctx.send_viewport_cmd(ViewportCommand::Title(title));
        }
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.autosave_now();
        self.save_settings();
    }

    fn on_exit(&mut self) {
        self.autosave_now();
        self.browser.close();
    }
}

/// Portable mode (USB stick): a folder "SongStreamer-Daten" next to the program
/// (next to SongStreamer.app on the Mac) holds settings and all data.
pub fn portable_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let mut dir = exe.parent()?.to_path_buf();
    if dir.ends_with("Contents/MacOS") {
        dir = dir.parent()?.parent()?.parent()?.to_path_buf();
    }
    let data = dir.join(PORTABLE_DIR);
    data.is_dir().then_some(data)
}

pub const PORTABLE_DIR: &str = "SongStreamer-Daten";

fn load_settings() -> (PathBuf, Settings, Option<String>) {
    let portable = portable_dir();
    let path = match &portable {
        Some(dir) => dir.join("settings.json"),
        None => directories::ProjectDirs::from("de", "SongStreamer", "SongStreamer")
            .map(|d| d.config_dir().join("settings.json"))
            .unwrap_or_else(|| PathBuf::from("songstreamer-settings.json")),
    };
    match Settings::load(&path) {
        Ok(mut s) => {
            if let Some(dir) = portable {
                // The stick may get a different drive letter / mount point every time.
                s.data_dir = dir;
            }
            (path, s, None)
        }
        Err(e) => (
            path,
            Settings::default(),
            Some(format!(
                "Einstellungen fehlerhaft, Standardwerte aktiv: {e}"
            )),
        ),
    }
}

fn default_data_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| {
            u.document_dir()
                .map(Path::to_path_buf)
                .or_else(|| Some(u.home_dir().to_path_buf()))
        })
        .unwrap_or_else(|| PathBuf::from("."))
        .join("SongStreamer")
}
