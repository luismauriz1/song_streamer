// SPDX-License-Identifier: GPL-3.0-or-later
//! Service schedule ("Ablaufplan"): own JSON format plus import of SongBeamer `.col` files.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::Library;
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ScheduleItem {
    Song {
        path: PathBuf,
        title: String,
    },
    Bible {
        reference: String,
        bible: PathBuf,
        /// Second translation shown underneath (like a song translation).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parallel: Option<PathBuf>,
    },
    Image {
        path: PathBuf,
        title: String,
    },
    Text {
        title: String,
        body: String,
    },
    Header {
        title: String,
    },
    /// Large clock and date, e.g. before the service starts.
    Clock {
        title: String,
    },
    /// PDF or presentation (PowerPoint, Keynote, Impress); every page is a slide.
    Document {
        path: PathBuf,
        title: String,
    },
    /// Live video from a camera or virtual camera (e.g. OBS Virtual Camera).
    Camera {
        device: String,
        title: String,
    },
    /// Web page or YouTube video, shown live and operated from the main window.
    Web {
        url: String,
        title: String,
    },
    /// Several images; optionally advancing automatically (and looping).
    Slideshow {
        paths: Vec<PathBuf>,
        title: String,
        /// Seconds per image; 0 = advance by hand.
        #[serde(default)]
        seconds: u32,
    },
    /// Video file, played on the outputs when live.
    Video {
        path: PathBuf,
        title: String,
        #[serde(default)]
        looped: bool,
        #[serde(default)]
        muted: bool,
        /// Go to the next slide when the video has ended.
        #[serde(default)]
        auto_next: bool,
    },
    /// Music: starts when live and keeps playing in the background.
    Audio {
        path: PathBuf,
        title: String,
        #[serde(default)]
        looped: bool,
    },
    /// Countdown for the congregation ("Gottesdienst beginnt in 4:32").
    Countdown {
        title: String,
        /// Time of day "HH:MM"; empty = `minutes` from the moment it goes live.
        #[serde(default)]
        until: String,
        #[serde(default)]
        minutes: u32,
        #[serde(default)]
        auto_next: bool,
    },
    /// Slides made with the slide designer.
    Design {
        title: String,
        slides: Vec<crate::design::DesignSlide>,
    },
}

/// One line of the schedule: the item plus settings every kind of item can have.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleEntry {
    #[serde(flatten)]
    pub item: ScheduleItem,
    /// Note for the operator (never shown to the congregation).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Name of the arrangement used for this song (empty = the song's own order).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrangement: Option<String>,
    /// Name of the design template used for this item (none = standard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
}

impl From<ScheduleItem> for ScheduleEntry {
    fn from(item: ScheduleItem) -> Self {
        ScheduleEntry {
            item,
            note: String::new(),
            arrangement: None,
            template: None,
        }
    }
}

impl std::ops::Deref for ScheduleEntry {
    type Target = ScheduleItem;
    fn deref(&self) -> &ScheduleItem {
        &self.item
    }
}

impl std::ops::DerefMut for ScheduleEntry {
    fn deref_mut(&mut self) -> &mut ScheduleItem {
        &mut self.item
    }
}

impl ScheduleItem {
    pub fn title(&self) -> String {
        match self {
            ScheduleItem::Song { title, .. }
            | ScheduleItem::Image { title, .. }
            | ScheduleItem::Text { title, .. }
            | ScheduleItem::Header { title }
            | ScheduleItem::Clock { title }
            | ScheduleItem::Document { title, .. }
            | ScheduleItem::Camera { title, .. }
            | ScheduleItem::Web { title, .. }
            | ScheduleItem::Slideshow { title, .. }
            | ScheduleItem::Video { title, .. }
            | ScheduleItem::Audio { title, .. }
            | ScheduleItem::Countdown { title, .. }
            | ScheduleItem::Design { title, .. } => title.clone(),
            ScheduleItem::Bible { reference, .. } => reference.clone(),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            ScheduleItem::Song { .. } => "♪",
            ScheduleItem::Bible { .. } => "✝",
            ScheduleItem::Image { .. } => "▣",
            ScheduleItem::Text { .. } => "¶",
            ScheduleItem::Header { .. } => "—",
            ScheduleItem::Clock { .. } => "◷",
            ScheduleItem::Document { .. } => "▤",
            ScheduleItem::Camera { .. } => "◉",
            ScheduleItem::Web { .. } => "🌐",
            ScheduleItem::Slideshow { .. } => "▦",
            ScheduleItem::Video { .. } => "▶",
            ScheduleItem::Audio { .. } => "🔊",
            ScheduleItem::Countdown { .. } => "⏱",
            ScheduleItem::Design { .. } => "✏",
        }
    }

    /// Kind of the item in words, e.g. for the printed running order.
    pub fn kind_name(&self) -> &'static str {
        match self {
            ScheduleItem::Song { .. } => "Lied",
            ScheduleItem::Bible { .. } => "Bibel",
            ScheduleItem::Image { .. } => "Bild",
            ScheduleItem::Text { .. } => "Text",
            ScheduleItem::Header { .. } => "",
            ScheduleItem::Clock { .. } => "Uhr",
            ScheduleItem::Document { .. } => "Präsentation",
            ScheduleItem::Camera { .. } => "Kamera",
            ScheduleItem::Web { .. } => "Internetseite",
            ScheduleItem::Slideshow { .. } => "Diashow",
            ScheduleItem::Video { .. } => "Video",
            ScheduleItem::Audio { .. } => "Musik",
            ScheduleItem::Countdown { .. } => "Countdown",
            ScheduleItem::Design { .. } => "Eigene Folien",
        }
    }

    pub fn is_presentable(&self) -> bool {
        !matches!(self, ScheduleItem::Header { .. })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub version: u32,
    pub items: Vec<ScheduleEntry>,
}

impl Schedule {
    pub fn load(path: &Path) -> Result<Schedule> {
        let text = std::fs::read_to_string(path).map_err(|e| CoreError::io(path, e))?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut copy = self.clone();
        copy.version = 1;
        let text = serde_json::to_string_pretty(&copy)?;
        // Write a new file and swap it in: a crash never leaves half a schedule.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".neu");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, text).map_err(|e| CoreError::io(&tmp, e))?;
        std::fs::rename(&tmp, path).map_err(|e| CoreError::io(path, e))
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if from < self.items.len() && to < self.items.len() && from != to {
            let item = self.items.remove(from);
            self.items.insert(to, item);
        }
    }
}

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff"];

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
}

/// File types the video decoder is offered.
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "avi", "webm", "wmv", "mpg", "mpeg", "ts", "flv",
];
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "m4a", "aac", "flac", "ogg", "wav"];

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| list.contains(&e.as_str()))
}

pub fn is_video_path(path: &Path) -> bool {
    has_extension(path, VIDEO_EXTENSIONS)
}

pub fn is_audio_path(path: &Path) -> bool {
    has_extension(path, AUDIO_EXTENSIONS)
}

/// Import a SongBeamer `.col` schedule. Songs are matched by file name in the library;
/// unknown entries become headers so nothing is silently lost.
pub fn import_col(text: &str, library: &Library) -> Schedule {
    let mut schedule = Schedule {
        version: 1,
        items: Vec::new(),
    };
    for item in parse_col_items(text) {
        let caption = item.caption.unwrap_or_default();
        let entry = match item.file_name {
            Some(file) => {
                // Windows paths: use the last path segment.
                let name = file.rsplit(['\\', '/']).next().unwrap_or(&file).to_string();
                let path = PathBuf::from(&name);
                let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase());
                if ext.as_deref() == Some("sng") {
                    match library.find_by_file_name(&name) {
                        Some(song) => ScheduleItem::Song {
                            path: song.path.clone().unwrap_or_default(),
                            title: if caption.is_empty() {
                                song.title()
                            } else {
                                caption
                            },
                        },
                        None => ScheduleItem::Header {
                            title: format!(
                                "{} (Lied fehlt: {name})",
                                if caption.is_empty() { &name } else { &caption }
                            ),
                        },
                    }
                } else if is_image_path(&path) {
                    let full = PathBuf::from(file.replace('\\', "/"));
                    ScheduleItem::Image {
                        title: if caption.is_empty() { name } else { caption },
                        path: full,
                    }
                } else if is_video_path(&path) {
                    ScheduleItem::Video {
                        title: if caption.is_empty() { name } else { caption },
                        path: PathBuf::from(file.replace('\\', "/")),
                        looped: false,
                        muted: false,
                        auto_next: false,
                    }
                } else if is_audio_path(&path) {
                    ScheduleItem::Audio {
                        title: if caption.is_empty() { name } else { caption },
                        path: PathBuf::from(file.replace('\\', "/")),
                        looped: false,
                    }
                } else {
                    ScheduleItem::Header {
                        title: if caption.is_empty() { name } else { caption },
                    }
                }
            }
            None => ScheduleItem::Header { title: caption },
        };
        schedule.items.push(entry.into());
    }
    schedule
}

#[derive(Debug, Default, PartialEq)]
struct ColItem {
    caption: Option<String>,
    file_name: Option<String>,
}

fn parse_col_items(text: &str) -> Vec<ColItem> {
    let mut items = Vec::new();
    let mut current: Option<ColItem> = None;
    // Values can continue on the next line when it ends with '+'.
    let mut pending: Option<(String, String)> = None;

    let finish_value = |key: &str, value: &str, current: &mut Option<ColItem>| {
        if let Some(item) = current.as_mut() {
            let v = parse_delphi_string(value);
            match key.to_ascii_lowercase().as_str() {
                "caption" => item.caption = Some(v),
                "filename" => item.file_name = Some(v),
                _ => {}
            }
        }
    };

    for raw in text.lines() {
        let line = raw.trim();
        if let Some((key, mut value)) = pending.take() {
            value.push_str(line);
            if line.ends_with('+') {
                pending = Some((key, value));
            } else {
                finish_value(&key, &value, &mut current);
            }
            continue;
        }
        if line.eq_ignore_ascii_case("item") {
            current = Some(ColItem::default());
        } else if line.eq_ignore_ascii_case("end") || line.eq_ignore_ascii_case("end>") {
            if let Some(item) = current.take() {
                items.push(item);
            }
        } else if let Some((key, value)) = line.split_once(" = ") {
            let key = key.trim().to_string();
            let value = value.trim().to_string();
            if value.ends_with('+') {
                pending = Some((key, value));
            } else {
                finish_value(&key, &value, &mut current);
            }
        }
    }
    items
}

/// Decode a Delphi string expression: `'abc'`, `''` = quote, `#252` = char code, `+` joins.
fn parse_delphi_string(expr: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\'' => {
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            out.push('\'');
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    out.push(chars[i]);
                    i += 1;
                }
            }
            '#' => {
                i += 1;
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let code: String = chars[start..i].iter().collect();
                if let Some(c) = code.parse::<u32>().ok().and_then(char::from_u32) {
                    out.push(c);
                }
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sng;

    #[test]
    fn decodes_delphi_strings() {
        assert_eq!(parse_delphi_string("'Gr'#252'n'"), "Grün");
        assert_eq!(parse_delphi_string("'It''s'"), "It's");
        assert_eq!(parse_delphi_string("'ab' +"), "ab");
        assert_eq!(parse_delphi_string("#8364"), "€");
    }

    const COL: &str = "object AblaufPlanItems: TAblaufPlanItems\r\n  items = <\r\n    item\r\n      Caption = 'Begr'#252#223'ung'\r\n      Color = clBlue\r\n    end\r\n    item\r\n      Caption = 'Mein Lied'\r\n      FileName = 'C:\\Lieder\\mein lied.sng'\r\n    end\r\n    item\r\n      Caption = 'Sehr langer ' +\r\n        'Titel'\r\n      FileName = 'Fehlt.sng'\r\n    end\r\n    item\r\n      FileName = 'Bilder\\Logo.png'\r\n    end>\r\nend\r\n";

    #[test]
    fn imports_col() {
        let mut lib = Library::default();
        let mut song = sng::parse_str("#Title=Mein Lied\n---\nText\n");
        song.path = Some(PathBuf::from("/x/Mein Lied.sng"));
        lib.upsert(song);
        let s = import_col(COL, &lib);
        assert_eq!(s.items.len(), 4);
        assert_eq!(
            s.items[0].item,
            ScheduleItem::Header {
                title: "Begrüßung".into()
            }
        );
        assert!(
            matches!(&s.items[1].item, ScheduleItem::Song { title, .. } if title == "Mein Lied")
        );
        assert!(
            matches!(&s.items[2].item, ScheduleItem::Header { title } if title.starts_with("Sehr langer Titel"))
        );
        assert!(
            matches!(&s.items[3].item, ScheduleItem::Image { title, .. } if title == "Logo.png")
        );
    }

    #[test]
    fn json_round_trip() {
        let s = Schedule {
            version: 1,
            items: vec![
                ScheduleItem::Header {
                    title: "Anfang".into(),
                }
                .into(),
                ScheduleItem::Text {
                    title: "Info".into(),
                    body: "a\n\nb".into(),
                }
                .into(),
            ],
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"type\":\"header\""));
        assert_eq!(serde_json::from_str::<Schedule>(&json).unwrap(), s);
        // Empty extras are not written, so older versions can still read the file.
        assert!(!json.contains("note") && !json.contains("template"));
        let mut s = s;
        s.items[0].note = "leise".into();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Schedule>(&json).unwrap(), s);
    }
}
