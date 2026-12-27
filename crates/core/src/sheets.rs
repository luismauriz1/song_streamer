// SPDX-License-Identifier: GPL-3.0-or-later
//! Song sheets and the running order as PDF. Written directly with the standard PDF
//! fonts (Helvetica), so no font files are embedded.

use crate::chords;
use crate::schedule::{ScheduleEntry, ScheduleItem};
use crate::song::Song;

const W: f32 = 595.0;
const H: f32 = 842.0;
const MARGIN: f32 = 56.0;

/// Widths of Helvetica for the characters 32–126 (1/1000 of the font size).
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn char_width(c: char) -> f32 {
    let n = match c {
        ' '..='~' => WIDTHS[c as usize - 32],
        'Ä' | 'À' | 'Á' | 'Â' | 'É' | 'È' | 'Ê' => 667,
        'Ö' | 'Ó' | 'Ô' => 778,
        'Ü' | 'Ú' => 722,
        'ß' => 611,
        '©' | '®' => 737,
        '—' | '…' => 1000,
        '„' | '“' | '”' => 333,
        '‚' | '‘' | '’' | 'í' | 'ì' | 'î' | 'ï' => 250,
        '·' => 278,
        'ç' => 500,
        _ => 556,
    };
    f32::from(n) / 1000.0
}

/// Width of a text; bold letters are a little wider.
fn width(s: &str, size: f32, bold: bool) -> f32 {
    s.chars().map(char_width).sum::<f32>() * size * if bold { 1.06 } else { 1.0 }
}

struct Pdf {
    pages: Vec<Vec<u8>>,
    y: f32,
}

impl Pdf {
    fn new() -> Self {
        Pdf {
            pages: vec![Vec::new()],
            y: MARGIN,
        }
    }

    fn page(&mut self) {
        self.pages.push(Vec::new());
        self.y = MARGIN;
    }

    /// Start a new page unless `h` points still fit.
    fn need(&mut self, h: f32) {
        if self.y + h > H - MARGIN && self.y > MARGIN {
            self.page();
        }
    }

    /// Text with its baseline `size` below the current position.
    fn text_at(&mut self, x: f32, s: &str, size: f32, bold: bool, gray: f32) {
        let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode(s);
        // Characters the font does not have arrive as `&#…;`: show a question mark.
        let clean: String;
        let bytes = if bytes.windows(2).any(|w| w == b"&#") && !s.contains("&#") {
            clean = s
                .chars()
                .map(|c| {
                    let mut b = [0u8; 4];
                    let (_, _, bad) = encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut b));
                    if bad { '?' } else { c }
                })
                .collect();
            encoding_rs::WINDOWS_1252.encode(&clean).0.into_owned()
        } else {
            bytes.into_owned()
        };
        let page = self.pages.last_mut().unwrap();
        page.extend(
            format!(
                "BT /F{} {size:.1} Tf {gray:.2} g {x:.1} {:.1} Td (",
                if bold { 2 } else { 1 },
                H - self.y - size
            )
            .bytes(),
        );
        for b in bytes {
            if matches!(b, b'(' | b')' | b'\\') {
                page.push(b'\\');
            }
            page.push(b);
        }
        page.extend(b") Tj ET\n");
    }

    fn line(&mut self, s: &str, size: f32, bold: bool, gray: f32) {
        for l in wrap(s, size, bold, W - 2.0 * MARGIN) {
            self.need(size * 1.35);
            self.text_at(MARGIN, &l, size, bold, gray);
            self.y += size * 1.35;
        }
    }

    fn finish(self) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        let n = self.pages.len();
        let mut object = |out: &mut Vec<u8>, body: &[u8]| {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n", offsets.len()).bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        };
        object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
        object(
            &mut out,
            format!("<< /Type /Pages /Count {n} /Kids [{}] >>", kids.join(" ")).as_bytes(),
        );
        for font in ["Helvetica", "Helvetica-Bold"] {
            object(
                &mut out,
                format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"
                )
                .as_bytes(),
            );
        }
        for (i, content) in self.pages.iter().enumerate() {
            object(
                &mut out,
                format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Contents {} 0 R /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> >>", 6 + 2 * i).as_bytes(),
            );
            let mut body = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
            body.extend(content);
            body.extend(b"\nendstream");
            object(&mut out, &body);
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).bytes());
        for o in &offsets {
            out.extend(format!("{o:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                offsets.len() + 1
            )
            .bytes(),
        );
        out
    }
}

fn wrap(s: &str, size: f32, bold: bool, max: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let test = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && width(&test, size, bold) > max {
            out.push(std::mem::replace(&mut cur, word.to_string()));
        } else {
            cur = test;
        }
    }
    out.push(cur);
    out
}

/// Position of each chord above its text, so that chords never overlap:
/// (x, chord) relative to the start of the line.
fn chord_positions(text: &str, chords: &[(usize, String)], size: f32) -> Vec<(f32, String)> {
    let mut end = f32::MIN;
    chords
        .iter()
        .map(|(pos, chord)| {
            let before: String = text.chars().take(*pos).collect();
            let missing = pos.saturating_sub(text.chars().count()) as f32;
            let x = (width(&before, size, false) + missing * 0.278 * size).max(end);
            end = x + width(chord, size, true) + size * 0.4;
            (x, chord.clone())
        })
        .collect()
}

/// Song sheets, each song on a new page. `with_chords` prints the transposed chords.
pub fn songs_pdf(songs: &[&Song], main_language: u8, with_chords: bool) -> Vec<u8> {
    let mut pdf = Pdf::new();
    for (i, song) in songs.iter().enumerate() {
        if i > 0 {
            pdf.page();
        }
        pdf.line(&song.title_in(main_language), 18.0, true, 0.0);
        let mut info = Vec::new();
        if let Some(a) = song.author() {
            info.push(a.to_string());
        }
        if with_chords && let Some(k) = chords::song_key(song) {
            let steps = song.transpose_steps();
            info.push(format!("Tonart {}", chords::transpose(&k, steps, false)));
        }
        if !info.is_empty() {
            pdf.line(&info.join(" · "), 10.0, false, 0.4);
        }
        let order = song.verse_order();
        if !order.is_empty() {
            pdf.line(&format!("Ablauf: {}", order.join(" – ")), 10.0, false, 0.4);
        }
        pdf.y += 10.0;
        for part in &song.parts {
            // Keep the heading together with at least two lines.
            pdf.need(60.0);
            if !part.label.is_empty() {
                pdf.line(&part.label, 11.0, true, 0.35);
            }
            for slide in &part.slides {
                let chord_lines = if with_chords {
                    song.chord_lines(slide, main_language)
                } else {
                    Vec::new()
                };
                let plain = song.display_lines(slide, main_language).primary;
                if chord_lines.is_empty() {
                    for l in plain {
                        pdf.line(&l, 12.0, false, 0.0);
                    }
                    continue;
                }
                for l in chord_lines {
                    let (text, ch) = chords::split_line(&l);
                    if ch.is_empty() {
                        pdf.line(&text, 12.0, false, 0.0);
                        continue;
                    }
                    pdf.need(32.0);
                    for (x, c) in chord_positions(&text, &ch, 12.0) {
                        pdf.text_at(MARGIN + x, &c, 11.0, true, 0.0);
                    }
                    pdf.y += 13.0;
                    pdf.text_at(MARGIN, &text, 12.0, false, 0.0);
                    pdf.y += 17.0;
                }
            }
            pdf.y += 10.0;
        }
        let mut foot = Vec::new();
        if let Some(c) = song.copyright() {
            foot.push(format!("© {}", c.trim()));
        }
        if let Some(n) = song.ccli() {
            foot.push(format!("CCLI-Liednummer {}", n.trim()));
        }
        if !foot.is_empty() {
            pdf.line(&foot.join(" · "), 9.0, false, 0.4);
        }
    }
    pdf.finish()
}

/// The running order as a list with notes, for everyone involved.
pub fn schedule_pdf(title: &str, items: &[ScheduleEntry]) -> Vec<u8> {
    let mut pdf = Pdf::new();
    pdf.line(title, 18.0, true, 0.0);
    pdf.y += 8.0;
    let mut n = 0;
    for e in items {
        if matches!(e.item, ScheduleItem::Header { .. }) {
            pdf.y += 8.0;
            pdf.need(40.0);
            pdf.line(&e.title(), 13.0, true, 0.0);
            continue;
        }
        n += 1;
        let extra = e
            .arrangement
            .as_ref()
            .map_or(String::new(), |a| format!(" ({a})"));
        pdf.line(
            &format!("{n}.  {} – {}{extra}", e.kind_name(), e.title()),
            12.0,
            false,
            0.0,
        );
        for l in e.note.lines() {
            for w in wrap(l, 10.0, false, W - 2.0 * MARGIN - 20.0) {
                pdf.need(14.0);
                pdf.text_at(MARGIN + 20.0, &w, 10.0, false, 0.4);
                pdf.y += 14.0;
            }
        }
    }
    pdf.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_consistent_pdf() {
        let song = crate::sng::parse_str(
            "#Title=Grüße (Test)\n#Author=A\n---\nVers 1\n[G]Schöne [D]Zeile\nzwei\n",
        );
        let pdf = songs_pdf(&[&song, &song], 1, true);
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.4") && s.contains("/Count 2"));
        assert!(s.contains("\\(Test\\)"));
        // The cross-reference table must point to the objects.
        let find = |needle: &[u8]| {
            pdf.windows(needle.len())
                .rposition(|w| w == needle)
                .unwrap()
        };
        let tail = String::from_utf8_lossy(&pdf[find(b"startxref")..]).into_owned();
        let xref: usize = tail.lines().nth(1).unwrap().parse().unwrap();
        assert!(pdf[xref..].starts_with(b"xref"));
        let table = String::from_utf8_lossy(&pdf[xref..]).into_owned();
        for (i, l) in table.lines().skip(3).take(8).enumerate() {
            let off: usize = l[..10].parse().unwrap();
            assert!(pdf[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
        }
    }

    #[test]
    fn close_chords_do_not_overlap() {
        let p = chord_positions("ab", &[(0, "Gsus4".into()), (1, "G".into())], 12.0);
        assert!(p[1].0 > p[0].0 + 25.0);
    }
}
