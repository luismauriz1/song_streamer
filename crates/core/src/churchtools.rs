// SPDX-License-Identifier: GPL-3.0-or-later
//! ChurchTools: turns the answers of its REST API into a schedule. The requests
//! themselves are made by the app; everything here works on JSON text.

use serde::Deserialize;

use crate::library::Library;
use crate::schedule::{ScheduleEntry, ScheduleItem};
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub id: i64,
    pub name: String,
    /// ISO time as ChurchTools sends it (UTC).
    pub start: String,
}

#[derive(Deserialize)]
struct Data<T> {
    data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEvent {
    id: i64,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    is_canceled: bool,
}

pub fn parse_events(json: &str) -> Result<Vec<Event>> {
    let raw: Data<Vec<RawEvent>> = serde_json::from_str(json)?;
    let mut events: Vec<Event> = raw
        .data
        .into_iter()
        .filter(|e| !e.is_canceled)
        .map(|e| Event {
            id: e.id,
            name: e.name.unwrap_or_default(),
            start: e.start_date.unwrap_or_default(),
        })
        .collect();
    events.sort_by(|a, b| a.start.cmp(&b.start));
    Ok(events)
}

#[derive(Deserialize)]
struct Agenda {
    #[serde(default)]
    items: Vec<RawItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    position: i64,
    #[serde(default)]
    song: Option<RawSong>,
    #[serde(default)]
    responsible: Option<Responsible>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSong {
    #[serde(default)]
    song_id: Option<i64>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    arrangement: Option<String>,
    #[serde(default)]
    key: Option<String>,
}

#[derive(Deserialize)]
struct Responsible {
    #[serde(default)]
    text: Option<String>,
}

/// CCLI number per song id (answer of `/events/{id}/agenda/songs`); a different or
/// missing answer just means that songs are matched by title.
pub fn parse_ccli(json: &str) -> Vec<(i64, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(list) = v["data"].as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|s| {
            let ccli = match &s["ccli"] {
                serde_json::Value::String(t) => t.trim().to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                _ => return None,
            };
            Some((s["id"].as_i64()?, ccli)).filter(|(_, c)| !c.is_empty())
        })
        .collect()
}

fn normalized(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Result of an import: the entries and the titles of songs that are not in the library.
#[derive(Debug, Default)]
pub struct Imported {
    pub entries: Vec<ScheduleEntry>,
    pub missing: Vec<String>,
}

pub fn agenda_to_schedule(
    agenda_json: &str,
    ccli: &[(i64, String)],
    library: &Library,
    main_language: u8,
) -> Result<Imported> {
    let raw: Data<Agenda> = serde_json::from_str(agenda_json)
        .map_err(|e| CoreError::format("ChurchTools-Ablauf", e.to_string()))?;
    let mut items = raw.data.items;
    items.sort_by_key(|i| i.position);
    let mut out = Imported::default();
    for item in items {
        let title = item.title.unwrap_or_default().trim().to_string();
        let mut note: Vec<String> = Vec::new();
        if let Some(r) = item
            .responsible
            .and_then(|r| r.text)
            .filter(|t| !t.trim().is_empty())
        {
            note.push(r.trim().to_string());
        }
        if let Some(n) = item.note.filter(|n| !n.trim().is_empty()) {
            note.push(n.trim().to_string());
        }
        let mut arrangement = None;
        let schedule_item = match item.song {
            Some(song) if item.kind == "song" => {
                let name = song.title.clone().unwrap_or_else(|| title.clone());
                let number = song
                    .song_id
                    .and_then(|id| ccli.iter().find(|(i, _)| *i == id))
                    .map(|(_, c)| c.as_str());
                let found = library
                    .entries
                    .iter()
                    .find(|e| number.is_some() && e.song.ccli().map(str::trim) == number)
                    .or_else(|| {
                        let want = normalized(&name);
                        library.entries.iter().find(|e| {
                            !want.is_empty()
                                && [1, 2]
                                    .iter()
                                    .any(|l| normalized(&e.song.title_in(*l)) == want)
                        })
                    });
                if let Some(k) = song.key.filter(|k| !k.trim().is_empty()) {
                    note.push(format!("Tonart {}", k.trim()));
                }
                match found.and_then(|e| Some((e, e.song.path.clone()?))) {
                    Some((entry, path)) => {
                        arrangement = song
                            .arrangement
                            .filter(|a| entry.song.arrangements().iter().any(|(n, _)| n == a));
                        ScheduleItem::Song {
                            path,
                            title: entry.song.title_in(main_language),
                        }
                    }
                    None => {
                        out.missing.push(name.clone());
                        ScheduleItem::Header {
                            title: format!("{name} (Lied fehlt)"),
                        }
                    }
                }
            }
            _ => ScheduleItem::Header { title },
        };
        let mut entry = ScheduleEntry::from(schedule_item);
        entry.note = note.join("\n");
        entry.arrangement = arrangement;
        out.entries.push(entry);
    }
    Ok(out)
}

/// `gemeinde`, `gemeinde.church.tools` or a full address → `https://…` without a slash.
/// Only https is accepted, because the token is sent along.
pub fn base_url(input: &str) -> Option<String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() || s.starts_with("http://") {
        return None;
    }
    let host = s.strip_prefix("https://").unwrap_or(s);
    let host = host.split('/').next().unwrap_or("");
    let ok = |c: char| c.is_ascii_alphanumeric() || "-.:".contains(c);
    if host.is_empty() || !host.chars().all(ok) {
        return None;
    }
    Some(if host.contains('.') {
        format!("https://{host}")
    } else {
        format!("https://{host}.church.tools")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_sorted_and_cancelled_ones_dropped() {
        let e = parse_events(
            r#"{"data":[{"id":2,"name":"Abend","startDate":"2026-12-31T18:00:00Z"},
            {"id":1,"name":"Morgen","startDate":"2026-12-28T09:00:00Z","isCanceled":false},
            {"id":3,"name":"Fällt aus","startDate":"2026-12-29T09:00:00Z","isCanceled":true}]}"#,
        )
        .unwrap();
        assert_eq!(e.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn agenda_matches_songs() {
        let mut lib = Library::default();
        for (file, title, ccli) in [("a", "Erstes Testlied", "11"), ("b", "Anderer Name", "22")] {
            let mut s = crate::sng::parse_str(&format!(
                "#Title={title}\n#CCLI={ccli}\n#Arrangement=Kurz:Vers 1\n---\nVers 1\nText\n"
            ));
            s.path = Some(format!("/x/{file}.sng").into());
            lib.upsert(s);
        }
        let agenda = r#"{"data":{"id":1,"items":[
          {"position":3,"type":"song","title":"Lied","song":{"songId":7,"title":"Zweites Testlied","arrangement":"Kurz","key":"D"}},
          {"position":1,"type":"header","title":"Beginn"},
          {"position":2,"type":"song","title":"Lied","note":"leise","song":{"songId":5,"title":"Erstes Testlied!","arrangement":"Standard","key":null}},
          {"position":4,"type":"text","title":"Predigt","responsible":{"persons":[],"text":"Pastorin"}},
          {"position":5,"type":"song","title":"Lied","song":{"songId":9,"title":"Unbekannt"}},
          {"position":6,"type":"song","title":"Freies Lied","song":null}]}}"#;
        let ccli = parse_ccli(r#"{"data":[{"id":7,"ccli":"22"},{"id":9,"ccli":null}]}"#);
        let r = agenda_to_schedule(agenda, &ccli, &lib, 1).unwrap();
        assert_eq!(r.entries.len(), 6);
        assert_eq!(r.entries[0].title(), "Beginn");
        assert_eq!(r.entries[1].title(), "Erstes Testlied");
        assert_eq!(r.entries[1].note, "leise");
        assert_eq!(r.entries[1].arrangement, None);
        assert_eq!(r.entries[2].title(), "Anderer Name");
        assert_eq!(r.entries[2].arrangement.as_deref(), Some("Kurz"));
        assert_eq!(r.entries[3].note, "Pastorin");
        assert_eq!(r.missing, ["Unbekannt"]);
    }

    #[test]
    fn addresses() {
        assert_eq!(
            base_url("gemeinde").as_deref(),
            Some("https://gemeinde.church.tools")
        );
        assert_eq!(
            base_url("https://ct.example.org/?q=x").as_deref(),
            Some("https://ct.example.org")
        );
        assert_eq!(base_url("http://ct.example.org"), None);
        assert_eq!(base_url("a b"), None);
    }
}
