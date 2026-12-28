// SPDX-License-Identifier: GPL-3.0-or-later
//! "Über" window: version, project page and update check.

use std::io::Read;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use egui::{Color32, OpenUrl, RichText};
use songstreamer_core::update::{self, LATEST_URL, REPO_URL, Release};

use crate::app::SongStreamerApp;

const MAX_ANSWER: u64 = 2 * 1024 * 1024;

#[derive(Default)]
enum Check {
    #[default]
    Idle,
    Running(Receiver<Result<Release, String>>),
    UpToDate,
    Newer(Release),
    Failed(String),
}

#[derive(Default)]
pub struct About {
    pub open: bool,
    check: Check,
}

impl About {
    pub fn update_available(&self) -> bool {
        matches!(self.check, Check::Newer(_))
    }
}

fn version() -> String {
    // SONGSTREAMER_DEMO_VERSION: pretend to be another version (screenshots).
    std::env::var("SONGSTREAMER_DEMO_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").into())
}

fn fetch_latest() -> Result<Release, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("SongStreamer")
        .build()
        .into();
    let resp = agent
        .get(LATEST_URL)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(403 | 429) => {
                "GitHub nimmt gerade keine weiteren Anfragen an. Bitte später noch einmal versuchen."
                    .to_string()
            }
            ureq::Error::StatusCode(code) => format!("GitHub antwortet mit Fehler {code}."),
            _ => "GitHub ist nicht erreichbar. Besteht eine Internetverbindung?".to_string(),
        })?;
    let mut text = String::new();
    resp.into_body()
        .into_reader()
        .take(MAX_ANSWER)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    update::parse_release(&text, std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| "Unerwartete Antwort von GitHub.".to_string())
}

impl SongStreamerApp {
    /// Ask GitHub in the background.
    pub fn check_for_updates(&mut self, ctx: &egui::Context) {
        if matches!(self.about.check, Check::Running(_)) {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fetch_latest());
            ctx.request_repaint();
        });
        self.about.check = Check::Running(rx);
    }

    pub fn about_window(&mut self, ctx: &egui::Context) {
        if let Check::Running(rx) = &self.about.check {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Ok(Ok(r)) if update::is_newer(&r.version, &version()) => {
                    self.about.check = Check::Newer(r);
                }
                Ok(Ok(_)) => self.about.check = Check::UpToDate,
                Ok(Err(e)) => self.about.check = Check::Failed(e),
                Err(TryRecvError::Disconnected) => {
                    self.about.check = Check::Failed("Die Suche wurde abgebrochen.".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if !self.about.open {
            return;
        }
        let mut open = true;
        let mut search = false;
        egui::Window::new("Über SongStreamer")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.heading("SongStreamer");
                ui.label(format!("Version {}", version()));
                ui.weak("Freie Präsentationssoftware für Gottesdienste, Lizenz GPL-3.0-or-later");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Projekt auf GitHub:");
                    ui.hyperlink_to(REPO_URL.trim_start_matches("https://"), REPO_URL);
                });
                ui.separator();
                match &self.about.check {
                    Check::Idle => {}
                    Check::Running(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Suche nach Updates …");
                        });
                    }
                    Check::UpToDate => {
                        ui.colored_label(
                            Color32::from_rgb(90, 190, 110),
                            "SongStreamer ist auf dem neuesten Stand.",
                        );
                    }
                    Check::Failed(e) => {
                        ui.colored_label(Color32::from_rgb(230, 160, 40), e);
                    }
                    Check::Newer(r) => {
                        ui.label(
                            RichText::new(format!("Version {} ist verfügbar", r.version))
                                .strong()
                                .size(16.0),
                        );
                        if !r.notes.is_empty() {
                            egui::ScrollArea::vertical()
                                .max_height(180.0)
                                .show(ui, |ui| ui.label(&r.notes));
                        }
                        ui.horizontal(|ui| {
                            if let Some(url) = &r.download
                                && ui
                                    .button(RichText::new("Herunterladen").strong())
                                    .on_hover_text(url)
                                    .clicked()
                            {
                                ui.ctx().open_url(OpenUrl::new_tab(url));
                            }
                            if ui.button("Auf GitHub ansehen").clicked() {
                                ui.ctx().open_url(OpenUrl::new_tab(&r.page));
                            }
                        });
                        ui.weak(if r.download.is_none() {
                            "Für diesen Computer gibt es keine fertige Datei."
                        } else if cfg!(target_os = "macos") {
                            "Der Browser lädt die Datei. Danach SongStreamer beenden, entpacken und die \
                             App in „Programme“ ersetzen. Deine Daten bleiben erhalten."
                        } else {
                            "Der Browser lädt die Datei. Danach SongStreamer beenden, entpacken und das \
                             alte Programm ersetzen. Deine Daten bleiben erhalten."
                        });
                    }
                }
                ui.add_space(4.0);
                search = ui
                    .add_enabled(
                        !matches!(self.about.check, Check::Running(_)),
                        egui::Button::new("Nach Updates suchen"),
                    )
                    .clicked();
                ui.checkbox(
                    &mut self.settings.update_check,
                    "Beim Programmstart automatisch nach Updates suchen",
                )
                .on_hover_text(
                    "Fragt bei GitHub die neueste Version ab. Heruntergeladen wird nichts von selbst.",
                );
            });
        self.about.open = open;
        if search {
            self.check_for_updates(ctx);
        }
    }
}
