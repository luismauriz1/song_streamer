// SPDX-License-Identifier: GPL-3.0-or-later
//! Remote control via OSC (UDP) and MIDI.
//!
//! OSC addresses (optionally prefixed with `/songstreamer`):
//! `/next`, `/prev`, `/next_item`, `/prev_item`, `/slide <n>`, `/item <n>`,
//! `/black`, `/textoff`, `/logo`, `/normal`, `/clock`, `/chorus`,
//! `/playpause`, `/play`, `/pause`, `/stop`, `/musicstop`.
//!
//! MIDI: note 60 (C4) next slide, 59 previous slide, 62 next item, 57 previous
//! item, 64 black, 65 text off, 67 logo, 69 normal, 71 clock, 72 chorus,
//! 74 play/pause, 76 fade music out, 77 stop;
//! program change 0–99 jumps to slide 1–100.

use std::net::UdpSocket;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Next,
    Prev,
    NextItem,
    PrevItem,
    /// 1-based slide of the live item.
    Slide(usize),
    /// 1-based schedule item, goes live at its first slide.
    Item(usize),
    Black,
    TextOff,
    Logo,
    Normal,
    Clock,
    /// Pause or resume the live video (or the music).
    PlayPause,
    Play,
    Pause,
    /// Stop the live video (or the music) and go back to its start.
    Stop,
    /// Jump to a second of the live video (or the music).
    Seek(u32),
    /// Fade the music out.
    MusicStop,
    Chorus,
}

/// Map an OSC address and its first numeric argument to a command.
pub fn osc_command(address: &str, arg: Option<f32>) -> Option<Command> {
    let a = address.to_ascii_lowercase();
    let a = a.strip_prefix("/songstreamer").unwrap_or(&a);
    // Buttons on control surfaces send 1 on press and 0 on release.
    let pressed = arg.is_none_or(|v| v != 0.0);
    let n = arg.filter(|v| *v >= 1.0).map(|v| v.round() as usize);
    let cmd = match a {
        "/next" | "/next_slide" => Command::Next,
        "/prev" | "/previous" | "/prev_slide" => Command::Prev,
        "/next_item" | "/nextitem" => Command::NextItem,
        "/prev_item" | "/previtem" => Command::PrevItem,
        "/slide" => return n.map(Command::Slide),
        "/item" => return n.map(Command::Item),
        "/black" => Command::Black,
        "/textoff" | "/blank" | "/background" => Command::TextOff,
        "/logo" => Command::Logo,
        "/normal" | "/clear" => Command::Normal,
        "/clock" => Command::Clock,
        "/playpause" => Command::PlayPause,
        "/play" => Command::Play,
        "/pause" => Command::Pause,
        "/stop" => Command::Stop,
        "/musicstop" => Command::MusicStop,
        "/chorus" | "/refrain" => Command::Chorus,
        _ => return None,
    };
    pressed.then_some(cmd)
}

/// Map a raw MIDI message to a command.
pub fn midi_command(msg: &[u8]) -> Option<Command> {
    let status = *msg.first()? & 0xF0;
    match (status, msg.get(1).copied(), msg.get(2).copied()) {
        (0x90, Some(note), Some(vel)) if vel > 0 => Some(match note {
            60 => Command::Next,
            59 => Command::Prev,
            62 => Command::NextItem,
            57 => Command::PrevItem,
            64 => Command::Black,
            65 => Command::TextOff,
            67 => Command::Logo,
            69 => Command::Normal,
            71 => Command::Clock,
            74 => Command::PlayPause,
            76 => Command::MusicStop,
            77 => Command::Stop,
            72 => Command::Chorus,
            _ => return None,
        }),
        (0xC0, Some(program), _) => Some(Command::Slide(program as usize + 1)),
        _ => None,
    }
}

pub struct Remote {
    tx: Sender<Command>,
    rx: Receiver<Command>,
    osc: Option<(u16, Arc<AtomicBool>)>,
    osc_error: Option<String>,
    midi: Option<Vec<midir::MidiInputConnection<()>>>,
    midi_ports: Vec<String>,
    midi_error: Option<String>,
}

impl Default for Remote {
    fn default() -> Self {
        let (tx, rx) = channel();
        Remote {
            tx,
            rx,
            osc: None,
            osc_error: None,
            midi: None,
            midi_ports: Vec::new(),
            midi_error: None,
        }
    }
}

impl Remote {
    /// Start or stop listeners to match the settings.
    pub fn update(&mut self, ctx: &egui::Context, osc_port: Option<u16>, midi: bool) {
        match (osc_port, &self.osc) {
            (Some(port), Some((p, _))) if *p == port => {}
            (Some(port), _) => {
                self.stop_osc();
                if self
                    .osc_error
                    .as_ref()
                    .is_none_or(|e| !e.contains(&port.to_string()))
                {
                    match start_osc(port, self.tx.clone(), ctx.clone()) {
                        Ok(stop) => {
                            self.osc = Some((port, stop));
                            self.osc_error = None;
                        }
                        Err(e) => self.osc_error = Some(format!("OSC-Port {port}: {e}")),
                    }
                }
            }
            (None, _) => {
                self.stop_osc();
                self.osc_error = None;
            }
        }
        match (midi, self.midi.is_some() || self.midi_error.is_some()) {
            (true, false) => match start_midi(self.tx.clone(), ctx.clone()) {
                Ok((conns, names)) => {
                    self.midi = Some(conns);
                    self.midi_ports = names;
                }
                Err(e) => self.midi_error = Some(e),
            },
            (false, _) => {
                self.midi = None;
                self.midi_ports.clear();
                self.midi_error = None;
            }
            _ => {}
        }
    }

    fn stop_osc(&mut self) {
        if let Some((_, stop)) = self.osc.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn poll(&self) -> Vec<Command> {
        self.rx.try_iter().collect()
    }

    pub fn status(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some((port, _)) = &self.osc {
            parts.push(format!("OSC empfängt auf UDP-Port {port}"));
        }
        if let Some(e) = &self.osc_error {
            parts.push(e.clone());
        }
        if self.midi.is_some() {
            if self.midi_ports.is_empty() {
                parts.push("MIDI: kein Eingang gefunden".into());
            } else {
                parts.push(format!("MIDI: {}", self.midi_ports.join(", ")));
            }
        }
        if let Some(e) = &self.midi_error {
            parts.push(format!("MIDI: {e}"));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop_osc();
    }
}

fn start_osc(
    port: u16,
    tx: Sender<Command>,
    ctx: egui::Context,
) -> Result<Arc<AtomicBool>, String> {
    let socket = UdpSocket::bind(("0.0.0.0", port)).map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::Builder::new()
        .name("osc".into())
        .spawn(move || {
            let mut buf = [0u8; rosc::decoder::MTU];
            while !flag.load(Ordering::Relaxed) {
                let Ok((n, _)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                if let Ok((_, packet)) = rosc::decoder::decode_udp(&buf[..n]) {
                    let mut cmds = Vec::new();
                    collect_osc(&packet, &mut cmds);
                    for c in cmds {
                        let _ = tx.send(c);
                    }
                    ctx.request_repaint();
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(stop)
}

fn collect_osc(packet: &rosc::OscPacket, out: &mut Vec<Command>) {
    match packet {
        rosc::OscPacket::Message(m) => {
            let arg = m.args.first().and_then(|a| match a {
                rosc::OscType::Int(i) => Some(*i as f32),
                rosc::OscType::Float(f) => Some(*f),
                rosc::OscType::Double(d) => Some(*d as f32),
                rosc::OscType::Long(l) => Some(*l as f32),
                rosc::OscType::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
                rosc::OscType::String(s) => s.trim().parse().ok(),
                _ => None,
            });
            if let Some(c) = osc_command(&m.addr, arg) {
                out.push(c);
            }
        }
        rosc::OscPacket::Bundle(b) => {
            for p in &b.content {
                collect_osc(p, out);
            }
        }
    }
}

type MidiConnections = (Vec<midir::MidiInputConnection<()>>, Vec<String>);

fn start_midi(tx: Sender<Command>, ctx: egui::Context) -> Result<MidiConnections, String> {
    let probe = midir::MidiInput::new("SongStreamer").map_err(|e| e.to_string())?;
    let ports = probe.ports();
    let mut conns = Vec::new();
    let mut names = Vec::new();
    for port in ports {
        let mut input = midir::MidiInput::new("SongStreamer").map_err(|e| e.to_string())?;
        input.ignore(midir::Ignore::All);
        let name = input.port_name(&port).unwrap_or_else(|_| "MIDI".into());
        let tx = tx.clone();
        let ctx = ctx.clone();
        if let Ok(conn) = input.connect(
            &port,
            "songstreamer-in",
            move |_, msg, _| {
                if let Some(c) = midi_command(msg) {
                    let _ = tx.send(c);
                    ctx.request_repaint();
                }
            },
            (),
        ) {
            conns.push(conn);
            names.push(name);
        }
    }
    Ok((conns, names))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_addresses() {
        assert_eq!(osc_command("/next", None), Some(Command::Next));
        assert_eq!(
            osc_command("/songstreamer/prev", Some(1.0)),
            Some(Command::Prev)
        );
        assert_eq!(osc_command("/next", Some(0.0)), None, "button release");
        assert_eq!(osc_command("/slide", Some(3.0)), Some(Command::Slide(3)));
        assert_eq!(osc_command("/slide", None), None);
        assert_eq!(osc_command("/unknown", None), None);
    }

    #[test]
    fn midi_messages() {
        assert_eq!(midi_command(&[0x90, 60, 100]), Some(Command::Next));
        assert_eq!(midi_command(&[0x91, 59, 1]), Some(Command::Prev));
        assert_eq!(
            midi_command(&[0x90, 60, 0]),
            None,
            "note-on with velocity 0 = off"
        );
        assert_eq!(midi_command(&[0xC0, 4]), Some(Command::Slide(5)));
    }
}
