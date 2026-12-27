// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading and writing SongBeamer-compatible `.sng` files.
//!
//! Layout: `#Key=Value` header lines, then blocks separated by `---` (new part)
//! and `--` (new slide within the same part). The first line of a block is the
//! part name if it looks like one ("Strophe 1", "Refrain", "Chorus 2", …).

use std::path::Path;

use crate::song::{SngEncoding, Song, SongPart, SongSlide};
use crate::{CoreError, Result};

/// Part names recognised at the start of a block (lowercase).
const PART_NAMES: &[&str] = &[
    "verse",
    "vers",
    "strophe",
    "refrain",
    "chorus",
    "pre-chorus",
    "prechorus",
    "pre-refrain",
    "bridge",
    "brücke",
    "intro",
    "outro",
    "coda",
    "ending",
    "schluss",
    "misc",
    "part",
    "teil",
    "interlude",
    "zwischenspiel",
    "instrumental",
    "solo",
    "tag",
    "unknown",
    "unbekannt",
    "unbenannt",
    "pre-bridge",
    "post-refrain",
    "post-chorus",
    "vamp",
    "rap",
];

/// Is `line` a part label such as "Strophe 2", "Chorus", "Refrain b", "Verse 1a"?
pub fn is_part_label(line: &str) -> bool {
    let l = line.trim().to_lowercase();
    if l.is_empty() || l.len() > 30 {
        return false;
    }
    PART_NAMES.iter().any(|name| {
        let Some(rest) = l.strip_prefix(name) else {
            return false;
        };
        let rest = rest.trim_start();
        rest.len() <= 4 && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
    })
}

/// Decode raw bytes, detecting UTF-8 (with/without BOM) or Windows-1252.
pub fn decode(bytes: &[u8]) -> (String, SngEncoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (
            String::from_utf8_lossy(rest).into_owned(),
            SngEncoding::Utf8Bom,
        );
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), SngEncoding::Utf8),
        Err(_) => {
            let (s, _, _) = encoding_rs::WINDOWS_1252.decode(bytes);
            (s.into_owned(), SngEncoding::Windows1252)
        }
    }
}

fn encode(text: &str, encoding: SngEncoding) -> Vec<u8> {
    match encoding {
        SngEncoding::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(text.as_bytes());
            v
        }
        SngEncoding::Utf8 => text.as_bytes().to_vec(),
        SngEncoding::Windows1252 => {
            let (bytes, _, had_errors) = encoding_rs::WINDOWS_1252.encode(text);
            if had_errors {
                // Characters not representable in 1252 → fall back to UTF-8 with BOM.
                encode(text, SngEncoding::Utf8Bom)
            } else {
                bytes.into_owned()
            }
        }
    }
}

pub fn parse(bytes: &[u8]) -> Song {
    let (text, encoding) = decode(bytes);
    let mut song = parse_str(&text);
    song.encoding = encoding;
    song
}

pub fn parse_str(text: &str) -> Song {
    let mut song = Song::default();
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();

    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim() == "---" {
            break;
        }
        if let Some(h) = line.strip_prefix('#') {
            if let Some((k, v)) = h.split_once('=') {
                song.headers.push((k.trim().to_string(), v.to_string()));
            }
            i += 1;
        } else if line.trim().is_empty() {
            i += 1;
        } else {
            break; // body without leading separator
        }
    }

    let body = lines[i..].join("\n");
    song.parts = parse_body(&body);
    crate::chords::import_header(&mut song, |b| decode(b).0);
    song
}

/// `--` or SongBeamer's variants with a suffix such as `--A` (but not `---`).
fn is_slide_separator(line: &str) -> bool {
    let t = line.trim();
    t.len() <= 6
        && t.starts_with("--")
        && t != "---"
        && t[2..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// Parse the body (everything from the first `---`).
pub fn parse_body(body: &str) -> Vec<SongPart> {
    let mut parts: Vec<SongPart> = Vec::new();
    let mut blocks: Vec<Vec<&str>> = vec![Vec::new()];
    for line in body.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim() == "---" {
            blocks.push(Vec::new());
        } else {
            blocks.last_mut().unwrap().push(line);
        }
    }

    for block in blocks {
        let mut lines: &[&str] = &block;
        while lines.first().is_some_and(|l| l.trim().is_empty()) {
            lines = &lines[1..];
        }
        if lines.is_empty() {
            continue;
        }
        let mut part = SongPart::default();
        if is_part_label(lines[0]) {
            part.label = lines[0].trim().to_string();
            lines = &lines[1..];
        }

        // Split at slide separators, remembering each separator line.
        let mut chunks: Vec<(Option<&str>, Vec<&str>)> = vec![(None, Vec::new())];
        for line in lines {
            if is_slide_separator(line) {
                chunks.push((Some(line.trim()), Vec::new()));
            } else {
                chunks.last_mut().unwrap().1.push(line);
            }
        }

        for (sep, chunk) in chunks {
            let mut v: Vec<String> = chunk.iter().map(|s| s.to_string()).collect();
            while v.last().is_some_and(|l| l.trim().is_empty()) {
                v.pop();
            }
            while v.first().is_some_and(|l| l.trim().is_empty()) {
                v.remove(0);
            }
            let mut repeated_label = None;
            if v.first().is_some_and(|l| is_part_label(l)) {
                let label = v.remove(0);
                if label.trim().eq_ignore_ascii_case(&part.label) {
                    repeated_label = Some(label);
                } else {
                    // A different part starts inside the block.
                    let finished = std::mem::replace(
                        &mut part,
                        SongPart {
                            label: label.trim().to_string(),
                            slides: Vec::new(),
                        },
                    );
                    if !finished.slides.is_empty() || !finished.label.is_empty() {
                        parts.push(finished);
                    }
                }
            }
            if !v.is_empty() {
                let separator = sep.filter(|s| *s != "--").map(str::to_string);
                part.slides.push(SongSlide {
                    lines: v,
                    separator,
                    repeated_label,
                });
            }
        }
        if !part.slides.is_empty() || !part.label.is_empty() {
            parts.push(part);
        }
    }
    parts
}

/// Body text in `.sng` syntax, used by the editor (lines joined with `\n`).
pub fn write_body(parts: &[SongPart]) -> String {
    let mut out = String::new();
    for part in parts {
        out.push_str("---\n");
        if !part.label.is_empty() {
            out.push_str(&part.label);
            out.push('\n');
        }
        for (i, slide) in part.slides.iter().enumerate() {
            if i > 0 {
                out.push_str(slide.separator.as_deref().unwrap_or("--"));
                out.push('\n');
                if let Some(label) = &slide.repeated_label {
                    out.push_str(label);
                    out.push('\n');
                }
            }
            for line in &slide.lines {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Full file text with CRLF line endings, as SongBeamer writes it.
pub fn write_str(song: &Song) -> String {
    let song = &crate::chords::export_header(song);
    let mut out = String::new();
    for (k, v) in &song.headers {
        out.push('#');
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    out.push_str(&write_body(&song.parts));
    out.replace('\n', "\r\n")
}

pub fn write(song: &Song) -> Vec<u8> {
    encode(&write_str(song), song.encoding)
}

pub fn load(path: &Path) -> Result<Song> {
    let bytes = std::fs::read(path).map_err(|e| CoreError::io(path, e))?;
    let mut song = parse(&bytes);
    song.path = Some(path.to_path_buf());
    if song.parts.is_empty() {
        return Err(CoreError::format(
            path.display().to_string(),
            "Lied enthält keinen Text",
        ));
    }
    Ok(song)
}

pub fn save(song: &Song, path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    }
    std::fs::write(path, write(song)).map_err(|e| CoreError::io(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "#LangCount=1\r\n#Title=Test Lied\r\n#Author=Jemand\r\n#VerseOrder=Strophe 1,Refrain,Strophe 1\r\n#Chords=AAEC\r\n---\r\nStrophe 1\r\nZeile eins\r\nZeile zwei\r\n--\r\nZeile drei\r\n---\r\nRefrain\r\n<b>Halleluja</b>\r\n";

    #[test]
    fn parses_headers_parts_and_slides() {
        let song = parse(SAMPLE.as_bytes());
        assert_eq!(song.title(), "Test Lied");
        assert_eq!(song.author(), Some("Jemand"));
        assert_eq!(song.parts.len(), 2);
        assert_eq!(song.parts[0].label, "Strophe 1");
        assert_eq!(song.parts[0].slides.len(), 2);
        assert_eq!(song.parts[0].slides[1].lines, vec!["Zeile drei"]);
        assert_eq!(song.parts[1].label, "Refrain");
        assert_eq!(song.ordered_parts().len(), 3);
        assert_eq!(song.encoding, SngEncoding::Utf8);
    }

    #[test]
    fn round_trip_is_lossless() {
        let song = parse(SAMPLE.as_bytes());
        assert_eq!(String::from_utf8(write(&song)).unwrap(), SAMPLE);
    }

    #[test]
    fn detects_windows_1252() {
        let bytes = b"#Title=Gr\xfc\xdfe\r\n---\r\nVers 1\r\nH\xe4nde\r\n";
        let song = parse(bytes);
        assert_eq!(song.encoding, SngEncoding::Windows1252);
        assert_eq!(song.title(), "Grüße");
        assert_eq!(song.parts[0].slides[0].lines, vec!["Hände"]);
        assert_eq!(write(&song), bytes.to_vec());
    }

    #[test]
    fn utf8_bom_is_kept() {
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice("#Title=Ä\r\n---\r\nText\r\n".as_bytes());
        let song = parse(&bytes);
        assert_eq!(song.encoding, SngEncoding::Utf8Bom);
        assert_eq!(song.title(), "Ä");
        assert_eq!(song.parts[0].label, "");
        assert_eq!(write(&song), bytes);
    }

    /// Structure of a real SongBeamer 4 file (text replaced by placeholders).
    const SONGBEAMER4: &str = "#LangCount=2\r\n#Title=Thirsty\r\n#TitleLang2=Durst\r\n#Editor=SongBeamer 4.20d\r\n---\r\nRefrain\r\n#1 One\r\n#2 Eins\r\n--A\r\nRefrain\r\n#1 Two\r\n#2 Zwei\r\n---\r\nVers 1\r\n#1 We sing:\r\n#2 Darum:\r\n#12\r\n#1 Come!\r\n#2 Komm!\r\n";

    #[test]
    fn parses_songbeamer4_layout() {
        let song = parse(SONGBEAMER4.as_bytes());
        assert_eq!(song.parts.len(), 2);
        let refrain = &song.parts[0];
        assert_eq!(refrain.label, "Refrain");
        assert_eq!(refrain.slides.len(), 2);
        assert_eq!(refrain.slides[1].lines, vec!["#1 Two", "#2 Zwei"]);
        assert_eq!(refrain.slides[1].separator.as_deref(), Some("--A"));
        let d = song.display_lines(&refrain.slides[1], 2);
        assert_eq!(d.primary, vec!["Zwei"]);
        assert_eq!(d.translation, vec!["Two"]);
        assert_eq!(song.title_in(2), "Durst");
        assert_eq!(String::from_utf8(write(&song)).unwrap(), SONGBEAMER4);
    }

    #[test]
    fn different_label_after_separator_starts_new_part() {
        let parts = parse_body("---\nVers 1\na\n--\nRefrain\nb\n");
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].label, "Refrain");
    }

    #[test]
    fn recognises_labels() {
        for l in [
            "Verse 1",
            "Strophe 12",
            "Refrain",
            "chorus 2b",
            "Pre-Chorus",
            "Bridge",
        ] {
            assert!(is_part_label(l), "{l}");
        }
        for l in ["Versammlung der Heiligen", "Jesus", "Refrain des Lebens"] {
            assert!(!is_part_label(l), "{l}");
        }
    }
}
