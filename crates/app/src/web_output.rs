// SPDX-License-Identifier: GPL-3.0-or-later
//! Outputs as web pages: every output of the kind "Webserver" is a page that shows
//! exactly its picture (projector, text only, stage view …) and nothing else. View
//! only; the speaker view with control is in `web.rs`.
//!
//! The page asks for the picture after the one it has and gets an answer as soon as
//! something changed, so a still slide causes no traffic.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tiny_http::{Header, Method, Request, Response, Server};

use crate::ndi::{Frame, PixelFormat, unpremultiply};

const PAGE: &str = include_str!("web/output.html");
/// Answer "nothing new" after this time.
const MAX_WAIT: Duration = Duration::from_secs(10);
/// A page counts as watching until it has been silent for this long.
const WATCHING: Duration = Duration::from_secs(13);

struct Feed {
    name: String,
    transparent: bool,
    /// Changes with every new picture; 0 = no picture yet.
    seq: u64,
    image: Arc<[u8]>,
    /// Tells a re-opened output from the previous one with the same number.
    id: u64,
    last_request: Option<Instant>,
}

#[derive(Default)]
struct State {
    feeds: BTreeMap<usize, Feed>,
    password: String,
    next: u64,
}

/// Pictures shared between the app and the server threads.
#[derive(Default)]
pub struct Hub {
    state: Mutex<State>,
    changed: Condvar,
}

impl Hub {
    /// Sequence numbers start at the clock, so pages notice a restart of the program.
    fn next(state: &mut State) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_millis() as u64);
        state.next = now.max(state.next + 1);
        state.next
    }

    /// Somebody is looking at output `number`.
    pub fn watched(&self, number: usize) -> bool {
        let state = self.state.lock().unwrap();
        state
            .feeds
            .get(&number)
            .and_then(|f| f.last_request)
            .is_some_and(|t| t.elapsed() < WATCHING)
    }

    fn set_password(&self, password: &str) {
        let mut state = self.state.lock().unwrap();
        if state.password != password {
            state.password = password.to_string();
        }
    }
}

/// Takes the frames of one output; compresses them on its own thread.
pub struct WebSender {
    tx: SyncSender<Frame>,
    hub: Arc<Hub>,
    number: usize,
    id: u64,
}

impl WebSender {
    pub fn new(hub: Arc<Hub>, number: usize, name: &str) -> Result<WebSender, String> {
        let id = {
            let mut state = hub.state.lock().unwrap();
            let id = Hub::next(&mut state);
            state.feeds.insert(
                number,
                Feed {
                    name: name.to_string(),
                    transparent: false,
                    seq: 0,
                    image: Arc::from([]),
                    id,
                    last_request: None,
                },
            );
            id
        };
        let (tx, rx) = sync_channel(1);
        let worker_hub = hub.clone();
        std::thread::Builder::new()
            .name(format!("web-output-{number}"))
            .spawn(move || compress_loop(&worker_hub, number, id, &rx))
            .map_err(|e| e.to_string())?;
        Ok(WebSender {
            tx,
            hub,
            number,
            id,
        })
    }

    pub fn number(&self) -> usize {
        self.number
    }

    /// Hand over a frame; dropped if the previous one is still being compressed.
    pub fn send(&self, frame: Frame) {
        let _ = self.tx.try_send(frame);
    }
}

impl Drop for WebSender {
    fn drop(&mut self) {
        let mut state = self.hub.state.lock().unwrap();
        if state
            .feeds
            .get(&self.number)
            .is_some_and(|f| f.id == self.id)
        {
            state.feeds.remove(&self.number);
        }
        drop(state);
        self.hub.changed.notify_all();
    }
}

fn compress_loop(hub: &Hub, number: usize, id: u64, rx: &Receiver<Frame>) {
    let mut last: Vec<u8> = Vec::new();
    while let Ok(frame) = rx.recv() {
        if frame.data == last {
            continue;
        }
        last.clone_from(&frame.data);
        let transparent = frame.premultiplied;
        let Some(image) = compress(frame) else {
            continue;
        };
        let mut state = hub.state.lock().unwrap();
        let seq = Hub::next(&mut state);
        if let Some(f) = state.feeds.get_mut(&number).filter(|f| f.id == id) {
            f.image = image.into();
            f.transparent = transparent;
            f.seq = seq;
        }
        drop(state);
        hub.changed.notify_all();
    }
}

/// JPEG, or PNG for pictures with transparency.
fn compress(mut frame: Frame) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    use image::codecs::{jpeg::JpegEncoder, png};
    if frame.premultiplied {
        unpremultiply(&mut frame.data);
    }
    let bgr = frame.format == PixelFormat::Bgra;
    let (w, h) = (frame.width, frame.height);
    let mut out = Vec::new();
    if frame.premultiplied {
        if bgr {
            for px in frame.data.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        png::PngEncoder::new_with_quality(
            &mut out,
            png::CompressionType::Fast,
            png::FilterType::Sub,
        )
        .write_image(&frame.data, w, h, image::ExtendedColorType::Rgba8)
        .ok()?;
    } else {
        let mut rgb = Vec::with_capacity(frame.data.len() / 4 * 3);
        for &[a, b, c, _] in frame.data.as_chunks::<4>().0 {
            rgb.extend_from_slice(&if bgr { [c, b, a] } else { [a, b, c] });
        }
        JpegEncoder::new_with_quality(&mut out, 90)
            .write_image(&rgb, w, h, image::ExtendedColorType::Rgb8)
            .ok()?;
    }
    Some(out)
}

struct WebOutputServer {
    server: Arc<Server>,
    port: u16,
}

impl Drop for WebOutputServer {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

impl WebOutputServer {
    fn start(port: u16, hub: Arc<Hub>, ctx: egui::Context) -> Result<Self, String> {
        let server = Arc::new(Server::http(("0.0.0.0", port)).map_err(|e| e.to_string())?);
        let port = server.server_addr().to_ip().map_or(port, |a| a.port());
        let srv = server.clone();
        std::thread::Builder::new()
            .name("web-output".into())
            .spawn(move || {
                for request in srv.incoming_requests() {
                    let (hub, ctx) = (hub.clone(), ctx.clone());
                    let _ = std::thread::Builder::new()
                        .name("web-output-request".into())
                        .spawn(move || handle(request, &hub, &ctx));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(WebOutputServer { server, port })
    }
}

/// The server for all web outputs; runs while at least one of them is switched on.
#[derive(Default)]
pub struct WebOutputs {
    pub hub: Arc<Hub>,
    server: Option<WebOutputServer>,
    pub error: Option<String>,
    retry_at: Option<Instant>,
}

impl WebOutputs {
    pub fn update(&mut self, wanted: Option<u16>, password: &str, ctx: &egui::Context) {
        self.hub.set_password(password);
        if wanted != self.server.as_ref().map(|s| s.port) {
            self.server = None;
        }
        let Some(port) = wanted else {
            self.error = None;
            self.retry_at = None;
            return;
        };
        // The port may be busy for a moment after switching off and on again.
        if self.server.is_none() && self.retry_at.is_none_or(|t| t <= Instant::now()) {
            match WebOutputServer::start(port, self.hub.clone(), ctx.clone()) {
                Ok(s) => {
                    self.server = Some(s);
                    self.error = None;
                }
                Err(e) => {
                    self.error = Some(format!("Port {port} ist nicht verfügbar: {e}"));
                    self.retry_at = Some(Instant::now() + Duration::from_secs(2));
                }
            }
        }
    }
}

/// Address of output `number` for other devices in the network.
pub fn address(port: u16, number: usize) -> String {
    let host = crate::web::local_ip().map_or("localhost".to_string(), |ip| ip.to_string());
    format!("http://{host}:{port}/{number}")
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn page(status: u16, content_type: &str, body: String) -> Response<Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn decode_base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut bits, mut n) = (0u32, 0);
    for c in s.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    Some(out)
}

/// Password from "Authorization: Basic …"; the user name does not matter.
fn basic_password(value: &str) -> Option<String> {
    let text = String::from_utf8(decode_base64(value.strip_prefix("Basic ")?.trim())?).ok()?;
    Some(text.split_once(':')?.1.to_string())
}

fn handle(req: Request, hub: &Hub, ctx: &egui::Context) {
    let given = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Authorization"))
        .and_then(|h| basic_password(h.value.as_str()));
    let (open, wrong) = {
        let state = hub.state.lock().unwrap();
        let ok = state.password.is_empty() || given.as_deref() == Some(state.password.as_str());
        (ok, !ok && given.is_some())
    };
    if !open {
        if wrong {
            // Slow down guessing.
            std::thread::sleep(Duration::from_millis(800));
        }
        let resp =
            page(401, "text/plain; charset=utf-8", "Passwort nötig".into()).with_header(header(
                "WWW-Authenticate",
                "Basic realm=\"SongStreamer\", charset=\"UTF-8\"",
            ));
        let _ = req.respond(resp);
        return;
    }
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let mut parts = path.trim_matches('/').split('/');
    let first = parts.next().unwrap_or("");
    let rest = parts.next();
    let html = "text/html; charset=utf-8";
    let resp = match (req.method(), first.parse::<usize>().ok(), rest) {
        (Method::Get, None, None) if first.is_empty() => page(200, html, overview(hub)),
        (Method::Get, Some(_), None) => page(200, html, PAGE.to_string()),
        (Method::Get, Some(number), Some("bild")) => {
            let after = query
                .strip_prefix("nach=")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            ctx.request_repaint();
            let _ = match next_image(hub, number, after, MAX_WAIT) {
                Answer::Image(image, seq, transparent) => {
                    let kind = if transparent {
                        "image/png"
                    } else {
                        "image/jpeg"
                    };
                    let len = image.len();
                    req.respond(Response::new(
                        200.into(),
                        vec![
                            header("Content-Type", kind),
                            header("Cache-Control", "no-store"),
                            header("X-Seq", &seq.to_string()),
                            header("X-Transparent", if transparent { "1" } else { "0" }),
                        ],
                        Cursor::new(image),
                        Some(len),
                        None,
                    ))
                }
                Answer::Unchanged => req.respond(Response::empty(204)),
                Answer::Off => req.respond(Response::empty(404)),
            };
            return;
        }
        _ => page(404, "text/plain; charset=utf-8", "Nicht gefunden".into()),
    };
    let _ = req.respond(resp);
}

enum Answer {
    Image(Arc<[u8]>, u64, bool),
    Unchanged,
    /// The output is switched off or does not exist.
    Off,
}

/// Wait for a picture other than `after`.
fn next_image(hub: &Hub, number: usize, after: u64, max_wait: Duration) -> Answer {
    let end = Instant::now() + max_wait;
    let mut state = hub.state.lock().unwrap();
    loop {
        let Some(feed) = state.feeds.get_mut(&number) else {
            return Answer::Off;
        };
        feed.last_request = Some(Instant::now());
        if feed.seq != 0 && feed.seq != after {
            return Answer::Image(feed.image.clone(), feed.seq, feed.transparent);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Answer::Unchanged;
        }
        state = hub.changed.wait_timeout(state, left).unwrap().0;
    }
}

/// Start page: links to all outputs that are switched on.
fn overview(hub: &Hub) -> String {
    let state = hub.state.lock().unwrap();
    let links: String = state
        .feeds
        .iter()
        .map(|(n, f)| format!("<a href=\"/{n}\">{}</a>", escape(&f.name)))
        .collect();
    format!(
        "<!DOCTYPE html><html lang=\"de\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>SongStreamer</title><style>body{{background:#1b1b1b;color:#ddd;\
         font:20px system-ui,sans-serif;max-width:520px;margin:40px auto;padding:0 16px}}\
         a{{display:block;margin:12px 0;padding:18px;border-radius:10px;background:#0b5a86;\
         color:#fff;text-decoration:none}}</style><h1>SongStreamer</h1>{links}</html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(colour: [u8; 4], premultiplied: bool) -> Frame {
        Frame {
            width: 16,
            height: 16,
            format: PixelFormat::Bgra,
            data: colour.repeat(256),
            premultiplied,
        }
    }

    #[test]
    fn pictures_keep_colour_and_transparency() {
        let jpg = compress(frame([0, 0, 255, 255], false)).unwrap();
        let p = image::load_from_memory(&jpg).unwrap().to_rgb8()[(8, 8)].0;
        assert!(p[0] > 240 && p[1] < 15 && p[2] < 15, "{p:?}");
        let png = compress(frame([0, 0, 128, 128], true)).unwrap();
        let p = image::load_from_memory(&png).unwrap().to_rgba8()[(8, 8)].0;
        assert_eq!(p, [255, 0, 0, 128]);
    }

    #[test]
    fn password_from_header() {
        assert_eq!(basic_password("Basic eDpnZWg6ZWlt").unwrap(), "geh:eim");
        assert_eq!(basic_password("Basic OsOkYg==").unwrap(), "äb");
        assert_eq!(basic_password("Bearer abc"), None);
        assert_eq!(basic_password("Basic !!"), None);
    }

    #[test]
    fn pages_over_http() {
        let mut web = WebOutputs::default();
        let hub = web.hub.clone();
        // Port 0: any free port.
        web.server =
            Some(WebOutputServer::start(0, hub.clone(), egui::Context::default()).expect("server"));
        let base = format!("http://127.0.0.1:{}", web.server.as_ref().unwrap().port);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let get = |path: &str| agent.get(format!("{base}{path}")).call().unwrap();

        assert_eq!(get("/2/bild?nach=0").status(), 404);
        let sender = WebSender::new(hub.clone(), 2, "Foyer <1>").unwrap();
        assert!(!hub.watched(2));
        let list = get("/").body_mut().read_to_string().unwrap();
        assert!(list.contains("href=\"/2\">Foyer &lt;1&gt;<"));

        sender.send(frame([9, 9, 9, 255], false));
        let r = get("/2/bild?nach=0");
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["Content-Type"], "image/jpeg");
        let seq = r.headers()["X-Seq"].to_str().unwrap().to_string();
        assert!(hub.watched(2));

        // Waits for the next picture; an identical one does not count.
        let later = std::thread::spawn({
            let (agent, url) = (agent.clone(), format!("{base}/2/bild?nach={seq}"));
            move || agent.get(url).call().unwrap()
        });
        sender.send(frame([9, 9, 9, 255], false));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!later.is_finished());
        sender.send(frame([5, 5, 5, 128], true));
        assert_eq!(later.join().unwrap().headers()["X-Transparent"], "1");

        hub.set_password("geheim");
        assert_eq!(get("/2").status(), 401);
        let r = agent
            .get(format!("{base}/2"))
            .header("Authorization", "Basic OmdlaGVpbQ==")
            .call()
            .unwrap();
        assert_eq!(r.status(), 200);
        hub.set_password("");
        drop(sender);
        assert_eq!(get("/2/bild?nach=0").status(), 404);
        assert_eq!(get("/../etc/passwd").status(), 404);
    }
}
