// SPDX-License-Identifier: GPL-3.0-or-later
//! Song usage log and reports (CCLI, VG Musikedition).
//!
//! Every song that goes live is appended once per day to `Reports/Liednutzung.csv`
//! (`Datum;Uhrzeit;Titel;Autor;Copyright;CCLI;Datei`). Reports count the uses per
//! song in a date range and are written as CSV that Excel opens directly.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use crate::song::Song;
use crate::{CoreError, Result};

pub const LOG_FILE: &str = "Liednutzung.csv";
const HEADER: &str = "Datum;Uhrzeit;Titel;Autor;Copyright;CCLI;Datei";

fn field(s: &str) -> String {
    let s = s.replace(['\r', '\n'], " ");
    if s.contains([';', '"']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// Split one CSV line (`;`-separated, `"` quoting).
fn split_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ';' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// One log line for a song shown at `date` (YYYY-MM-DD) and `time` (HH:MM).
pub fn log_line(date: &str, time: &str, song: &Song, file_name: &str) -> String {
    [
        date.to_string(),
        time.to_string(),
        song.title(),
        song.author().unwrap_or_default().to_string(),
        song.copyright().unwrap_or_default().to_string(),
        song.ccli().unwrap_or_default().to_string(),
        file_name.to_string(),
    ]
    .iter()
    .map(|f| field(f))
    .collect::<Vec<_>>()
    .join(";")
}

/// Append a use, unless this song file was already logged on that date.
pub fn record(log: &Path, date: &str, time: &str, song: &Song, file_name: &str) -> Result<bool> {
    let existing = std::fs::read_to_string(log).unwrap_or_default();
    let already = existing.lines().skip(1).any(|l| {
        let f = split_line(l);
        f.first().map(String::as_str) == Some(date)
            && f.get(6).map(String::as_str) == Some(file_name)
    });
    if already {
        return Ok(false);
    }
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(|e| CoreError::io(log, e))?;
    let mut text = String::new();
    if existing.is_empty() {
        text.push_str(HEADER);
        text.push('\n');
    }
    text.push_str(&log_line(date, time, song, file_name));
    text.push('\n');
    f.write_all(text.as_bytes())
        .map_err(|e| CoreError::io(log, e))?;
    Ok(true)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRow {
    pub title: String,
    pub author: String,
    pub copyright: String,
    pub ccli: String,
    pub count: usize,
}

/// Count uses per song between `from` and `to` (inclusive, YYYY-MM-DD).
pub fn report(log_text: &str, from: &str, to: &str) -> Vec<ReportRow> {
    let mut rows: BTreeMap<(String, String), ReportRow> = BTreeMap::new();
    for line in log_text.lines().skip(1) {
        let f = split_line(line);
        if f.len() < 7 || f[0].as_str() < from || f[0].as_str() > to {
            continue;
        }
        let key = (f[2].to_lowercase(), f[5].clone());
        rows.entry(key)
            .or_insert_with(|| ReportRow {
                title: f[2].clone(),
                author: f[3].clone(),
                copyright: f[4].clone(),
                ccli: f[5].clone(),
                count: 0,
            })
            .count += 1;
    }
    rows.into_values().collect()
}

/// The report as CSV (UTF-8 with BOM so Excel shows umlauts correctly).
pub fn report_csv(rows: &[ReportRow], from: &str, to: &str) -> String {
    let mut s = String::from("\u{feff}");
    s.push_str(&format!("Liednutzung {from} bis {to}\n"));
    s.push_str("Titel;Autor;Copyright;CCLI-Liednummer;Anzahl\n");
    for r in rows {
        s.push_str(&format!(
            "{};{};{};{};{}\n",
            field(&r.title),
            field(&r.author),
            field(&r.copyright),
            field(&r.ccli),
            r.count
        ));
    }
    s
}

/// First and last day of a quarter (1–4).
pub fn quarter_range(year: i32, quarter: u8) -> (String, String) {
    let q = quarter.clamp(1, 4);
    let first_month = (q - 1) * 3 + 1;
    let last_month = first_month + 2;
    let last_day = if last_month == 6 || last_month == 9 {
        30
    } else {
        31
    };
    (
        format!("{year:04}-{first_month:02}-01"),
        format!("{year:04}-{last_month:02}-{last_day:02}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, ccli: &str) -> Song {
        let mut s = Song::default();
        s.set_header("Title", title);
        s.set_header("Author", "A; B");
        s.set_header("CCLI", ccli);
        s
    }

    #[test]
    fn records_once_per_day_and_reports() {
        let dir = std::env::temp_dir().join(format!("ss-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = dir.join(LOG_FILE);
        let a = song("Großer Gott", "123");
        assert!(record(&log, "2026-01-04", "10:05", &a, "a.sng").unwrap());
        assert!(!record(&log, "2026-01-04", "10:30", &a, "a.sng").unwrap());
        assert!(record(&log, "2026-01-11", "10:05", &a, "a.sng").unwrap());
        assert!(record(&log, "2026-04-01", "10:05", &song("Später", "9"), "b.sng").unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        let (from, to) = quarter_range(2026, 1);
        let rows = report(&text, &from, &to);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Großer Gott");
        assert_eq!(rows[0].author, "A; B");
        assert_eq!(rows[0].count, 2);
        let csv = report_csv(&rows, &from, &to);
        assert!(csv.contains("Großer Gott;\"A; B\";;123;2"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quarters() {
        assert_eq!(
            quarter_range(2026, 2),
            ("2026-04-01".into(), "2026-06-30".into())
        );
        assert_eq!(
            quarter_range(2026, 4),
            ("2026-10-01".into(), "2026-12-31".into())
        );
    }
}
