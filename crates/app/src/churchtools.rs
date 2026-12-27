// SPDX-License-Identifier: GPL-3.0-or-later
//! ChurchTools window: load the running order of an event as schedule.

use std::io::Read;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use songstreamer_core::churchtools::{self as ct, Event};

use crate::app::SongStreamerApp;

const MAX_ANSWER: u64 = 20 * 1024 * 1024;

enum Answer {
    Events(Result<Vec<Event>, String>),
    /// Agenda and song numbers as JSON.
    Agenda(String, Result<(String, String), String>),
}

#[derive(Default)]
pub struct ChurchToolsDialog {
    pub open: bool,
    rx: Option<Receiver<Answer>>,
    events: Vec<Event>,
    message: String,
    /// Ask before replacing a changed schedule.
    pending: Option<(String, String, String)>,
}

fn get(base: &str, token: &str, path: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        // Never send the token to another address.
        .max_redirects(0)
        .build()
        .into();
    let resp = agent
        .get(format!("{base}/api{path}"))
        .header("Authorization", format!("Login {token}"))
        .header("Accept", "application/json")
        .call();
    match resp {
        Ok(r) if r.status().is_success() => {
            let mut text = String::new();
            r.into_body()
                .into_reader()
                .take(MAX_ANSWER)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            Ok(text)
        }
        Ok(r) => Err(format!(
            "unerwartete Antwort {} – Adresse prüfen",
            r.status()
        )),
        Err(ureq::Error::StatusCode(401 | 403)) => {
            Err("Zugriff verweigert – Token und Rechte prüfen".into())
        }
        Err(ureq::Error::StatusCode(404)) => {
            Err("Für diese Veranstaltung gibt es keinen Ablauf".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// "2026-12-28T09:00:00Z" → "Mo, 28.12. 10:00" in local time.
fn local_time(iso: &str) -> String {
    use chrono::Datelike;
    match chrono::DateTime::parse_from_rfc3339(iso) {
        Ok(t) => {
            let t = t.with_timezone(&chrono::Local);
            let day = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"]
                [t.weekday().num_days_from_monday() as usize];
            format!("{day}, {}", t.format("%d.%m. %H:%M"))
        }
        Err(_) => iso.to_string(),
    }
}

impl SongStreamerApp {
    fn churchtools_request(
        &mut self,
        ctx: &egui::Context,
        job: impl FnOnce(&str, &str) -> Answer + Send + 'static,
    ) {
        let token = self.settings.churchtools_token.trim().to_string();
        let Some(base) = ct::base_url(&self.settings.churchtools_url) else {
            self.churchtools.message =
                "Bitte die ChurchTools-Adresse eintragen, z. B. gemeinde.church.tools".into();
            return;
        };
        if token.is_empty() {
            self.churchtools.message = "Bitte den Login-Token eintragen.".into();
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(&base, &token));
            ctx.request_repaint();
        });
        self.churchtools.rx = Some(rx);
        self.churchtools.message.clear();
    }

    pub fn churchtools_window(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.churchtools.rx
            && let Ok(answer) = rx.try_recv()
        {
            self.churchtools.rx = None;
            match answer {
                Answer::Events(Ok(e)) => {
                    if e.is_empty() {
                        self.churchtools.message =
                            "Keine kommenden Veranstaltungen gefunden.".into();
                    }
                    self.churchtools.events = e;
                }
                Answer::Agenda(name, Ok((agenda, songs))) => {
                    self.autosave_now();
                    if self.schedule_dirty {
                        self.churchtools.pending = Some((name, agenda, songs));
                    } else {
                        self.apply_agenda(&name, &agenda, &songs);
                    }
                }
                Answer::Events(Err(e)) | Answer::Agenda(_, Err(e)) => self.churchtools.message = e,
            }
        }
        if !self.churchtools.open {
            return;
        }
        let mut open = true;
        let mut load = None;
        egui::Window::new("Ablauf aus ChurchTools")
            .open(&mut open)
            .collapsible(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                egui::Grid::new("ct").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Adresse");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.churchtools_url)
                            .hint_text("gemeinde.church.tools")
                            .desired_width(280.0),
                    );
                    ui.end_row();
                    ui.label("Login-Token");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.churchtools_token)
                            .password(true)
                            .desired_width(280.0),
                    );
                    ui.end_row();
                });
                ui.weak("Den Token findest du in ChurchTools bei deiner Person unter „Berechtigungen“ → „Login-Token“. Er wird auf diesem Rechner in den Einstellungen gespeichert.");
                let busy = self.churchtools.rx.is_some();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!busy, egui::Button::new("Veranstaltungen laden"))
                        .clicked()
                    {
                        self.save_settings();
                        let from = chrono::Local::now().date_naive();
                        let to = from + chrono::Duration::days(60);
                        self.churchtools_request(ctx, move |base, token| {
                            Answer::Events(
                                get(base, token, &format!("/events?from={from}&to={to}"))
                                    .and_then(|t| ct::parse_events(&t).map_err(|e| e.to_string())),
                            )
                        });
                    }
                    if busy {
                        ui.spinner();
                    }
                });
                if !self.churchtools.message.is_empty() {
                    ui.colored_label(egui::Color32::from_rgb(230, 160, 80), &self.churchtools.message);
                }
                if let Some((name, agenda, songs)) = self.churchtools.pending.clone() {
                    ui.separator();
                    ui.label("Der aktuelle Ablauf hat ungespeicherte Änderungen. Ersetzen?");
                    ui.horizontal(|ui| {
                        if ui.button("Ersetzen").clicked() {
                            self.churchtools.pending = None;
                            self.apply_agenda(&name, &agenda, &songs);
                        }
                        if ui.button("Abbrechen").clicked() {
                            self.churchtools.pending = None;
                        }
                    });
                }
                if !self.churchtools.events.is_empty() {
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for e in &self.churchtools.events {
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(format!("{}   {}", local_time(&e.start), e.name)),
                                )
                                .clicked()
                            {
                                load = Some(e.clone());
                            }
                        }
                    });
                }
            });
        if let Some(e) = load {
            self.churchtools_request(ctx, move |base, token| {
                let agenda = get(base, token, &format!("/events/{}/agenda", e.id));
                let songs =
                    get(base, token, &format!("/events/{}/agenda/songs", e.id)).unwrap_or_default();
                Answer::Agenda(e.name, agenda.map(|a| (a, songs)))
            });
        }
        if !open {
            self.churchtools.open = false;
            self.save_settings();
        }
    }

    fn apply_agenda(&mut self, name: &str, agenda: &str, songs: &str) {
        let numbers = ct::parse_ccli(songs);
        match ct::agenda_to_schedule(agenda, &numbers, &self.library, self.settings.main_language) {
            Ok(r) => {
                self.new_schedule();
                let n = r.entries.len();
                self.schedule.items = r.entries;
                self.schedule_dirty = true;
                self.rebuild_slides();
                self.churchtools.message.clear();
                if r.missing.is_empty() {
                    self.churchtools.open = false;
                } else {
                    self.churchtools.message = format!(
                        "Diese Lieder fehlen in der Liederdatenbank: {}",
                        r.missing.join(", ")
                    );
                }
                self.status = format!("„{name}“ aus ChurchTools geladen: {n} Einträge");
            }
            Err(e) => self.churchtools.message = e.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn sends_token_and_reports_errors() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let t = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for answer in [
                "HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"data\":[]}",
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 302 Found\r\nLocation: http://example.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ] {
                let (mut s, _) = server.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut head = String::new();
                while r.read_line(&mut head).unwrap() > 2 {}
                seen.push(head);
                s.write_all(answer.as_bytes()).unwrap();
            }
            seen
        });
        assert_eq!(get(&base, "geheim", "/events").unwrap(), "{\"data\":[]}");
        assert!(get(&base, "x", "/events").unwrap_err().contains("Token"));
        assert!(get(&base, "x", "/events").is_err());
        let seen = t.join().unwrap();
        assert!(seen[0].starts_with("GET /api/events "));
        assert!(
            seen[0]
                .to_lowercase()
                .contains("authorization: login geheim")
        );
    }

    #[test]
    fn unreadable_time_is_shown_as_is() {
        assert_eq!(local_time("bald"), "bald");
        assert!(local_time("2026-12-28T09:00:00Z").contains("28.12."));
    }
}
