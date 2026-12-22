// SPDX-License-Identifier: GPL-3.0-or-later
//! Developer aid: `SONGSTREAMER_SCREENSHOT=<folder>` fills a demo schedule, goes live,
//! saves screenshots of the main and output windows as PNG and quits.
//! Used to check the rendering on machines without screen-recording permission.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui::{ColorImage, ScreenshotCallback, ViewportCommand};

pub struct DevShot {
    dir: PathBuf,
    frame: u32,
    /// Set in the frame the output window should send its screenshot request.
    pub output_pending: bool,
    saved: Arc<AtomicUsize>,
}

impl DevShot {
    pub fn from_env() -> Option<DevShot> {
        let dir = PathBuf::from(std::env::var_os("SONGSTREAMER_SCREENSHOT")?);
        Some(DevShot { dir, frame: 0, output_pending: false, saved: Arc::default() })
    }

    /// Call once per main-window frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        ctx.request_repaint();
        if self.frame == 40 {
            ctx.send_viewport_cmd(self.callback("main.png"));
            self.output_pending = true;
        }
        if self.saved.load(Ordering::SeqCst) >= 2 || self.frame > 600 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    pub fn callback(&self, name: &str) -> ViewportCommand {
        let path = self.dir.join(name);
        let saved = self.saved.clone();
        ViewportCommand::Screenshot(ScreenshotCallback::new(move |img: Arc<ColorImage>| {
            let [w, h] = img.resolution();
            let bytes: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                let _ = buf.save(&path);
            }
            saved.fetch_add(1, Ordering::SeqCst);
        }))
    }
}
