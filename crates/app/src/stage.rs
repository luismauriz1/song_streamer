// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage monitor: a confidence screen for musicians and speakers with the current and
//! next slide, a clock, a countdown and messages that the congregation does not see.

use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Align2, Color32, FontId, Painter, Rect, Stroke, pos2, vec2};
use songstreamer_core::chords;
use songstreamer_core::presentation::DisplayMode;
use songstreamer_core::settings::StageLayout;
use songstreamer_core::slides::{SlideContent, SlideKind};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Countdown {
    Idle,
    Running { end: Instant },
    Paused { remaining: Duration },
}

pub struct Stage {
    pub open: bool,
    pub fullscreen: bool,
    pub fullscreen_cmd: Option<bool>,
    /// Text being typed in the control panel.
    pub message_input: String,
    /// Message currently shown on the stage screen.
    pub message: Option<String>,
    pub countdown_minutes: u32,
    countdown: Countdown,
}

impl Default for Stage {
    fn default() -> Self {
        Stage {
            open: false,
            fullscreen: false,
            fullscreen_cmd: None,
            message_input: String::new(),
            message: None,
            countdown_minutes: 25,
            countdown: Countdown::Idle,
        }
    }
}

impl Stage {
    pub fn toggle_fullscreen(&mut self) {
        self.open = true;
        self.fullscreen = !self.fullscreen;
        self.fullscreen_cmd = Some(self.fullscreen);
    }

    pub fn start(&mut self) {
        let remaining = match self.countdown {
            Countdown::Paused { remaining } => remaining,
            Countdown::Running { .. } => return,
            Countdown::Idle => Duration::from_secs(u64::from(self.countdown_minutes) * 60),
        };
        self.countdown = Countdown::Running {
            end: Instant::now() + remaining,
        };
    }

    pub fn pause(&mut self) {
        if let Countdown::Running { end } = self.countdown {
            self.countdown = Countdown::Paused {
                remaining: end.saturating_duration_since(Instant::now()),
            };
        }
    }

    pub fn reset(&mut self) {
        self.countdown = Countdown::Idle;
    }

    pub fn is_running(&self) -> bool {
        matches!(self.countdown, Countdown::Running { .. })
    }

    /// Remaining seconds (negative once the time is up), `None` when no countdown is set.
    pub fn remaining_secs(&self) -> Option<i64> {
        match self.countdown {
            Countdown::Idle => None,
            Countdown::Paused { remaining } => Some(remaining.as_secs() as i64),
            Countdown::Running { end } => {
                let now = Instant::now();
                Some(if end >= now {
                    end.duration_since(now).as_secs_f64().ceil() as i64
                } else {
                    -(now.duration_since(end).as_secs() as i64)
                })
            }
        }
    }

    pub fn send_message(&mut self) {
        let t = self.message_input.trim();
        self.message = (!t.is_empty()).then(|| t.to_string());
    }
}

/// "12:34" or "-01:05" for overtime; hours are shown when needed.
pub fn format_countdown(secs: i64) -> String {
    let sign = if secs < 0 { "-" } else { "" };
    let s = secs.unsigned_abs();
    if s >= 3600 {
        format!("{sign}{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{sign}{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn countdown_color(secs: i64) -> Color32 {
    if secs < 0 {
        Color32::from_rgb(255, 70, 70)
    } else if secs <= 60 {
        Color32::from_rgb(255, 170, 40)
    } else {
        Color32::from_rgb(120, 220, 120)
    }
}

/// Everything the stage screen shows.
pub struct StageView<'a> {
    pub current: Option<&'a SlideContent>,
    pub next: Option<&'a SlideContent>,
    pub item_title: String,
    pub mode: DisplayMode,
    pub overlay_on_output: bool,
    pub message: Option<&'a str>,
    pub countdown: Option<i64>,
    pub clock: String,
    pub layout: &'a StageLayout,
    /// Operator note of the live item.
    pub note: &'a str,
}

fn slide_text(slide: &SlideContent) -> String {
    match &slide.kind {
        SlideKind::Text { primary, .. } => primary.join("\n"),
        SlideKind::Clock => "[Uhr]".into(),
        SlideKind::Design(d) => match d.plain_text() {
            t if t.is_empty() => format!("[{}]", slide.label),
            t => t,
        },
        SlideKind::Countdown { .. } => format!("[Countdown: {}]", slide.label),
        SlideKind::Web(_) => format!("[Internetseite: {}]", slide.label),
        SlideKind::Camera(d) => format!("[Kamera: {d}]"),
        SlideKind::Video { .. } => format!("[Video: {}]", slide.label),
        SlideKind::Audio { .. } => format!("[Musik: {}]", slide.label),
        SlideKind::Image(p) => format!(
            "[Bild: {}]",
            p.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        ),
    }
}

/// Paint `text` as large as possible (up to `max_size`) into `rect`.
fn paint_fitted(
    painter: &Painter,
    rect: Rect,
    text: &str,
    max_size: f32,
    color: Color32,
    align: Align,
) {
    if text.trim().is_empty() || rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let mut size = max_size;
    let galley = loop {
        let mut job = LayoutJob::default();
        job.wrap.max_width = rect.width();
        job.halign = align;
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: FontId::proportional(size),
                color,
                line_height: Some(size * 1.15),
                ..Default::default()
            },
        );
        let g = painter.layout_job(job);
        if g.size().y <= rect.height() || size <= 8.0 {
            break g;
        }
        size = (size * 0.92).max(8.0);
    };
    let b = galley.rect;
    let x = match align {
        Align::Min => rect.left(),
        _ => rect.center().x - b.width() / 2.0,
    };
    let pos = pos2(x, rect.top()) - b.min.to_vec2();
    painter.galley(pos, galley, color);
}

/// Text with chords above it, as large as fits.
fn paint_chords(painter: &Painter, rect: Rect, lines: &[String], max_size: f32) {
    let lines: Vec<_> = lines.iter().map(|l| chords::split_line(l)).collect();
    let mut size = max_size;
    loop {
        let font = FontId::proportional(size);
        let chord_font = FontId::proportional(size * 0.72);
        let layout =
            |s: &str, f: &FontId, c: Color32| painter.layout_no_wrap(s.to_string(), f.clone(), c);
        // First pass measures, second pass paints.
        let mut width = 0.0f32;
        let mut shapes = Vec::new();
        let mut y = rect.top();
        for (text, chords) in &lines {
            if !chords.is_empty() {
                let mut end = f32::MIN;
                for (pos, chord) in chords {
                    let before: String = text
                        .chars()
                        .chain(std::iter::repeat(' '))
                        .take(*pos)
                        .collect();
                    // A trailing space has no width in the layout; measure with a mark.
                    let mark = layout("|", &font, Color32::WHITE).size().x;
                    let x = (layout(&format!("{before}|"), &font, Color32::WHITE)
                        .size()
                        .x
                        - mark)
                        .max(end);
                    let g = layout(chord, &chord_font, Color32::from_rgb(255, 200, 70));
                    end = x + g.size().x + size * 0.3;
                    width = width.max(x + g.size().x);
                    shapes.push((pos2(rect.left() + x, y), g));
                }
                y += size * 0.78;
            }
            let g = layout(text, &font, Color32::WHITE);
            width = width.max(g.size().x);
            shapes.push((pos2(rect.left(), y), g));
            y += size * 1.2;
        }
        if (width <= rect.width() && y <= rect.bottom()) || size <= 8.0 {
            for (pos, g) in shapes {
                painter.galley(pos, g, Color32::WHITE);
            }
            return;
        }
        size = (size * 0.93).max(8.0);
    }
}

pub fn paint_stage(painter: &Painter, rect: Rect, v: &StageView) {
    let h = rect.height();
    let pad = h * 0.025;
    painter.rect_filled(rect, 0.0, Color32::BLACK);

    // Top bar: clock · item · countdown
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), h * 0.11));
    painter.rect_filled(bar, 0.0, Color32::from_gray(22));
    let big = FontId::proportional(h * 0.075);
    if v.layout.clock {
        painter.text(
            pos2(bar.left() + pad, bar.center().y),
            Align2::LEFT_CENTER,
            &v.clock,
            big.clone(),
            Color32::WHITE,
        );
    }
    painter.text(
        bar.center(),
        Align2::CENTER_CENTER,
        &v.item_title,
        FontId::proportional(h * 0.045),
        Color32::from_gray(170),
    );
    if let Some(secs) = v.countdown.filter(|_| v.layout.countdown) {
        painter.text(
            pos2(bar.right() - pad, bar.center().y),
            Align2::RIGHT_CENTER,
            format_countdown(secs),
            big,
            countdown_color(secs),
        );
    }
    let mut top = bar.bottom();

    // State banner: the band must know when the projector shows something else.
    let banner = match v.mode {
        DisplayMode::Normal if v.overlay_on_output => {
            Some(("EINBLENDUNG AKTIV", Color32::from_rgb(90, 150, 255)))
        }
        DisplayMode::Normal => None,
        DisplayMode::Black => Some(("BEAMER: SCHWARZ", Color32::from_rgb(255, 170, 40))),
        DisplayMode::BackgroundOnly => Some(("BEAMER: TEXT AUS", Color32::from_rgb(255, 170, 40))),
        DisplayMode::Logo => Some(("BEAMER: LOGO", Color32::from_rgb(255, 170, 40))),
    };
    if let Some((text, color)) = banner {
        let r = Rect::from_min_size(pos2(rect.left(), top), vec2(rect.width(), h * 0.06));
        painter.rect_filled(r, 0.0, color.gamma_multiply(0.25));
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(h * 0.04),
            color,
        );
        top = r.bottom();
    }

    // Message band at the bottom.
    let mut bottom = rect.bottom();
    if let Some(msg) = v.message {
        let r = Rect::from_min_max(pos2(rect.left(), rect.bottom() - h * 0.16), rect.max);
        painter.rect_filled(r, 0.0, Color32::from_rgb(250, 215, 40));
        paint_fitted(
            painter,
            r.shrink(pad),
            msg,
            h * 0.07,
            Color32::BLACK,
            Align::Center,
        );
        bottom = r.top();
    }

    if v.layout.notes && !v.note.trim().is_empty() {
        let r = Rect::from_min_max(
            pos2(rect.left(), bottom - h * 0.1),
            pos2(rect.right(), bottom),
        );
        painter.rect_filled(r, 0.0, Color32::from_rgb(30, 45, 60));
        paint_fitted(
            painter,
            r.shrink(pad * 0.6),
            v.note,
            h * 0.04,
            Color32::from_rgb(170, 210, 255),
            Align::Min,
        );
        bottom = r.top();
    }

    // Current (left) and next (right) slide.
    let body = Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), bottom)).shrink(pad);
    let share = if v.layout.next {
        f32::from(v.layout.split_percent.clamp(30, 90)) / 100.0
    } else {
        1.0
    };
    let split = body.left() + body.width() * share + if v.layout.next { 0.0 } else { pad };
    let cur = Rect::from_min_max(body.min, pos2(split - pad, body.bottom()));
    let next = Rect::from_min_max(pos2(split + pad, body.top()), body.max);
    let text_scale = f32::from(v.layout.text_percent.clamp(40, 200)) / 100.0;
    if v.layout.next {
        painter.line_segment(
            [pos2(split, body.top()), pos2(split, body.bottom())],
            Stroke::new(2.0, Color32::from_gray(60)),
        );
    }

    let label_font = FontId::proportional(h * 0.035);
    let label_h = h * 0.055;
    let cur_label = v.current.map_or("–".to_string(), |s| s.label.clone());
    painter.text(
        cur.left_top(),
        Align2::LEFT_TOP,
        format!("JETZT · {cur_label}"),
        label_font.clone(),
        Color32::from_rgb(230, 60, 60),
    );
    if let Some(s) = v.current {
        let r = Rect::from_min_max(pos2(cur.left(), cur.top() + label_h), cur.max);
        if v.layout.chords && !s.chords.is_empty() {
            paint_chords(painter, r, &s.chords, h * 0.075 * text_scale);
        } else {
            paint_fitted(
                painter,
                r,
                &slide_text(s),
                h * 0.085 * text_scale,
                Color32::WHITE,
                Align::Center,
            );
        }
    }
    if !v.layout.next {
        return;
    }

    let next_label = v.next.map_or("Ende".to_string(), |s| s.label.clone());
    painter.text(
        next.left_top(),
        Align2::LEFT_TOP,
        format!("NÄCHSTE · {next_label}"),
        label_font,
        Color32::from_gray(150),
    );
    if let Some(s) = v.next {
        let r = Rect::from_min_max(pos2(next.left(), next.top() + label_h), next.max);
        paint_fitted(
            painter,
            r,
            &slide_text(s),
            h * 0.05 * text_scale,
            Color32::from_gray(170),
            Align::Min,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_countdown() {
        assert_eq!(format_countdown(25 * 60), "25:00");
        assert_eq!(format_countdown(59), "00:59");
        assert_eq!(format_countdown(-65), "-01:05");
        assert_eq!(format_countdown(3725), "1:02:05");
    }

    #[test]
    fn countdown_pause_and_reset() {
        let mut s = Stage {
            countdown_minutes: 2,
            ..Default::default()
        };
        assert_eq!(s.remaining_secs(), None);
        s.start();
        assert!(s.is_running());
        let r = s.remaining_secs().unwrap();
        assert!((119..=120).contains(&r));
        s.pause();
        assert!(!s.is_running());
        assert!(s.remaining_secs().unwrap() <= 120);
        s.reset();
        assert_eq!(s.remaining_secs(), None);
    }
}
