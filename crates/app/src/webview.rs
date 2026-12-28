// SPDX-License-Identifier: GPL-3.0-or-later
//! Connects the speaker web view (`web.rs`) with the app: publishes the state as
//! JSON and carries out what the browser asks for.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use serde_json::{Value, json};
use songstreamer_core::presentation::DisplayMode;
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::slides::{SlideContent, SlideKind};

use crate::app::SongStreamerApp;
use crate::web::{WebCommand, WebServer};

pub struct WebView {
    pub server: Option<WebServer>,
    pub error: Option<(u16, String)>,
    tx: Sender<WebCommand>,
    rx: Receiver<WebCommand>,
    last_sync: f64,
    /// QR code of the address (texture), rebuilt when the address changes.
    pub qr: Option<(String, egui::TextureHandle)>,
}

impl Default for WebView {
    fn default() -> Self {
        let (tx, rx) = channel();
        WebView {
            server: None,
            error: None,
            tx,
            rx,
            last_sync: f64::NEG_INFINITY,
            qr: None,
        }
    }
}

/// One slide for the browser; images get an id under which the file is served.
fn slide_json(s: &SlideContent, id: String, files: &mut HashMap<String, PathBuf>) -> Value {
    let mut v = json!({ "label": s.label });
    match &s.kind {
        SlideKind::Text {
            primary,
            translation,
        } => {
            v["text"] = json!(primary.join("\n"));
            if !s.chords.is_empty() {
                v["chords"] = json!(s.chords);
            }
            if !translation.is_empty() {
                v["translation"] = json!(translation.join("\n"));
            }
        }
        SlideKind::Image(path) => {
            files.insert(id.clone(), path.clone());
            v["image"] = json!(id);
        }
        SlideKind::Video { .. } => v["text"] = json!(format!("▶ Video: {}", s.label)),
        SlideKind::Audio { .. } => v["text"] = json!(format!("♫ Musik: {}", s.label)),
        SlideKind::Countdown { .. } => v["text"] = json!(format!("⏱ {}", s.label)),
        SlideKind::Design(d) => {
            v["text"] = match d.plain_text() {
                t if t.is_empty() && d.has_clock() => json!("◷ Uhr"),
                t => json!(t),
            }
        }
        SlideKind::Clock => v["text"] = json!("◷ Uhr"),
        SlideKind::Web(_) => v["text"] = json!(format!("🌐 {}", s.label)),
        SlideKind::Camera(device) => v["text"] = json!(format!("◉ Kamera: {device}")),
    }
    v
}

impl SongStreamerApp {
    /// Start/stop the server to match the settings, publish the state, run commands.
    pub fn update_web(&mut self, ctx: &egui::Context) {
        let wanted = self.settings.web_enabled.then_some(self.settings.web_port);
        let running = self.web.server.as_ref().map(|s| s.port);
        if wanted != running {
            self.web.server = None;
            if let Some(port) = wanted
                && self.web.error.as_ref().is_none_or(|(p, _)| *p != port)
            {
                match WebServer::start(port, self.web.tx.clone(), ctx.clone()) {
                    Ok(s) => {
                        self.web.server = Some(s);
                        self.web.error = None;
                    }
                    Err(e) => self.web.error = Some((port, e)),
                }
            }
            if wanted.is_none() {
                self.web.error = None;
            }
        }
        while let Ok(cmd) = self.web.rx.try_recv() {
            self.apply_web(cmd);
        }
        if self.web.server.is_none() {
            return;
        }
        let now = ctx.input(|i| i.time);
        if now - self.web.last_sync >= 0.25 {
            self.web.last_sync = now;
            self.publish_web_state();
        }
        // Keep the published clock and countdown fresh while phones are watching.
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }

    fn apply_web(&mut self, cmd: WebCommand) {
        match cmd {
            WebCommand::Remote(c) => self.apply_remote(c),
            WebCommand::GoTo { item, slide } => {
                let counts = self.slide_counts();
                if slide < counts.get(item).copied().unwrap_or(0) {
                    self.go_live(item, slide);
                    self.presentation.mode = DisplayMode::Normal;
                }
            }
            WebCommand::Message(text) => {
                self.presentation.overlay = text;
                self.presentation.overlay_ticker = false;
            }
            WebCommand::ShowImage(path) => {
                let title = format!("Foto vom Handy ({})", chrono::Local::now().format("%H:%M"));
                // Inserted after the live item, so "Weiter" afterwards continues the service.
                self.selected = self.presentation.item.or(self.selected);
                self.add_item(ScheduleItem::Image { path, title });
                if let Some(pos) = self.selected {
                    self.go_live(pos, 0);
                }
                self.presentation.mode = DisplayMode::Normal;
                self.status = "Foto vom Handy wird gezeigt".into();
            }
        }
        self.web.last_sync = f64::NEG_INFINITY;
    }

    fn publish_web_state(&mut self) {
        let Some(server) = &self.web.server else {
            return;
        };
        let mut files = HashMap::new();
        let live = self
            .presentation
            .item
            .map(|i| json!({ "item": i, "slide": self.presentation.slide }));
        let current = self.live_slide().map(|s| {
            slide_json(
                s,
                format!(
                    "c{}-{}",
                    self.presentation.item.unwrap_or(0),
                    self.presentation.slide
                ),
                &mut files,
            )
        });
        let next = self
            .next_slide()
            .map(|s| slide_json(s, "next".into(), &mut files));
        let items: Vec<Value> = self
            .schedule
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let slides: Vec<Value> = match self.slides.get(i) {
                    Some(Ok(v)) => v
                        .iter()
                        .enumerate()
                        .map(|(j, s)| slide_json(s, format!("{i}-{j}"), &mut files))
                        .collect(),
                    _ => Vec::new(),
                };
                json!({ "title": it.title(), "icon": it.icon(), "slides": slides })
            })
            .collect();
        let mode = match self.presentation.mode {
            DisplayMode::Normal => "normal",
            DisplayMode::Black => "black",
            DisplayMode::BackgroundOnly => "textoff",
            DisplayMode::Logo => "logo",
        };
        let playback = self.live_playback().map(|p| {
            json!({ "title": p.title, "playing": p.playing, "position": p.position,
                "duration": p.duration })
        });
        let state = json!({
            "time": self.clock.time,
            "date": self.clock.date,
            "title": self.live_item_title(),
            "mode": mode,
            "overlay": self.presentation.overlay,
            "messages": self.settings.messages,
            "clock_overlay": self.presentation.clock_overlay,
            "message": self.stage.message,
            "note": self.presentation.item.and_then(|i| self.schedule.items.get(i)).map(|e| e.note.clone()),
            "countdown": self.stage.remaining_secs(),
            "control": self.settings.web_allow_control,
            "live": live,
            "playback": playback,
            "current": current,
            "next": next,
            "items": items,
        });
        let mut sh = server.shared.lock().unwrap();
        sh.state = state.to_string();
        sh.files = files;
        sh.password = self.settings.web_password.clone();
        sh.allow_control = self.settings.web_allow_control;
        sh.upload_dir = self.settings.backgrounds_dir().join("Handy");
    }

    /// QR code texture for the address, so a phone can simply scan it.
    pub fn web_qr(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureHandle> {
        if self.web.qr.as_ref().is_none_or(|(u, _)| u != url) {
            let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
            let w = code.width();
            let quiet = 2;
            let size = w + 2 * quiet;
            let mut img = egui::ColorImage::filled([size, size], egui::Color32::WHITE);
            for (n, c) in code.to_colors().iter().enumerate() {
                if *c == qrcode::Color::Dark {
                    img[(n % w + quiet, n / w + quiet)] = egui::Color32::BLACK;
                }
            }
            let tex = ctx.load_texture("web-qr", img, egui::TextureOptions::NEAREST);
            self.web.qr = Some((url.to_string(), tex));
        }
        self.web.qr.as_ref().map(|(_, t)| t.clone())
    }
}
