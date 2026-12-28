// SPDX-License-Identifier: GPL-3.0-or-later
//! The menus, described once: shown in the system menu bar on the Mac and inside the window
//! on Windows and Linux.

use std::path::PathBuf;

use egui::{Key, KeyboardShortcut, Modifiers};
use songstreamer_core::presentation::DisplayMode;
use songstreamer_core::settings::OutputKind;

use crate::app::SongStreamerApp;
use crate::remote::Command;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    NewSong,
    NewPlan,
    OpenPlan,
    OpenRecent(PathBuf),
    ClearRecent,
    SavePlan,
    SavePlanAs,
    AppendPlan,
    ImportCol,
    ImportPackage,
    ExportPackage,
    ChurchTools,
    ImportSongs,
    ImportBibles,
    OpenSongSelect,
    ToggleSongSelectWatch,
    ToggleSongSelectAdd,
    RescanSongs,
    UsageReport,
    PrintPlan,
    PrintSongs { chords: bool },
    PdfPlan,
    PdfSongs { chords: bool },
    Quit,

    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    EditItem,
    DuplicateItem,
    MoveUp,
    MoveDown,
    RemoveItem,

    FindSong,
    InsertBible,
    InsertText,
    InsertHeader,
    InsertImage,
    InsertSlideshow,
    InsertVideo,
    InsertMusic,
    InsertDocument,
    InsertCamera,
    InsertWeb,
    InsertCountdown,
    InsertDesign,
    InsertClock,

    Show(Command),
    ToggleStage,

    ToggleOutput(usize),
    AllOutputs(bool),
    Fullscreen,
    OutputSettings,

    Settings,
    Manual,
    Keys,
    CheckUpdates,
    About,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item(Item),
    Sub(String, Vec<Entry>),
    Separator,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub label: String,
    pub action: Action,
    /// Together with Cmd (Mac) or Ctrl; `true` = also Shift.
    pub key: Option<(Key, bool)>,
    pub enabled: bool,
    pub checked: Option<bool>,
}

impl Item {
    fn key(mut self, key: Key) -> Self {
        self.key = Some((key, false));
        self
    }
    fn shift_key(mut self, key: Key) -> Self {
        self.key = Some((key, true));
        self
    }
    fn when(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    fn shortcut(&self) -> Option<KeyboardShortcut> {
        let (key, shift) = self.key?;
        let mut m = Modifiers::COMMAND;
        m.shift = shift;
        Some(KeyboardShortcut::new(m, key))
    }
}

impl From<Item> for Entry {
    fn from(i: Item) -> Self {
        Entry::Item(i)
    }
}

fn item(label: impl Into<String>, action: Action) -> Item {
    Item {
        label: label.into(),
        action,
        key: None,
        enabled: true,
        checked: None,
    }
}

/// Everything the menus depend on, so they can be built (and tested) without the window.
#[derive(Debug, Clone, Default)]
pub struct State {
    pub mac: bool,
    /// An editing window is open; changing the schedule underneath would mix up its items.
    pub busy: bool,
    /// The cursor is in a text field.
    pub typing: bool,
    pub selected: Option<usize>,
    pub items: usize,
    pub can_undo: bool,
    pub can_redo: bool,
    pub recent: Vec<PathBuf>,
    pub watch_downloads: bool,
    pub add_downloads: bool,
    pub outputs: Vec<(String, bool)>,
    pub mode: DisplayMode,
    pub clock: bool,
    pub stage: bool,
    pub update_available: bool,
}

pub fn build(s: &State) -> Vec<(&'static str, Vec<Entry>)> {
    use Entry::Separator as Sep;
    let free = !s.busy;
    let sel = s.selected.filter(|_| free);

    let mut recent: Vec<Entry> = s
        .recent
        .iter()
        .map(|p| {
            let name = p.file_stem().unwrap_or_default().to_string_lossy();
            item(name, Action::OpenRecent(p.clone())).when(free).into()
        })
        .collect();
    if !recent.is_empty() {
        recent.extend([Sep, item("Liste leeren", Action::ClearRecent).into()]);
    }

    let mut file = vec![
        item("Neues Lied…", Action::NewSong)
            .key(Key::N)
            .when(free)
            .into(),
        Sep,
        item("Neuer Ablauf", Action::NewPlan).when(free).into(),
        item("Ablauf öffnen…", Action::OpenPlan)
            .key(Key::O)
            .when(free)
            .into(),
        Entry::Sub("Zuletzt benutzte Abläufe".into(), recent),
        item("Ablauf speichern", Action::SavePlan)
            .key(Key::S)
            .into(),
        item("Ablauf speichern unter…", Action::SavePlanAs)
            .shift_key(Key::S)
            .into(),
        Sep,
        Entry::Sub(
            "Ablauf importieren".into(),
            vec![
                item("SongStreamer-Paket…", Action::ImportPackage)
                    .when(free)
                    .into(),
                item("Aus SongBeamer (.col)…", Action::ImportCol)
                    .when(free)
                    .into(),
                item("Aus ChurchTools…", Action::ChurchTools)
                    .when(free)
                    .into(),
            ],
        ),
        item("Anderen Ablauf anhängen…", Action::AppendPlan)
            .when(free)
            .into(),
        item(
            "Ablauf mit allen Dateien exportieren…",
            Action::ExportPackage,
        )
        .when(s.items > 0)
        .into(),
        Sep,
        item("Lieder importieren…", Action::ImportSongs).into(),
        item("Bibel importieren…", Action::ImportBibles).into(),
        Entry::Sub(
            "CCLI SongSelect".into(),
            vec![
                item("Im Browser öffnen", Action::OpenSongSelect).into(),
                Sep,
                item(
                    "Downloads automatisch importieren",
                    Action::ToggleSongSelectWatch,
                )
                .checked(s.watch_downloads)
                .into(),
                item(
                    "… und gleich zum Ablauf hinzufügen",
                    Action::ToggleSongSelectAdd,
                )
                .checked(s.add_downloads)
                .when(s.watch_downloads)
                .into(),
            ],
        ),
        item("Liederordner neu einlesen", Action::RescanSongs).into(),
        Sep,
        item("Liedbericht (CCLI / VG Musikedition)…", Action::UsageReport).into(),
        Sep,
        Entry::Sub(
            "Als PDF speichern".into(),
            vec![
                item("Ablaufplan mit Notizen…", Action::PdfPlan).into(),
                item(
                    "Liedblätter mit Akkorden…",
                    Action::PdfSongs { chords: true },
                )
                .into(),
                item("Liedblätter nur Text…", Action::PdfSongs { chords: false }).into(),
            ],
        ),
        Entry::Sub(
            "Drucken".into(),
            vec![
                item("Ablaufplan mit Notizen…", Action::PrintPlan)
                    .key(Key::P)
                    .into(),
                item(
                    "Liedblätter mit Akkorden…",
                    Action::PrintSongs { chords: true },
                )
                .into(),
                item(
                    "Liedblätter nur Text…",
                    Action::PrintSongs { chords: false },
                )
                .into(),
            ],
        ),
    ];

    let edit = vec![
        item("Rückgängig", Action::Undo)
            .key(Key::Z)
            .when(s.can_undo || s.busy || s.typing)
            .into(),
        item("Wiederholen", Action::Redo)
            .shift_key(Key::Z)
            .when(s.can_redo || s.busy || s.typing)
            .into(),
        Sep,
        item("Ausschneiden", Action::Cut).key(Key::X).into(),
        item("Kopieren", Action::Copy).key(Key::C).into(),
        item("Einsetzen", Action::Paste).key(Key::V).into(),
        Sep,
        item("Element bearbeiten…", Action::EditItem)
            .key(Key::E)
            .when(sel.is_some())
            .into(),
        item("Element duplizieren", Action::DuplicateItem)
            .key(Key::D)
            .when(sel.is_some())
            .into(),
        item("Element nach oben", Action::MoveUp)
            .when(sel.is_some_and(|i| i > 0))
            .into(),
        item("Element nach unten", Action::MoveDown)
            .when(sel.is_some_and(|i| i + 1 < s.items))
            .into(),
        item("Element entfernen", Action::RemoveItem)
            .when(sel.is_some())
            .into(),
    ];

    let insert = vec![
        item("Lied suchen…", Action::FindSong).key(Key::F).into(),
        item("Bibelstelle…", Action::InsertBible)
            .key(Key::B)
            .when(free)
            .into(),
        Sep,
        item("Bild…", Action::InsertImage).when(free).into(),
        item("Diashow…", Action::InsertSlideshow).when(free).into(),
        item("Video…", Action::InsertVideo).when(free).into(),
        item("Musik…", Action::InsertMusic).when(free).into(),
        item("Kamera…", Action::InsertCamera).when(free).into(),
        item("Internetseite / YouTube…", Action::InsertWeb)
            .when(free)
            .into(),
        Sep,
        item("PDF, PowerPoint, Keynote…", Action::InsertDocument)
            .when(free)
            .into(),
        item("Eigene Folien…", Action::InsertDesign)
            .when(free)
            .into(),
        item("Text…", Action::InsertText).when(free).into(),
        item("Notiz / Überschrift…", Action::InsertHeader)
            .when(free)
            .into(),
        Sep,
        item("Countdown…", Action::InsertCountdown)
            .when(free)
            .into(),
        item("Uhr", Action::InsertClock).when(free).into(),
    ];

    let live = s.items > 0;
    let show = |label: &str, c: Command| item(label, Action::Show(c));
    let present = vec![
        show("Nächste Folie  (→)", Command::Next).when(live).into(),
        show("Vorherige Folie  (←)", Command::Prev)
            .when(live)
            .into(),
        show("Nächstes Element", Command::NextItem)
            .when(live)
            .into(),
        show("Vorheriges Element", Command::PrevItem)
            .when(live)
            .into(),
        show("Zum Refrain  (R)", Command::Chorus).when(live).into(),
        Sep,
        show("Schwarz  (B)", Command::Black)
            .checked(s.mode == DisplayMode::Black)
            .into(),
        show("Text aus  (T)", Command::TextOff)
            .checked(s.mode == DisplayMode::BackgroundOnly)
            .into(),
        show("Logo  (L)", Command::Logo)
            .checked(s.mode == DisplayMode::Logo)
            .into(),
        show("Uhr einblenden  (U)", Command::Clock)
            .checked(s.clock)
            .into(),
        show("Alles normal  (Esc)", Command::Normal).into(),
        Sep,
        show(
            "Video / Musik anhalten oder fortsetzen  (P)",
            Command::PlayPause,
        )
        .into(),
        show("Video / Musik stoppen", Command::Stop).into(),
        show("Musik ausblenden", Command::MusicStop).into(),
    ];

    let mut output: Vec<Entry> = s
        .outputs
        .iter()
        .enumerate()
        .map(|(i, (name, open))| item(name, Action::ToggleOutput(i)).checked(*open).into())
        .collect();
    output.extend([
        item("Stage-Monitor", Action::ToggleStage)
            .checked(s.stage)
            .into(),
        Sep,
        item("Alle Ausgaben an", Action::AllOutputs(true)).into(),
        item("Alle Ausgaben aus", Action::AllOutputs(false)).into(),
        item("Vollbild an/aus  (F11)", Action::Fullscreen).into(),
        Sep,
        item("Ausgaben einrichten…", Action::OutputSettings).into(),
    ]);

    let mut help = vec![
        item("Anleitung", Action::Manual).into(),
        item("Tastenkürzel…", Action::Keys).into(),
    ];
    let about = if s.update_available {
        "Über SongStreamer (Update verfügbar)…"
    } else {
        "Über SongStreamer…"
    };
    let updates = item("Nach Updates suchen…", Action::CheckUpdates);
    let settings = item("Einstellungen…", Action::Settings).key(Key::Comma);

    let mut menus = Vec::new();
    if s.mac {
        // The rest of the application menu is added by the system part below.
        menus.push((
            APP_MENU,
            vec![
                item(about, Action::About).into(),
                updates.into(),
                Sep,
                settings.into(),
            ],
        ));
        menus.push(("Ablage", file));
    } else {
        help.extend([Sep, updates.into(), item(about, Action::About).into()]);
        file.extend([
            Sep,
            settings.into(),
            item("Beenden", Action::Quit).key(Key::Q).into(),
        ]);
        menus.push(("Datei", file));
    }
    menus.extend([
        ("Bearbeiten", edit),
        ("Einfügen", insert),
        ("Präsentation", present),
        ("Ausgabe", output),
        ("Hilfe", help),
    ]);
    menus
}

const APP_MENU: &str = "SongStreamer";

impl SongStreamerApp {
    /// Changing the schedule now would mix up an open editing window.
    pub fn editing(&self) -> bool {
        self.editor.is_some()
            || self.designer.is_some()
            || self.bible_dialog.is_some()
            || self.text_dialog.is_some()
            || self.camera_dialog.is_some()
            || self.web_dialog.is_some()
            || self.countdown_dialog.is_some()
    }

    fn menu_state(&self, ctx: &egui::Context, mac: bool) -> State {
        State {
            mac,
            busy: self.editing(),
            typing: ctx.egui_wants_keyboard_input(),
            selected: self.selected.filter(|i| *i < self.schedule.items.len()),
            items: self.schedule.items.len(),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            recent: self.settings.recent_schedules.clone(),
            watch_downloads: self.settings.songselect_watch,
            add_downloads: self.settings.songselect_add_to_schedule,
            outputs: self
                .settings
                .outputs
                .iter()
                .zip(&self.outputs)
                .map(|(cfg, rt)| {
                    let kind = match cfg.kind {
                        OutputKind::Window => "",
                        OutputKind::Ndi => "  (NDI)",
                        OutputKind::Web => "  (Webseite)",
                    };
                    (format!("{}{kind}", cfg.name), rt.open)
                })
                .collect(),
            mode: self.presentation.mode,
            clock: self.presentation.clock_overlay,
            stage: self.stage.open,
            update_available: self.about.update_available(),
        }
    }

    /// Is the menu in the Mac's own menu bar? `SONGSTREAMER_MENU=window` shows the window
    /// version there too (to check it without Windows or Linux).
    pub fn system_menu() -> bool {
        cfg!(target_os = "macos") && std::env::var("SONGSTREAMER_MENU").as_deref() != Ok("window")
    }

    /// Mac: keep the system menu up to date and carry out what was chosen there.
    pub fn update_system_menu(&mut self, ctx: &egui::Context) {
        #[cfg(target_os = "macos")]
        if Self::system_menu() {
            let menus = build(&self.menu_state(ctx, true));
            for action in self.mac_menu.update(ctx, menus) {
                self.run_menu_action(ctx, action);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ctx;
    }

    /// Windows and Linux: the menus inside the window, including their keyboard shortcuts.
    pub fn window_menus(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let menus = build(&self.menu_state(&ctx, false));
        let mut chosen = None;
        for (title, entries) in &menus {
            ui.menu_button(*title, |ui| show_entries(ui, entries, &mut chosen));
        }
        if chosen.is_none() {
            // Longer shortcuts first: Ctrl+Z also matches Ctrl+Shift+Z.
            let mut items = Vec::new();
            for (_, entries) in &menus {
                with_keys(entries, &mut items);
            }
            items.sort_by_key(|i| !i.key.is_some_and(|k| k.1));
            let typing = ctx.egui_wants_keyboard_input();
            chosen = items
                .iter()
                .filter(|i| match i.action {
                    // egui handles the clipboard itself and undo inside text fields.
                    Action::Cut | Action::Copy | Action::Paste => false,
                    Action::Undo | Action::Redo => !typing,
                    _ => true,
                })
                .find(|i| {
                    i.shortcut()
                        .is_some_and(|k| ctx.input_mut(|inp| inp.consume_shortcut(&k)))
                })
                .map(|i| i.action.clone());
        }
        if let Some(action) = chosen {
            self.run_menu_action(&ctx, action);
        }
    }
}

fn with_keys<'a>(entries: &'a [Entry], out: &mut Vec<&'a Item>) {
    for e in entries {
        match e {
            Entry::Item(i) if i.enabled && i.key.is_some() => out.push(i),
            Entry::Sub(_, sub) => with_keys(sub, out),
            _ => {}
        }
    }
}

fn show_entries(ui: &mut egui::Ui, entries: &[Entry], chosen: &mut Option<Action>) {
    for e in entries {
        match e {
            Entry::Separator => {
                ui.separator();
            }
            Entry::Sub(label, sub) => {
                ui.add_enabled_ui(!sub.is_empty(), |ui| {
                    ui.menu_button(label, |ui| show_entries(ui, sub, chosen));
                });
            }
            Entry::Item(i) => {
                let clicked = if let Some(on) = i.checked {
                    let mut on = on;
                    ui.add_enabled(i.enabled, egui::Checkbox::new(&mut on, &i.label))
                        .clicked()
                } else {
                    let mut b = egui::Button::new(&i.label);
                    if let Some(k) = i.shortcut() {
                        b = b.shortcut_text(ui.ctx().format_shortcut(&k));
                    }
                    ui.add_enabled(i.enabled, b).clicked()
                };
                if clicked {
                    *chosen = Some(i.action.clone());
                    ui.close();
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::MacMenu;

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};

    use muda::accelerator::Accelerator;
    use muda::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

    use super::{APP_MENU, Action, Entry, Item};

    type Menus = Vec<(&'static str, Vec<Entry>)>;

    #[derive(Default)]
    pub struct MacMenu {
        shown: Option<(Menu, Menus)>,
        /// The id of a system menu item is its place in this list.
        actions: Vec<Action>,
        events: Option<Receiver<String>>,
    }

    impl MacMenu {
        /// Returns the actions chosen since the last call; rebuilds the menu bar if needed.
        pub fn update(&mut self, ctx: &egui::Context, menus: Menus) -> Vec<Action> {
            let events = self.events.get_or_insert_with(|| {
                let (tx, rx) = channel();
                let ctx = ctx.clone();
                MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
                    let _ = tx.send(e.id().0.clone());
                    ctx.request_repaint_of(egui::ViewportId::ROOT);
                })));
                rx
            });
            let chosen: Vec<Action> = events
                .try_iter()
                .filter_map(|id| self.actions.get(id.parse::<usize>().ok()?).cloned())
                .collect();
            // After a click the check marks were changed by the system: build them again.
            if !chosen.is_empty() || self.shown.as_ref().is_none_or(|(_, m)| *m != menus) {
                self.actions.clear();
                match self.install(&menus) {
                    Ok(menu) => self.shown = Some((menu, menus)),
                    Err(e) => eprintln!("Menüleiste: {e}"),
                }
            }
            chosen
        }

        fn install(&mut self, menus: &Menus) -> muda::Result<Menu> {
            let bar = Menu::new();
            let mut subs = Vec::new();
            for (title, entries) in menus {
                let sub = Submenu::new(title, true);
                self.fill(&sub, entries)?;
                if *title == APP_MENU {
                    sub.append_items(&[
                        &PredefinedMenuItem::separator(),
                        &PredefinedMenuItem::services(Some("Dienste")),
                        &PredefinedMenuItem::separator(),
                        &PredefinedMenuItem::hide(Some("SongStreamer ausblenden")),
                        &PredefinedMenuItem::hide_others(Some("Andere ausblenden")),
                        &PredefinedMenuItem::show_all(Some("Alle einblenden")),
                        &PredefinedMenuItem::separator(),
                    ])?;
                    // Closes the window normally, so everything is saved first.
                    let mut quit = super::item("SongStreamer beenden", Action::Quit);
                    quit.key = Some((egui::Key::Q, false));
                    self.fill(&sub, &[quit.into()])?;
                }
                if *title == "Hilfe" {
                    let window = Submenu::with_items(
                        "Fenster",
                        true,
                        &[
                            &PredefinedMenuItem::minimize(Some("Im Dock ablegen")),
                            &PredefinedMenuItem::maximize(Some("Zoomen")),
                            &PredefinedMenuItem::separator(),
                            &PredefinedMenuItem::bring_all_to_front(Some(
                                "Alle nach vorne bringen",
                            )),
                        ],
                    )?;
                    subs.push(window);
                }
                subs.push(sub);
            }
            for s in &subs {
                bar.append(s)?;
            }
            bar.init_for_nsapp();
            for s in &subs {
                match s.text().as_str() {
                    "Fenster" => s.set_as_windows_menu_for_nsapp(),
                    "Hilfe" => s.set_as_help_menu_for_nsapp(),
                    _ => {}
                }
            }
            Ok(bar)
        }

        fn fill(&mut self, menu: &Submenu, entries: &[Entry]) -> muda::Result<()> {
            for e in entries {
                let native: Box<dyn IsMenuItem> = match e {
                    Entry::Separator => Box::new(PredefinedMenuItem::separator()),
                    Entry::Sub(label, sub) => {
                        let m = Submenu::new(label, !sub.is_empty());
                        self.fill(&m, sub)?;
                        Box::new(m)
                    }
                    Entry::Item(i) => {
                        let id = self.actions.len().to_string();
                        self.actions.push(i.action.clone());
                        let label = i.label.replace('&', "&&");
                        let key = accelerator(i);
                        match i.checked {
                            Some(on) => {
                                Box::new(CheckMenuItem::with_id(id, label, i.enabled, on, key))
                            }
                            None => Box::new(MenuItem::with_id(id, label, i.enabled, key)),
                        }
                    }
                };
                menu.append(native.as_ref())?;
            }
            Ok(())
        }
    }

    pub(super) fn accelerator(i: &Item) -> Option<Accelerator> {
        let (key, shift) = i.key?;
        let shift = if shift { "Shift+" } else { "" };
        format!("Cmd+{shift}{}", key.name()).parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all<'a>(entries: &'a [Entry], out: &mut Vec<&'a Item>) {
        for e in entries {
            match e {
                Entry::Item(i) => out.push(i),
                Entry::Sub(_, s) => all(s, out),
                Entry::Separator => {}
            }
        }
    }

    #[test]
    fn menus_have_unique_actions_and_keys() {
        for mac in [true, false] {
            let menus = build(&State {
                mac,
                items: 3,
                selected: Some(1),
                recent: vec!["/a/Sonntag.ssplan".into()],
                outputs: vec![("Beamer".into(), true)],
                ..Default::default()
            });
            let mut items = Vec::new();
            for (_, m) in &menus {
                assert!(!matches!(m.last(), Some(Entry::Separator)));
                assert!(!m.windows(2).any(|w| w[0] == w[1]), "double separator");
                all(m, &mut items);
            }
            for (n, a) in items.iter().enumerate() {
                for b in &items[n + 1..] {
                    assert_ne!(a.action, b.action);
                    assert!(a.key.is_none() || a.key != b.key, "{} {}", a.label, b.label);
                }
                #[cfg(target_os = "macos")]
                assert_eq!(mac::accelerator(a).is_some(), a.key.is_some());
            }
            assert_eq!(mac, !items.iter().any(|i| i.action == Action::Quit));
        }
    }

    #[test]
    fn schedule_is_locked_while_editing() {
        let menus = build(&State {
            busy: true,
            items: 3,
            selected: Some(1),
            ..Default::default()
        });
        let mut items = Vec::new();
        menus.iter().for_each(|(_, m)| all(m, &mut items));
        let on = |a: Action| items.iter().find(|i| i.action == a).unwrap().enabled;
        assert!(!on(Action::RemoveItem) && !on(Action::OpenPlan) && !on(Action::NewSong));
        assert!(on(Action::Copy) && on(Action::SavePlan) && on(Action::Show(Command::Black)));
    }
}
