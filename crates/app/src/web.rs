// SPDX-License-Identifier: GPL-3.0-or-later
//! Speaker view in the browser ("Referentenansicht"): a phone or tablet in the same
//! network shows the current and next slide, clock and countdown, and can switch
//! slides, pick any slide of the schedule or show a photo. Optional password.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::io::Read;
use std::net::{IpAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::remote::Command;

const INDEX_HTML: &str = include_str!("web/index.html");
const MAX_UPLOAD: usize = 25 * 1024 * 1024;

/// Requests from the browser, carried out by the app on its next frame.
#[derive(Debug, Clone, PartialEq)]
pub enum WebCommand {
    Remote(Command),
    /// Go live at a schedule item (0-based) and slide (0-based).
    GoTo {
        item: usize,
        slide: usize,
    },
    /// Show (or with `None` hide) a message on the outputs.
    Message(Option<String>),
    /// A photo uploaded from the phone: add it to the schedule and show it.
    ShowImage(PathBuf),
}

/// Data shared between the app (writer) and the server threads (readers).
#[derive(Default)]
pub struct Shared {
    /// The current state as JSON, rebuilt by the app.
    pub state: String,
    /// Image files the browser may load, by id.
    pub files: HashMap<String, PathBuf>,
    pub password: String,
    pub allow_control: bool,
    pub upload_dir: PathBuf,
    tokens: HashSet<String>,
}

pub struct WebServer {
    server: Arc<Server>,
    pub port: u16,
    pub shared: Arc<Mutex<Shared>>,
}

impl Drop for WebServer {
    fn drop(&mut self) {
        self.server.unblock();
    }
}

impl WebServer {
    pub fn start(
        port: u16,
        tx: Sender<WebCommand>,
        ctx: egui::Context,
    ) -> Result<WebServer, String> {
        let server = Arc::new(Server::http(("0.0.0.0", port)).map_err(|e| e.to_string())?);
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (srv, sh) = (server.clone(), shared.clone());
        std::thread::Builder::new()
            .name("web".into())
            .spawn(move || {
                for request in srv.incoming_requests() {
                    let (sh, tx, ctx) = (sh.clone(), tx.clone(), ctx.clone());
                    // One thread per request: several phones may poll at once.
                    let _ = std::thread::Builder::new()
                        .name("web-request".into())
                        .spawn(move || handle(request, &sh, &tx, &ctx));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(WebServer {
            server,
            port,
            shared,
        })
    }

    /// Addresses phones can use, e.g. `http://192.168.1.20:8080`.
    pub fn url(&self) -> String {
        match local_ip() {
            Some(ip) => format!("http://{ip}:{}", self.port),
            None => format!("http://localhost:{}", self.port),
        }
    }
}

/// The address of this computer in the local network (no packet is sent).
pub fn local_ip() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

fn random_token() -> String {
    // RandomState is seeded from the operating system's random source.
    let mut out = String::new();
    for _ in 0..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn text(status: u16, body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
}

fn cookie_token(req: &Request) -> Option<String> {
    req.headers()
        .iter()
        .filter(|h| h.field.equiv("Cookie"))
        .flat_map(|h| h.value.as_str().split(';'))
        .find_map(|c| c.trim().strip_prefix("ss_token=").map(str::to_string))
}

fn content_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "image/jpeg",
    }
}

fn handle(mut req: Request, shared: &Mutex<Shared>, tx: &Sender<WebCommand>, ctx: &egui::Context) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let method = req.method().clone();

    if method == Method::Get && (path == "/" || path == "/index.html") {
        let resp = Response::from_string(INDEX_HTML)
            .with_header(header("Content-Type", "text/html; charset=utf-8"))
            .with_header(header("Cache-Control", "no-store"));
        let _ = req.respond(resp);
        return;
    }

    if method == Method::Post && path == "/api/login" {
        let mut body = String::new();
        let _ = req.as_reader().take(1024).read_to_string(&mut body);
        let token = {
            let mut sh = shared.lock().unwrap();
            if sh.password.is_empty() || body.trim() == sh.password {
                let t = random_token();
                sh.tokens.insert(t.clone());
                Some(t)
            } else {
                None
            }
        };
        let resp = match token {
            Some(t) => text(200, "ok").with_header(header(
                "Set-Cookie",
                &format!("ss_token={t}; Path=/; HttpOnly; SameSite=Strict; Max-Age=2592000"),
            )),
            None => {
                // Slow down guessing.
                std::thread::sleep(std::time::Duration::from_millis(800));
                text(401, "Falsches Passwort")
            }
        };
        let _ = req.respond(resp);
        return;
    }

    // Everything below needs a valid login (if a password is set).
    let wrong_password;
    let (authorized, allow_control) = {
        let sh = shared.lock().unwrap();
        // Button panels (Bitfocus Companion, Stream Deck) send the password as a header.
        let header_password = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("X-Password"))
            .map(|h| h.value.as_str() == sh.password);
        let ok = sh.password.is_empty()
            || cookie_token(&req).is_some_and(|t| sh.tokens.contains(&t))
            || header_password == Some(true);
        wrong_password = header_password == Some(false);
        (ok, sh.allow_control)
    };
    if !authorized && wrong_password {
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    if !authorized {
        let _ = req.respond(text(401, "Anmeldung nötig"));
        return;
    }

    match (method, path.as_str()) {
        (Method::Get, "/api/state") => {
            let state = shared.lock().unwrap().state.clone();
            let resp = Response::from_string(state)
                .with_header(header("Content-Type", "application/json; charset=utf-8"))
                .with_header(header("Cache-Control", "no-store"));
            let _ = req.respond(resp);
        }
        (Method::Get, p) if p.starts_with("/api/file/") => {
            let id = &p["/api/file/".len()..];
            let file = shared.lock().unwrap().files.get(id).cloned();
            match file.and_then(|f| std::fs::read(&f).ok().map(|b| (f, b))) {
                Some((f, bytes)) => {
                    let resp = Response::from_data(bytes)
                        .with_header(header("Content-Type", content_type(&f)))
                        .with_header(header("Cache-Control", "max-age=300"));
                    let _ = req.respond(resp);
                }
                None => {
                    let _ = req.respond(text(404, "Nicht gefunden"));
                }
            }
        }
        (Method::Post, _) if !allow_control => {
            let _ = req.respond(text(403, "Steuern ist in SongStreamer ausgeschaltet"));
        }
        (Method::Post, "/api/cmd") => {
            let mut body = String::new();
            let _ = req.as_reader().take(4096).read_to_string(&mut body);
            match parse_command(&body) {
                Some(cmd) => {
                    let _ = tx.send(cmd);
                    ctx.request_repaint();
                    let _ = req.respond(text(200, "ok"));
                }
                None => {
                    let _ = req.respond(text(400, "Unbekannter Befehl"));
                }
            }
        }
        (Method::Post, "/api/upload") => {
            let name = req
                .headers()
                .iter()
                .find(|h| h.field.equiv("X-Filename"))
                .map(|h| h.value.as_str().to_string())
                .unwrap_or_else(|| "foto.jpg".into());
            let ext = std::path::Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .filter(|e| ["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&e.as_str()));
            let Some(ext) = ext else {
                let _ = req.respond(text(415, "Nur Bilder (JPG, PNG, GIF, WebP)"));
                return;
            };
            let mut bytes = Vec::new();
            let _ = req
                .as_reader()
                .take(MAX_UPLOAD as u64 + 1)
                .read_to_end(&mut bytes);
            if bytes.is_empty() || bytes.len() > MAX_UPLOAD {
                let _ = req.respond(text(413, "Bild leer oder größer als 25 MB"));
                return;
            }
            let dir = shared.lock().unwrap().upload_dir.clone();
            let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
            let file = dir.join(format!("Handy-{stamp}.{ext}"));
            let result = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, &bytes));
            match result {
                Ok(()) => {
                    let _ = tx.send(WebCommand::ShowImage(file));
                    ctx.request_repaint();
                    let _ = req.respond(text(200, "ok"));
                }
                Err(e) => {
                    let _ = req.respond(text(500, &e.to_string()));
                }
            }
        }
        _ => {
            let _ = req.respond(text(404, "Nicht gefunden"));
        }
    }
}

/// `{"cmd":"next"}`, `{"cmd":"goto","item":2,"slide":0}` …
pub fn parse_command(body: &str) -> Option<WebCommand> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let num = |k: &str| v.get(k).and_then(|n| n.as_u64()).map(|n| n as usize);
    Some(match v.get("cmd")?.as_str()? {
        "next" => WebCommand::Remote(Command::Next),
        "prev" => WebCommand::Remote(Command::Prev),
        "next_item" => WebCommand::Remote(Command::NextItem),
        "prev_item" => WebCommand::Remote(Command::PrevItem),
        "black" => WebCommand::Remote(Command::Black),
        "textoff" => WebCommand::Remote(Command::TextOff),
        "logo" => WebCommand::Remote(Command::Logo),
        "normal" => WebCommand::Remote(Command::Normal),
        "clock" => WebCommand::Remote(Command::Clock),
        "playpause" => WebCommand::Remote(Command::PlayPause),
        "play" => WebCommand::Remote(Command::Play),
        "pause" => WebCommand::Remote(Command::Pause),
        "stop" => WebCommand::Remote(Command::Stop),
        "seek" => WebCommand::Remote(Command::Seek(num("to")?.try_into().ok()?)),
        "musicstop" => WebCommand::Remote(Command::MusicStop),
        "message" => {
            let text: String = v.get("text")?.as_str()?.trim().chars().take(300).collect();
            WebCommand::Message((!text.is_empty()).then_some(text))
        }
        "slide" => WebCommand::Remote(Command::Slide(num("slide")?)),
        "item" => WebCommand::Remote(Command::Item(num("item")?)),
        "goto" => WebCommand::GoTo {
            item: num("item")?,
            slide: num("slide")?,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_from_json() {
        assert_eq!(
            parse_command(r#"{"cmd":"next"}"#),
            Some(WebCommand::Remote(Command::Next))
        );
        assert_eq!(
            parse_command(r#"{"cmd":"goto","item":2,"slide":1}"#),
            Some(WebCommand::GoTo { item: 2, slide: 1 })
        );
        assert_eq!(parse_command(r#"{"cmd":"goto","item":2}"#), None);
        assert_eq!(parse_command(r#"{"cmd":"rm -rf"}"#), None);
        assert_eq!(
            parse_command(r#"{"cmd":"stop"}"#),
            Some(WebCommand::Remote(Command::Stop))
        );
        assert_eq!(
            parse_command(r#"{"cmd":"seek","to":75}"#),
            Some(WebCommand::Remote(Command::Seek(75)))
        );
        assert_eq!(parse_command(r#"{"cmd":"seek","to":-3}"#), None);
        assert_eq!(parse_command("kein json"), None);
        assert_eq!(
            parse_command(r#"{"cmd":"message","text":" Hallo "}"#),
            Some(WebCommand::Message(Some("Hallo".into())))
        );
        assert_eq!(
            parse_command(r#"{"cmd":"message","text":""}"#),
            Some(WebCommand::Message(None))
        );
    }

    #[test]
    fn tokens_differ() {
        assert_ne!(random_token(), random_token());
        assert_eq!(random_token().len(), 32);
    }
}
