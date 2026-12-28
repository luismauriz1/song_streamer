// SPDX-License-Identifier: GPL-3.0-or-later
//! Slide designer: place text, shapes and pictures with the mouse.

use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use songstreamer_core::design::{
    ClockShow, DesignSlide, Element, ElementKind, TextAlign, snap_axis,
};
use songstreamer_core::schedule::ScheduleItem;
use songstreamer_core::slides::{SlideContent, SlideKind};

use crate::app::SongStreamerApp;
use crate::ui::dialogs::BACKGROUND_EXTENSIONS;

pub struct Designer {
    title: String,
    slides: Vec<DesignSlide>,
    slide: usize,
    element: Option<usize>,
    /// Dragging the resize handle (otherwise the whole element).
    resizing: bool,
    /// Frame of the element when the drag began, and the pointer position then.
    drag: Option<([f32; 4], Pos2)>,
    undo: Vec<Vec<DesignSlide>>,
    /// State after the last finished change.
    settled: Vec<DesignSlide>,
    edit_index: Option<usize>,
}

impl Designer {
    pub fn new() -> Self {
        let slide = DesignSlide::presets().swap_remove(1).1;
        Designer {
            title: "Eigene Folien".into(),
            settled: vec![slide.clone()],
            slides: vec![slide],
            slide: 0,
            element: None,
            resizing: false,
            drag: None,
            undo: Vec::new(),
            edit_index: None,
        }
    }

    pub fn edit(index: usize, title: String, slides: Vec<DesignSlide>) -> Self {
        let slides = if slides.is_empty() {
            vec![DesignSlide::default()]
        } else {
            slides
        };
        Designer {
            title,
            settled: slides.clone(),
            slides,
            edit_index: Some(index),
            ..Designer::new()
        }
    }

    /// Call once per frame: a finished change (mouse released, field left) becomes one
    /// undo step.
    fn settle(&mut self, busy: bool) {
        if !busy && self.slides != self.settled {
            self.undo
                .push(std::mem::replace(&mut self.settled, self.slides.clone()));
            if self.undo.len() > 60 {
                self.undo.remove(0);
            }
        }
    }

    fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.slides != self.settled
    }

    fn undo(&mut self) {
        if self.slides == self.settled
            && let Some(s) = self.undo.pop()
        {
            self.settled = s;
        }
        self.slides = self.settled.clone();
        self.slide = self.slide.min(self.slides.len() - 1);
        self.element = None;
    }

    fn add(&mut self, e: Element) {
        let list = &mut self.slides[self.slide].elements;
        list.push(e);
        self.element = Some(list.len() - 1);
    }
}

fn frame(canvas: Rect, r: [f32; 4]) -> Rect {
    Rect::from_min_size(
        canvas.min + vec2(r[0] * canvas.width(), r[1] * canvas.height()),
        vec2(r[2] * canvas.width(), r[3] * canvas.height()),
    )
}

impl SongStreamerApp {
    pub fn designer_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.designer.take() else {
            return;
        };
        let mut open = true;
        let mut done = false;
        let mut cancel = false;
        let screen = ctx.content_rect().size();
        egui::Window::new("Folien gestalten")
            .open(&mut open)
            .collapsible(false)
            .default_size(vec2(screen.x * 0.9, screen.y * 0.86))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Titel");
                    ui.add(egui::TextEdit::singleline(&mut d.title).desired_width(220.0));
                    ui.separator();
                    self.designer_add_buttons(ui, &mut d);
                    ui.separator();
                    if ui
                        .add_enabled(d.can_undo(), egui::Button::new("Rückgängig"))
                        .clicked()
                    {
                        d.undo();
                    }
                });
                ui.separator();
                let bottom = 36.0;
                let height = (ui.available_height() - bottom).max(240.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(150.0, height), |ui| {
                        ui.vertical(|ui| self.designer_slides(ui, &mut d));
                    });
                    let props = 230.0;
                    let w = (ui.available_width() - props - 16.0).max(320.0);
                    let size = if w * 9.0 / 16.0 <= height {
                        vec2(w, w * 9.0 / 16.0)
                    } else {
                        vec2(height * 16.0 / 9.0, height)
                    };
                    self.designer_canvas(ui, &mut d, size);
                    ui.allocate_ui(vec2(props, height), |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("designer_props")
                            .show(ui, |ui| ui.vertical(|ui| designer_properties(ui, &mut d)));
                    });
                });
                ui.horizontal(|ui| {
                    if ui
                        .button(egui::RichText::new("Übernehmen").strong())
                        .clicked()
                    {
                        done = true;
                    }
                    if ui.button("Abbrechen").clicked() {
                        cancel = true;
                    }
                    ui.weak("Ziehen = verschieben · Ecke unten rechts = Größe · {Uhrzeit} und {Datum} werden ersetzt");
                });
            });
        if done {
            let title = match d.title.trim() {
                "" => "Eigene Folien".to_string(),
                t => t.to_string(),
            };
            let item = ScheduleItem::Design {
                title,
                slides: d.slides,
            };
            match d.edit_index.filter(|i| *i < self.schedule.items.len()) {
                Some(i) => {
                    *self.schedule.items[i] = item;
                    self.schedule_dirty = true;
                    self.rebuild_slides();
                }
                None => self.add_item(item),
            }
        } else if open && !cancel {
            let busy = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
            d.settle(busy);
            self.designer = Some(d);
        }
    }

    fn designer_add_buttons(&mut self, ui: &mut egui::Ui, d: &mut Designer) {
        if ui.button("+ Text").clicked() {
            d.add(Element::text(
                [0.25, 0.4, 0.5, 0.2],
                "Neuer Text",
                70.0,
                TextAlign::Center,
            ));
        }
        if ui.button("+ Rechteck").clicked() {
            d.add(Element::new(
                [0.3, 0.3, 0.4, 0.4],
                ElementKind::Rect {
                    color: [50, 100, 170],
                    radius: 20.0,
                },
            ));
        }
        if ui.button("+ Ellipse").clicked() {
            d.add(Element::new(
                [0.36, 0.25, 0.28, 0.5],
                ElementKind::Ellipse {
                    color: [230, 160, 50],
                },
            ));
        }
        if ui.button("+ Uhr").clicked() {
            d.add(Element::new(
                [0.62, 0.06, 0.34, 0.24],
                ElementKind::Clock {
                    show: ClockShow::Both,
                    seconds: false,
                    size: 120.0,
                    color: [255, 255, 255],
                    align: TextAlign::Right,
                    shadow: true,
                },
            ));
        }
        if ui.button("+ Bild").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Bilder", &["jpg", "jpeg", "png", "bmp", "gif", "webp"])
                .set_directory(self.settings.backgrounds_dir())
                .pick_file()
        {
            d.add(Element::new(
                [0.3, 0.25, 0.4, 0.5],
                ElementKind::Image { path, cover: false },
            ));
        }
    }

    fn designer_slides(&mut self, ui: &mut egui::Ui, d: &mut Designer) {
        let ctx = ui.ctx().clone();
        ui.menu_button("+ Folie", |ui| {
            for (name, preset) in DesignSlide::presets() {
                if ui.button(name).clicked() {
                    d.slides.insert(d.slide + 1, preset);
                    d.slide += 1;
                    d.element = None;
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.small_button("Kopie").clicked() {
                let s = d.slides[d.slide].clone();
                d.slides.insert(d.slide + 1, s);
                d.slide += 1;
            }
            if ui
                .add_enabled(d.slides.len() > 1, egui::Button::new("Löschen").small())
                .clicked()
            {
                d.slides.remove(d.slide);
                d.slide = d.slide.min(d.slides.len() - 1);
                d.element = None;
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(d.slide > 0, egui::Button::new("⬆").small())
                .clicked()
            {
                d.slides.swap(d.slide, d.slide - 1);
                d.slide -= 1;
            }
            if ui
                .add_enabled(d.slide + 1 < d.slides.len(), egui::Button::new("⬇").small())
                .clicked()
            {
                d.slides.swap(d.slide, d.slide + 1);
                d.slide += 1;
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("designer_slides")
            .show(ui, |ui| {
                for i in 0..d.slides.len() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(130.0, 73.0), Sense::click());
                    let content = design_content(&d.slides[i]);
                    let painter = ui.painter().clone();
                    self.paint_slide(&ctx, &painter, rect, Some(&content));
                    let selected = d.slide == i;
                    crate::render::tile_border(&painter, rect, false, selected || resp.hovered());
                    if resp.clicked() {
                        d.slide = i;
                        d.element = None;
                    }
                    ui.weak(format!("Folie {}", i + 1));
                }
            });
    }

    fn designer_canvas(&mut self, ui: &mut egui::Ui, d: &mut Designer, size: Vec2) {
        let ctx = ui.ctx().clone();
        let (canvas, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let painter = ui.painter().clone();
        let content = design_content(&d.slides[d.slide]);
        self.paint_slide(&ctx, &painter, canvas, Some(&content));
        crate::render::tile_border(&painter, canvas, false, false);

        let handle = |r: Rect| Rect::from_center_size(r.max, Vec2::splat(12.0));
        let pointer = resp.interact_pointer_pos();
        let hit = |d: &Designer, p: Pos2| {
            // The selected element stays in reach below others.
            let list = &d.slides[d.slide].elements;
            if let Some(i) = d.element
                && let Some(e) = list.get(i)
                && frame(canvas, e.rect).expand(4.0).contains(p)
            {
                return Some(i);
            }
            (0..list.len())
                .rev()
                .find(|&i| frame(canvas, list[i].rect).expand(3.0).contains(p))
        };
        if resp.drag_started()
            && let Some(p) = ctx.input(|i| i.pointer.press_origin())
        {
            d.resizing = d
                .element
                .and_then(|i| d.slides[d.slide].elements.get(i))
                .is_some_and(|e| handle(frame(canvas, e.rect)).expand(5.0).contains(p));
            if !d.resizing {
                d.element = hit(d, p);
            }
            if let Some(i) = d.element {
                d.drag = Some((d.slides[d.slide].elements[i].rect, p));
            }
        }
        if let (Some((start, origin)), Some(p), Some(i)) = (d.drag, pointer, d.element)
            && resp.dragged()
        {
            let delta = p - origin;
            let (dx, dy) = (delta.x / canvas.width(), delta.y / canvas.height());
            let r = &mut d.slides[d.slide].elements[i].rect;
            if d.resizing {
                r[2] = (start[2] + dx).clamp(0.005, 2.0);
                r[3] = (start[3] + dy).clamp(0.005, 2.0);
            } else {
                r[0] = snap_axis(start[0] + dx, r[2]);
                r[1] = snap_axis(start[1] + dy, r[3]);
            }
        }
        if resp.drag_stopped() {
            d.drag = None;
        }
        if resp.clicked()
            && let Some(p) = pointer
        {
            // A click picks the topmost element.
            let list = &d.slides[d.slide].elements;
            d.element = (0..list.len())
                .rev()
                .find(|&i| frame(canvas, list[i].rect).expand(3.0).contains(p));
        }
        if let Some(e) = d.element.and_then(|i| d.slides[d.slide].elements.get(i)) {
            let r = frame(canvas, e.rect);
            let blue = Color32::from_rgb(80, 150, 255);
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, blue), StrokeKind::Outside);
            painter.rect_filled(handle(r), 2.0, blue);
            if d.drag.is_some() {
                // Centre lines while moving
                let line = Stroke::new(1.0, Color32::from_rgb(255, 80, 160));
                if (r.center().x - canvas.center().x).abs() < 1.0 {
                    painter.line_segment(
                        [
                            pos2(canvas.center().x, canvas.top()),
                            pos2(canvas.center().x, canvas.bottom()),
                        ],
                        line,
                    );
                }
                if (r.center().y - canvas.center().y).abs() < 1.0 {
                    painter.line_segment(
                        [
                            pos2(canvas.left(), canvas.center().y),
                            pos2(canvas.right(), canvas.center().y),
                        ],
                        line,
                    );
                }
            }
        }
        if !ctx.egui_wants_keyboard_input()
            && ctx
                .input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
            && let Some(i) = d.element.take()
        {
            d.slides[d.slide].elements.remove(i);
        }
    }
}

fn design_content(s: &DesignSlide) -> SlideContent {
    SlideContent {
        kind: SlideKind::Design(s.clone()),
        ..Default::default()
    }
}

/// Colour, shadow and alignment of text and clock.
fn text_look(ui: &mut egui::Ui, color: &mut [u8; 3], align: &mut TextAlign, shadow: &mut bool) {
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(color);
        ui.checkbox(shadow, "Schatten");
    });
    ui.horizontal(|ui| {
        ui.selectable_value(align, TextAlign::Left, "links");
        ui.selectable_value(align, TextAlign::Center, "mitte");
        ui.selectable_value(align, TextAlign::Right, "rechts");
    });
}

fn designer_properties(ui: &mut egui::Ui, d: &mut Designer) {
    let slide = &mut d.slides[d.slide];
    let n = slide.elements.len();
    let Some(i) = d.element.filter(|i| *i < n) else {
        ui.strong("Folie");
        ui.horizontal(|ui| {
            ui.label("Farbe");
            ui.color_edit_button_srgb(&mut slide.background);
        });
        ui.label("Hintergrund (Bild/Video)");
        ui.horizontal(|ui| {
            if ui.button("Wählen…").clicked()
                && let Some(p) = rfd::FileDialog::new()
                    .add_filter("Bilder und Videos", BACKGROUND_EXTENSIONS)
                    .pick_file()
            {
                slide.background_image = Some(p);
            }
            if slide.background_image.is_some() && ui.button("Entfernen").clicked() {
                slide.background_image = None;
            }
        });
        ui.add_space(8.0);
        ui.weak("Element anklicken, um es zu bearbeiten.");
        return;
    };
    let mut remove = false;
    let mut swap = None;
    let mut copy = false;
    {
        let e = &mut slide.elements[i];
        ui.strong(e.kind.name());
        match &mut e.kind {
            ElementKind::Text {
                text,
                size,
                color,
                align,
                shadow,
            } => {
                ui.add(
                    egui::TextEdit::multiline(text)
                        .desired_rows(4)
                        .desired_width(210.0),
                );
                ui.add(egui::Slider::new(size, 16.0..=400.0).text("Größe"));
                text_look(ui, color, align, shadow);
            }
            ElementKind::Clock {
                show,
                seconds,
                size,
                color,
                align,
                shadow,
            } => {
                ui.radio_value(show, ClockShow::Time, "Uhrzeit");
                ui.radio_value(show, ClockShow::Date, "Datum");
                ui.radio_value(show, ClockShow::Both, "Uhrzeit und Datum");
                ui.add_enabled(
                    *show != ClockShow::Date,
                    egui::Checkbox::new(seconds, "Sekunden anzeigen"),
                );
                ui.add(egui::Slider::new(size, 16.0..=600.0).text("Größe"));
                text_look(ui, color, align, shadow);
            }
            ElementKind::Rect { color, radius } => {
                ui.color_edit_button_srgb(color);
                ui.add(egui::Slider::new(radius, 0.0..=300.0).text("Ecken"));
            }
            ElementKind::Ellipse { color } => {
                ui.color_edit_button_srgb(color);
            }
            ElementKind::Image { path, cover } => {
                ui.weak(
                    path.file_name()
                        .map_or(String::new(), |n| n.to_string_lossy().into_owned()),
                );
                if ui.button("Anderes Bild…").clicked()
                    && let Some(p) = rfd::FileDialog::new()
                        .add_filter("Bilder", &["jpg", "jpeg", "png", "bmp", "gif", "webp"])
                        .pick_file()
                {
                    *path = p;
                }
                ui.checkbox(cover, "Rahmen füllen");
            }
        }
        ui.add(egui::Slider::new(&mut e.opacity, 0.0..=1.0).text("Deckkraft"));
        ui.add_space(6.0);
        ui.weak("Lage und Größe in %");
        egui::Grid::new("design_rect")
            .num_columns(4)
            .show(ui, |ui| {
                for (k, label) in ["x", "y", "b", "h"].into_iter().enumerate() {
                    ui.label(label);
                    let mut v = e.rect[k] * 100.0;
                    let range = if k < 2 { -100.0..=100.0 } else { 0.5..=200.0 };
                    if ui
                        .add(egui::DragValue::new(&mut v).range(range).max_decimals(1))
                        .changed()
                    {
                        e.rect[k] = v / 100.0;
                    }
                    if k == 1 {
                        ui.end_row();
                    }
                }
            });
        ui.horizontal(|ui| {
            if ui.button("Mittig ↔").clicked() {
                e.rect[0] = 0.5 - e.rect[2] / 2.0;
            }
            if ui.button("Mittig ↕").clicked() {
                e.rect[1] = 0.5 - e.rect[3] / 2.0;
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(i + 1 < n, egui::Button::new("Nach vorn"))
                .clicked()
            {
                swap = Some(i + 1);
            }
            if ui
                .add_enabled(i > 0, egui::Button::new("Nach hinten"))
                .clicked()
            {
                swap = Some(i - 1);
            }
        });
        ui.horizontal(|ui| {
            copy = ui.button("Kopieren").clicked();
            remove = ui.button("Löschen").clicked();
        });
    }
    if let Some(j) = swap {
        slide.elements.swap(i, j);
        d.element = Some(j);
    } else if copy {
        let mut e = slide.elements[i].clone();
        e.rect[0] += 0.03;
        e.rect[1] += 0.03;
        slide.elements.push(e);
        d.element = Some(n);
    } else if remove {
        slide.elements.remove(i);
        d.element = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_is_one_undo_step() {
        let mut d = Designer::new();
        let start = d.slides.clone();
        for x in [0.1, 0.2, 0.3] {
            d.slides[0].elements[0].rect[0] = x;
            d.settle(true);
        }
        d.settle(false);
        d.slides[0].background = [1, 2, 3];
        d.settle(false);
        d.undo();
        assert_eq!(d.slides[0].elements[0].rect[0], 0.3);
        d.undo();
        assert_eq!(d.slides, start);
        assert!(!d.can_undo());
    }
}
