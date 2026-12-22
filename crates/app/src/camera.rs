// SPDX-License-Identifier: GPL-3.0-or-later
//! Camera input (webcams, capture cards, OBS Virtual Camera) via `nokhwa`.
//! Each active camera runs in its own thread; the newest frame is uploaded as a texture.
//! Cameras only run while they are needed (live, next, or selected for preview).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};
use nokhwa::Camera;
use nokhwa::pixel_format::RgbFormat;
use nokhwa::utils::{ApiBackend, RequestedFormat, RequestedFormatType};

struct Stream {
    stop: Arc<AtomicBool>,
    frame: Arc<Mutex<Option<ColorImage>>>,
    error: Arc<Mutex<Option<String>>>,
}

#[derive(Default)]
pub struct CameraManager {
    streams: HashMap<String, Stream>,
    pub textures: HashMap<String, TextureHandle>,
    /// Device names from the last scan.
    pub devices: Vec<String>,
    pub devices_error: Option<String>,
    initialized: bool,
}

/// macOS asks for camera permission once; the answer is handled by the system.
fn initialize() {
    #[cfg(target_os = "macos")]
    nokhwa::nokhwa_initialize(|_granted| {});
}

impl CameraManager {
    pub fn refresh_devices(&mut self) {
        if !self.initialized {
            initialize();
            self.initialized = true;
        }
        match nokhwa::query(ApiBackend::Auto) {
            Ok(list) => {
                self.devices = list.iter().map(|c| c.human_name()).collect();
                self.devices_error = None;
            }
            Err(e) => {
                self.devices.clear();
                self.devices_error = Some(format!("Kameras konnten nicht abgefragt werden: {e}"));
            }
        }
    }

    pub fn error(&self, device: &str) -> Option<String> {
        self.streams
            .get(device)
            .and_then(|s| s.error.lock().ok()?.clone())
    }

    /// Start the cameras in `wanted`, stop all others, upload new frames.
    pub fn update(&mut self, ctx: &egui::Context, wanted: &HashSet<String>) {
        let stale: Vec<String> = self
            .streams
            .keys()
            .filter(|d| !wanted.contains(*d))
            .cloned()
            .collect();
        for device in stale {
            if let Some(s) = self.streams.remove(&device) {
                s.stop.store(true, Ordering::SeqCst);
            }
            self.textures.remove(&device);
        }
        for device in wanted {
            if !self.streams.contains_key(device) {
                if !self.initialized {
                    initialize();
                    self.initialized = true;
                }
                self.streams
                    .insert(device.clone(), start(ctx, device.clone()));
            }
        }
        for (device, stream) in &self.streams {
            let frame = stream.frame.lock().ok().and_then(|mut f| f.take());
            if let Some(img) = frame {
                match self.textures.get_mut(device) {
                    Some(tex) => tex.set(img, TextureOptions::LINEAR),
                    None => {
                        let tex = ctx.load_texture(
                            format!("camera:{device}"),
                            img,
                            TextureOptions::LINEAR,
                        );
                        self.textures.insert(device.clone(), tex);
                    }
                }
            }
        }
    }
}

impl Drop for CameraManager {
    fn drop(&mut self) {
        for s in self.streams.values() {
            s.stop.store(true, Ordering::SeqCst);
        }
    }
}

fn start(ctx: &egui::Context, device: String) -> Stream {
    let stream = Stream {
        stop: Arc::new(AtomicBool::new(false)),
        frame: Arc::default(),
        error: Arc::default(),
    };
    let (stop, frame, error, ctx) = (
        stream.stop.clone(),
        stream.frame.clone(),
        stream.error.clone(),
        ctx.clone(),
    );
    std::thread::spawn(move || {
        let set_error = |msg: String| {
            if let Ok(mut e) = error.lock() {
                *e = Some(msg);
            }
            ctx.request_repaint();
        };
        let info = match nokhwa::query(ApiBackend::Auto) {
            Ok(list) => list.into_iter().find(|c| c.human_name() == device),
            Err(e) => return set_error(e.to_string()),
        };
        let Some(info) = info else {
            return set_error(format!("Kamera „{device}“ nicht gefunden"));
        };
        let format =
            RequestedFormat::new::<RgbFormat>(RequestedFormatType::AbsoluteHighestResolution);
        let mut camera = match Camera::new(info.index().clone(), format) {
            Ok(c) => c,
            Err(e) => return set_error(format!("Kamera lässt sich nicht öffnen: {e}")),
        };
        if let Err(e) = camera.open_stream() {
            return set_error(format!("Kamera-Stream lässt sich nicht starten: {e}"));
        }
        let mut failures = 0;
        while !stop.load(Ordering::SeqCst) {
            match camera.frame().and_then(|b| b.decode_image::<RgbFormat>()) {
                Ok(img) => {
                    failures = 0;
                    let size = [img.width() as usize, img.height() as usize];
                    let color = ColorImage::from_rgb(size, img.as_raw());
                    if let Ok(mut f) = frame.lock() {
                        *f = Some(color);
                    }
                    ctx.request_repaint();
                }
                Err(e) => {
                    failures += 1;
                    if failures > 50 {
                        set_error(format!("Kamera liefert keine Bilder: {e}"));
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
        let _ = camera.stop_stream();
    });
    stream
}
