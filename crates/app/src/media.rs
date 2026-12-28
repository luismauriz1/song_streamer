// SPDX-License-Identifier: GPL-3.0-or-later
//! Video and music playback.
//!
//! Videos are decoded by the `ffmpeg` program, one process for the picture and one for
//! the sound; that way every common format works the same on macOS, Windows and Linux.
//! Music files are decoded inside the app and need no ffmpeg.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

use crate::playback::Control;

const SAMPLE_RATE: u32 = 48_000;
const FPS: f64 = 30.0;
/// Length of the fade when music is stopped.
const FADE: Duration = Duration::from_millis(1500);

pub const FFMPEG_HINT: &str = "Für Videos wird das kostenlose Programm „ffmpeg“ gebraucht. \
Mac: brew install ffmpeg · Windows: winget install Gyan.FFmpeg · Linux: apt install ffmpeg. \
Alternativ die Programmdatei neben SongStreamer legen. Danach SongStreamer neu starten.";

/// Find ffmpeg: next to the program, in the usual folders, then in the PATH.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.to_path_buf());
        dirs.push(dir.join("../Resources"));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    // Programs started from the Finder do not see the Homebrew folders in the PATH.
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

fn command(ffmpeg: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c.stdin(Stdio::null()).stderr(Stdio::null());
    c
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MediaInfo {
    pub duration: Option<f64>,
    pub has_audio: bool,
    pub has_video: bool,
}

/// Read the summary ffmpeg prints about a file.
pub fn parse_info(text: &str) -> MediaInfo {
    let mut info = MediaInfo::default();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("Duration:") {
            let t = rest.split(',').next().unwrap_or("").trim();
            let mut secs = 0.0;
            let mut ok = true;
            for p in t.split(':') {
                match p.parse::<f64>() {
                    Ok(v) => secs = secs * 60.0 + v,
                    Err(_) => ok = false,
                }
            }
            info.duration = (ok && secs > 0.0).then_some(secs);
        } else if l.starts_with("Stream #") {
            info.has_audio |= l.contains("Audio:");
            info.has_video |= l.contains("Video:");
        }
    }
    info
}

fn probe(ffmpeg: &Path, path: &Path) -> MediaInfo {
    command(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(path)
        .stderr(Stdio::piped())
        .output()
        .map(|o| parse_info(&String::from_utf8_lossy(&o.stderr)))
        .unwrap_or_default()
}

/// Read one picture in PAM format (RGBA); `None` at the end of the stream.
fn read_pam(r: &mut impl BufRead) -> Option<ColorImage> {
    let (mut w, mut h) = (0usize, 0usize);
    let mut line = String::new();
    loop {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let l = line.trim();
        if let Some(v) = l.strip_prefix("WIDTH ") {
            w = v.parse().ok()?;
        } else if let Some(v) = l.strip_prefix("HEIGHT ") {
            h = v.parse().ok()?;
        } else if l == "ENDHDR" {
            break;
        }
    }
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    let mut data = vec![0u8; w * h * 4];
    r.read_exact(&mut data).ok()?;
    Some(ColorImage::from_rgba_premultiplied([w, h], &data))
}

fn scale_filter(max_height: u32) -> String {
    format!(
        "scale=w='min(iw,{})':h='min(ih,{max_height})':force_original_aspect_ratio=decrease:force_divisible_by=2",
        max_height * 16 / 9
    )
}

/// Playing time. Follows the sound card while there is sound, otherwise the wall clock.
struct Clock {
    /// Position reached at `since` (seconds from the start of this player).
    base: f64,
    /// Running since; `None` = paused or not started yet.
    since: Option<Instant>,
}

struct Shared {
    stop: AtomicBool,
    paused: AtomicBool,
    ended: AtomicBool,
    frame: Mutex<Option<ColorImage>>,
    clock: Mutex<Clock>,
    /// Interleaved stereo samples handed to the sound card.
    samples: AtomicU64,
    sound_active: AtomicBool,
    children: Mutex<Vec<Child>>,
    error: Mutex<Option<String>>,
}

impl Shared {
    fn position(&self) -> f64 {
        let mut c = self.clock.lock().unwrap();
        if self.sound_active.load(SeqCst) {
            c.base = self.samples.load(SeqCst) as f64 / f64::from(SAMPLE_RATE * 2);
            if c.since.is_some() {
                c.since = Some(Instant::now());
            }
            return c.base;
        }
        c.base + c.since.map_or(0.0, |s| s.elapsed().as_secs_f64())
    }

    fn set_paused(&self, paused: bool) {
        let pos = self.position();
        let mut c = self.clock.lock().unwrap();
        c.base = pos;
        c.since = (!paused).then(Instant::now);
        self.paused.store(paused, SeqCst);
    }

    /// Register a process so it is ended together with the player.
    fn adopt(&self, mut child: Child) {
        if self.stop.load(SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
        } else {
            self.children.lock().unwrap().push(child);
        }
    }
}

/// Sound of a video: samples arrive from the ffmpeg reader thread.
struct PcmSource {
    rx: Receiver<Vec<i16>>,
    chunk: std::vec::IntoIter<i16>,
    shared: Arc<Shared>,
}

impl Iterator for PcmSource {
    type Item = rodio::Sample;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(s) = self.chunk.next() {
                self.shared.samples.fetch_add(1, SeqCst);
                return Some(f32::from(s) / 32768.0);
            }
            match self.rx.try_recv() {
                Ok(c) => self.chunk = c.into_iter(),
                // Decoder too slow: silence, and the clock waits.
                Err(TryRecvError::Empty) => return Some(0.0),
                Err(TryRecvError::Disconnected) => {
                    self.shared.position();
                    self.shared.sound_active.store(false, SeqCst);
                    return None;
                }
            }
        }
    }
}

impl rodio::Source for PcmSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        rodio::ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        rodio::SampleRate::new(SAMPLE_RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// One playing video.
pub struct VideoPlayer {
    shared: Arc<Shared>,
    sound: Option<rodio::Player>,
    start: f64,
    pub info: MediaInfo,
}

struct VideoOptions {
    looped: bool,
    muted: bool,
    start: f64,
    max_height: u32,
    /// Show the first picture and wait.
    paused: bool,
}

impl VideoPlayer {
    fn new(
        ctx: &Context,
        ffmpeg: &Path,
        path: &Path,
        info: MediaInfo,
        o: VideoOptions,
        engine: &mut SoundEngine,
    ) -> VideoPlayer {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            paused: AtomicBool::new(o.paused),
            ended: AtomicBool::new(false),
            frame: Mutex::new(None),
            clock: Mutex::new(Clock {
                base: 0.0,
                since: None,
            }),
            samples: AtomicU64::new(0),
            sound_active: AtomicBool::new(false),
            children: Mutex::default(),
            error: Mutex::default(),
        });
        let input = |c: &mut Command, looped: bool| {
            c.args(["-v", "error", "-nostdin"]);
            if looped {
                c.args(["-stream_loop", "-1"]);
            }
            if o.start > 0.0 {
                c.args(["-ss", &format!("{:.3}", o.start)]);
            }
            c.arg("-i").arg(path);
        };
        // With sound the manager restarts the video at the end, which keeps picture and
        // sound together; silent loops run seamlessly inside ffmpeg.
        let with_sound = info.has_audio && !o.muted;
        let mut sound = None;
        if with_sound && let Some(player) = engine.player() {
            let mut c = command(ffmpeg);
            input(&mut c, false);
            c.args(["-vn", "-f", "s16le", "-ac", "2", "-ar", "48000", "-"]);
            if let Ok(mut child) = c.stdout(Stdio::piped()).spawn()
                && let Some(out) = child.stdout.take()
            {
                shared.adopt(child);
                let (tx, rx) = sync_channel::<Vec<i16>>(48);
                std::thread::spawn(move || read_pcm(out, &tx));
                shared.sound_active.store(true, SeqCst);
                if o.paused {
                    player.pause();
                }
                player.append(PcmSource {
                    rx,
                    chunk: Vec::new().into_iter(),
                    shared: shared.clone(),
                });
                sound = Some(player);
            }
        }
        let mut c = command(ffmpeg);
        input(&mut c, o.looped && !with_sound);
        c.args(["-an", "-vf"])
            .arg(format!("fps={FPS},{}", scale_filter(o.max_height)))
            .args(["-pix_fmt", "rgba", "-c:v", "pam", "-f", "image2pipe", "-"]);
        match c.stdout(Stdio::piped()).spawn() {
            Ok(mut child) => {
                if let Some(out) = child.stdout.take() {
                    shared.adopt(child);
                    let (sh, ctx) = (shared.clone(), ctx.clone());
                    std::thread::spawn(move || play_frames(out, &sh, &ctx));
                }
            }
            Err(e) => {
                *shared.error.lock().unwrap() = Some(format!("ffmpeg startet nicht: {e}"));
                shared.ended.store(true, SeqCst);
            }
        }
        VideoPlayer {
            shared,
            sound,
            start: o.start,
            info,
        }
    }

    pub fn position(&self) -> f64 {
        self.start + self.shared.position()
    }
    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(SeqCst)
    }
    pub fn ended(&self) -> bool {
        self.shared.ended.load(SeqCst)
    }
    fn set_paused(&self, paused: bool) {
        self.shared.set_paused(paused);
        if let Some(s) = &self.sound {
            if paused { s.pause() } else { s.play() }
        }
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.shared.stop.store(true, SeqCst);
        if let Some(s) = &self.sound {
            s.stop();
        }
        let children = std::mem::take(&mut *self.shared.children.lock().unwrap());
        for mut c in children {
            let _ = c.kill();
            std::thread::spawn(move || c.wait());
        }
    }
}

fn read_pcm(mut out: impl Read, tx: &SyncSender<Vec<i16>>) {
    let mut buf = [0u8; 8192];
    let mut filled = 0;
    loop {
        match out.read(&mut buf[filled..]) {
            Ok(0) | Err(_) => return,
            Ok(n) => filled += n,
        }
        let even = filled & !3; // whole stereo samples
        if even == 0 {
            continue;
        }
        let chunk = buf[..even]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        buf.copy_within(even..filled, 0);
        filled -= even;
        if tx.send(chunk).is_err() {
            return;
        }
    }
}

fn play_frames(out: impl Read, sh: &Shared, ctx: &Context) {
    let mut r = BufReader::with_capacity(1 << 20, out);
    let mut n = 0u64;
    let nap = Duration::from_millis(4);
    while let Some(img) = read_pam(&mut r) {
        let due = n as f64 / FPS;
        n += 1;
        if n == 1 {
            // The clock starts with the first picture, not with the start of ffmpeg.
            let mut c = sh.clock.lock().unwrap();
            if !sh.paused.load(SeqCst) {
                c.since = Some(Instant::now());
            }
        } else {
            while sh.position() < due {
                if sh.stop.load(SeqCst) {
                    return;
                }
                std::thread::sleep(nap);
            }
            if sh.position() - due > 0.15 {
                continue; // too late: drop the picture and catch up
            }
        }
        if sh.stop.load(SeqCst) {
            return;
        }
        *sh.frame.lock().unwrap() = Some(img);
        ctx.request_repaint();
    }
    if n == 0 {
        *sh.error.lock().unwrap() = Some("Video lässt sich nicht lesen".into());
    }
    let end = n as f64 / FPS;
    while n > 0 && !sh.stop.load(SeqCst) && sh.position() < end {
        std::thread::sleep(nap);
    }
    sh.ended.store(true, SeqCst);
    ctx.request_repaint();
}

/// The sound card, opened when first needed.
#[derive(Default)]
struct SoundEngine {
    sink: Option<rodio::MixerDeviceSink>,
    error: Option<String>,
}

impl SoundEngine {
    fn player(&mut self) -> Option<rodio::Player> {
        if self.sink.is_none() {
            match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut s) => {
                    s.log_on_drop(false);
                    self.sink = Some(s);
                    self.error = None;
                }
                Err(e) => self.error = Some(format!("Keine Tonausgabe: {e}")),
            }
        }
        self.sink
            .as_ref()
            .map(|s| rodio::Player::connect_new(s.mixer()))
    }
}

pub struct Music {
    pub title: String,
    player: rodio::Player,
    pub duration: Option<Duration>,
    fade_start: Option<Instant>,
}

impl Music {
    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }
    pub fn set_paused(&self, paused: bool) {
        if paused {
            self.player.pause();
        } else {
            self.player.play();
        }
    }
    pub fn position(&self) -> Duration {
        self.player.get_pos()
    }
    pub fn seek(&self, secs: f64) {
        let _ = self.player.try_seek(Duration::from_secs_f64(secs));
    }
}

/// What the live slide wants to play.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveVideo {
    /// Schedule position, so the same file twice in a row starts again.
    pub key: (usize, usize),
    pub path: PathBuf,
    pub looped: bool,
    pub muted: bool,
}

enum Poster {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct Media {
    ffmpeg: Option<PathBuf>,
    engine: SoundEngine,
    live: Option<(LiveVideo, VideoPlayer)>,
    loops: HashMap<PathBuf, VideoPlayer>,
    /// Newest picture per playing video.
    pub textures: HashMap<PathBuf, TextureHandle>,
    posters: HashMap<PathBuf, Poster>,
    poster_tx: std::sync::mpsc::Sender<(PathBuf, Option<ColorImage>)>,
    poster_rx: Receiver<(PathBuf, Option<ColorImage>)>,
    pub music: Option<Music>,
    fading: Vec<Music>,
    /// 0..1, for videos and music.
    pub volume: f32,
    pub error: Option<String>,
}

impl Default for Media {
    fn default() -> Self {
        let (poster_tx, poster_rx) = channel();
        Media {
            ffmpeg: find_ffmpeg(),
            engine: SoundEngine::default(),
            live: None,
            loops: HashMap::new(),
            textures: HashMap::new(),
            posters: HashMap::new(),
            poster_tx,
            poster_rx,
            music: None,
            fading: Vec::new(),
            volume: 1.0,
            error: None,
        }
    }
}

impl Media {
    pub fn has_ffmpeg(&self) -> bool {
        self.ffmpeg.is_some()
    }

    pub fn live(&self) -> Option<&VideoPlayer> {
        self.live.as_ref().map(|(_, p)| p)
    }

    pub fn sound_error(&self) -> Option<&str> {
        self.engine.error.as_deref()
    }

    fn start_live(&mut self, ctx: &Context, want: LiveVideo, start: f64, paused: bool) {
        self.live = None;
        let Some(ff) = self.ffmpeg.clone() else {
            self.error = Some(FFMPEG_HINT.into());
            return;
        };
        self.error = None;
        let info = probe(&ff, &want.path);
        let player = VideoPlayer::new(
            ctx,
            &ff,
            &want.path,
            info,
            VideoOptions {
                looped: want.looped,
                muted: want.muted,
                start,
                max_height: 1080,
                paused,
            },
            &mut self.engine,
        );
        self.live = Some((want, player));
    }

    /// Start, stop and update everything. Returns true once when the live video has ended.
    pub fn update(
        &mut self,
        ctx: &Context,
        live: Option<LiveVideo>,
        backgrounds: &HashSet<PathBuf>,
        keep_last_picture: bool,
    ) -> bool {
        // Live video
        let mut ended = false;
        if self.live.as_ref().map(|(w, _)| w) != live.as_ref() {
            match live {
                Some(w) => self.start_live(ctx, w, 0.0, false),
                None => self.live = None,
            }
        }
        if let Some((want, p)) = &self.live
            && p.ended()
        {
            if let Some(e) = p.shared.error.lock().unwrap().take() {
                self.error = Some(e);
            } else if want.looped {
                let w = want.clone();
                self.start_live(ctx, w, 0.0, false);
            } else {
                ended = true;
            }
        }

        // Moving backgrounds: silent loops
        self.loops.retain(|p, _| backgrounds.contains(p));
        if let Some(ff) = self.ffmpeg.clone() {
            for path in backgrounds {
                if !self.loops.contains_key(path) && path.is_file() {
                    let o = VideoOptions {
                        looped: true,
                        muted: true,
                        start: 0.0,
                        max_height: 1080,
                        paused: false,
                    };
                    let p =
                        VideoPlayer::new(ctx, &ff, path, MediaInfo::default(), o, &mut self.engine);
                    self.loops.insert(path.clone(), p);
                }
            }
        }

        // New pictures
        let players = self
            .live
            .iter()
            .map(|(w, p)| (&w.path, p))
            .chain(self.loops.iter());
        let mut playing: HashSet<PathBuf> = HashSet::new();
        for (path, p) in players {
            playing.insert(path.clone());
            let frame = p.shared.frame.lock().unwrap().take();
            if let Some(img) = frame {
                match self.textures.get_mut(path) {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => {
                        let t = ctx.load_texture("video", img, TextureOptions::LINEAR);
                        self.textures.insert(path.clone(), t);
                    }
                }
            }
        }
        if !keep_last_picture {
            self.textures.retain(|p, _| playing.contains(p));
        }
        while let Ok((path, img)) = self.poster_rx.try_recv() {
            let p = match img {
                Some(i) => Poster::Ready(ctx.load_texture("poster", i, TextureOptions::LINEAR)),
                None => Poster::Failed,
            };
            self.posters.insert(path, p);
        }

        // Volume and fades
        if let Some((_, p)) = &self.live
            && let Some(s) = &p.sound
        {
            s.set_volume(self.volume);
        }
        if let Some(m) = &self.music {
            m.player.set_volume(self.volume);
            if m.player.empty() {
                self.music = None;
            } else if !m.is_paused() {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        let volume = self.volume;
        self.fading.retain(|m| {
            let t = m
                .fade_start
                .map_or(1.0, |f| f.elapsed().as_secs_f32() / FADE.as_secs_f32());
            m.player.set_volume(volume * (1.0 - t).max(0.0));
            t < 1.0
        });
        if !self.fading.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        ended
    }

    pub fn control_video(&mut self, ctx: &Context, control: Control) {
        let Some((want, p)) = &self.live else { return };
        let (want, paused) = (want.clone(), p.is_paused());
        match control {
            // After the end: from the beginning.
            Control::Play if p.ended() => self.start_live(ctx, want, 0.0, false),
            Control::Play if paused => p.set_paused(false),
            Control::Pause if !paused && !p.ended() => p.set_paused(true),
            Control::Play | Control::Pause => {}
            Control::Stop => self.start_live(ctx, want, 0.0, true),
            Control::Seek(t) => self.start_live(ctx, want, f64::from(t), paused),
        }
    }

    pub fn play_music(&mut self, path: &Path, title: &str, looped: bool) {
        self.stop_music();
        let result = (|| -> Result<Music, String> {
            use rodio::Source;
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let len = file.metadata().map_err(|e| e.to_string())?.len();
            let builder = rodio::Decoder::builder()
                .with_data(BufReader::new(file))
                .with_byte_len(len)
                .with_seekable(true);
            let player = self
                .engine
                .player()
                .ok_or_else(|| self.engine.error.clone().unwrap_or_default())?;
            let duration;
            if looped {
                let d = builder.build_looped().map_err(|e| e.to_string())?;
                duration = None;
                player.append(d);
            } else {
                let d = builder.build().map_err(|e| e.to_string())?;
                duration = d.total_duration();
                player.append(d);
            }
            Ok(Music {
                title: title.to_string(),
                player,
                duration,
                fade_start: None,
            })
        })();
        match result {
            Ok(m) => {
                self.error = None;
                self.music = Some(m);
            }
            Err(e) => self.error = Some(format!("„{title}“ lässt sich nicht abspielen: {e}")),
        }
    }

    /// Fade the music out.
    pub fn stop_music(&mut self) {
        if let Some(mut m) = self.music.take()
            && !m.is_paused()
        {
            m.fade_start = Some(Instant::now());
            self.fading.push(m);
        }
    }

    /// Current picture of a playing video, otherwise its preview picture.
    pub fn picture(&mut self, ctx: &Context, path: &Path) -> Option<TextureHandle> {
        if let Some(t) = self.textures.get(path) {
            return Some(t.clone());
        }
        match self.posters.get(path) {
            Some(Poster::Ready(t)) => return Some(t.clone()),
            Some(_) => return None,
            None => {}
        }
        let ff = self.ffmpeg.clone()?;
        self.posters.insert(path.to_path_buf(), Poster::Loading);
        let (tx, path, ctx) = (self.poster_tx.clone(), path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let grab = |at: &str| {
                let out = command(&ff)
                    .args(["-v", "error", "-nostdin", "-ss", at, "-i"])
                    .arg(&path)
                    .args(["-an", "-frames:v", "1", "-vf"])
                    .arg(scale_filter(540))
                    .args(["-pix_fmt", "rgba", "-c:v", "pam", "-f", "image2pipe", "-"])
                    .output()
                    .ok()?;
                read_pam(&mut out.stdout.as_slice())
            };
            // Many videos start black: take a picture after one second if there is one.
            let img = grab("1").or_else(|| grab("0"));
            let _ = tx.send((path, img));
            ctx.request_repaint();
        });
        None
    }

    pub fn poster_failed(&self, path: &Path) -> bool {
        self.ffmpeg.is_none() || matches!(self.posters.get(path), Some(Poster::Failed))
    }
}

/// "3:07" for the player display.
pub fn format_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ffmpeg_summary() {
        let i = parse_info(
            "Input #0, mov, from 'a.mp4':\n  Duration: 00:01:02.50, start: 0.000000, bitrate: 1 kb/s\n  Stream #0:0[0x1](und): Video: h264\n  Stream #0:1[0x2](und): Audio: aac\n",
        );
        assert_eq!(i.duration, Some(62.5));
        assert!(i.has_audio && i.has_video);
        assert_eq!(parse_info("Duration: N/A, x").duration, None);
    }

    #[test]
    fn reads_pam_pictures() {
        let mut data =
            b"P7\nWIDTH 2\nHEIGHT 1\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n".to_vec();
        data.extend([1, 2, 3, 255, 4, 5, 6, 255]);
        let twice = [data.clone(), data].concat();
        let mut r = twice.as_slice();
        for _ in 0..2 {
            let img = read_pam(&mut r).unwrap();
            assert_eq!(img.resolution(), [2, 1]);
            assert_eq!(img[(1, 0)], egui::Color32::from_rgb(4, 5, 6));
        }
        assert!(read_pam(&mut r).is_none());
    }

    /// Plays a generated clip with the real ffmpeg (skipped where it is missing).
    #[test]
    fn plays_and_ends_on_time() {
        let Some(ff) = find_ffmpeg() else { return };
        let file = std::env::temp_dir().join(format!("ss-media-{}.mp4", std::process::id()));
        let ok = command(&ff)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc=d=1:s=320x180:r=25",
            ])
            .args(["-pix_fmt", "yuv420p"])
            .arg(&file)
            .status()
            .unwrap();
        assert!(ok.success());
        let info = probe(&ff, &file);
        assert!(info.has_video && !info.has_audio);
        let o = VideoOptions {
            looped: false,
            muted: true,
            start: 0.0,
            max_height: 90,
            paused: false,
        };
        let ctx = Context::default();
        let p = VideoPlayer::new(&ctx, &ff, &file, info, o, &mut SoundEngine::default());
        let t = Instant::now();
        while !p.ended() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(p.ended() && t.elapsed().as_secs_f64() >= 0.95);
        let img = p.shared.frame.lock().unwrap().take().unwrap();
        assert_eq!(img.resolution(), [160, 90]);

        // Stopped: the first picture is there, but the video waits until it is played.
        let mut m = Media::default();
        let want = LiveVideo {
            key: (0, 0),
            path: file.clone(),
            looped: false,
            muted: true,
        };
        m.start_live(&ctx, want, 0.0, false);
        m.control_video(&ctx, Control::Stop);
        std::thread::sleep(Duration::from_millis(1500));
        let p = m.live().unwrap();
        assert!(p.is_paused() && !p.ended() && p.position() == 0.0);
        assert!(p.shared.frame.lock().unwrap().is_some());
        m.control_video(&ctx, Control::Play);
        let t = Instant::now();
        while !m.live().unwrap().ended() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(m.live().unwrap().ended());
        m.control_video(&ctx, Control::Play);
        let p = m.live().unwrap();
        assert!(!p.ended() && !p.is_paused());
        let _ = std::fs::remove_file(file);
    }
}
