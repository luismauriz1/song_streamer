// SPDX-License-Identifier: GPL-3.0-or-later
//! Bibles in Zefania XML format, book names and reference parsing.

use std::path::Path;

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use crate::{CoreError, Result};

/// Book number (1–66), display name, aliases (German and English).
const BOOKS: &[(u8, &str, &[&str])] = &[
    (1, "1. Mose", &["1. Mose", "1Mo", "Genesis", "Gen", "Gn"]),
    (2, "2. Mose", &["2. Mose", "2Mo", "Exodus", "Ex"]),
    (
        3,
        "3. Mose",
        &["3. Mose", "3Mo", "Levitikus", "Leviticus", "Lev"],
    ),
    (
        4,
        "4. Mose",
        &["4. Mose", "4Mo", "Numeri", "Numbers", "Num"],
    ),
    (
        5,
        "5. Mose",
        &[
            "5. Mose",
            "5Mo",
            "Deuteronomium",
            "Deuteronomy",
            "Dtn",
            "Deut",
        ],
    ),
    (6, "Josua", &["Josua", "Jos", "Joshua", "Josh"]),
    (7, "Richter", &["Richter", "Ri", "Judges", "Judg"]),
    (8, "Rut", &["Rut", "Ruth", "Rt"]),
    (9, "1. Samuel", &["1. Samuel", "1Sam", "1Sa"]),
    (10, "2. Samuel", &["2. Samuel", "2Sam", "2Sa"]),
    (
        11,
        "1. Könige",
        &["1. Könige", "1Kön", "1Kö", "1Koenige", "1Kings", "1Kgs"],
    ),
    (
        12,
        "2. Könige",
        &["2. Könige", "2Kön", "2Kö", "2Koenige", "2Kings", "2Kgs"],
    ),
    (
        13,
        "1. Chronik",
        &["1. Chronik", "1Chr", "1Chronicles", "1Chron"],
    ),
    (
        14,
        "2. Chronik",
        &["2. Chronik", "2Chr", "2Chronicles", "2Chron"],
    ),
    (15, "Esra", &["Esra", "Esr", "Ezra"]),
    (16, "Nehemia", &["Nehemia", "Neh", "Nehemiah"]),
    (17, "Ester", &["Ester", "Est", "Esther"]),
    (18, "Hiob", &["Hiob", "Hi", "Ijob", "Job"]),
    (19, "Psalm", &["Psalm", "Psalmen", "Ps", "Psalms", "Psa"]),
    (
        20,
        "Sprüche",
        &["Sprüche", "Spr", "Sprichwörter", "Proverbs", "Prov"],
    ),
    (
        21,
        "Prediger",
        &["Prediger", "Pred", "Kohelet", "Koh", "Ecclesiastes", "Eccl"],
    ),
    (
        22,
        "Hohelied",
        &["Hohelied", "Hld", "Song of Songs", "Song of Solomon"],
    ),
    (23, "Jesaja", &["Jesaja", "Jes", "Isaiah", "Isa"]),
    (24, "Jeremia", &["Jeremia", "Jer", "Jeremiah"]),
    (
        25,
        "Klagelieder",
        &["Klagelieder", "Klgl", "Lamentations", "Lam"],
    ),
    (
        26,
        "Hesekiel",
        &["Hesekiel", "Hes", "Ezechiel", "Ez", "Ezekiel", "Ezek"],
    ),
    (27, "Daniel", &["Daniel", "Dan", "Dn"]),
    (28, "Hosea", &["Hosea", "Hos"]),
    (29, "Joel", &["Joel", "Joe"]),
    (30, "Amos", &["Amos", "Am"]),
    (31, "Obadja", &["Obadja", "Obd", "Ob", "Obadiah", "Obad"]),
    (32, "Jona", &["Jona", "Jon", "Jonah"]),
    (33, "Micha", &["Micha", "Mi", "Mic", "Micah"]),
    (34, "Nahum", &["Nahum", "Nah"]),
    (35, "Habakuk", &["Habakuk", "Hab", "Habakkuk"]),
    (
        36,
        "Zefanja",
        &["Zefanja", "Zef", "Zephanja", "Zeph", "Zephaniah"],
    ),
    (37, "Haggai", &["Haggai", "Hag"]),
    (38, "Sacharja", &["Sacharja", "Sach", "Zechariah", "Zech"]),
    (39, "Maleachi", &["Maleachi", "Mal", "Malachi"]),
    (
        40,
        "Matthäus",
        &["Matthäus", "Mt", "Matthew", "Matt", "Mat"],
    ),
    (41, "Markus", &["Markus", "Mk", "Mark", "Mar"]),
    (42, "Lukas", &["Lukas", "Lk", "Luke", "Luk"]),
    (43, "Johannes", &["Johannes", "Joh", "John", "Jn"]),
    (
        44,
        "Apostelgeschichte",
        &["Apostelgeschichte", "Apg", "Acts", "Act"],
    ),
    (45, "Römer", &["Römer", "Röm", "Roemer", "Romans", "Rom"]),
    (
        46,
        "1. Korinther",
        &["1. Korinther", "1Kor", "1Ko", "1Corinthians", "1Cor"],
    ),
    (
        47,
        "2. Korinther",
        &["2. Korinther", "2Kor", "2Ko", "2Corinthians", "2Cor"],
    ),
    (48, "Galater", &["Galater", "Gal", "Galatians"]),
    (49, "Epheser", &["Epheser", "Eph", "Ephesians"]),
    (
        50,
        "Philipper",
        &["Philipper", "Phil", "Philippians", "Php"],
    ),
    (51, "Kolosser", &["Kolosser", "Kol", "Colossians", "Col"]),
    (
        52,
        "1. Thessalonicher",
        &[
            "1. Thessalonicher",
            "1Thess",
            "1Thes",
            "1Th",
            "1Thessalonians",
        ],
    ),
    (
        53,
        "2. Thessalonicher",
        &[
            "2. Thessalonicher",
            "2Thess",
            "2Thes",
            "2Th",
            "2Thessalonians",
        ],
    ),
    (
        54,
        "1. Timotheus",
        &["1. Timotheus", "1Tim", "1Ti", "1Timothy"],
    ),
    (
        55,
        "2. Timotheus",
        &["2. Timotheus", "2Tim", "2Ti", "2Timothy"],
    ),
    (56, "Titus", &["Titus", "Tit"]),
    (57, "Philemon", &["Philemon", "Phlm", "Phm", "Philem"]),
    (58, "Hebräer", &["Hebräer", "Hebr", "Heb", "Hebrews"]),
    (59, "Jakobus", &["Jakobus", "Jak", "James", "Jas"]),
    (
        60,
        "1. Petrus",
        &["1. Petrus", "1Petr", "1Pt", "1Pet", "1Peter"],
    ),
    (
        61,
        "2. Petrus",
        &["2. Petrus", "2Petr", "2Pt", "2Pet", "2Peter"],
    ),
    (62, "1. Johannes", &["1. Johannes", "1Joh", "1John", "1Jn"]),
    (63, "2. Johannes", &["2. Johannes", "2Joh", "2John", "2Jn"]),
    (64, "3. Johannes", &["3. Johannes", "3Joh", "3John", "3Jn"]),
    (65, "Judas", &["Judas", "Jud", "Jude"]),
    (
        66,
        "Offenbarung",
        &[
            "Offenbarung",
            "Offb",
            "Off",
            "Apokalypse",
            "Apk",
            "Revelation",
            "Rev",
        ],
    ),
];

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace() && *c != '.')
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'ä' => 'a',
            'ö' => 'o',
            'ü' => 'u',
            other => other,
        })
        .collect()
}

/// German display name for a book number.
pub fn book_name(number: u8) -> &'static str {
    BOOKS
        .iter()
        .find(|(n, _, _)| *n == number)
        .map(|(_, name, _)| *name)
        .unwrap_or("?")
}

/// Resolve a book name or abbreviation to its number (1–66).
pub fn book_number(name: &str) -> Option<u8> {
    let wanted = normalize(name);
    if wanted.is_empty() {
        return None;
    }
    for (n, _, aliases) in BOOKS {
        if aliases.iter().any(|a| normalize(a) == wanted) {
            return Some(*n);
        }
    }
    if wanted.chars().filter(|c| c.is_alphabetic()).count() < 2 {
        return None;
    }
    BOOKS
        .iter()
        .find(|(_, _, aliases)| aliases.iter().any(|a| normalize(a).starts_with(&wanted)))
        .map(|(n, _, _)| *n)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reference {
    pub book: u8,
    pub start_chapter: u32,
    pub start_verse: Option<u32>,
    pub end_chapter: u32,
    pub end_verse: Option<u32>,
}

impl Reference {
    /// Human-readable form, e.g. "Johannes 3,16-18".
    pub fn label(&self) -> String {
        let mut s = format!("{} {}", book_name(self.book), self.start_chapter);
        if let Some(v) = self.start_verse {
            s.push_str(&format!(",{v}"));
        }
        let same_chapter = self.end_chapter == self.start_chapter;
        match (same_chapter, self.end_verse) {
            (true, Some(ev)) if Some(ev) != self.start_verse => s.push_str(&format!("-{ev}")),
            (false, Some(ev)) => s.push_str(&format!("-{},{ev}", self.end_chapter)),
            (false, None) => s.push_str(&format!("-{}", self.end_chapter)),
            _ => {}
        }
        s
    }
}

/// Parse "Joh 3,16", "1. Kor 13,4-7", "Ps 23", "Joh 3:16-4:2", "Mt 5-7".
pub fn parse_reference(input: &str) -> Result<Reference> {
    let err = || CoreError::Reference(input.to_string());
    let s = input.trim();
    let chars: Vec<char> = s.chars().collect();

    // Book: optional ordinal prefix, then everything up to the first digit after a letter.
    let mut seen_letter = false;
    let mut split = chars.len();
    for (i, c) in chars.iter().enumerate() {
        if c.is_alphabetic() {
            seen_letter = true;
        } else if c.is_ascii_digit() && seen_letter {
            split = i;
            break;
        }
    }
    let book_str: String = chars[..split].iter().collect();
    let nums: String = chars[split..]
        .iter()
        .filter(|c| !c.is_whitespace())
        .collect();
    let book = book_number(&book_str).ok_or_else(err)?;
    if nums.is_empty() {
        return Err(err());
    }

    let nums = nums.replace(':', ",");
    let (left, right) = match nums.split_once(['-', '–']) {
        Some((l, r)) => (l, Some(r)),
        None => (nums.as_str(), None),
    };
    let parse_cv = |p: &str| -> Option<(u32, Option<u32>)> {
        match p.split_once(',') {
            Some((c, v)) => Some((c.parse().ok()?, Some(v.parse().ok()?))),
            None => Some((p.parse().ok()?, None)),
        }
    };
    let (sc, sv) = parse_cv(left).ok_or_else(err)?;
    let (ec, ev) = match right {
        None => (sc, sv),
        Some(r) if r.contains(',') => parse_cv(r).ok_or_else(err)?,
        Some(r) => {
            let n: u32 = r.parse().map_err(|_| err())?;
            if sv.is_some() {
                (sc, Some(n))
            } else {
                (n, None)
            }
        }
    };
    if sc == 0 || ec < sc || (ec == sc && matches!((sv, ev), (Some(a), Some(b)) if b < a)) {
        return Err(err());
    }
    Ok(Reference {
        book,
        start_chapter: sc,
        start_verse: sv,
        end_chapter: ec,
        end_verse: ev,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verse {
    pub chapter: u32,
    pub verse: u32,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct Book {
    pub number: u8,
    pub name: String,
    pub chapters: Vec<(u32, Vec<Verse>)>,
}

#[derive(Debug, Clone, Default)]
pub struct Bible {
    pub name: String,
    pub books: Vec<Book>,
}

impl Bible {
    pub fn load(path: &Path) -> Result<Bible> {
        let text = std::fs::read_to_string(path).map_err(|e| CoreError::io(path, e))?;
        let mut bible = parse_zefania(text.trim_start_matches('\u{feff}'))?;
        if bible.name.is_empty() {
            bible.name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        Ok(bible)
    }

    pub fn book(&self, number: u8) -> Option<&Book> {
        self.books.iter().find(|b| b.number == number)
    }

    /// Full-text search: verses containing all words of `query` (case-insensitive).
    pub fn search(&self, query: &str, limit: usize) -> Vec<(u8, Verse)> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| w.to_lowercase())
            .filter(|w| !w.is_empty())
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for book in &self.books {
            for (_, verses) in &book.chapters {
                for v in verses {
                    let text = v.text.to_lowercase();
                    if words.iter().all(|w| text.contains(w.as_str())) {
                        out.push((book.number, v.clone()));
                        if out.len() >= limit {
                            return out;
                        }
                    }
                }
            }
        }
        out
    }

    /// The verses of a reference joined as one text ("16 … 17 …").
    pub fn passage_text(&self, r: &Reference) -> Option<String> {
        let verses = self.lookup(r).ok()?;
        Some(
            verses
                .iter()
                .map(|v| format!("{} {}", v.verse, v.text))
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// All verses covered by a reference.
    pub fn lookup(&self, r: &Reference) -> Result<Vec<Verse>> {
        let book = self.book(r.book).ok_or_else(|| {
            CoreError::Reference(format!("{} fehlt in dieser Bibel", book_name(r.book)))
        })?;
        let start_v = r.start_verse.unwrap_or(1);
        let end_v = r.end_verse.unwrap_or(u32::MAX);
        let verses: Vec<Verse> = book
            .chapters
            .iter()
            .filter(|(c, _)| *c >= r.start_chapter && *c <= r.end_chapter)
            .flat_map(|(_, vs)| vs.iter())
            .filter(|v| {
                (v.chapter > r.start_chapter || v.verse >= start_v)
                    && (v.chapter < r.end_chapter || v.verse <= end_v)
            })
            .cloned()
            .collect();
        if verses.is_empty() {
            return Err(CoreError::Reference(format!(
                "{} nicht gefunden",
                r.label()
            )));
        }
        Ok(verses)
    }
}

/// Parse a Zefania XML bible.
pub fn parse_zefania(xml: &str) -> Result<Bible> {
    let mut reader = Reader::from_str(xml);
    let mut bible = Bible::default();
    let mut chapter: u32 = 0;
    let mut verse: Option<Verse> = None;
    let mut skip_depth = 0usize; // inside NOTE / footnotes
    let mut in_info_title = false;
    let mut info_title = String::new();
    let mut xml_name = String::new();

    let attr = |e: &quick_xml::events::BytesStart, name: &str| -> Option<String> {
        e.attributes()
            .flatten()
            .find(|a| a.key.as_ref().eq_ignore_ascii_case(name))
            .and_then(|a| {
                a.normalized_value(XmlVersion::Implicit1_0)
                    .ok()
                    .map(|v| v.into_owned())
            })
    };

    loop {
        let event = reader
            .read_event()
            .map_err(|e| CoreError::format("Zefania-XML", e.to_string()))?;
        match event {
            Event::Start(e) => {
                let tag = e.name().as_ref().to_ascii_uppercase();
                match tag.as_str() {
                    "XMLBIBLE" => xml_name = attr(&e, "biblename").unwrap_or_default(),
                    "TITLE" if bible.books.is_empty() => in_info_title = true,
                    "BIBLEBOOK" => {
                        let number = attr(&e, "bnumber")
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(0);
                        let name = attr(&e, "bname")
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| book_name(number).to_string());
                        bible.books.push(Book {
                            number,
                            name,
                            chapters: Vec::new(),
                        });
                    }
                    "CHAPTER" => {
                        chapter = attr(&e, "cnumber")
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(0);
                        if let Some(book) = bible.books.last_mut() {
                            book.chapters.push((chapter, Vec::new()));
                        }
                    }
                    "VERS" => {
                        let n = attr(&e, "vnumber")
                            .and_then(|n| n.parse().ok())
                            .unwrap_or(0);
                        verse = Some(Verse {
                            chapter,
                            verse: n,
                            text: String::new(),
                        });
                    }
                    "NOTE" | "REMARK" | "XREF" => skip_depth += 1,
                    _ => {}
                }
            }
            Event::End(e) => {
                let tag = e.name().as_ref().to_ascii_uppercase();
                match tag.as_str() {
                    "VERS" => {
                        if let Some(mut v) = verse.take() {
                            v.text = tidy_text(&v.text);
                            if let Some((_, vs)) =
                                bible.books.last_mut().and_then(|b| b.chapters.last_mut())
                            {
                                vs.push(v);
                            }
                        }
                    }
                    "NOTE" | "REMARK" | "XREF" => skip_depth = skip_depth.saturating_sub(1),
                    "TITLE" => in_info_title = false,
                    _ => {}
                }
            }
            Event::Text(t) if in_info_title => {
                info_title.push_str(&t.xml_content(XmlVersion::Implicit1_0))
            }
            Event::Text(t) if skip_depth == 0 => {
                if let Some(v) = verse.as_mut() {
                    v.text.push_str(&t.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(r) if skip_depth == 0 => {
                if let Some(v) = verse.as_mut() {
                    v.text
                        .push_str(&resolve_entity(&r.xml_content(XmlVersion::Implicit1_0)));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if bible.books.is_empty() {
        return Err(CoreError::format("Zefania-XML", "keine Bücher gefunden"));
    }
    // <INFORMATION><title> is usually more accurate than the biblename attribute.
    bible.name = if info_title.trim().is_empty() {
        xml_name
    } else {
        info_title.trim().to_string()
    };
    Ok(bible)
}

/// Collapse whitespace and remove gaps left by removed footnotes ("Wort , weiter").
fn tidy_text(text: &str) -> String {
    let mut s = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for p in [",", ".", ";", ":", "!", "?", ")"] {
        s = s.replace(&format!(" {p}"), p);
    }
    s
}

fn resolve_entity(name: &str) -> String {
    match name {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        _ => {
            let code = if let Some(hex) = name.strip_prefix("#x") {
                u32::from_str_radix(hex, 16).ok()
            } else {
                name.strip_prefix('#').and_then(|d| d.parse().ok())
            };
            code.and_then(char::from_u32)
                .map(String::from)
                .unwrap_or_default()
        }
    }
}

/// One projected bible slide.
#[derive(Debug, Clone, PartialEq)]
pub struct BibleSlide {
    pub label: String,
    pub text: String,
    /// The verses on this slide (to show the same verses in a second translation).
    pub reference: Reference,
}

/// Group verses into slides of at most `max_chars` characters (a verse is never split).
pub fn split_into_slides(book: u8, verses: &[Verse], max_chars: usize) -> Vec<BibleSlide> {
    let mut slides = Vec::new();
    let mut current: Vec<&Verse> = Vec::new();
    let mut len = 0;
    let flush = |current: &mut Vec<&Verse>, slides: &mut Vec<BibleSlide>| {
        if let (Some(first), Some(last)) = (current.first(), current.last()) {
            let r = Reference {
                book,
                start_chapter: first.chapter,
                start_verse: Some(first.verse),
                end_chapter: last.chapter,
                end_verse: Some(last.verse),
            };
            let text = current
                .iter()
                .map(|v| format!("{} {}", v.verse, v.text))
                .collect::<Vec<_>>()
                .join(" ");
            slides.push(BibleSlide {
                label: r.label(),
                text,
                reference: r,
            });
        }
        current.clear();
    };
    for v in verses {
        let vlen = v.text.chars().count() + 4;
        if !current.is_empty() && (len + vlen > max_chars || current[0].chapter != v.chapter) {
            flush(&mut current, &mut slides);
            len = 0;
        }
        current.push(v);
        len += vlen;
    }
    flush(&mut current, &mut slides);
    slides
}

/// All `*.xml` files in a folder that parse as Zefania bibles, with their names.
pub fn scan_bibles(dir: &Path) -> Vec<(std::path::PathBuf, String)> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<_> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| !crate::library::is_hidden(p))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")))
        .filter_map(|p| Bible::load(&p).ok().map(|b| (p, b.name)))
        .collect();
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_book_names() {
        assert_eq!(book_number("Joh"), Some(43));
        assert_eq!(book_number("Johannes"), Some(43));
        assert_eq!(book_number("1. Joh"), Some(62));
        assert_eq!(book_number("1Kor"), Some(46));
        assert_eq!(book_number("1. Korinther"), Some(46));
        assert_eq!(book_number("Römer"), Some(45));
        assert_eq!(book_number("Romer"), Some(45));
        assert_eq!(book_number("Psalm"), Some(19));
        assert_eq!(book_number("Offb"), Some(66));
        assert_eq!(book_number("John"), Some(43));
        assert_eq!(book_number("Apostel"), Some(44));
        assert_eq!(book_number("x"), None);
    }

    #[test]
    fn parses_references() {
        let r = parse_reference("Joh 3,16").unwrap();
        assert_eq!(
            (r.book, r.start_chapter, r.start_verse, r.end_verse),
            (43, 3, Some(16), Some(16))
        );
        let r = parse_reference("1. Kor 13,4-7").unwrap();
        assert_eq!(
            (r.book, r.start_chapter, r.start_verse, r.end_verse),
            (46, 13, Some(4), Some(7))
        );
        let r = parse_reference("Ps 23").unwrap();
        assert_eq!(
            (r.book, r.start_chapter, r.start_verse, r.end_chapter),
            (19, 23, None, 23)
        );
        let r = parse_reference("Joh 3:16-4:2").unwrap();
        assert_eq!((r.end_chapter, r.end_verse), (4, Some(2)));
        let r = parse_reference("Mt 5-7").unwrap();
        assert_eq!((r.start_chapter, r.end_chapter), (5, 7));
        assert!(parse_reference("Joh").is_err());
        assert!(parse_reference("Joh 3,18-16").is_err());
        assert_eq!(
            parse_reference("joh 3,16-18").unwrap().label(),
            "Johannes 3,16-18"
        );
    }

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<XMLBIBLE biblename="Testbibel">
 <BIBLEBOOK bnumber="43" bname="Johannes">
  <CHAPTER cnumber="3">
   <VERS vnumber="16">Also hat Gott die Welt geliebt<NOTE>Fußnote</NOTE> &amp; so.</VERS>
   <VERS vnumber="17">Zweiter <DIV><NOTE type="x-studynote">Anm.</NOTE></DIV> , Vers.</VERS>
  </CHAPTER>
  <CHAPTER cnumber="4"><VERS vnumber="1">Kapitel vier.</VERS></CHAPTER>
 </BIBLEBOOK>
</XMLBIBLE>"#;

    #[test]
    fn parses_zefania_and_looks_up() {
        let bible = parse_zefania(XML).unwrap();
        assert_eq!(bible.name, "Testbibel");
        let verses = bible.lookup(&parse_reference("Joh 3,16").unwrap()).unwrap();
        assert_eq!(verses[0].text, "Also hat Gott die Welt geliebt & so.");
        let verses = bible
            .lookup(&parse_reference("Joh 3,17-4,1").unwrap())
            .unwrap();
        assert_eq!(verses.len(), 2);
        assert_eq!(verses[0].text, "Zweiter, Vers.");
        assert!(bible.lookup(&parse_reference("Joh 9").unwrap()).is_err());
    }

    #[test]
    fn splits_slides_by_length_and_chapter() {
        let bible = parse_zefania(XML).unwrap();
        let verses = bible.lookup(&parse_reference("Joh 3-4").unwrap()).unwrap();
        let slides = split_into_slides(43, &verses, 350);
        assert_eq!(slides.len(), 2);
        assert_eq!(slides[0].label, "Johannes 3,16-17");
        assert_eq!(slides[1].label, "Johannes 4,1");
        let slides = split_into_slides(43, &verses[..2], 30);
        assert_eq!(slides.len(), 2);
    }
}
