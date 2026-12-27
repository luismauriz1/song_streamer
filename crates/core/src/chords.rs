// SPDX-License-Identifier: GPL-3.0-or-later
//! Chords. Inside the program they stand in the text as `[G]`, right before the letter
//! they are played on (like ChordPro). SongBeamer keeps them in a `#Chords` header
//! instead: base64 of `column,line,chord\r…`, where line 0 is the first line after the
//! first `---`. This module converts between both, transposes and finds chords.

use crate::song::{Song, SongPart};

const SHARP: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const FLAT: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
];

/// Split a chord into root (0 = C) and the rest: `F#m7` → (6, "m7").
/// `H` is the German B, `<` SongBeamer's flat sign.
fn root(chord: &str) -> Option<(i32, &str)> {
    let mut chars = chord.char_indices();
    let (_, c) = chars.next()?;
    let base = match c {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' | 'H' => 11,
        _ => return None,
    };
    match chars.next() {
        Some((i, '#' | '♯')) => Some((
            base + 1,
            &chord[i..][chord[i..].chars().next()?.len_utf8()..],
        )),
        Some((i, 'b' | '♭' | '<')) => Some((
            base + 11,
            &chord[i..][chord[i..].chars().next()?.len_utf8()..],
        )),
        Some((i, _)) => Some((base, &chord[i..])),
        None => Some((base, "")),
    }
}

/// Is the text between brackets a chord (and not a remark such as `[2x]`)?
pub fn is_chord(s: &str) -> bool {
    let (main, bass) = match s.split_once('/') {
        Some((m, b)) => (m, Some(b)),
        None => (s, None),
    };
    if bass.is_some_and(|b| !root(b).is_some_and(|(_, rest)| rest.is_empty())) {
        return false;
    }
    let Some((_, mut rest)) = root(main) else {
        return false;
    };
    const SUFFIXES: [&str; 13] = [
        "maj", "min", "sus", "add", "dim", "aug", "no", "m", "M", "j", "°", "+", "-",
    ];
    while !rest.is_empty() {
        if let Some(r) = SUFFIXES.iter().find_map(|p| rest.strip_prefix(p)) {
            rest = r;
        } else if let Some(c) = rest.chars().next()
            && (c.is_ascii_digit() || "()#b♯♭ø".contains(c))
        {
            rest = &rest[c.len_utf8()..];
        } else {
            return false;
        }
    }
    true
}

/// Take the chords out of a line: plain text and (character position, chord).
pub fn split_line(line: &str) -> (String, Vec<(usize, String)>) {
    let mut text = String::with_capacity(line.len());
    let mut chords = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find(']') {
            Some(close) if is_chord(&after[..close]) => {
                chords.push((text.chars().count(), after[..close].to_string()));
                rest = &after[close + 1..];
            }
            _ => {
                text.push('[');
                rest = after;
            }
        }
    }
    text.push_str(rest);
    (text, chords)
}

/// Put chords back into a line.
pub fn join_line(text: &str, chords: &[(usize, String)]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    let mut sorted: Vec<_> = chords.iter().collect();
    sorted.sort_by_key(|(p, _)| *p);
    if let Some((last, _)) = sorted.last()
        && *last > chars.len()
    {
        chars.resize(*last, ' ');
    }
    let mut out = String::new();
    let mut next = 0;
    for i in 0..=chars.len() {
        while next < sorted.len() && sorted[next].0 == i {
            out.push('[');
            out.push_str(&sorted[next].1);
            out.push(']');
            next += 1;
        }
        if let Some(c) = chars.get(i) {
            out.push(*c);
        }
    }
    out
}

pub fn strip(line: &str) -> String {
    if line.contains('[') {
        split_line(line).0
    } else {
        line.to_string()
    }
}

pub fn has_chords(song: &Song) -> bool {
    song.parts
        .iter()
        .flat_map(|p| &p.slides)
        .flat_map(|s| &s.lines)
        .any(|l| !split_line(l).1.is_empty())
}

/// Move a chord by half tones. `flats` chooses Bb instead of A#.
pub fn transpose(chord: &str, steps: i32, flats: bool) -> String {
    if steps.rem_euclid(12) == 0 {
        return chord.to_string();
    }
    let names = if flats { &FLAT } else { &SHARP };
    let shift = |c: &str| match root(c) {
        Some((r, rest)) => format!("{}{rest}", names[(r + steps).rem_euclid(12) as usize]),
        None => c.to_string(),
    };
    match chord.split_once('/') {
        Some((m, b)) => format!("{}/{}", shift(m), shift(b)),
        None => shift(chord),
    }
}

/// Are flats the usual spelling in this key? (F, Bb, Eb, Ab, Db, Gb and their minors)
pub fn key_uses_flats(key: &str) -> bool {
    let Some((r, rest)) = root(key) else {
        return false;
    };
    let minor = rest.starts_with('m') && !rest.starts_with("maj");
    let major = if minor { r + 3 } else { r }.rem_euclid(12);
    matches!(major, 1 | 3 | 5 | 8 | 10)
}

/// Key of the song: the `Key` header or the first chord.
pub fn song_key(song: &Song) -> Option<String> {
    song.header("Key")
        .map(str::trim)
        .filter(|k| root(k).is_some())
        .map(str::to_string)
        .or_else(|| {
            song.parts
                .iter()
                .flat_map(|p| &p.slides)
                .flat_map(|s| &s.lines)
                .find_map(|l| split_line(l).1.into_iter().next())
                .map(|(_, c)| c.split('/').next().unwrap_or("").to_string())
        })
}

/// Transpose all chords of one line that is shown with chords.
pub fn transpose_line(line: &str, steps: i32, flats: bool) -> String {
    let (text, chords) = split_line(line);
    let moved: Vec<_> = chords
        .into_iter()
        .map(|(p, c)| (p, transpose(&c, steps, flats)))
        .collect();
    join_line(&text, &moved)
}

// ---------------------------------------------------------------- SongBeamer header

/// Visit every text line with its SongBeamer line number.
fn for_each_line(parts: &mut [SongPart], mut f: impl FnMut(i64, &mut String)) {
    let mut n = -1i64;
    for part in parts {
        n += 1; // `---`
        if !part.label.is_empty() {
            n += 1;
        }
        for (i, slide) in part.slides.iter_mut().enumerate() {
            if i > 0 {
                n += 1; // `--`
                if slide.repeated_label.is_some() {
                    n += 1;
                }
            }
            for line in &mut slide.lines {
                // Columns count from the text, not from a language marker (`#1 `).
                let marker = crate::song::language_prefix(line).0.len();
                let mut text = line.split_off(marker);
                f(n, &mut text);
                line.push_str(&text);
                n += 1;
            }
        }
    }
}

/// Read the `#Chords` header and put the chords into the text.
/// `decode` turns the bytes into text in the encoding of the file.
pub fn import_header(song: &mut Song, decode: impl Fn(&[u8]) -> String) {
    let Some(bytes) = song.header("Chords").and_then(base64_decode) else {
        return;
    };
    let mut table: Vec<(i64, usize, String)> = Vec::new();
    for entry in decode(&bytes).split('\r') {
        let mut f = entry.trim().splitn(3, ',');
        if let (Some(col), Some(line), Some(chord)) = (f.next(), f.next(), f.next())
            && let (Ok(col), Ok(line)) = (col.trim().parse::<f64>(), line.trim().parse::<i64>())
        {
            let chord = chord.trim().replace('<', "b");
            if is_chord(&chord) {
                table.push((line, col.max(0.0).ceil() as usize, chord));
            }
        }
    }
    // Only take over what can be placed; otherwise keep the header untouched.
    let mut lines = std::collections::HashSet::new();
    for_each_line(&mut song.parts, |n, _| {
        lines.insert(n);
    });
    if table.is_empty() || table.iter().any(|(l, _, _)| !lines.contains(l)) {
        return;
    }
    for_each_line(&mut song.parts, |n, line| {
        let chords: Vec<_> = table
            .iter()
            .filter(|(l, _, _)| *l == n)
            .map(|(_, c, name)| (*c, name.clone()))
            .collect();
        if !chords.is_empty() {
            *line = join_line(line, &chords);
        }
    });
    song.remove_header("Chords");
}

/// The song as SongBeamer stores it: plain text plus `#Chords` header.
pub fn export_header(song: &Song) -> Song {
    let mut out = song.clone();
    let mut table = String::new();
    let mut found = false;
    for_each_line(&mut out.parts, |n, line| {
        let (text, chords) = split_line(line);
        for (col, chord) in chords {
            found = true;
            table.push_str(&format!("{col},{n},{chord}\r"));
        }
        *line = text;
    });
    if found {
        out.set_header("Chords", &base64_encode(table.as_bytes()));
    }
    out
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = u32::from(c[0]) << 16
            | u32::from(*c.get(1).unwrap_or(&0)) << 8
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.bytes().filter(|b| !b.is_ascii_whitespace() && *b != b'=') {
        let v = B64.iter().position(|x| *x == b)? as u32;
        acc = (acc << 6 | v) & 0xFF_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sng;

    #[test]
    fn recognises_chords() {
        for c in [
            "G", "Am7", "F#m", "Bb", "Hm", "D/F#", "Csus4", "Gmaj7", "Eb(add9)", "C2", "Bdim",
            "A7b9",
        ] {
            assert!(is_chord(c), "{c}");
        }
        for c in ["2x", "Refrain", "Alle", "", "G/x", "Band", "Chor", "Ende"] {
            assert!(!is_chord(c), "{c}");
        }
    }

    #[test]
    fn splits_and_joins_lines() {
        let line = "[G]Schöne [D/F#]Zeile [2x]";
        let (text, chords) = split_line(line);
        assert_eq!(text, "Schöne Zeile [2x]");
        assert_eq!(chords, [(0, "G".into()), (7, "D/F#".into())]);
        assert_eq!(join_line(&text, &chords), line);
        assert_eq!(join_line("ab", &[(4, "C".into())]), "ab  [C]");
    }

    #[test]
    fn transposes() {
        assert_eq!(transpose("D/F#", 2, false), "E/G#");
        assert_eq!(transpose("Am7", 1, true), "Bbm7");
        assert_eq!(transpose("C", -1, false), "B");
        assert_eq!(transpose("H", 1, false), "C");
        assert!(key_uses_flats("Dm") && key_uses_flats("Eb") && !key_uses_flats("Em"));
    }

    #[test]
    fn songbeamer_header_round_trip() {
        // Line 0 is the first line after the first `---` (here the label).
        let table = base64_encode(b"0,1,G\r4.5,1,D/F#\r0,4,E<\r");
        let src = format!("#Title=T\n#Chords={table}\n---\nVers 1\nEins zwei\ndrei\n--\nvier\n");
        let song = sng::parse_str(&src);
        assert_eq!(song.parts[0].slides[0].lines[0], "[G]Eins [D/F#]zwei");
        assert_eq!(song.parts[0].slides[1].lines[0], "[Eb]vier");
        assert!(song.header("Chords").is_none());
        let file = sng::write_str(&song);
        assert!(file.contains("\r\nEins zwei\r\n") && file.contains("#Chords="));
        assert_eq!(sng::parse_str(&file).parts, song.parts);
    }

    #[test]
    fn unknown_chord_table_is_kept() {
        let table = base64_encode(b"0,99,G\r");
        let song = sng::parse_str(&format!("#Chords={table}\n---\nText\n"));
        assert_eq!(song.header("Chords"), Some(table.as_str()));
        assert!(sng::write_str(&song).contains(&table));
    }
}
