// SPDX-License-Identifier: GPL-3.0-or-later
//! The one renderer used for thumbnails, previews and the projector output,
//! so what the operator sees matches the projection exactly.

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, Context, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2,
    vec2,
};
use songstreamer_core::design::{ClockShow, DesignSlide, ElementKind, TextAlign};
use songstreamer_core::presentation::DisplayMode;
use songstreamer_core::schedule::is_video_path;
use songstreamer_core::settings::{Corner, HAlign, OutputContent, Settings, Theme, VAlign};
use songstreamer_core::slides::{SlideContent, SlideKind};
use std::collections::HashMap;

use crate::media::Media;
use crate::textures::TextureCache;

/// Everything that is visible on the output (except the overlay, which is not cross-faded).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    pub slide: Option<SlideContent>,
    pub mode: DisplayMode,
}

/// Reference height: theme sizes are given for a 1080 px high output.
const REF_HEIGHT: f32 = 1080.0;

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Largest 16:9 rect that fits into `outer`, centered.
pub fn fit_16_9(outer: Rect) -> Rect {
    let w = outer.width().min(outer.height() * 16.0 / 9.0);
    Rect::from_center_size(outer.center(), vec2(w, w * 9.0 / 16.0))
}

/// Text of a designed element: starts at the top of its frame and wraps at its width.
/// Each part has its own size in pixels.
fn paint_box(
    painter: &Painter,
    area: Rect,
    parts: &[(String, f32)],
    color: [u8; 3],
    align: TextAlign,
    shadow: bool,
) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = area.width();
    job.halign = match align {
        TextAlign::Left => Align::LEFT,
        TextAlign::Center => Align::Center,
        TextAlign::Right => Align::RIGHT,
    };
    for (text, px) in parts {
        let px = px.max(1.0);
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: FontId::proportional(px),
                color: rgb(color),
                line_height: Some(px * 1.2),
                ..Default::default()
            },
        );
    }
    let galley = painter.layout_job(job);
    let b = galley.rect;
    let left = match align {
        TextAlign::Left => area.left(),
        TextAlign::Center => area.center().x - b.width() / 2.0,
        TextAlign::Right => area.right() - b.width(),
    };
    let pos = pos2(left, area.top()) - b.min.to_vec2();
    if shadow {
        let px = parts.first().map_or(0.0, |p| p.1);
        painter.galley_with_override_text_color(
            pos + Vec2::splat((px * 0.05).max(0.5)),
            galley.clone(),
            Color32::from_black_alpha(150),
        );
    }
    painter.galley(pos, galley, rgb(color));
}

/// Current time and date, formatted once per frame.
#[derive(Debug, Clone, Default)]
pub struct ClockText {
    pub time: String,
    pub date: String,
    /// Seconds since midnight.
    pub now_secs: i64,
    /// Seconds the live countdown has been running.
    pub live_secs: i64,
}

impl ClockText {
    pub fn now(seconds: bool) -> Self {
        use chrono::{Datelike, Local, Timelike};
        let now = Local::now();
        ClockText {
            time: now
                .format(if seconds { "%H:%M:%S" } else { "%H:%M" })
                .to_string(),
            date: songstreamer_core::clock::format_date_de(
                now.weekday().num_days_from_monday(),
                now.day(),
                now.month(),
                now.year(),
            ),
            now_secs: i64::from(now.num_seconds_from_midnight()),
            live_secs: 0,
        }
    }
}

impl ClockText {
    /// The time with or without seconds, whatever the general setting is.
    pub fn time_of_day(&self, seconds: bool) -> String {
        let s = self.now_secs;
        let mut t = format!("{:02}:{:02}", s / 3600, s / 60 % 60);
        if seconds {
            t += &format!(":{:02}", s % 60);
        }
        t
    }

    /// Replace the placeholders for time and date.
    pub fn fill(&self, text: &str) -> String {
        text.replace("{Uhrzeit}", &self.time)
            .replace("{Datum}", &self.date)
    }

    /// Remaining seconds of a countdown slide (never negative).
    pub fn countdown(&self, until: &str, minutes: u32) -> i64 {
        songstreamer_core::messages::seconds_until(until, self.now_secs)
            .unwrap_or_else(|| (i64::from(minutes) * 60 - self.live_secs).max(0))
    }
}

/// What one output shows: content, layers and look.
#[derive(Debug, Clone, Copy)]
pub struct Look<'a> {
    /// Everything, or only the text for keying in a stream.
    pub content: OutputContent,
    /// Paint background images (theme and per song); off = background colour only.
    pub background_images: bool,
    pub slide: bool,
    pub messages: bool,
    pub clock: bool,
    /// Template of the output; wins over the one of the slide.
    pub template: Option<&'a str>,
}

impl Default for Look<'_> {
    fn default() -> Self {
        Look {
            content: OutputContent::Full,
            background_images: true,
            slide: true,
            messages: true,
            clock: true,
            template: None,
        }
    }
}

impl<'a> From<&'a songstreamer_core::settings::OutputConfig> for Look<'a> {
    fn from(c: &'a songstreamer_core::settings::OutputConfig) -> Self {
        Look {
            content: c.content,
            background_images: !c.hide_background_image,
            slide: c.show_slide,
            messages: c.show_messages,
            clock: c.show_clock,
            template: c.template.as_deref(),
        }
    }
}

pub struct Renderer<'a> {
    pub ctx: &'a Context,
    pub settings: &'a Settings,
    pub look: Look<'a>,
    /// Background chosen by hand during the service; replaces all others.
    pub live_background: Option<&'a std::path::Path>,
    /// Look of the slide being painted (set by `paint_scene`).
    pub theme: &'a Theme,
    pub textures: &'a mut TextureCache,
    pub media: &'a mut Media,
    pub clock: &'a ClockText,
    /// Latest frame per camera device.
    pub cameras: &'a HashMap<String, egui::TextureHandle>,
    /// Latest picture per web page.
    pub pages: &'a HashMap<String, egui::TextureHandle>,
}

impl Renderer<'_> {
    /// Paint a scene into `rect` with the given opacity (used for cross-fades).
    pub fn paint_scene(&mut self, painter: &Painter, rect: Rect, scene: &Scene, opacity: f32) {
        let mut painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        painter.multiply_opacity(opacity);
        let scale = rect.height() / REF_HEIGHT;
        // The logo belongs to the output, not to the slide that happens to be live.
        let of_slide = scene
            .slide
            .as_ref()
            .filter(|_| scene.mode != DisplayMode::Logo)
            .and_then(|s| s.template.as_deref());
        self.theme = self.settings.theme_for(self.look.template.or(of_slide));
        let hidden;
        let scene = if !self.look.slide && scene.mode == DisplayMode::Normal {
            hidden = Scene {
                slide: scene.slide.clone(),
                mode: DisplayMode::BackgroundOnly,
            };
            &hidden
        } else {
            scene
        };
        if self.look.content != OutputContent::Full {
            self.paint_keyed(&painter, rect, scene, scale);
            return;
        }

        if scene.mode == DisplayMode::Black {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            return;
        }

        // Image slides replace the background entirely.
        if scene.mode == DisplayMode::Normal
            && let Some(SlideContent {
                kind: SlideKind::Image(path) | SlideKind::Video { path, .. },
                ..
            }) = &scene.slide
        {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            self.paint_image(&painter, rect, path, false);
            return;
        }
        if scene.mode == DisplayMode::Normal
            && let Some(SlideContent {
                kind: SlideKind::Camera(device),
                ..
            }) = &scene.slide
        {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            match self.cameras.get(device) {
                Some(tex) => paint_texture(&painter, rect, tex, false),
                None => {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        format!("◉ {device}"),
                        FontId::proportional((rect.height() / 16.0).max(8.0)),
                        Color32::from_gray(150),
                    );
                }
            }
            return;
        }

        if scene.mode == DisplayMode::Normal
            && let Some(SlideContent {
                kind: SlideKind::Web(url),
                ..
            }) = &scene.slide
        {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
            if let Some(tex) = self.pages.get(url) {
                paint_texture(&painter, rect, tex, false);
            }
            return;
        }

        if scene.mode == DisplayMode::Normal
            && let Some(SlideContent {
                kind: SlideKind::Design(design),
                ..
            }) = &scene.slide
        {
            painter.rect_filled(rect, 0.0, rgb(design.background));
            if self.look.background_images
                && let Some(p) = &design.background_image
            {
                self.paint_image(&painter, rect, p, true);
            }
            self.paint_design(&painter, rect, design, scale);
            return;
        }

        self.paint_background(&painter, rect, scene.slide.as_ref());

        match scene.mode {
            DisplayMode::Logo => self.paint_logo(&painter, rect, scale),
            DisplayMode::BackgroundOnly | DisplayMode::Black => {}
            DisplayMode::Normal => {
                if let Some(slide) = &scene.slide {
                    if slide.kind == SlideKind::Clock {
                        self.paint_clock_slide(&painter, rect, scale);
                    }
                    if let SlideKind::Countdown { until, minutes } = &slide.kind {
                        self.paint_countdown(&painter, rect, &slide.label, until, *minutes, scale);
                    }
                    if let SlideKind::Text {
                        primary,
                        translation,
                    } = &slide.kind
                    {
                        let footer_space = if slide.footer.is_some() && self.theme.show_footer {
                            60.0 * scale
                        } else {
                            0.0
                        };
                        self.paint_text(&painter, rect, primary, translation, scale, footer_space);
                    }
                    if self.theme.show_footer
                        && let Some(footer) = &slide.footer
                    {
                        self.paint_footer(&painter, rect, footer, scale);
                    }
                }
            }
        }
    }

    /// Text-only outputs: no background, images or logo, so the picture can be keyed
    /// over a camera image (transparent everywhere except the text).
    fn paint_keyed(&mut self, painter: &Painter, rect: Rect, scene: &Scene, scale: f32) {
        if scene.mode != DisplayMode::Normal {
            return;
        }
        let Some(slide) = &scene.slide else { return };
        match &slide.kind {
            SlideKind::Design(design) => {
                if self.look.content == OutputContent::TextOnly {
                    self.paint_design(painter, rect, design, scale);
                } else {
                    let text = self.clock.fill(&design.plain_text());
                    let lines: Vec<String> = text.lines().map(str::to_string).collect();
                    self.paint_lower_third(painter, rect, &lines, scale);
                }
            }
            SlideKind::Clock if self.look.content == OutputContent::TextOnly => {
                self.paint_clock_slide(painter, rect, scale)
            }
            SlideKind::Countdown { until, minutes }
                if self.look.content == OutputContent::TextOnly =>
            {
                self.paint_countdown(painter, rect, &slide.label, until, *minutes, scale)
            }
            SlideKind::Text {
                primary,
                translation,
            } => {
                if self.look.content == OutputContent::LowerThird {
                    // Only the main language: a lower third has room for a few lines.
                    self.paint_lower_third(painter, rect, primary, scale);
                } else {
                    let footer_space = if slide.footer.is_some() && self.theme.show_footer {
                        60.0 * scale
                    } else {
                        0.0
                    };
                    self.paint_text(painter, rect, primary, translation, scale, footer_space);
                    if self.theme.show_footer
                        && let Some(footer) = &slide.footer
                    {
                        self.paint_footer(painter, rect, footer, scale);
                    }
                }
            }
            _ => {}
        }
    }

    fn paint_lower_third(&self, painter: &Painter, rect: Rect, lines: &[String], scale: f32) {
        if lines.iter().all(|l| l.trim().is_empty()) {
            return;
        }
        let margin = 40.0 * scale;
        let band = Rect::from_min_max(
            pos2(rect.left() + margin, rect.bottom() - rect.height() * 0.30),
            pos2(rect.right() - margin, rect.bottom() - margin),
        );
        painter.rect_filled(band, 16.0 * scale, Color32::from_black_alpha(170));
        self.paint_text(
            painter,
            band.shrink(12.0 * scale),
            lines,
            &[],
            scale * 0.75,
            0.0,
        );
    }

    /// Elements of a designed slide, bottom to top.
    fn paint_design(&mut self, painter: &Painter, rect: Rect, design: &DesignSlide, scale: f32) {
        for e in &design.elements {
            let [x, y, w, h] = e.rect;
            let area = Rect::from_min_size(
                rect.min + vec2(x * rect.width(), y * rect.height()),
                vec2(w * rect.width(), h * rect.height()),
            );
            let mut painter = painter.clone();
            painter.multiply_opacity(e.opacity.clamp(0.0, 1.0));
            match &e.kind {
                ElementKind::Rect { color, radius } => {
                    painter.rect_filled(area, radius * scale, rgb(*color));
                }
                ElementKind::Ellipse { color } => {
                    // Own outline: the built-in ellipse has visible corners when large.
                    let points = (0..128)
                        .map(|i| {
                            let a = i as f32 / 128.0 * std::f32::consts::TAU;
                            area.center()
                                + vec2(a.cos() * area.width(), a.sin() * area.height()) / 2.0
                        })
                        .collect();
                    painter.add(egui::Shape::convex_polygon(
                        points,
                        rgb(*color),
                        Stroke::NONE,
                    ));
                }
                ElementKind::Image { path, cover } => {
                    self.paint_image(&painter, area, path, *cover);
                }
                ElementKind::Text {
                    text,
                    size,
                    color,
                    align,
                    shadow,
                } => {
                    let text = self.clock.fill(text);
                    paint_box(
                        &painter,
                        area,
                        &[(text, size * scale)],
                        *color,
                        *align,
                        *shadow,
                    );
                }
                ElementKind::Clock {
                    show,
                    seconds,
                    size,
                    color,
                    align,
                    shadow,
                } => {
                    let px = size * scale;
                    let time = self.clock.time_of_day(*seconds);
                    let date = self.clock.date.clone();
                    let parts = match show {
                        ClockShow::Time => vec![(time, px)],
                        ClockShow::Date => vec![(date, px)],
                        ClockShow::Both => vec![(format!("{time}\n"), px), (date, px * 0.35)],
                    };
                    paint_box(&painter, area, &parts, *color, *align, *shadow);
                }
            }
        }
    }

    /// Countdown for the congregation: title above, large digits below.
    fn paint_countdown(
        &self,
        painter: &Painter,
        rect: Rect,
        title: &str,
        until: &str,
        minutes: u32,
        scale: f32,
    ) {
        let secs = self.clock.countdown(until, minutes);
        let color = rgb(self.theme.text_color);
        let mut y = rect.center().y - 170.0 * scale;
        for (text, size) in [
            (title.to_string(), 80.0),
            (crate::stage::format_countdown(secs), 240.0),
        ] {
            let g = painter.layout(
                text,
                FontId::proportional(size * scale),
                color,
                rect.width() * 0.9,
            );
            let pos = pos2(rect.center().x - g.size().x / 2.0, y);
            if self.theme.shadow {
                painter.galley_with_override_text_color(
                    pos + Vec2::splat(4.0 * scale),
                    g.clone(),
                    Color32::from_black_alpha(150),
                );
            }
            y += g.size().y + 10.0 * scale;
            painter.galley(pos, g, color);
        }
    }

    /// A message scrolling from right to left. `t` = seconds since it was switched on.
    pub fn paint_ticker(&self, painter: &Painter, rect: Rect, text: &str, t: f64) {
        let scale = rect.height() / REF_HEIGHT;
        let galley = painter.layout_no_wrap(
            text.replace('\n', "   ·   "),
            FontId::proportional(46.0 * scale),
            Color32::WHITE,
        );
        let band_h = galley.size().y + 36.0 * scale;
        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - band_h), rect.max);
        painter.rect_filled(band, 0.0, Color32::from_black_alpha(240));
        let way = rect.width() + galley.size().x;
        let x = (t as f32 * 190.0 * scale) % way.max(1.0);
        painter
            .with_clip_rect(band.intersect(painter.clip_rect()))
            .galley(
                pos2(band.right() - x, band.top() + 18.0 * scale),
                galley,
                Color32::WHITE,
            );
    }

    /// The "Einblendung": a translucent band at the bottom.
    pub fn paint_overlay(&self, painter: &Painter, rect: Rect, text: &str) {
        let scale = rect.height() / REF_HEIGHT;
        let font = FontId::proportional(46.0 * scale);
        let galley = painter.layout(text.to_string(), font, Color32::WHITE, rect.width() * 0.9);
        let pad = 24.0 * scale;
        let band_h = galley.size().y + 2.0 * pad;
        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - band_h), rect.max);
        painter.rect_filled(band, 0.0, Color32::from_black_alpha(240));
        painter.line_segment(
            [band.left_top(), band.right_top()],
            Stroke::new((4.0 * scale).max(1.0), Color32::from_rgb(220, 60, 60)),
        );
        let pos = pos2(band.center().x - galley.size().x / 2.0, band.top() + pad);
        painter.galley(pos, galley, Color32::WHITE);
    }

    /// Large clock with the date underneath.
    fn paint_clock_slide(&self, painter: &Painter, rect: Rect, scale: f32) {
        let color = rgb(self.theme.text_color);
        let time = painter.layout_no_wrap(
            self.clock.time.clone(),
            FontId::proportional(230.0 * scale),
            color,
        );
        let date = painter.layout_no_wrap(
            self.clock.date.clone(),
            FontId::proportional(64.0 * scale),
            color,
        );
        let gap = 10.0 * scale;
        let total = time.size().y + gap + date.size().y;
        let top = rect.center().y - total / 2.0;
        let tpos = pos2(rect.center().x - time.size().x / 2.0, top);
        let dpos = pos2(
            rect.center().x - date.size().x / 2.0,
            top + time.size().y + gap,
        );
        for (pos, g) in [(tpos, time), (dpos, date)] {
            if self.theme.shadow {
                painter.galley_with_override_text_color(
                    pos + Vec2::splat(4.0 * scale),
                    g.clone(),
                    Color32::from_black_alpha(150),
                );
            }
            painter.galley(pos, g, color);
        }
    }

    /// Small clock (and date) in a corner of the output, on top of everything.
    pub fn paint_clock_overlay(&self, painter: &Painter, rect: Rect) {
        let scale = rect.height() / REF_HEIGHT;
        let size = self.theme.clock_size * scale;
        let mut job = LayoutJob::default();
        let fmt = |s: f32| TextFormat {
            font_id: FontId::proportional(s),
            color: Color32::WHITE,
            ..Default::default()
        };
        job.halign = match self.theme.clock_corner {
            Corner::TopLeft | Corner::BottomLeft => Align::LEFT,
            _ => Align::RIGHT,
        };
        job.append(&self.clock.time, 0.0, fmt(size));
        if self.theme.clock_show_date {
            job.append(&format!("\n{}", self.clock.date), 0.0, fmt(size * 0.45));
        }
        let galley = painter.layout_job(job);
        let pad = vec2(18.0, 10.0) * scale;
        let margin = 24.0 * scale;
        let box_size = galley.rect.size() + pad * 2.0;
        let min = match self.theme.clock_corner {
            Corner::TopLeft => pos2(rect.left() + margin, rect.top() + margin),
            Corner::TopRight => pos2(rect.right() - margin - box_size.x, rect.top() + margin),
            Corner::BottomLeft => pos2(rect.left() + margin, rect.bottom() - margin - box_size.y),
            Corner::BottomRight => pos2(
                rect.right() - margin - box_size.x,
                rect.bottom() - margin - box_size.y,
            ),
        };
        let bg = Rect::from_min_size(min, box_size);
        painter.rect_filled(bg, 12.0 * scale, Color32::from_black_alpha(150));
        let pos = bg.min + pad - galley.rect.min.to_vec2();
        painter.galley(pos, galley, Color32::WHITE);
    }

    fn paint_background(&mut self, painter: &Painter, rect: Rect, slide: Option<&SlideContent>) {
        painter.rect_filled(rect, 0.0, rgb(self.theme.background_color));
        if !self.look.background_images {
            return;
        }
        let image = self
            .live_background
            .map(std::path::Path::to_path_buf)
            .or_else(|| slide.and_then(|s| s.background.clone()))
            .or_else(|| self.theme.background_image.clone());
        if let Some(path) = image {
            self.paint_image(painter, rect, &path, true);
        }
    }

    /// Draw an image either covering the rect (cropped) or contained in it (letterboxed).
    fn paint_image(&mut self, painter: &Painter, rect: Rect, path: &std::path::Path, cover: bool) {
        let video = is_video_path(path);
        let tex = if video {
            self.media.picture(self.ctx, path)
        } else {
            self.textures.get(self.ctx, path)
        };
        let Some(tex) = tex else {
            if video && !self.media.poster_failed(path) {
                return; // preview picture is on its way
            }
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                if video {
                    "Video nicht lesbar"
                } else {
                    "Bild nicht gefunden"
                },
                FontId::proportional((rect.height() / 20.0).max(8.0)),
                Color32::LIGHT_RED,
            );
            return;
        };
        paint_texture(painter, rect, &tex, cover);
    }

    fn paint_logo(&mut self, painter: &Painter, rect: Rect, scale: f32) {
        if let Some(path) = self.theme.logo_image.clone() {
            let area = Rect::from_center_size(rect.center(), rect.size() * 0.6);
            self.paint_image(painter, area, &path, false);
        } else if !self.theme.logo_text.trim().is_empty() {
            let lines = vec![self.theme.logo_text.clone()];
            self.paint_text(painter, rect, &lines, &[], scale * 1.2, 0.0);
        }
    }

    fn text_job(
        &self,
        primary: &[String],
        translation: &[String],
        size: f32,
        width: f32,
    ) -> LayoutJob {
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        job.halign = match self.theme.h_align {
            HAlign::Left => Align::LEFT,
            HAlign::Center => Align::Center,
        };
        let main = TextFormat {
            font_id: FontId::proportional(size),
            color: rgb(self.theme.text_color),
            line_height: Some(size * 1.18),
            ..Default::default()
        };
        let tsize = size * self.theme.translation_scale;
        let trans = TextFormat {
            font_id: FontId::proportional(tsize),
            color: rgb(self.theme.translation_color),
            line_height: Some(tsize * 1.25),
            ..Default::default()
        };
        let mut first = true;
        let mut push = |job: &mut LayoutJob, text: &str, fmt: &TextFormat| {
            if !first {
                job.append("\n", 0.0, fmt.clone());
            }
            first = false;
            job.append(text, 0.0, fmt.clone());
        };
        if !translation.is_empty() && translation.len() == primary.len() {
            // Same number of lines: show each translation directly below its line.
            for (p, t) in primary.iter().zip(translation) {
                push(&mut job, p, &main);
                push(&mut job, t, &trans);
            }
        } else {
            for p in primary {
                push(&mut job, p, &main);
            }
            if !translation.is_empty() {
                push(&mut job, "", &trans);
                for t in translation {
                    push(&mut job, t, &trans);
                }
            }
        }
        job
    }

    fn paint_text(
        &self,
        painter: &Painter,
        rect: Rect,
        primary: &[String],
        translation: &[String],
        scale: f32,
        footer_space: f32,
    ) {
        if primary
            .iter()
            .chain(translation)
            .all(|l| l.trim().is_empty())
        {
            return;
        }
        let margin = vec2(
            rect.width() * self.theme.margin,
            rect.height() * self.theme.margin,
        );
        let mut area = rect.shrink2(margin);
        area.max.y -= footer_space;
        if area.width() < 4.0 || area.height() < 4.0 {
            return;
        }

        // Shrink the font until everything fits.
        let mut size = self.theme.font_size * scale;
        let min_size = (14.0 * scale).max(2.0);
        let galley = loop {
            let g = painter.layout_job(self.text_job(primary, translation, size, area.width()));
            if (g.size().y <= area.height() && g.size().x <= area.width() + 1.0) || size <= min_size
            {
                break g;
            }
            size = (size * 0.92).max(min_size);
        };

        let bounds = galley.rect;
        let x = match self.theme.h_align {
            HAlign::Left => area.left(),
            HAlign::Center => area.center().x - bounds.width() / 2.0,
        };
        let y = match self.theme.v_align {
            VAlign::Top => area.top(),
            VAlign::Center => area.center().y - bounds.height() / 2.0,
            VAlign::Bottom => area.bottom() - bounds.height(),
        };
        let pos = pos2(x, y) - bounds.min.to_vec2();

        if self.theme.shadow {
            let off = Vec2::splat((size * 0.05).max(1.0));
            painter.galley_with_override_text_color(
                pos + off,
                galley.clone(),
                Color32::from_black_alpha(150),
            );
        }
        if self.theme.outline {
            let w = (size * 0.035).max(0.6);
            let outline = rgb(self.theme.outline_color);
            for (dx, dy) in [
                (-1., -1.),
                (0., -1.),
                (1., -1.),
                (-1., 0.),
                (1., 0.),
                (-1., 1.),
                (0., 1.),
                (1., 1.),
            ] {
                painter.galley_with_override_text_color(
                    pos + vec2(dx * w, dy * w),
                    galley.clone(),
                    outline,
                );
            }
        }
        painter.galley(pos, galley, rgb(self.theme.text_color));
    }

    fn paint_footer(&self, painter: &Painter, rect: Rect, footer: &str, scale: f32) {
        let font = FontId::proportional(24.0 * scale);
        let color = rgb(self.theme.text_color).gamma_multiply(0.82);
        let margin = rect.width() * self.theme.margin;
        let galley = painter.layout(footer.to_string(), font, color, rect.width() - 2.0 * margin);
        let pos = pos2(
            rect.left() + margin,
            rect.bottom() - galley.size().y - 18.0 * scale,
        );
        if self.theme.shadow {
            painter.galley_with_override_text_color(
                pos + Vec2::splat(1.5 * scale),
                galley.clone(),
                Color32::from_black_alpha(160),
            );
        }
        painter.galley(pos, galley, color);
    }
}

/// Draw a texture contained in (or covering) `rect`.
pub fn paint_texture(painter: &Painter, rect: Rect, tex: &egui::TextureHandle, cover: bool) {
    let size = tex.resolution_vec2();
    let full_uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    if cover {
        let (img_aspect, rect_aspect) = (size.x / size.y, rect.width() / rect.height());
        let uv = if img_aspect > rect_aspect {
            let w = rect_aspect / img_aspect;
            Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
        } else {
            let h = img_aspect / rect_aspect;
            Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
        };
        painter.image(tex.id(), rect, uv, Color32::WHITE);
    } else {
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        let target = Rect::from_center_size(rect.center(), size * scale);
        painter.image(tex.id(), target, full_uv, Color32::WHITE);
    }
}

/// Small frame around thumbnails; red when live.
pub fn tile_border(painter: &Painter, rect: Rect, live: bool, hovered: bool) {
    let stroke = if live {
        Stroke::new(3.0, Color32::from_rgb(230, 50, 50))
    } else if hovered {
        Stroke::new(2.0, Color32::from_rgb(120, 160, 255))
    } else {
        Stroke::new(1.0, Color32::from_gray(70))
    };
    painter.rect_stroke(rect, 2.0, stroke, StrokeKind::Outside);
}
