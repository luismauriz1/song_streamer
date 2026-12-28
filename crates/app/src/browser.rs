// SPDX-License-Identifier: GPL-3.0-or-later
//! Live web pages: an installed Chrome, Edge or Chromium runs without a window. Its picture is
//! fetched over the DevTools protocol and painted like a camera image, so it works on every
//! output; mouse and keyboard input from the main window is sent back to the page.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use egui::{ColorImage, TextureHandle, TextureOptions};
use serde_json::{Value, json};
use songstreamer_core::webpage;
use tungstenite::{Message, WebSocket};

use crate::playback::Control;

/// Size of the page in pixels; the picture is scaled to the outputs.
pub const PAGE: [f32; 2] = [1920.0, 1080.0];

const NO_BROWSER: &str =
    "Für Internetseiten wird Google Chrome, Microsoft Edge oder Chromium gebraucht.";

/// Links that want a new tab open in the same page, there is only this one.
const PAGE_SCRIPT: &str = "document.addEventListener('click', e => {
  const a = e.target instanceof Element && e.target.closest('a[target]');
  if (a) a.target = '_self';
}, true);
window.open = u => { if (u) location.href = u; return window; };";
/// Only the YouTube page starts by itself when it goes live.
const PLAY: &str = "window.ssPlay?.()";
const PLAY_AGAIN: &str = "window.ssPlay?.(true)";
const PAUSE: &str = "window.ssPause?.();
document.querySelectorAll('video,audio').forEach(m => m.pause())";
/// The video or sound of an ordinary page: what is playing, otherwise the first one.
const MEDIA: &str = "const all = [...document.querySelectorAll('video,audio')]
  .filter(m => m.readyState > 0 || m.currentSrc);
const m = all.find(m => !m.paused) || all[0];";
/// How often the page is asked what its video is doing.
const STATUS_EVERY: Duration = Duration::from_millis(400);

fn media_script(control: Control) -> String {
    let (own, other) = match control {
        Control::Play => ("ssPlay(true)".into(), "m.play()".into()),
        Control::Pause => ("ssPause()".into(), "m.pause()".into()),
        Control::Stop => ("ssStop()".into(), "m.pause(); m.currentTime = 0".into()),
        Control::Seek(t) => (format!("ssSeek({t})"), format!("m.currentTime = {t}")),
    };
    format!(
        "(() => {{ if (window.ssStatus) {{ {own}; return; }} {MEDIA} if (m) {{ {other}; }} }})()"
    )
}

fn status_script() -> String {
    format!(
        "(() => {{ if (window.ssStatus) return ssStatus(); {MEDIA}
          return m ? {{ playing: !m.paused && !m.ended, position: m.currentTime,
            duration: isFinite(m.duration) ? m.duration : 0 }} : null; }})()"
    )
}

fn parse_status(v: &Value) -> Option<PageMedia> {
    Some(PageMedia {
        playing: v["playing"].as_bool()?,
        position: v["position"].as_f64().unwrap_or(0.0),
        duration: v["duration"].as_f64().filter(|d| *d > 0.0),
    })
}

/// What the video of a page is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageMedia {
    pub playing: bool,
    pub position: f64,
    pub duration: Option<f64>,
}

/// Own small page with YouTube's embedded player: only the video, no suggestions beside it.
/// It has to come from a web server, YouTube refuses pages without an address.
fn youtube_server() -> Option<u16> {
    static PORT: std::sync::OnceLock<Option<u16>> = std::sync::OnceLock::new();
    *PORT.get_or_init(|| {
        let server = tiny_http::Server::http("127.0.0.1:0").ok()?;
        let port = server.server_addr().to_ip()?.port();
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let mut r = tiny_http::Response::from_string(include_str!("web/youtube.html"));
                if let Ok(h) =
                    tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8")
                {
                    r.add_header(h);
                }
                let _ = request.respond(r);
            }
        });
        Some(port)
    })
}

/// Address to load: YouTube links use the embedded player.
fn target(url: &str) -> String {
    webpage::youtube_query(url)
        .and_then(|q| {
            Some(format!(
                "http://127.0.0.1:{}/youtube?{q}",
                youtube_server()?
            ))
        })
        .unwrap_or_else(|| url.to_string())
}

/// Address to show; the page with the embedded player stands for the YouTube link.
fn shown(url: &str) -> String {
    youtube_server()
        .and_then(|port| url.strip_prefix(&format!("http://127.0.0.1:{port}/youtube?")))
        .map_or_else(
            || url.to_string(),
            |q| {
                let q = q.trim_end_matches("&t=0");
                format!("https://www.youtube.com/watch?{q}")
            },
        )
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Move(egui::Pos2),
    Button {
        pos: egui::Pos2,
        down: bool,
        clicks: u8,
    },
    Wheel(egui::Pos2, egui::Vec2),
    Text(String),
    Key(egui::Key, egui::Modifiers),
    Back,
    Forward,
    Reload,
    Go(String),
    /// Went live: a YouTube video starts and fills the picture.
    Live(bool),
    Media(Control),
}

#[derive(Default)]
struct Shared {
    frame: Option<ColorImage>,
    address: String,
    error: Option<String>,
    media: Option<PageMedia>,
}

struct Page {
    input: Sender<Input>,
    shared: Arc<Mutex<Shared>>,
    live: bool,
}

pub struct Browser {
    pages: HashMap<String, Page>,
    pub textures: HashMap<String, TextureHandle>,
    process: Arc<Mutex<Option<Process>>>,
    /// Folder for cookies and logins.
    profile: PathBuf,
}

struct Process {
    child: Child,
    port: u16,
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Browser {
    pub fn new(profile: PathBuf) -> Self {
        Browser {
            pages: HashMap::new(),
            textures: HashMap::new(),
            process: Arc::default(),
            profile,
        }
    }

    /// Keep exactly the `wanted` pages open; `live` is the one the congregation sees.
    pub fn update(&mut self, ctx: &egui::Context, wanted: &HashSet<String>, live: Option<&str>) {
        // Dropping the sender ends the thread, which closes the tab.
        self.pages.retain(|url, _| wanted.contains(url));
        self.textures.retain(|url, _| wanted.contains(url));
        for url in wanted {
            if !self.pages.contains_key(url) {
                let page = open(ctx, url, self.process.clone(), self.profile.clone());
                self.pages.insert(url.clone(), page);
            }
        }
        for (url, page) in &mut self.pages {
            let now = live == Some(url.as_str());
            if page.live != now {
                page.live = now;
                let _ = page.input.send(Input::Live(now));
            }
            let frame = page.shared.lock().ok().and_then(|mut s| s.frame.take());
            if let Some(img) = frame {
                match self.textures.get_mut(url) {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => {
                        let t =
                            ctx.load_texture(format!("page:{url}"), img, TextureOptions::LINEAR);
                        self.textures.insert(url.clone(), t);
                    }
                }
            }
        }
    }

    pub fn send(&self, url: &str, input: Input) {
        if let Some(p) = self.pages.get(url) {
            let _ = p.input.send(input);
        }
    }

    pub fn error(&self, url: &str) -> Option<String> {
        self.pages.get(url)?.shared.lock().ok()?.error.clone()
    }

    /// The video on the page, `None` if there is none.
    pub fn media(&self, url: &str) -> Option<PageMedia> {
        self.pages.get(url)?.shared.lock().ok()?.media
    }

    /// Where the page is now, after following links.
    pub fn address(&self, url: &str) -> Option<String> {
        let a = self.pages.get(url)?.shared.lock().ok()?.address.clone();
        (!a.is_empty()).then_some(a)
    }

    pub fn close(&mut self) {
        self.pages.clear();
        if let Ok(mut p) = self.process.lock() {
            *p = None;
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.close();
    }
}

fn open(
    ctx: &egui::Context,
    url: &str,
    process: Arc<Mutex<Option<Process>>>,
    profile: PathBuf,
) -> Page {
    let (tx, rx) = channel();
    let shared: Arc<Mutex<Shared>> = Arc::default();
    let page = Page {
        input: tx,
        shared: shared.clone(),
        live: false,
    };
    let (ctx, url) = (ctx.clone(), url.to_string());
    std::thread::spawn(move || {
        let result = port(&process, &profile)
            .and_then(Tab::open)
            .and_then(|mut tab| tab.run(&ctx, &url, &rx, &shared));
        if let Err(e) = result {
            if let Ok(mut s) = shared.lock() {
                s.error = Some(e);
            }
            ctx.request_repaint();
        }
    });
    page
}

/// Port of the running browser; starts one if needed.
fn port(process: &Mutex<Option<Process>>, profile: &Path) -> Result<u16, String> {
    let mut guard = process.lock().map_err(|e| e.to_string())?;
    if let Some(p) = guard.as_mut()
        && matches!(p.child.try_wait(), Ok(None))
    {
        return Ok(p.port);
    }
    *guard = None;
    let program = find_browser().ok_or(NO_BROWSER)?;
    std::fs::create_dir_all(profile).map_err(|e| e.to_string())?;
    close_leftover(profile);
    let mut child = Command::new(program)
        .args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--hide-scrollbars",
            "--autoplay-policy=no-user-gesture-required",
        ])
        .arg(format!("--window-size={},{}", PAGE[0], PAGE[1]))
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Der Browser startet nicht: {e}"))?;
    let stderr = child.stderr.take();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // Keep reading, otherwise the browser blocks once the pipe is full.
        for line in stderr
            .into_iter()
            .flat_map(|s| BufReader::new(s).lines())
            .map_while(Result::ok)
        {
            if let Some(port) = line
                .split("ws://127.0.0.1:")
                .nth(1)
                .and_then(|r| r.split('/').next()?.parse::<u16>().ok())
            {
                let _ = tx.send(port);
            }
        }
    });
    let started = rx.recv_timeout(Duration::from_secs(20));
    let mut p = Process { child, port: 0 };
    p.port = started.map_err(|_| "Der Browser antwortet nicht.")?;
    let port = p.port;
    *guard = Some(p);
    Ok(port)
}

/// After a crash of SongStreamer its browser may still run and lock the profile.
fn close_leftover(profile: &Path) {
    let file = profile.join("DevToolsActivePort");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    let _ = std::fs::remove_file(&file);
    let mut lines = text.lines();
    if let (Some(port), Some(path)) = (lines.next(), lines.next())
        && let Ok(port) = port.parse()
        && path.starts_with("/devtools/browser/")
        && let Ok(mut ws) = connect(port, path)
    {
        let _ = ws.send(Message::text(
            json!({"id":1,"method":"Browser.close"}).to_string(),
        ));
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn connect(port: u16, path: &str) -> Result<WebSocket<TcpStream>, String> {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let stream =
        TcpStream::connect_timeout(&address, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream)
        .map(|(ws, _)| ws)
        .map_err(|e| e.to_string())
}

struct Tab {
    ws: WebSocket<TcpStream>,
    next_id: u64,
}

impl Tab {
    fn open(port: u16) -> Result<Tab, String> {
        let text = ureq::put(format!("http://127.0.0.1:{port}/json/new?about:blank"))
            .send_empty()
            .and_then(|mut r| r.body_mut().read_to_string())
            .map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let id = v["id"].as_str().ok_or("Der Browser antwortet nicht.")?;
        let ws = connect(port, &format!("/devtools/page/{id}"))?;
        // Short, so input is handled quickly while the page stands still.
        ws.get_ref()
            .set_read_timeout(Some(Duration::from_millis(8)))
            .map_err(|e| e.to_string())?;
        Ok(Tab { ws, next_id: 0 })
    }

    fn call(&mut self, method: &str, params: Value) -> Result<u64, String> {
        self.next_id += 1;
        let text = json!({"id": self.next_id, "method": method, "params": params}).to_string();
        self.ws
            .send(Message::text(text))
            .map_err(|e| e.to_string())?;
        Ok(self.next_id)
    }

    fn script(&mut self, code: &str) -> Result<u64, String> {
        self.call(
            "Runtime.evaluate",
            json!({"expression": code, "userGesture": true}),
        )
    }

    fn run(
        &mut self,
        ctx: &egui::Context,
        url: &str,
        input: &Receiver<Input>,
        shared: &Mutex<Shared>,
    ) -> Result<(), String> {
        self.call("Page.enable", json!({}))?;
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": PAGE[0], "height": PAGE[1], "deviceScaleFactor": 1, "mobile": false}),
        )?;
        self.call(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": PAGE_SCRIPT}),
        )?;
        self.call("Browser.setDownloadBehavior", json!({"behavior": "deny"}))?;
        self.call(
            "Page.startScreencast",
            json!({"format": "jpeg", "quality": 85, "maxWidth": PAGE[0], "maxHeight": PAGE[1]}),
        )?;
        let mut navigation = self.call("Page.navigate", json!({"url": target(url)}))?;
        let mut history = 0;
        let mut history_step = 0;
        let mut live = false;
        // The player is ready some time after the page has loaded.
        let mut start_video: Option<(Instant, u8)> = None;
        let status = status_script();
        let mut status_call = 0;
        let mut status_at = Instant::now();
        loop {
            loop {
                match input.try_recv() {
                    Ok(Input::Go(u)) => {
                        navigation = self.call("Page.navigate", json!({"url": target(&u)}))?
                    }
                    Ok(i @ (Input::Back | Input::Forward)) => {
                        history_step = if i == Input::Back { -1 } else { 1 };
                        history = self.call("Page.getNavigationHistory", json!({}))?;
                    }
                    Ok(Input::Live(on)) => {
                        live = on;
                        if on {
                            start_video = Some((Instant::now(), 0));
                        } else {
                            start_video = None;
                            self.script(PAUSE)?;
                        }
                    }
                    Ok(Input::Media(c)) => {
                        // The operator decides now, not the automatic start.
                        start_video = None;
                        self.script(&media_script(c))?;
                        status_at = Instant::now();
                    }
                    Ok(i) => self.input(i)?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        let _ = self.call("Page.close", json!({}));
                        return Ok(());
                    }
                }
            }
            if let Some((at, tries)) = start_video
                && at <= Instant::now()
            {
                self.script(if tries == 0 { PLAY_AGAIN } else { PLAY })?;
                start_video =
                    (tries < 5).then(|| (Instant::now() + Duration::from_secs(1), tries + 1));
            }
            if status_at <= Instant::now() {
                status_at = Instant::now() + STATUS_EVERY;
                status_call = self.call(
                    "Runtime.evaluate",
                    json!({"expression": status, "returnByValue": true}),
                )?;
            }
            let text = match self.ws.read() {
                Ok(Message::Text(t)) => t,
                Ok(Message::Close(_)) => return Err("Die Seite wurde beendet.".into()),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(format!("Verbindung zum Browser verloren: {e}")),
            };
            let Ok(v) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if v["id"] == navigation {
                let error = v["result"]["errorText"].as_str();
                if let Ok(mut s) = shared.lock() {
                    s.error = error
                        .filter(|e| *e != "net::ERR_ABORTED")
                        .map(|e| format!("Die Seite lässt sich nicht öffnen ({e})."));
                }
                ctx.request_repaint();
            } else if v["id"] == status_call {
                let media = parse_status(&v["result"]["result"]["value"]);
                if let Ok(mut s) = shared.lock()
                    && s.media != media
                {
                    s.media = media;
                    ctx.request_repaint();
                }
            } else if v["id"] == history && history != 0 {
                let r = &v["result"];
                let target = r["currentIndex"].as_i64().unwrap_or(0) + history_step;
                // Entry 0 is the empty page every tab starts with.
                if target >= 1
                    && let Some(id) = r["entries"][target as usize]["id"].as_i64()
                {
                    self.call("Page.navigateToHistoryEntry", json!({"entryId": id}))?;
                }
            }
            match v["method"].as_str() {
                Some("Page.screencastFrame") => {
                    let p = &v["params"];
                    self.call(
                        "Page.screencastFrameAck",
                        json!({"sessionId": p["sessionId"]}),
                    )?;
                    if let Some(img) = p["data"].as_str().and_then(decode) {
                        if let Ok(mut s) = shared.lock() {
                            s.frame = Some(img);
                        }
                        ctx.request_repaint();
                    }
                }
                Some("Page.frameNavigated") if v["params"]["frame"]["parentId"].is_null() => {
                    if let (Ok(mut s), Some(u)) =
                        (shared.lock(), v["params"]["frame"]["url"].as_str())
                    {
                        s.address = shown(u);
                    }
                    if live {
                        start_video = Some((Instant::now() + Duration::from_secs(1), 0));
                    }
                }
                Some("Page.navigatedWithinDocument") => {
                    if let (Ok(mut s), Some(u)) = (shared.lock(), v["params"]["url"].as_str()) {
                        s.address = shown(u);
                    }
                }
                // A message box would stop the page.
                Some("Page.javascriptDialogOpening") => {
                    self.call("Page.handleJavaScriptDialog", json!({"accept": false}))?;
                }
                _ => {}
            }
        }
    }

    fn input(&mut self, input: Input) -> Result<(), String> {
        let mouse = |kind: &str, p: egui::Pos2| json!({"type": kind, "x": p.x, "y": p.y});
        match input {
            Input::Move(p) => {
                self.call("Input.dispatchMouseEvent", mouse("mouseMoved", p))?;
            }
            Input::Button { pos, down, clicks } => {
                let mut v = mouse(
                    if down {
                        "mousePressed"
                    } else {
                        "mouseReleased"
                    },
                    pos,
                );
                v["button"] = json!("left");
                v["clickCount"] = json!(clicks);
                self.call("Input.dispatchMouseEvent", v)?;
            }
            Input::Wheel(p, d) => {
                let mut v = mouse("mouseWheel", p);
                v["deltaX"] = json!(-d.x);
                v["deltaY"] = json!(-d.y);
                self.call("Input.dispatchMouseEvent", v)?;
            }
            Input::Text(t) => {
                self.call("Input.insertText", json!({"text": t}))?;
            }
            Input::Key(key, m) => {
                if let Some((name, code, text)) = key_event(key) {
                    let modifiers = u8::from(m.alt)
                        | u8::from(m.ctrl) << 1
                        | u8::from(m.mac_cmd) << 2
                        | u8::from(m.shift) << 3;
                    let mut v = json!({"type": "keyDown", "key": name, "code": name,
                        "windowsVirtualKeyCode": code, "modifiers": modifiers});
                    if let Some(t) = text {
                        v["text"] = json!(t);
                    }
                    self.call("Input.dispatchKeyEvent", v.clone())?;
                    v["type"] = json!("keyUp");
                    self.call("Input.dispatchKeyEvent", v)?;
                }
            }
            Input::Reload => {
                self.call("Page.reload", json!({}))?;
            }
            Input::Back | Input::Forward | Input::Go(_) | Input::Live(_) | Input::Media(_) => {}
        }
        Ok(())
    }
}

/// Name, key code and typed character of the keys that are not plain text.
fn key_event(key: egui::Key) -> Option<(&'static str, u32, Option<&'static str>)> {
    use egui::Key;
    Some(match key {
        Key::Enter => ("Enter", 13, Some("\r")),
        Key::Tab => ("Tab", 9, None),
        Key::Backspace => ("Backspace", 8, None),
        Key::Delete => ("Delete", 46, None),
        Key::Escape => ("Escape", 27, None),
        Key::ArrowLeft => ("ArrowLeft", 37, None),
        Key::ArrowUp => ("ArrowUp", 38, None),
        Key::ArrowRight => ("ArrowRight", 39, None),
        Key::ArrowDown => ("ArrowDown", 40, None),
        Key::PageUp => ("PageUp", 33, None),
        Key::PageDown => ("PageDown", 34, None),
        Key::Home => ("Home", 36, None),
        Key::End => ("End", 35, None),
        _ => return None,
    })
}

fn decode(data: &str) -> Option<ColorImage> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgb8();
    Some(ColorImage::from_rgb(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    ))
}

fn find_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for name in [
            "Google Chrome",
            "Microsoft Edge",
            "Brave Browser",
            "Chromium",
        ] {
            let inside = format!("Applications/{name}.app/Contents/MacOS/{name}");
            candidates.push(Path::new("/").join(&inside));
            candidates.extend(home.as_ref().map(|h| h.join(&inside)));
        }
    } else if cfg!(target_os = "windows") {
        for program in [
            r"Google\Chrome\Application\chrome.exe",
            r"Microsoft\Edge\Application\msedge.exe",
            r"BraveSoftware\Brave-Browser\Application\brave.exe",
        ] {
            for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
                candidates.extend(std::env::var_os(var).map(|d| Path::new(&d).join(program)));
            }
        }
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        for name in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "brave-browser",
        ] {
            candidates.extend(std::env::split_paths(&path).map(|d| d.join(name)));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, pos2, vec2};

    const HTML: &str = "<!doctype html><title>t</title><body style='margin:0;height:4000px;\
        background:linear-gradient(#f00 0 1080px,#00f 1080px)'>\
        <a href='/zwei' target='_blank' style='position:fixed;left:0;top:0;width:200px;height:200px;\
        background:#0f0'></a><div id=m style='position:fixed;top:600px;width:200px;height:200px;\
        background:#fff'></div><script>let t=0;(function f(){t+=8;m.style.left=(300+t%1300)+'px';\
        requestAnimationFrame(f)})()</script>";

    /// Needs an installed browser: `cargo test -p songstreamer -- --ignored page`
    #[test]
    #[ignore = "braucht Chrome, Edge oder Chromium"]
    fn page_can_be_seen_and_operated() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        std::thread::spawn(move || {
            for r in server.incoming_requests() {
                let html = if r.url() == "/zwei" {
                    "<body style='background:#ff0'>"
                } else {
                    HTML
                };
                let h = tiny_http::Header::from_bytes("Content-Type", "text/html").unwrap();
                let _ = r.respond(tiny_http::Response::from_string(html).with_header(h));
            }
        });
        let url = format!("http://127.0.0.1:{port}/");
        let profile = std::env::temp_dir().join(format!("ss-browser-{}", std::process::id()));
        let mut b = Browser::new(profile.clone());
        let ctx = egui::Context::default();
        let wanted = HashSet::from([url.clone()]);
        b.update(&ctx, &wanted, Some(&url));
        let shared = b.pages[&url].shared.clone();
        let mut frames = 0;
        let mut wait_for = |x: usize, y: usize, want: Color32| {
            let end = Instant::now() + Duration::from_secs(25);
            while Instant::now() < end {
                let mut s = shared.lock().unwrap();
                assert_eq!(s.error, None);
                if let Some(f) = s.frame.take() {
                    frames += 1;
                    let c = f.pixels()[y * f.resolution()[0] + x];
                    let near = |a: u8, b: u8| a.abs_diff(b) < 40;
                    if near(c.r(), want.r()) && near(c.g(), want.g()) && near(c.b(), want.b()) {
                        return f.resolution();
                    }
                }
                drop(s);
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("Farbe {want:?} nicht gesehen");
        };
        let size = wait_for(1800, 300, Color32::RED);
        assert_eq!(size, [1920, 1080]);
        // Frame rate of a moving page.
        let t = Instant::now();
        let mut n = 0;
        while t.elapsed() < Duration::from_secs(4) {
            n += usize::from(b.pages[&url].shared.lock().unwrap().frame.take().is_some());
            std::thread::sleep(Duration::from_millis(3));
        }
        eprintln!("{} Bilder/s", n / 4);
        assert!(n / 4 >= 10);

        b.send(&url, Input::Wheel(pos2(900.0, 300.0), vec2(0.0, -1500.0)));
        wait_for(1800, 300, Color32::BLUE);
        for down in [true, false] {
            let pos = pos2(50.0, 50.0);
            b.send(
                &url,
                Input::Button {
                    pos,
                    down,
                    clicks: 1,
                },
            );
        }
        wait_for(1800, 300, Color32::YELLOW);
        assert!(b.address(&url).unwrap().ends_with("/zwei"));
        b.send(&url, Input::Back);
        wait_for(50, 50, Color32::GREEN);
        b.close();
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(&profile);
    }

    /// Look at a real page: `SONGSTREAMER_TEST_URL=… SONGSTREAMER_TEST_PICTURE=x.png`
    #[test]
    #[ignore = "braucht einen Browser und das Internet"]
    fn picture_of_real_site() {
        let (Ok(url), Ok(file)) = (
            std::env::var("SONGSTREAMER_TEST_URL"),
            std::env::var("SONGSTREAMER_TEST_PICTURE"),
        ) else {
            return;
        };
        let profile = std::env::temp_dir().join(format!("ss-site-{}", std::process::id()));
        let mut b = Browser::new(profile.clone());
        let wanted = HashSet::from([url.clone()]);
        b.update(&egui::Context::default(), &wanted, Some(&url));
        std::thread::sleep(Duration::from_secs(12));
        let s = b.pages[&url].shared.lock().unwrap().frame.take();
        eprintln!("{:?} {:?}", b.address(&url), b.error(&url));
        b.close();
        let _ = std::fs::remove_dir_all(&profile);
        let img = s.expect("kein Bild");
        let [w, h] = img.resolution();
        let rgb: Vec<u8> = img
            .pixels()
            .iter()
            .flat_map(|c| [c.r(), c.g(), c.b()])
            .collect();
        image::save_buffer(file, &rgb, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
    }
}
