// SPDX-License-Identifier: GPL-3.0-or-later
//! Web page items: the dialog, and the large view for operating the page.

use egui::{Color32, Event, Key, RichText, Sense, vec2};
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::webpage;

use crate::app::SongStreamerApp;
use crate::browser::{Input, PAGE};
use crate::render::{fit_16_9, paint_texture, tile_border};

#[derive(Default)]
pub struct WebDialog {
    pub title: String,
    pub url: String,
    pub edit_index: Option<usize>,
}

/// State of the large view.
#[derive(Default)]
pub struct WebPanel {
    address: String,
    pressed: bool,
    /// The keyboard belongs to the page.
    pub focused: bool,
}

impl SongStreamerApp {
    pub fn web_dialog_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.web_dialog.take() else {
            return;
        };
        let (mut open, mut ok, mut cancel) = (true, false, false);
        let url = webpage::normalize(&d.url);
        egui::Window::new("Internetseite oder YouTube-Video")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Adresse");
                let field = ui.add(
                    egui::TextEdit::singleline(&mut d.url)
                        .hint_text("z. B. www.gemeinde.de oder ein YouTube-Link")
                        .desired_width(440.0),
                );
                if d.url.is_empty() {
                    field.request_focus();
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if url.is_none() && !d.url.trim().is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, "Das ist keine Internetadresse.");
                }
                ui.label("Name im Ablauf (freiwillig)");
                ui.add(egui::TextEdit::singleline(&mut d.title).desired_width(440.0));
                ui.weak("Die Seite braucht im Gottesdienst eine Internetverbindung.");
                ui.horizontal(|ui| {
                    ok = ui
                        .add_enabled(url.is_some(), egui::Button::new("Übernehmen"))
                        .clicked()
                        || (enter && url.is_some());
                    cancel = ui.button("Abbrechen").clicked();
                });
            });
        match url.filter(|_| ok) {
            Some(url) => {
                let title = match d.title.trim() {
                    "" if webpage::is_youtube(&url) => "YouTube-Video".to_string(),
                    "" => webpage::host(&url).unwrap_or_else(|| url.clone()),
                    t => t.to_string(),
                };
                let item = ScheduleItem::Web { url, title };
                match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                    Some(i) => {
                        *self.schedule.items[i] = item;
                        self.schedule_dirty = true;
                        self.rebuild_slides();
                    }
                    None => self.add_item(item),
                }
            }
            None if open && !cancel => self.web_dialog = Some(d),
            None => {}
        }
    }

    /// The page in large: look at it, prepare it and operate it while it is live.
    pub fn web_page_view(&mut self, ui: &mut egui::Ui, sel: usize, url: &str) {
        let live = self.presentation.item == Some(sel);
        ui.horizontal(|ui| {
            if live {
                ui.label(
                    RichText::new("● LIVE")
                        .strong()
                        .color(super::panels::LIVE_RED),
                );
            } else if ui
                .button(RichText::new("▶ Live zeigen").strong())
                .on_hover_text("Vorher kannst du die Seite hier in Ruhe vorbereiten")
                .clicked()
            {
                self.go_live(sel, 0);
            }
            ui.separator();
            for (icon, hint, input) in [
                ("⬅", "Zurück", Input::Back),
                ("➡", "Vorwärts", Input::Forward),
                ("⟳", "Neu laden", Input::Reload),
            ] {
                if ui.button(icon).on_hover_text(hint).clicked() {
                    self.browser.send(url, input);
                }
            }
            let current = self.browser.address(url).unwrap_or_else(|| url.to_string());
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.web_panel.address)
                    .desired_width((ui.available_width() - 170.0).max(120.0)),
            );
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && let Some(to) = webpage::normalize(&self.web_panel.address)
            {
                self.browser.send(url, Input::Go(to));
            } else if !field.has_focus() {
                self.web_panel.address.clone_from(&current);
            }
            if ui
                .add_enabled(
                    !live && current != url,
                    egui::Button::new("Als Start merken"),
                )
                .on_hover_text("Diese Seite im Ablauf speichern statt der bisherigen")
                .clicked()
                && let Some(new) = webpage::normalize(&current)
                && let Some(ScheduleItem::Web { url, .. }) =
                    self.schedule.items.get_mut(sel).map(|e| &mut e.item)
            {
                *url = new;
                self.schedule_dirty = true;
                self.rebuild_slides();
            }
        });
        if let Some(e) = self.browser.error(url) {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
        ui.weak(if self.web_panel.focused {
            "Die Tastatur gehört jetzt der Seite. Zum Weiterschalten neben die Seite klicken."
        } else {
            "Klicken und Scrollen im Bild bedient die Seite, auch während sie live ist."
        });

        self.page_media_controls(ui, url);

        let space = ui.available_size();
        let (area, _) = ui.allocate_exact_size(vec2(space.x, space.y - 4.0), Sense::hover());
        let rect = fit_16_9(area);
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("web-page", sel)),
            Sense::click_and_drag(),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        match self.browser.textures.get(url) {
            Some(t) => paint_texture(&painter, rect, t, false),
            None if self.browser.error(url).is_none() => {
                egui::Spinner::new().paint_at(
                    ui,
                    egui::Rect::from_center_size(rect.center(), vec2(40.0, 40.0)),
                );
            }
            None => {}
        }
        tile_border(&painter, rect, live, self.web_panel.focused);

        for input in self.web_input(ui, &resp, rect) {
            self.browser.send(url, input);
        }
    }

    fn web_input(&mut self, ui: &egui::Ui, resp: &egui::Response, rect: egui::Rect) -> Vec<Input> {
        let mut out = Vec::new();
        let scale = PAGE[0] / rect.width().max(1.0);
        let to_page = |p: egui::Pos2| ((p - rect.min) * scale).to_pos2();
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let (moved, down, up, wheel) = ui.input(|i| {
            (
                i.pointer.delta() != egui::Vec2::ZERO,
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.smooth_scroll_delta(),
            )
        });
        if let Some(p) = pointer {
            let pos = to_page(p);
            if moved && (resp.hovered() || self.web_panel.pressed) {
                out.push(Input::Move(pos));
            }
            if down && resp.is_pointer_button_down_on() {
                resp.request_focus();
                self.web_panel.pressed = true;
                out.push(Input::Move(pos));
                out.push(Input::Button {
                    pos,
                    down: true,
                    clicks: 1,
                });
            } else if down {
                resp.surrender_focus();
            }
            if resp.hovered() && wheel != egui::Vec2::ZERO {
                out.push(Input::Wheel(pos, wheel * scale));
            }
            if up && std::mem::take(&mut self.web_panel.pressed) {
                out.push(Input::Button {
                    pos,
                    down: false,
                    clicks: 1,
                });
            }
        }
        self.web_panel.focused = resp.has_focus();
        if resp.has_focus() {
            // Arrow keys, Tab and Esc go to the page instead of moving the focus.
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    resp.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
            ui.input(|i| {
                for e in &i.events {
                    match e {
                        Event::Text(t) | Event::Paste(t) => out.push(Input::Text(t.clone())),
                        Event::Key {
                            key,
                            pressed: true,
                            modifiers,
                            ..
                        } => out.push(Input::Key(*key, *modifiers)),
                        _ => {}
                    }
                }
            });
        }
        out
    }
}
