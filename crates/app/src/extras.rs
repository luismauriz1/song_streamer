// SPDX-License-Identifier: GPL-3.0-or-later
//! Remote control, text file for OBS, song usage log and reports.

use songstreamer_core::presentation::{DisplayMode, PartKey};
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::slides::SlideKind;
use songstreamer_core::usage;

use crate::app::SongStreamerApp;
use crate::playback::Control;
use crate::remote::Command;

impl SongStreamerApp {
    /// Start/stop OSC and MIDI listeners and carry out received commands.
    pub fn update_remote(&mut self, ctx: &egui::Context) {
        let osc = self.settings.osc_enabled.then_some(self.settings.osc_port);
        self.remote.update(ctx, osc, self.settings.midi_enabled);
        for cmd in self.remote.poll() {
            self.apply_remote(cmd);
        }
    }

    pub fn apply_remote(&mut self, cmd: Command) {
        let counts = self.slide_counts();
        let advance = self.settings.auto_advance_item;
        let p = &mut self.presentation;
        match cmd {
            Command::Next => {
                p.next(&counts, advance);
            }
            Command::Prev => {
                p.prev(&counts, advance);
            }
            Command::NextItem => {
                p.next_item(&counts);
            }
            Command::PrevItem => {
                p.prev_item(&counts);
            }
            Command::Slide(n) => {
                if let Some(item) = p.item.or(self.selected)
                    && n >= 1
                    && n <= counts.get(item).copied().unwrap_or(0)
                {
                    p.go_to(item, n - 1);
                }
            }
            Command::Item(n) => {
                if n >= 1 && counts.get(n - 1).copied().unwrap_or(0) > 0 {
                    p.go_to(n - 1, 0);
                }
            }
            Command::Black => {
                p.toggle(DisplayMode::Black);
            }
            Command::TextOff => {
                p.toggle(DisplayMode::BackgroundOnly);
            }
            Command::Logo => {
                p.toggle(DisplayMode::Logo);
            }
            Command::Normal => {
                p.mode = DisplayMode::Normal;
                p.overlay = None;
            }
            Command::PlayPause => self.play_pause(),
            Command::Play => self.control_playback(Control::Play),
            Command::Pause => self.control_playback(Control::Pause),
            Command::Stop => self.control_playback(Control::Stop),
            Command::Seek(t) => self.control_playback(Control::Seek(t)),
            Command::MusicStop => self.media.stop_music(),
            Command::Clock => {
                p.clock_overlay = !p.clock_overlay;
            }
            Command::Chorus => {
                if let Some(item) = p.item
                    && let Some(Ok(slides)) = self.slides.get(item)
                {
                    let _ = p.jump_to_part(slides, PartKey::Chorus);
                }
            }
        }
        self.selected = self.presentation.item.or(self.selected);
    }

    /// Slideshows with "seconds" set advance automatically and loop.
    pub fn advance_slideshow(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let pos = (self.presentation.item, self.presentation.slide);
        if self.slideshow_clock.0 != pos {
            self.slideshow_clock = (pos, now);
        }
        let (Some(item), slide) = pos else { return };
        let Some(ScheduleItem::Slideshow { seconds, .. }) =
            self.schedule.items.get(item).map(|e| &e.item)
        else {
            return;
        };
        if *seconds == 0 || self.presentation.mode != DisplayMode::Normal {
            return;
        }
        let count = self.slide_counts().get(item).copied().unwrap_or(0);
        let wait = *seconds as f64 - (now - self.slideshow_clock.1);
        if wait <= 0.0 && count > 0 {
            self.presentation.go_to(item, (slide + 1) % count);
            self.slideshow_clock = ((Some(item), (slide + 1) % count), now);
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.05)));
        }
    }

    /// Text of the live slide as plain lines ("" when nothing is shown).
    pub fn live_text(&self) -> String {
        if self.presentation.mode != DisplayMode::Normal {
            return String::new();
        }
        match self.live_slide().map(|s| &s.kind) {
            Some(SlideKind::Text {
                primary,
                translation,
            }) => {
                let mut lines: Vec<&str> = primary.iter().map(String::as_str).collect();
                if !translation.is_empty() {
                    lines.push("");
                    lines.extend(translation.iter().map(String::as_str));
                }
                lines.join("\n").trim().to_string()
            }
            Some(SlideKind::Design(d)) => self.clock.fill(&d.plain_text()),
            _ => String::new(),
        }
    }

    /// Keep the OBS text file in sync with the live slide.
    pub fn update_text_file(&mut self) {
        let Some(path) = self.settings.text_file.clone() else {
            return;
        };
        let text = self.live_text();
        if self.last_text_file.as_deref() == Some(text.as_str()) {
            return;
        }
        // Write to a temporary file first, so OBS never reads a half-written file.
        let tmp = path.with_extension("tmp");
        let result = std::fs::write(&tmp, &text).and_then(|_| std::fs::rename(&tmp, &path));
        if let Err(e) = result {
            self.status = format!("Textdatei {}: {e}", path.display());
        }
        self.last_text_file = Some(text);
    }

    /// Log a song for the CCLI / VG Musikedition report when it goes live.
    pub fn log_usage(&mut self) {
        if !self.settings.usage_log {
            return;
        }
        let Some(item) = self.presentation.item else {
            return;
        };
        let Some(ScheduleItem::Song { path, .. }) = self.schedule.items.get(item).map(|e| &e.item)
        else {
            return;
        };
        if self.last_logged.as_ref() == Some(path) {
            return;
        }
        self.last_logged = Some(path.clone());
        let full = if path.is_absolute() {
            path.clone()
        } else {
            self.settings.songs_dir().join(path)
        };
        let song = match self.library.get_by_path(&full) {
            Some(s) => s.clone(),
            None => match songstreamer_core::sng::load(&full) {
                Ok(s) => s,
                Err(_) => return,
            },
        };
        let now = chrono::Local::now();
        let file = full
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let log = self.settings.reports_dir().join(usage::LOG_FILE);
        if let Err(e) = usage::record(
            &log,
            &now.format("%Y-%m-%d").to_string(),
            &now.format("%H:%M").to_string(),
            &song,
            &file,
        ) {
            self.status = format!("Liednutzung konnte nicht gespeichert werden: {e}");
        }
    }

    /// "Liedbericht" window: export the uses of a quarter as CSV.
    pub fn report_window(&mut self, ctx: &egui::Context) {
        let mut open = self.report.is_some();
        let Some((year, quarter)) = self.report.as_mut() else {
            return;
        };
        let mut export = false;
        egui::Window::new("Liedbericht (CCLI / VG Musikedition)")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Gezeigte Lieder eines Quartals als Tabelle (CSV, öffnet in Excel) – für die CCLI-Meldung und die VG Musikedition.");
                ui.horizontal(|ui| {
                    ui.label("Jahr");
                    ui.add(egui::DragValue::new(year).range(2000..=2100));
                    ui.label("Quartal");
                    for q in 1..=4u8 {
                        ui.selectable_value(quarter, q, format!("Q{q}"));
                    }
                });
                export = ui.button("Bericht speichern…").clicked();
            });
        if export {
            let (y, q) = (*year, *quarter);
            let (from, to) = usage::quarter_range(y, q);
            let log = std::fs::read_to_string(self.settings.reports_dir().join(usage::LOG_FILE))
                .unwrap_or_default();
            let rows = usage::report(&log, &from, &to);
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_directory(self.settings.reports_dir())
                .set_file_name(format!("Liedbericht-{y}-Q{q}.csv"))
                .save_file()
            {
                self.status = match std::fs::write(&path, usage::report_csv(&rows, &from, &to)) {
                    Ok(()) => format!(
                        "Liedbericht gespeichert: {} Lieder ({})",
                        rows.len(),
                        path.display()
                    ),
                    Err(e) => format!("Liedbericht: {e}"),
                };
            }
        }
        if !open {
            self.report = None;
        }
    }
}
