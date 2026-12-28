// SPDX-License-Identifier: GPL-3.0-or-later
//! Play, pause and stop: one set of controls for videos, music and the video on a web page,
//! used by the main window, the speaker view in the browser, keys, OSC and MIDI.

use egui::RichText;
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::slides::SlideKind;
use songstreamer_core::webpage;

use crate::app::SongStreamerApp;
use crate::browser::{Input, PageMedia};
use crate::media::format_time;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Go on, or start again after the end.
    Play,
    Pause,
    /// Halt and go back to the start.
    Stop,
    /// Jump to this second.
    Seek(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Page(String),
    Video,
    Music,
}

/// What the controls act on.
#[derive(Debug, Clone, PartialEq)]
pub struct Playback {
    pub source: Source,
    pub title: String,
    pub playing: bool,
    pub position: f64,
    pub duration: Option<f64>,
}

fn page_playback(url: &str, title: &str, m: Option<PageMedia>) -> Playback {
    Playback {
        source: Source::Page(url.to_string()),
        title: format!("▶ {title}"),
        playing: m.is_some_and(|m| m.playing),
        position: m.map_or(0.0, |m| m.position),
        duration: m.and_then(|m| m.duration),
    }
}

/// Buttons and time bar. Returns what was clicked.
pub fn playback_bar(ui: &mut egui::Ui, p: &Playback) -> Option<Control> {
    let mut out = None;
    ui.horizontal(|ui| {
        let (label, control) = if p.playing {
            ("⏸ Pause", Control::Pause)
        } else {
            ("▶ Abspielen", Control::Play)
        };
        let size = egui::vec2(110.0, 28.0);
        if ui
            .add_sized(size, egui::Button::new(RichText::new(label).strong()))
            .on_hover_text("Taste P, wenn es live ist")
            .clicked()
        {
            out = Some(control);
        }
        if ui
            .add_sized(egui::vec2(80.0, 28.0), egui::Button::new("⏹ Stopp"))
            .on_hover_text("Anhalten und zurück zum Anfang")
            .clicked()
        {
            out = Some(Control::Stop);
        }
    });
    ui.horizontal(|ui| {
        let Some(d) = p.duration else {
            ui.monospace(format_time(p.position));
            return;
        };
        let mut t = p.position.min(d);
        ui.spacing_mut().slider_width = (ui.available_width() - 110.0).clamp(60.0, 500.0);
        let r = ui.add(egui::Slider::new(&mut t, 0.0..=d).show_value(false));
        ui.monospace(format!("{} / {}", format_time(t), format_time(d)));
        // Jump when the handle is released or the bar was clicked.
        if r.drag_stopped() || r.clicked() {
            out = Some(Control::Seek(t as u32));
        }
    });
    out
}

impl SongStreamerApp {
    /// The live video, the video on the live page, or the music.
    pub fn live_playback(&self) -> Option<Playback> {
        let live = self.live_slide();
        if let Some(s) = live
            && let SlideKind::Web(url) = &s.kind
        {
            let media = self.browser.media(url);
            if media.is_some() || webpage::is_youtube(url) {
                return Some(page_playback(url, &s.label, media));
            }
        }
        if let Some(v) = self.media.live() {
            return Some(Playback {
                source: Source::Video,
                title: format!("▶ {}", live.map_or("Video", |s| &s.label)),
                playing: !v.is_paused() && !v.ended(),
                position: v.position().min(v.info.duration.unwrap_or(f64::MAX)),
                duration: v.info.duration,
            });
        }
        if let Some(m) = &self.media.music {
            return Some(Playback {
                source: Source::Music,
                title: format!("♫ {}", m.title),
                playing: !m.is_paused(),
                position: m.position().as_secs_f64(),
                duration: m.duration.map(|d| d.as_secs_f64()),
            });
        }
        // Music that has ended or was stopped can be started again.
        live.filter(|s| matches!(s.kind, SlideKind::Audio { .. }))
            .map(|s| Playback {
                source: Source::Music,
                title: format!("♫ {}", s.label),
                playing: false,
                position: 0.0,
                duration: None,
            })
    }

    pub fn control_playback(&mut self, control: Control) {
        let Some(p) = self.live_playback() else {
            return;
        };
        match p.source {
            Source::Page(url) => self.browser.send(&url, Input::Media(control)),
            Source::Video => {
                let ctx = self.ctx.clone();
                self.media.control_video(&ctx, control);
            }
            Source::Music => match (control, &self.media.music) {
                (Control::Play, Some(m)) => m.set_paused(false),
                // Start the live music item again.
                (Control::Play, None) => self.music_started = None,
                (Control::Pause, Some(m)) => m.set_paused(true),
                (Control::Seek(t), Some(m)) => m.seek(f64::from(t)),
                (Control::Stop, _) => self.media.stop_music(),
                (_, None) => {}
            },
        }
    }

    /// Key P.
    pub fn play_pause(&mut self) {
        if let Some(p) = self.live_playback() {
            self.control_playback(if p.playing {
                Control::Pause
            } else {
                Control::Play
            });
        }
    }

    /// Controls above the slide of a video or music item.
    pub fn item_playback(&mut self, ui: &mut egui::Ui, sel: usize) {
        let video = match self.schedule.items.get(sel).map(|e| &e.item) {
            Some(ScheduleItem::Video { .. }) => true,
            Some(ScheduleItem::Audio { .. }) => false,
            _ => return,
        };
        let live = self.presentation.item == Some(sel);
        if live && let Some(p) = self.live_playback() {
            if let Some(c) = playback_bar(ui, &p) {
                self.control_playback(c);
            }
        } else if ui
            .button(RichText::new("▶ Abspielen").strong())
            .on_hover_text(if video {
                "Zeigt das Video auf allen Ausgaben"
            } else {
                "Schaltet die Musik live"
            })
            .clicked()
        {
            self.go_live(sel, 0);
        }
    }

    /// Controls above a web page, also while it is only being prepared.
    pub fn page_media_controls(&mut self, ui: &mut egui::Ui, url: &str) {
        let media = self.browser.media(url);
        if (media.is_some() || webpage::is_youtube(url))
            && let Some(c) = playback_bar(ui, &page_playback(url, "", media))
        {
            self.browser.send(url, Input::Media(c));
        }
    }
}
