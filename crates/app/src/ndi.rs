// SPDX-License-Identifier: GPL-3.0-or-later
//! NDI® output.
//!
//! SongStreamer does not ship the NDI SDK: the NDI runtime (part of the free
//! "NDI Tools", or the NDI SDK) is loaded at run time, if it is installed.
//! NDI® is a registered trademark of Vizrt NDI AB.

use std::ffi::{CString, c_char, c_void};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, OnceLock};

use libloading::Library;

#[repr(C)]
struct SendCreate {
    p_ndi_name: *const c_char,
    p_groups: *const c_char,
    clock_video: bool,
    clock_audio: bool,
}

#[repr(C)]
struct VideoFrameV2 {
    xres: i32,
    yres: i32,
    fourcc: u32,
    frame_rate_n: i32,
    frame_rate_d: i32,
    picture_aspect_ratio: f32,
    frame_format_type: i32,
    timecode: i64,
    p_data: *const u8,
    line_stride_in_bytes: i32,
    p_metadata: *const c_char,
    timestamp: i64,
}

const FRAME_FORMAT_PROGRESSIVE: i32 = 1;
const TIMECODE_SYNTHESIZE: i64 = i64::MAX;

type FnInitialize = unsafe extern "C" fn() -> bool;
type FnSendCreate = unsafe extern "C" fn(*const SendCreate) -> *mut c_void;
type FnSendDestroy = unsafe extern "C" fn(*mut c_void);
type FnSendVideo = unsafe extern "C" fn(*mut c_void, *const VideoFrameV2);
type FnSendConnections = unsafe extern "C" fn(*mut c_void, u32) -> i32;

/// The loaded NDI runtime.
pub struct NdiLib {
    send_create: FnSendCreate,
    send_destroy: FnSendDestroy,
    send_video: FnSendVideo,
    send_connections: FnSendConnections,
    pub path: PathBuf,
    _lib: Library,
}

/// Where the NDI runtime is usually installed.
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    let file = "Processing.NDI.Lib.x64.dll";
    #[cfg(target_os = "macos")]
    let file = "libndi.dylib";
    #[cfg(all(unix, not(target_os = "macos")))]
    let file = "libndi.so.6";
    for var in ["NDI_RUNTIME_DIR_V6", "NDI_RUNTIME_DIR_V5"] {
        if let Some(dir) = std::env::var_os(var) {
            out.push(PathBuf::from(dir).join(file));
        }
    }
    #[cfg(target_os = "macos")]
    for p in [
        "/usr/local/lib/libndi.dylib",
        "/opt/homebrew/lib/libndi.dylib",
        "/Library/NDI SDK for Apple/lib/macOS/libndi.dylib",
        "/Library/NDI Advanced SDK for Apple/lib/macOS/libndi_advanced.dylib",
    ] {
        out.push(PathBuf::from(p));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    for p in [
        "/usr/lib/x86_64-linux-gnu/libndi.so.6",
        "/usr/local/lib/libndi.so.6",
        "/usr/lib/libndi.so.6",
        "libndi.so.6",
        "libndi.so.5",
        "libndi.so",
    ] {
        out.push(PathBuf::from(p));
    }
    // Plain file name: let the system search its library path.
    out.push(PathBuf::from(file));
    out
}

impl NdiLib {
    fn load() -> Result<NdiLib, String> {
        for path in candidates() {
            if path.is_absolute() && !path.exists() {
                continue;
            }
            // SAFETY: loading the NDI runtime runs its initialisers; that is how the
            // library is meant to be used.
            let Ok(lib) = (unsafe { Library::new(&path) }) else {
                continue;
            };
            // SAFETY: the symbols are part of the stable NDI C API (v5/v6) and the
            // function types match the declarations in Processing.NDI.Lib.h.
            unsafe {
                let init = lib.get::<FnInitialize>(b"NDIlib_initialize\0");
                let create = lib.get::<FnSendCreate>(b"NDIlib_send_create\0");
                let destroy = lib.get::<FnSendDestroy>(b"NDIlib_send_destroy\0");
                let video = lib.get::<FnSendVideo>(b"NDIlib_send_send_video_v2\0");
                let conns = lib.get::<FnSendConnections>(b"NDIlib_send_get_no_connections\0");
                let (Ok(init), Ok(create), Ok(destroy), Ok(video), Ok(conns)) =
                    (init, create, destroy, video, conns)
                else {
                    continue;
                };
                if !init() {
                    return Err(
                        "Die NDI-Laufzeit wird von diesem Prozessor nicht unterstützt.".into(),
                    );
                }
                return Ok(NdiLib {
                    send_create: *create,
                    send_destroy: *destroy,
                    send_video: *video,
                    send_connections: *conns,
                    path,
                    _lib: lib,
                });
            }
        }
        Err(
            "NDI ist nicht installiert. Bitte die kostenlosen „NDI Tools“ (ndi.video) \
             installieren und SongStreamer neu starten."
                .into(),
        )
    }
}

/// The NDI runtime, loaded on first use.
pub fn runtime() -> Result<Arc<NdiLib>, String> {
    static NDI: OnceLock<Result<Arc<NdiLib>, String>> = OnceLock::new();
    NDI.get_or_init(|| NdiLib::load().map(Arc::new)).clone()
}

/// Pixel layout of the frames handed to a sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra,
    Rgba,
}

/// One video frame, tightly packed (width × 4 bytes per row).
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub data: Vec<u8>,
    /// The pixels have premultiplied alpha and must be converted (NDI expects straight
    /// alpha). Only needed for transparent outputs.
    pub premultiplied: bool,
}

/// An NDI source on the network. Frames are sent from a worker thread.
pub struct NdiSender {
    tx: SyncSender<Frame>,
    connections: Arc<AtomicI32>,
}

struct Instance(*mut c_void);
// SAFETY: an NDI send instance may be used from any thread, just not concurrently;
// it is only ever used by the one worker thread that owns it.
unsafe impl Send for Instance {}

impl NdiSender {
    pub fn new(name: &str) -> Result<NdiSender, String> {
        let lib = runtime()?;
        let c_name = CString::new(name).map_err(|_| "Ungültiger NDI-Name".to_string())?;
        let desc = SendCreate {
            p_ndi_name: c_name.as_ptr(),
            p_groups: std::ptr::null(),
            clock_video: false,
            clock_audio: false,
        };
        // SAFETY: `desc` and the name it points to live until the call returns.
        let instance = unsafe { (lib.send_create)(&desc) };
        if instance.is_null() {
            return Err(format!("NDI-Quelle „{name}“ konnte nicht erstellt werden."));
        }
        let (tx, rx) = sync_channel::<Frame>(1);
        let connections = Arc::new(AtomicI32::new(0));
        let conns = connections.clone();
        let instance = Instance(instance);
        std::thread::Builder::new()
            .name(format!("ndi-{name}"))
            .spawn(move || send_loop(lib, instance, rx, conns))
            .map_err(|e| e.to_string())?;
        Ok(NdiSender { tx, connections })
    }

    /// Queue a frame; dropped if the previous one is still being sent.
    pub fn send(&self, frame: Frame) {
        match self.tx.try_send(frame) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Number of receivers currently watching this source.
    pub fn connections(&self) -> i32 {
        self.connections.load(Ordering::Relaxed)
    }
}

fn send_loop(lib: Arc<NdiLib>, instance: Instance, rx: Receiver<Frame>, conns: Arc<AtomicI32>) {
    while let Ok(mut frame) = rx.recv() {
        if frame.premultiplied {
            unpremultiply(&mut frame.data);
        }
        let video = VideoFrameV2 {
            xres: frame.width as i32,
            yres: frame.height as i32,
            fourcc: u32::from_le_bytes(match frame.format {
                PixelFormat::Bgra => *b"BGRA",
                PixelFormat::Rgba => *b"RGBA",
            }),
            frame_rate_n: 30,
            frame_rate_d: 1,
            picture_aspect_ratio: frame.width as f32 / frame.height.max(1) as f32,
            frame_format_type: FRAME_FORMAT_PROGRESSIVE,
            timecode: TIMECODE_SYNTHESIZE,
            p_data: frame.data.as_ptr(),
            line_stride_in_bytes: frame.width as i32 * 4,
            p_metadata: std::ptr::null(),
            timestamp: 0,
        };
        // SAFETY: the synchronous send copies the frame before returning, and `frame`
        // outlives the call.
        unsafe {
            (lib.send_video)(instance.0, &video);
            conns.store((lib.send_connections)(instance.0, 0), Ordering::Relaxed);
        }
    }
    // SAFETY: the instance was created by send_create and is no longer used.
    unsafe { (lib.send_destroy)(instance.0) };
}

/// Convert premultiplied to straight alpha (4 bytes per pixel, alpha last).
pub fn unpremultiply(data: &mut [u8]) {
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpremultiply_restores_colour() {
        let mut px = [64, 32, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        unpremultiply(&mut px);
        assert_eq!(&px[..4], &[128, 64, 0, 128]);
        assert_eq!(&px[4..8], &[10, 20, 30, 255]);
        assert_eq!(&px[8..], &[0, 0, 0, 0]);
    }
}
