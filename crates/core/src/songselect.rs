// SPDX-License-Identifier: GPL-3.0-or-later
//! Import of lyrics files downloaded from CCLI SongSelect.
//!
//! SongSelect offers two lyric downloads per song:
//! * a plain text file (`.txt`): title, sections with headings, then a footer
//!   with CCLI song number, authors and copyright;
//! * the "SongSelect import file" (`.usr`), an INI-like file with `Title=`,
//!   `Author=`, `Fields=` and `Words=` keys.
//!
//! Both are turned into a [`Song`] that can be saved as a SongBeamer `.sng`.

use std::path::Path;

use crate::song::{SngEncoding, Song, SongPart, SongSlide};
use crate::{CoreError, Result};

/// Most lines put on one slide when a section is split.
pub const MAX_LINES_PER_SLIDE: usize = 4;

/// File extensions SongSelect uses for lyric downloads.
pub const EXTENSIONS: &[&str] = &["txt", "usr"];

/// Read a SongSelect file (`.txt` or `.usr`).
pub fn load(path: &Path) -> Result<Song> {
    let bytes = std::fs::read(path).map_err(|e| CoreError::io(path, e))?;
    let (text, _) = crate::sng::decode(&bytes);
    let song = if is_usr(&text) {
        parse_usr(&text)
    } else {
        parse_txt(&text)
    };
    song.ok_or_else(|| {
        CoreError::format(
            path.display().to_string(),
            "keine SongSelect-Liedtextdatei erkannt",
        )
    })
}

/// True if the file content looks like a SongSelect download.
pub fn looks_like_songselect(text: &str) -> bool {
    if is_usr(text) {
        return true;
    }
    text.lines().any(|l| ccli_number_in(l).is_some())
        && text.lines().any(|l| is_footer_line(l.trim()))
}

fn is_usr(text: &str) -> bool {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    t.starts_with("[File]") && t.contains("SongSelect")
        || t.lines().any(|l| l.trim().starts_with("[S A"))
}

// ---------------------------------------------------------------- .usr

/// Parse a SongSelect `.usr` import file.
pub fn parse_usr(text: &str) -> Option<Song> {
    let mut title = String::new();
    let mut author = String::new();
    let mut copyright = String::new();
    let mut admin = String::new();
    let mut ccli = String::new();
    let mut key = String::new();
    let mut fields = String::new();
    let mut words = String::new();

    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}').trim_end_matches('\r');
        if let Some(rest) = line.trim().strip_prefix("[S ") {
            let n: String = rest
                .trim_end_matches(']')
                .chars()
                .filter(|c| c.is_ascii_digit())
                .collect();
            if !n.is_empty() {
                ccli = n;
            }
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim().to_string();
        match k.trim().to_ascii_lowercase().as_str() {
            "title" => title = v,
            "author" => author = v,
            "copyright" => copyright = v,
            "admin" => admin = v,
            "keys" => key = v,
            "fields" => fields = v,
            "words" => words = v,
            _ => {}
        }
    }
    if words.trim().is_empty() {
        return None;
    }

    let labels: Vec<&str> = fields.split("/t").collect();
    let mut parts = Vec::new();
    for (i, block) in words.split("/t").enumerate() {
        let lines: Vec<String> = block
            .split("/n")
            .map(strip_chords)
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let label = labels.get(i).map(|l| l.trim()).unwrap_or("");
        parts.push(make_part(label, lines));
    }

    let authors = join_list(&author);
    let mut copyright = join_list(&copyright);
    if !admin.trim().is_empty() {
        copyright = format!("{copyright} (Admin. by {})", join_list(&admin));
    }
    Some(build_song(&title, &authors, &copyright, &ccli, &key, parts))
}

/// SongSelect separates list entries with " | ".
fn join_list(s: &str) -> String {
    s.split('|')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Remove inline chords such as `[G]` or `[Am7]`.
fn strip_chords(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut depth = 0usize;
    for c in line.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- .txt

/// Parse a SongSelect plain-text lyrics download.
pub fn parse_txt(text: &str) -> Option<Song> {
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim_end_matches('\r').trim())
        .collect();

    // Footer: everything from the CCLI song number line on (or from the
    // first footer-like line if the number comes later).
    let footer_start = lines
        .iter()
        .position(|l| ccli_number_in(l).is_some())
        .unwrap_or(lines.len());
    let (body, footer) = lines.split_at(footer_start);

    let mut ccli = String::new();
    let mut authors = String::new();
    let mut copyright = String::new();
    for l in footer {
        if l.is_empty() || is_footer_line(l) {
            continue;
        }
        if let Some(n) = ccli_number_in(l) {
            ccli = n;
        } else if is_copyright_line(l) {
            copyright = clean_copyright(l);
        } else if authors.is_empty() {
            authors = join_list(l);
        }
    }

    // Body: first non-empty line is the title, then labelled sections.
    let mut iter = body.iter().copied().skip_while(|l| l.is_empty());
    let title = iter.next()?.to_string();

    let mut parts: Vec<SongPart> = Vec::new();
    let mut label = String::new();
    let mut buf: Vec<String> = Vec::new();
    let flush = |label: &str, buf: &mut Vec<String>, parts: &mut Vec<SongPart>| {
        if !buf.is_empty() {
            parts.push(make_part(label, std::mem::take(buf)));
        }
    };
    for l in iter {
        if l.is_empty() {
            continue;
        }
        if is_section_heading(l) {
            flush(&label, &mut buf, &mut parts);
            label = l.to_string();
        } else if is_copyright_line(l) && parts.is_empty() && buf.is_empty() {
            // Some exports put the copyright right under the title.
            copyright = clean_copyright(l);
        } else {
            buf.push(strip_chords(l));
        }
    }
    flush(&label, &mut buf, &mut parts);
    if parts.is_empty() {
        return None;
    }
    Some(build_song(&title, &authors, &copyright, &ccli, "", parts))
}

/// CCLI song number in lines like "CCLI Song # 1234567",
/// "CCLI Song Number 1234567" or German "CCLI-Liednummer 1234567".
fn ccli_number_in(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    let rest = [
        "ccli song #",
        "ccli song number",
        "ccli song nr",
        "ccli-liednummer",
        "ccli liednummer",
        "ccli-liednr",
        "ccli song",
    ]
    .iter()
    .find_map(|p| lower.trim().strip_prefix(p))?;
    let n: String = rest
        .trim_start_matches([' ', '#', ':', '.'])
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    (!n.is_empty()).then_some(n)
}

/// Footer lines that carry no song data (licence notice, licence number).
fn is_footer_line(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("songselect")
        || l.contains("terms of use")
        || l.contains("nutzungsbedingungen")
        || l.starts_with("ccli license")
        || l.starts_with("ccli licence")
        || l.starts_with("ccli-lizenz")
        || l.starts_with("ccli lizenz")
        || l.contains("www.ccli.com")
        || l.contains("all rights reserved")
        || l.contains("alle rechte vorbehalten")
}

fn is_copyright_line(line: &str) -> bool {
    let l = line.trim_start().to_lowercase();
    l.starts_with('©') || l.starts_with("(c)") || l.starts_with("copyright")
}

fn clean_copyright(line: &str) -> String {
    let l = line.trim();
    let l = l
        .strip_prefix('©')
        .or_else(|| l.strip_prefix("(c)"))
        .or_else(|| l.strip_prefix("(C)"))
        .or_else(|| l.strip_prefix("Copyright"))
        .unwrap_or(l);
    join_list(l.trim())
}

/// Section headings SongSelect uses ("Verse 1", "Chorus 2", "Bridge", …).
fn is_section_heading(line: &str) -> bool {
    crate::sng::is_part_label(line)
        || [
            "pre-chorus",
            "post-chorus",
            "chorus",
            "verse",
            "bridge",
            "tag",
            "ending",
            "intro",
            "outro",
            "misc",
            "interlude",
            "instrumental",
            "vamp",
            "refrain",
            "strophe",
            "brücke",
            "schluss",
            "zwischenspiel",
        ]
        .iter()
        .any(|h| {
            let l = line.to_lowercase();
            l.strip_prefix(h).is_some_and(|rest| {
                let rest = rest.trim();
                rest.len() <= 3 && rest.chars().all(|c| c.is_ascii_alphanumeric())
            })
        })
}

// ---------------------------------------------------------------- shared

/// Translate SongSelect section names to the names SongBeamer users know.
pub fn map_label(label: &str) -> String {
    let label = label.trim();
    let lower = label.to_lowercase();
    let map: &[(&str, &str)] = &[
        ("pre-chorus", "Pre-Refrain"),
        ("prechorus", "Pre-Refrain"),
        ("post-chorus", "Post-Refrain"),
        ("chorus", "Refrain"),
        ("verse", "Vers"),
        ("misc", "Teil"),
    ];
    for (from, to) in map {
        if let Some(rest) = lower.strip_prefix(from) {
            let rest = rest.trim();
            return if rest.is_empty() {
                (*to).to_string()
            } else {
                format!("{to} {rest}")
            };
        }
    }
    label.to_string()
}

/// Build a part, splitting long sections into balanced slides.
fn make_part(label: &str, lines: Vec<String>) -> SongPart {
    let label = if label.is_empty() {
        String::new()
    } else {
        map_label(label)
    };
    SongPart {
        label,
        slides: split_balanced(lines, MAX_LINES_PER_SLIDE)
            .into_iter()
            .map(|lines| SongSlide {
                lines,
                separator: None,
                repeated_label: None,
            })
            .collect(),
    }
}

/// Split `lines` into the fewest slides of at most `max` lines, as even as
/// possible (8 lines → 4+4, 6 lines → 3+3, 5 lines → 3+2).
pub fn split_balanced(lines: Vec<String>, max: usize) -> Vec<Vec<String>> {
    let n = lines.len();
    if n == 0 {
        return Vec::new();
    }
    let count = n.div_ceil(max.max(1));
    let base = n / count;
    let extra = n % count;
    let mut out = Vec::with_capacity(count);
    let mut it = lines.into_iter();
    for i in 0..count {
        let take = base + usize::from(i < extra);
        out.push(it.by_ref().take(take).collect());
    }
    out
}

fn build_song(
    title: &str,
    authors: &str,
    copyright: &str,
    ccli: &str,
    key: &str,
    parts: Vec<SongPart>,
) -> Song {
    let mut song = Song {
        path: None,
        headers: Vec::new(),
        parts,
        encoding: SngEncoding::Utf8Bom,
    };
    song.set_header("LangCount", "1");
    song.set_header("Title", title.trim());
    song.set_optional_header("Author", authors);
    song.set_optional_header("(c)", copyright);
    song.set_optional_header("CCLI", ccli);
    song.set_optional_header("Key", key);
    song
}

#[cfg(test)]
mod tests {
    use super::*;

    const TXT: &str = "\u{feff}Amazing Grace (My Chains Are Gone)\r
\r
Verse 1\r
Amazing grace how sweet the sound\r
That saved a wretch like me\r
I once was lost but now am found\r
Was blind but now I see\r
\r
Chorus\r
My chains are gone\r
I've been set free\r
My God my Savior has ransomed me\r
And like a flood His mercy rains\r
Unending love\r
Amazing grace\r
\r
Bridge\r
The earth shall soon dissolve like snow\r
\r
CCLI Song # 4768151\r
Chris Tomlin | John Newton | Louie Giglio\r
© 2006 sixsteps Music | Vamos Publishing\r
For use solely with the SongSelect® Terms of Use. All rights reserved. www.ccli.com\r
CCLI License # 1234567\r
";

    #[test]
    fn parses_txt_download() {
        assert!(looks_like_songselect(TXT));
        let song = parse_txt(TXT).unwrap();
        assert_eq!(song.title(), "Amazing Grace (My Chains Are Gone)");
        assert_eq!(song.ccli(), Some("4768151"));
        assert_eq!(
            song.author(),
            Some("Chris Tomlin, John Newton, Louie Giglio")
        );
        assert_eq!(
            song.copyright(),
            Some("2006 sixsteps Music, Vamos Publishing")
        );
        let labels: Vec<_> = song.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["Vers 1", "Refrain", "Bridge"]);
        // 6 chorus lines → two slides of 3.
        assert_eq!(song.parts[1].slides.len(), 2);
        assert_eq!(song.parts[1].slides[0].lines.len(), 3);
        // Licence number and terms notice are not lyrics.
        let all = crate::sng::write_str(&song);
        assert!(!all.contains("1234567"));
        assert!(!all.contains("Terms of Use"));
        assert!(all.contains("#CCLI=4768151"));
    }

    #[test]
    fn parses_german_txt_download() {
        let txt = "Ihr, die ihr Durst habt\n\nStrophe 1\nKommt her zu mir\nihr Durstigen\n\nRefrain\nKommt alle\n\nCCLI-Liednummer 2489788\nBrian Doerksen\n© 1998 Vineyard Songs\nNur zur Verwendung gemäß den SongSelect® Nutzungsbedingungen.\nCCLI-Lizenznummer 999\n";
        let song = parse_txt(txt).unwrap();
        assert_eq!(song.ccli(), Some("2489788"));
        assert_eq!(song.author(), Some("Brian Doerksen"));
        assert_eq!(song.parts.len(), 2);
        assert_eq!(song.parts[1].label, "Refrain");
    }

    const USR: &str = "[File]\r
Type=SongSelect Import File\r
Version=3.0\r
[S A4768151]\r
Title=Amazing Grace (My Chains Are Gone)\r
Author=Chris Tomlin | John Newton | Louie Giglio\r
Copyright=2006 sixsteps Music | Vamos Publishing\r
Admin=Capitol CMG Publishing\r
Themes=Grace/tFreedom\r
Keys=G\r
Fields=Verse 1/tChorus/tPre-Chorus\r
Words=Amazing [G]grace how sweet the sound/nThat saved a wretch like me/tMy chains are gone/nI've been set free/tAnd like a flood\r
";

    #[test]
    fn parses_usr_file() {
        assert!(looks_like_songselect(USR));
        let song = parse_usr(USR).unwrap();
        assert_eq!(song.title(), "Amazing Grace (My Chains Are Gone)");
        assert_eq!(song.ccli(), Some("4768151"));
        assert_eq!(song.header("Key"), Some("G"));
        assert_eq!(
            song.copyright(),
            Some("2006 sixsteps Music, Vamos Publishing (Admin. by Capitol CMG Publishing)")
        );
        let labels: Vec<_> = song.parts.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["Vers 1", "Refrain", "Pre-Refrain"]);
        assert_eq!(
            song.parts[0].slides[0].lines[0],
            "Amazing grace how sweet the sound"
        );
        // Round trip through the SongBeamer format keeps the parts.
        let back = crate::sng::parse_str(&crate::sng::write_str(&song));
        assert_eq!(back.parts.len(), 3);
        assert_eq!(back.ccli(), Some("4768151"));
    }

    #[test]
    fn ordinary_text_is_not_songselect() {
        assert!(!looks_like_songselect("Einkaufsliste\nMilch\nBrot\n"));
        assert!(parse_usr("[File]\nType=Other\n").is_none());
    }

    #[test]
    fn balanced_split() {
        let l = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        let sizes = |v: Vec<Vec<String>>| v.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(sizes(split_balanced(l(4), 4)), [4]);
        assert_eq!(sizes(split_balanced(l(5), 4)), [3, 2]);
        assert_eq!(sizes(split_balanced(l(8), 4)), [4, 4]);
        assert_eq!(sizes(split_balanced(l(9), 4)), [3, 3, 3]);
    }
}
