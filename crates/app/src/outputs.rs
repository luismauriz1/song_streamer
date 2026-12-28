// SPDX-License-Identifier: GPL-3.0-or-later
//! Several outputs at once: projector/TV windows, NDI® sources and web pages.

use std::time::{Duration, Instant};

use egui::epaint::ClippedShape;
use egui::{
    Color32, Id, LayerId, Order, Rect, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2,
};
use songstreamer_core::settings::{OutputConfig, OutputContent, OutputKind};

use crate::app::SongStreamerApp;
use crate::ndi::NdiSender;
use crate::offscreen::Offscreen;
use crate::web_output::WebSender;

/// Pause between two pictures of a web page, while watched and otherwise.
const WEB_FRAME: Duration = Duration::from_millis(38);
const WEB_IDLE_FRAME: Duration = Duration::from_millis(500);

/// Run-time state of one output (the configuration lives in the settings).
#[derive(Default)]
pub struct OutputRuntime {
    /// Window shown / NDI source sending / web page available.
    pub open: bool,
    pub fullscreen: bool,
    pub fullscreen_cmd: Option<bool>,
    pub ndi: Option<NdiSender>,
    pub web: Option<WebSender>,
    /// When the web page got its last picture (limits load and traffic).
    web_last: Option<Instant>,
    pub offscreen: Option<Offscreen>,
    /// Shapes painted last frame, rendered this frame (so new glyphs are uploaded).
    pending: Option<(Vec<ClippedShape>, f32, bool)>,
    pub error: Option<String>,
    frames_seen: u32,
    /// Leave the window closed for one frame, so it is created anew (e.g. on another screen).
    pub skip_frame: bool,
}

pub fn output_viewport_id(index: usize) -> ViewportId {
    if index == 0 {
        ViewportId::from_hash_of("songstreamer-output")
    } else {
        ViewportId::from_hash_of(("songstreamer-output", index))
    }
}

/// The picture area inside an output, after projection size and shift.
pub fn projection_rect(config: &OutputConfig, full: Rect) -> Rect {
    let s = config.scale_percent.clamp(10, 100) as f32 / 100.0;
    let size = full.size() * s;
    let shift = vec2(
        config.offset_percent[0] as f32 / 100.0 * full.width(),
        config.offset_percent[1] as f32 / 100.0 * full.height(),
    );
    Rect::from_center_size(full.center() + shift, size)
}

impl SongStreamerApp {
    /// Keep one run-time entry per configured output.
    pub fn sync_outputs(&mut self) {
        self.settings.ensure_outputs();
        let n = self.settings.outputs.len();
        self.outputs.resize_with(n, OutputRuntime::default);
    }

    pub fn any_output_open(&self) -> bool {
        self.outputs.iter().any(|o| o.open)
    }

    pub fn any_window_fullscreen(&self) -> bool {
        self.outputs.iter().any(|o| o.open && o.fullscreen)
    }

    /// Open or close all outputs.
    pub fn set_all_outputs(&mut self, open: bool) {
        self.sync_outputs();
        for i in 0..self.outputs.len() {
            self.set_output_open(i, open);
        }
    }

    pub fn set_output_open(&mut self, index: usize, open: bool) {
        let fullscreen = self
            .settings
            .outputs
            .get(index)
            .is_some_and(|c| c.kind == OutputKind::Window && c.fullscreen);
        let Some(rt) = self.outputs.get_mut(index) else {
            return;
        };
        if open && !rt.open && fullscreen {
            rt.fullscreen = true;
            rt.fullscreen_cmd = Some(true);
        }
        rt.open = open;
        if !open {
            rt.fullscreen = false;
            rt.ndi = None;
            rt.web = None;
            rt.offscreen = None;
            rt.pending = None;
            rt.error = None;
        }
    }

    /// Projector picture and stage view as web pages, switched on.
    pub fn add_web_outputs(&mut self) {
        self.sync_outputs();
        for (name, content) in [
            ("Web: Beamerbild", OutputContent::Full),
            ("Web: Stage-Monitor", OutputContent::Stage),
        ] {
            self.settings.outputs.push(OutputConfig {
                name: name.into(),
                kind: OutputKind::Web,
                content,
                ..OutputConfig::default()
            });
            self.sync_outputs();
            self.set_output_open(self.outputs.len() - 1, true);
        }
    }

    /// F11 / "Vollbild": all open windows (opening them first if none is open).
    pub fn toggle_fullscreen(&mut self) {
        self.sync_outputs();
        let windows: Vec<usize> = (0..self.outputs.len())
            .filter(|&i| self.settings.outputs[i].kind == OutputKind::Window)
            .collect();
        if !windows.iter().any(|&i| self.outputs[i].open) {
            for &i in &windows {
                self.outputs[i].open = true;
            }
        }
        let target = !self.any_window_fullscreen();
        for &i in &windows {
            if self.outputs[i].open {
                self.outputs[i].fullscreen = target;
                self.outputs[i].fullscreen_cmd = Some(target);
            }
        }
    }

    pub fn toggle_output_fullscreen(&mut self, index: usize) {
        if let Some(rt) = self.outputs.get_mut(index) {
            rt.fullscreen = !rt.fullscreen;
            rt.fullscreen_cmd = Some(rt.fullscreen);
        }
    }

    /// Show all open output windows.
    pub fn show_output_windows(&mut self, ctx: &egui::Context) {
        for i in 0..self.outputs.len().min(self.settings.outputs.len()) {
            if std::mem::take(&mut self.outputs[i].skip_frame) {
                ctx.request_repaint();
                continue;
            }
            if self.outputs[i].open && self.settings.outputs[i].kind == OutputKind::Window {
                self.show_output_window(ctx, i);
            }
        }
    }

    fn show_output_window(&mut self, ctx: &egui::Context, index: usize) {
        let config = self.settings.outputs[index].clone();
        let mut builder = ViewportBuilder::default()
            .with_title(format!("SongStreamer – {}", config.name))
            .with_inner_size([960.0, 540.0]);
        let monitor = config
            .monitor
            .and_then(|m| self.monitors.get(m.wrapping_sub(1)))
            .cloned();
        if let Some(m) = monitor {
            // Centred on the chosen screen; fullscreen then fills exactly that screen.
            let size = (m.size * 0.5).max(vec2(320.0, 180.0));
            builder = builder
                .with_position(m.center - size / 2.0)
                .with_inner_size(size);
        } else if let Some([x, y, w, h]) = config.rect {
            builder = builder.with_position([x, y]).with_inner_size([w, h]);
        }
        ctx.show_viewport_immediate(output_viewport_id(index), builder, |ui, _class| {
            let octx = ui.ctx().clone();
            if index == 0
                && let Some(d) = self.devshot.as_mut().filter(|d| d.output_pending)
            {
                d.output_pending = false;
                octx.send_viewport_cmd(d.callback("output.png"));
            }
            if let Some(fs) = self.outputs[index].fullscreen_cmd.take() {
                octx.send_viewport_cmd(ViewportCommand::Fullscreen(fs));
                octx.send_viewport_cmd(ViewportCommand::CursorVisible(!fs));
            }
            let (close, outer, inner) = octx.input(|i| {
                let v = i.viewport();
                (v.close_requested(), v.outer_rect, v.inner_rect)
            });
            if close {
                self.set_output_open(index, false);
            }
            if !self.outputs[index].fullscreen
                && let (Some(o), Some(inner)) = (outer, inner)
            {
                self.settings.outputs[index].rect =
                    Some([o.min.x, o.min.y, inner.width(), inner.height()]);
            }
            self.handle_keys(&octx);
            let full = ui.max_rect();
            let painter = ui.painter().clone();
            painter.rect_filled(full, 0.0, Color32::BLACK);
            self.paint_output(&octx, &painter, full, &config);
            let resp = ui.interact(
                full,
                ui.scope_id().with("output-area"),
                egui::Sense::click(),
            );
            if resp.double_clicked() {
                self.toggle_output_fullscreen(index);
            }
        });
    }

    /// Paint what an output shows into `full` (its whole area).
    fn paint_output(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        full: Rect,
        config: &OutputConfig,
    ) {
        if config.content == OutputContent::Stage {
            let view = self.stage_view();
            crate::stage::paint_stage(painter, full, &view);
            return;
        }
        let rect = projection_rect(config, full);
        self.paint_live_as(ctx, &painter.with_clip_rect(rect), rect, config.into());
    }

    /// NDI and web pages, part 1 (start of the frame): render last frame's shapes, send finished frames.
    pub fn offscreen_render(&mut self, ctx: &egui::Context) {
        let web = (self.outputs.iter().zip(&self.settings.outputs))
            .any(|(rt, c)| rt.open && c.kind == OutputKind::Web);
        self.web_outputs.update(
            web.then_some(self.settings.web_output_port),
            &self.settings.web_output_password,
            ctx,
        );
        let Some(rs) = self.render_state.clone() else {
            for (i, rt) in self.outputs.iter_mut().enumerate() {
                if rt.open && self.settings.outputs[i].kind.is_offscreen() {
                    rt.error = Some("Diese Ausgabe braucht die wgpu-Grafikausgabe.".into());
                }
            }
            return;
        };
        let (mut active, mut idle) = (false, false);
        for i in 0..self.outputs.len().min(self.settings.outputs.len()) {
            let config = &self.settings.outputs[i];
            let rt = &mut self.outputs[i];
            if !rt.open || !config.kind.is_offscreen() {
                continue;
            }
            let is_web = config.kind == OutputKind::Web;
            // The number changes when an output further up is removed.
            if rt.web.as_ref().is_some_and(|s| s.number() != i + 1) {
                rt.web = None;
            }
            if is_web && rt.web.is_none() && rt.error.is_none() {
                match WebSender::new(self.web_outputs.hub.clone(), i + 1, &config.name) {
                    Ok(s) => rt.web = Some(s),
                    Err(e) => rt.error = Some(e),
                }
            }
            if is_web && !self.web_outputs.hub.watched(i + 1) {
                // Nobody is looking: keep a fairly recent picture ready.
                idle = true;
            } else {
                active = true;
            }
            // Developer aid: SONGSTREAMER_NDI_DUMP=dir saves one frame per NDI output as PNG,
            // even without an NDI runtime.
            let dump = std::env::var_os("SONGSTREAMER_NDI_DUMP").map(std::path::PathBuf::from);
            if !is_web && rt.ndi.is_none() && rt.error.is_none() {
                match NdiSender::new(&config.name) {
                    Ok(s) => rt.ndi = Some(s),
                    Err(e) => rt.error = Some(e),
                }
            }
            if rt.offscreen.as_ref().map(|o| o.size()) != Some(config.resolution)
                && (rt.ndi.is_some() || rt.web.is_some() || dump.is_some())
            {
                match Offscreen::new(&rs, config.resolution) {
                    Ok(o) => rt.offscreen = Some(o),
                    Err(e) => rt.error = Some(e),
                }
            }
            let Some(off) = &mut rt.offscreen else {
                continue;
            };
            if let Some((shapes, ppp, transparent)) = rt.pending.take() {
                let prims = ctx.tessellate(shapes, ppp);
                off.render(&rs, &prims, ppp, transparent);
            }
            if let Some(mut frame) = off.poll(&rs) {
                if let Some(dir) = dump {
                    rt.frames_seen += 1;
                    if rt.frames_seen == 20 {
                        save_frame(&mut frame, &dir.join(format!("ndi{i}.png")));
                    }
                }
                if let Some(sender) = &rt.ndi {
                    sender.send(frame);
                } else if let Some(sender) = &rt.web {
                    sender.send(frame);
                }
            }
        }
        if active {
            // Keep sending frames (fades, clock, cameras; receivers like a steady signal).
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        } else if idle {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// NDI and web pages, part 2: paint the live picture of every such output into a hidden layer.
    pub fn offscreen_paint(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        for i in 0..self.outputs.len().min(self.settings.outputs.len()) {
            if !self.outputs[i].open
                || !self.settings.outputs[i].kind.is_offscreen()
                || self.outputs[i].offscreen.is_none()
            {
                continue;
            }
            if self.settings.outputs[i].kind == OutputKind::Web {
                let now = Instant::now();
                let pause = if self.web_outputs.hub.watched(i + 1) {
                    WEB_FRAME
                } else {
                    WEB_IDLE_FRAME
                };
                let rt = &mut self.outputs[i];
                // `pause` is checked anew: a page opened just now is served at once.
                if rt.web_last.is_some_and(|last| now < last + pause) {
                    continue;
                }
                rt.web_last = Some(now);
            }
            let config = self.settings.outputs[i].clone();
            let [w, h] = config.resolution;
            let full = Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32 / ppp, h as f32 / ppp));
            let layer = LayerId::new(Order::Background, Id::NULL.with(("songstreamer-ndi", i)));
            let transparent = matches!(
                config.content,
                OutputContent::TextOnly | OutputContent::LowerThird
            );
            let painter = egui::Painter::new(ctx.clone(), layer, full);
            if !transparent {
                painter.rect_filled(full, 0.0, Color32::BLACK);
            }
            self.paint_output(ctx, &painter, full, &config);
            // Take the shapes out again so they never appear in the main window.
            let shapes: Vec<ClippedShape> = ctx.graphics_mut(|g| {
                std::mem::take(g.entry(layer))
                    .all_entries()
                    .cloned()
                    .collect()
            });
            self.outputs[i].pending = Some((shapes, ppp, transparent));
        }
    }
}

/// Save a frame as PNG (developer aid).
fn save_frame(frame: &mut crate::ndi::Frame, path: &std::path::Path) {
    if frame.premultiplied {
        crate::ndi::unpremultiply(&mut frame.data);
    }
    if frame.format == crate::ndi::PixelFormat::Bgra {
        for px in frame.data.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
    }
    if let Some(img) = image::RgbaImage::from_raw(frame.width, frame.height, frame.data.clone()) {
        let _ = img.save(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_shrinks_and_shifts() {
        let full = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 500.0));
        let mut c = OutputConfig::default();
        assert_eq!(projection_rect(&c, full), full);
        c.scale_percent = 50;
        c.offset_percent = [10, -10];
        let r = projection_rect(&c, full);
        assert_eq!(r.size(), vec2(500.0, 250.0));
        assert_eq!(r.center(), pos2(600.0, 200.0));
    }
}
