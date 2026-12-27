// SPDX-License-Identifier: GPL-3.0-or-later
//! Import of songs in the open formats ChordPro (`.cho`, `.chordpro`, …) and
//! OpenLyrics (`.xml`).

use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::song::{SngEncoding, Song, SongPart, SongSlide};
use crate::songselect::{MAX_LINES_PER_SLIDE, map_label, split_balanced};
use crate::{CoreError, Result, sng};

pub const CHORDPRO_EXTENSIONS: &[&str] = &["cho", "chordpro", "chopro", "crd", "pro"];

pub fn load_chordpro(path: &Path) -> Result<Song> {
    let bytes = std::fs::read(path).map_err(|e| CoreError::io(path, e))?;
    let mut song = parse_chordpro(&sng::decode(&bytes).0);
    if song.parts.is_empty() {
        return Err(CoreError::format(
            path.display().to_string(),
            "kein Liedtext gefunden",
        ));
    }
    if song.header("Title").is_none_or(|t| t.trim().is_empty())
        && let Some(stem) = path.file_stem()
    {
        song.set_header("Title", &stem.to_string_lossy());
    }
    Ok(song)
}

pub fn load_openlyrics(path: &Path) -> Result<Song> {
    let text = std::fs::read_to_string(path).map_err(|e| CoreError::io(path, e))?;
    parse_openlyrics(&text)
        .ok_or_else(|| CoreError::format(path.display().to_string(), "keine OpenLyrics-Lieddatei"))
}

fn new_song() -> Song {
    let mut song = Song {
        encoding: SngEncoding::Utf8Bom,
        ..Default::default()
    };
    song.set_header("LangCount", "1");
    song.set_header("Title", "");
    song
}

fn part(label: &str, lines: Vec<String>) -> SongPart {
    SongPart {
        label: map_label(label),
        slides: split_balanced(lines, MAX_LINES_PER_SLIDE)
            .into_iter()
            .map(|lines| SongSlide {
                lines,
                ..Default::default()
            })
            .collect(),
    }
}

pub fn parse_chordpro(text: &str) -> Song {
    let mut song = new_song();
    let mut label = String::new();
    let mut lines: Vec<String> = Vec::new();
    let mut verses = 0;
    let mut skip = false;

    // Unnamed verses are numbered after the verses seen so far.
    fn flush(song: &mut Song, label: &mut String, lines: &mut Vec<String>, verses: &mut usize) {
        if !lines.is_empty() {
            if label.is_empty() {
                *verses += 1;
                *label = format!("Vers {verses}");
            }
            let p = part(label, std::mem::take(lines));
            if let Some(n) = p.label.strip_prefix("Vers ").and_then(|n| n.parse().ok()) {
                *verses = (*verses).max(n);
            }
            song.parts.push(p);
        }
        label.clear();
    }

    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some(d) = line.strip_prefix('{').and_then(|l| l.strip_suffix('}')) {
            let (key, value) = d.split_once(':').unwrap_or((d, ""));
            let (key, value) = (key.trim().to_lowercase(), value.trim());
            match key.as_str() {
                "title" | "t" => song.set_header("Title", value),
                "artist" | "composer" | "lyricist" | "subtitle" | "st" => {
                    let all = match song.author() {
                        Some(a) if a.split(", ").any(|x| x == value) => a.to_string(),
                        Some(a) => format!("{a}, {value}"),
                        None => value.to_string(),
                    };
                    song.set_optional_header("Author", &all);
                }
                "copyright" => {
                    song.set_optional_header("(c)", value.trim_start_matches(['©', ' ']))
                }
                "ccli" | "ccli_song_number" => song.set_optional_header("CCLI", value),
                "key" => song.set_optional_header("Key", value),
                "comment" | "c" | "comment_italic" | "ci" if sng::is_part_label(value) => {
                    flush(&mut song, &mut label, &mut lines, &mut verses);
                    label = value.to_string();
                }
                "start_of_tab" | "sot" | "start_of_grid" | "sog" => skip = true,
                "end_of_tab" | "eot" | "end_of_grid" | "eog" => skip = false,
                k if k.starts_with("start_of_") || ["soc", "sov", "sob"].contains(&k) => {
                    flush(&mut song, &mut label, &mut lines, &mut verses);
                    label = if !value.is_empty() {
                        value.to_string()
                    } else {
                        match k {
                            "soc" | "start_of_chorus" => "Refrain".into(),
                            "sob" | "start_of_bridge" => "Bridge".into(),
                            _ => String::new(),
                        }
                    };
                }
                k if k.starts_with("end_of_") || ["eoc", "eov", "eob"].contains(&k) => {
                    flush(&mut song, &mut label, &mut lines, &mut verses);
                }
                _ => {}
            }
            continue;
        }
        if skip {
            continue;
        }
        if line.is_empty() {
            flush(&mut song, &mut label, &mut lines, &mut verses);
        } else if lines.is_empty() && sng::is_part_label(line.trim_end_matches(':')) {
            label = line.trim_end_matches(':').to_string();
        } else {
            lines.push(line.to_string());
        }
    }
    flush(&mut song, &mut label, &mut lines, &mut verses);
    song
}

/// `v1` → "Vers 1", `c` → "Refrain", `b2` → "Bridge 2" (OpenLyrics verse names).
fn openlyrics_label(name: &str) -> String {
    let split = name
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(name.len());
    let (kind, rest) = name.split_at(split);
    let word = match kind {
        "v" => "Vers",
        "c" => "Refrain",
        "p" => "Pre-Refrain",
        "b" => "Bridge",
        "e" => "Ending",
        "i" => "Intro",
        "o" => "Outro",
        _ => "Teil",
    };
    format!("{word} {rest}").trim().to_string()
}

pub fn parse_openlyrics(xml: &str) -> Option<Song> {
    let mut reader = Reader::from_str(xml);
    let mut song = new_song();
    let mut path: Vec<String> = Vec::new();
    let mut is_song = false;
    let mut titles: Vec<String> = Vec::new();
    let mut authors: Vec<String> = Vec::new();
    let mut order = String::new();
    let mut label = String::new();
    // Lines of the current verse; each <lines> element starts a new slide.
    let mut slides: Vec<Vec<String>> = Vec::new();
    let mut text = String::new();
    let mut seen: Vec<String> = Vec::new();
    // Text of the current title or author.
    let mut value = String::new();

    let attr = |e: &quick_xml::events::BytesStart, name: &str| -> Option<String> {
        e.attributes()
            .flatten()
            .find_map(|a| (a.key.local_name().as_ref() == name).then(|| a.value.to_string()))
    };
    let end_line = |text: &mut String, slides: &mut Vec<Vec<String>>| {
        let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
        text.clear();
        if !t.is_empty()
            && let Some(s) = slides.last_mut()
        {
            s.push(t);
        }
    };

    loop {
        let event = reader.read_event().ok()?;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let name = e.local_name().as_ref().to_string();
                match name.as_str() {
                    "song" => is_song = true,
                    "verse" => {
                        label = attr(e, "name").unwrap_or_default();
                        slides.clear();
                    }
                    "lines" => slides.push(Vec::new()),
                    "br" => end_line(&mut text, &mut slides),
                    "chord" => {
                        let chord = attr(e, "name").or_else(|| {
                            // OpenLyrics 0.9: root, structure, bass
                            let root = attr(e, "root")?;
                            let bass = attr(e, "bass").map(|b| format!("/{b}"));
                            let kind = match attr(e, "structure").as_deref() {
                                Some("min") => "m",
                                Some("min7") => "m7",
                                Some("maj7") => "maj7",
                                Some("dom7") => "7",
                                _ => "",
                            };
                            Some(format!("{root}{kind}{}", bass.unwrap_or_default()))
                        });
                        if let Some(c) = chord.filter(|c| crate::chords::is_chord(c)) {
                            text.push_str(&format!("[{c}]"));
                        }
                    }
                    _ => {}
                }
                if !empty {
                    path.push(name);
                }
            }
            Event::End(_) => {
                match path.pop().as_deref() {
                    Some("title") => titles.push(std::mem::take(&mut value).trim().to_string()),
                    Some("author") => authors.push(std::mem::take(&mut value).trim().to_string()),
                    Some("lines") => end_line(&mut text, &mut slides),
                    // The same verse in another language has the same name: keep the first.
                    Some("verse") if !seen.contains(&label) => {
                        seen.push(label.clone());
                        let found: Vec<SongSlide> = slides
                            .drain(..)
                            .flat_map(|l| split_balanced(l, MAX_LINES_PER_SLIDE))
                            .map(|lines| SongSlide {
                                lines,
                                ..Default::default()
                            })
                            .collect();
                        if !found.is_empty() {
                            song.parts.push(SongPart {
                                label: openlyrics_label(&label),
                                slides: found,
                            });
                        }
                    }
                    _ => {}
                }
                if path.last().is_none_or(|p| p != "lines" && p != "chord") {
                    text.clear();
                }
            }
            Event::Text(t) => {
                let s = t.to_string();
                add_text(&s, &path, &mut value, &mut order, &mut text, &mut song);
            }
            Event::GeneralRef(r) => {
                let s = match &*r {
                    "amp" => "&".to_string(),
                    "lt" => "<".to_string(),
                    "gt" => ">".to_string(),
                    "quot" => "\"".to_string(),
                    "apos" => "'".to_string(),
                    _ => r
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .map(String::from)
                        .unwrap_or_default(),
                };
                if path.iter().any(|p| p == "lines") {
                    text.push_str(&s);
                } else if path.last().is_some_and(|p| p == "title" || p == "author") {
                    value.push_str(&s);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !is_song || song.parts.is_empty() {
        return None;
    }
    song.set_header("Title", titles.first().map_or("Unbenannt", String::as_str));
    song.set_optional_header("Author", &authors.join(", "));
    let order: Vec<String> = order.split_whitespace().map(openlyrics_label).collect();
    song.set_optional_header("VerseOrder", &order.join(","));
    Some(song)
}

fn add_text(
    s: &str,
    path: &[String],
    name: &mut String,
    order: &mut String,
    text: &mut String,
    song: &mut Song,
) {
    let value = s.trim();
    match path.last().map(String::as_str) {
        _ if path.iter().any(|p| p == "lines") => {
            if !path.iter().any(|p| p == "comment") {
                text.push_str(s);
            }
        }
        Some("title" | "author") => name.push_str(s),
        _ if value.is_empty() => {}
        Some("copyright") => song.set_optional_header("(c)", value.trim_start_matches(['©', ' '])),
        Some("ccliNo") => song.set_optional_header("CCLI", value),
        Some("key") => song.set_optional_header("Key", value),
        Some("verseOrder") => order.push_str(value),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chordpro() {
        let song = parse_chordpro(
            "{title: Testlied}\n{artist: A. Autor}\n{copyright: © 2026 Verlag}\n{key: G}\n\n{comment: Verse 1}\n[G]Eine Zeile [D/F#]hier\nzweite Zeile\n\n{soc}\n[C]Kehrvers\n{eoc}\n\nnoch ein Vers\n{sot}\ne|--0--|\n{eot}\n",
        );
        assert_eq!(song.title(), "Testlied");
        assert_eq!(song.copyright(), Some("2026 Verlag"));
        let labels: Vec<_> = song.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["Vers 1", "Refrain", "Vers 2"]);
        assert_eq!(song.parts[0].slides[0].lines[0], "[G]Eine Zeile [D/F#]hier");
        assert_eq!(song.parts[2].slides[0].lines, ["noch ein Vers"]);
    }

    #[test]
    fn openlyrics() {
        let xml = r#"<?xml version="1.0"?><song xmlns="http://openlyrics.info/namespace/2009/song" version="0.8">
<properties><titles><title>Testlied &amp; mehr</title></titles><authors><author>A. Autor</author></authors>
<ccliNo>4711</ccliNo><verseOrder>v1 c v1</verseOrder></properties>
<lyrics><verse name="v1"><lines><chord name="G"/>Eine Zeile<br/>zweite <chord name="D"/>Zeile</lines></verse>
<verse name="c"><lines>Kehrvers</lines></verse></lyrics></song>"#;
        let song = parse_openlyrics(xml).unwrap();
        assert_eq!(song.title(), "Testlied & mehr");
        assert_eq!(song.ccli(), Some("4711"));
        assert_eq!(song.header("VerseOrder"), Some("Vers 1,Refrain,Vers 1"));
        assert_eq!(
            song.parts[0].slides[0].lines,
            ["[G]Eine Zeile", "zweite [D]Zeile"]
        );
        assert_eq!(song.parts[1].label, "Refrain");
        assert!(parse_openlyrics("<html></html>").is_none());
    }
}
