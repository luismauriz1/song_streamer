// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns schedule items into a flat list of displayable slides.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::bible::{self, Bible};
use crate::library::Library;
use crate::schedule::{ScheduleEntry, ScheduleItem};
use crate::settings::Settings;
use crate::sng;
use crate::song::Song;
use crate::{CoreError, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum SlideKind {
    Text {
        primary: Vec<String>,
        translation: Vec<String>,
    },
    Image(PathBuf),
    /// Large clock with date.
    Clock,
    /// Live camera image; the string is the device name.
    Camera(String),
    /// Live web page; the string is the address.
    Web(String),
    Video {
        path: PathBuf,
        looped: bool,
        muted: bool,
    },
    /// Large countdown under the title.
    Countdown {
        until: String,
        minutes: u32,
    },
    /// Freely designed slide.
    Design(crate::design::DesignSlide),
    /// Music starts; the picture shows only the background.
    Audio {
        path: PathBuf,
        looped: bool,
    },
}

impl Default for SlideKind {
    fn default() -> Self {
        SlideKind::Text {
            primary: Vec::new(),
            translation: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SlideContent {
    /// Short label for the slide tile, e.g. "Strophe 1" or "Johannes 3,16".
    pub label: String,
    /// Song part name ("" for non-songs); used for jump keys.
    pub part: String,
    pub kind: SlideKind,
    /// Copyright line, shown on the first slide of a song.
    pub footer: Option<String>,
    /// Main text with chords (`[G]text`) for the stage view; empty without chords.
    pub chords: Vec<String>,
    /// Item-specific background that overrides the theme.
    pub background: Option<PathBuf>,
    /// Name of the design template chosen for the item.
    pub template: Option<String>,
}

/// Lazily loaded bibles, keyed by file path.
#[derive(Default)]
pub struct BibleCache {
    bibles: HashMap<PathBuf, std::sync::Arc<Bible>>,
}

impl BibleCache {
    pub fn get(&mut self, path: &Path) -> Result<std::sync::Arc<Bible>> {
        if !self.bibles.contains_key(path) {
            let bible = Bible::load(path)?;
            self.bibles
                .insert(path.to_path_buf(), std::sync::Arc::new(bible));
        }
        Ok(self.bibles[path].clone())
    }
}

pub struct Sources<'a> {
    pub library: &'a Library,
    pub bibles: &'a mut BibleCache,
    pub settings: &'a Settings,
    /// Where rendered document pages are cached.
    pub cache_dir: &'a Path,
}

pub fn build(entry: &ScheduleEntry, src: &mut Sources) -> Result<Vec<SlideContent>> {
    let mut slides = build_item(entry, src)?;
    if entry.template.is_some() {
        for s in &mut slides {
            s.template = entry.template.clone();
        }
    }
    Ok(slides)
}

fn build_item(entry: &ScheduleEntry, src: &mut Sources) -> Result<Vec<SlideContent>> {
    match &entry.item {
        ScheduleItem::Song { path, .. } => {
            let loaded;
            let song = match src.library.get_by_path(path) {
                Some(s) => s,
                None => {
                    loaded = sng::load(path)?;
                    &loaded
                }
            };
            Ok(song_slides(
                song,
                src.settings,
                entry.arrangement.as_deref(),
            ))
        }
        ScheduleItem::Bible {
            reference,
            bible,
            parallel,
        } => {
            let r = bible::parse_reference(reference)?;
            let b = src.bibles.get(bible)?;
            let verses = b.lookup(&r)?;
            let mut name = b.name.clone();
            let second = match parallel {
                Some(p) if p != bible => Some(src.bibles.get(p)?),
                _ => None,
            };
            if let Some(p) = &second {
                name = format!("{name} / {}", p.name);
            }
            // Two translations share a slide, so each gets half the text.
            let max = if second.is_some() {
                src.settings.bible_slide_chars / 2
            } else {
                src.settings.bible_slide_chars
            };
            Ok(bible::split_into_slides(r.book, &verses, max.max(60))
                .into_iter()
                .map(|s| {
                    let translation = second
                        .as_ref()
                        .and_then(|p| p.passage_text(&s.reference))
                        .map(|t| vec![t])
                        .unwrap_or_default();
                    SlideContent {
                        label: s.label.clone(),
                        part: String::new(),
                        kind: SlideKind::Text {
                            primary: vec![s.text],
                            translation,
                        },
                        footer: Some(format!("{} ({name})", s.label)),
                        ..Default::default()
                    }
                })
                .collect())
        }
        ScheduleItem::Image { path, title } => {
            if !path.exists() {
                return Err(CoreError::format(
                    title.clone(),
                    format!("Bild fehlt: {}", path.display()),
                ));
            }
            Ok(vec![SlideContent {
                label: title.clone(),
                part: String::new(),
                kind: SlideKind::Image(path.clone()),
                ..Default::default()
            }])
        }
        ScheduleItem::Text { title, body } => Ok(text_slides(title, body)),
        ScheduleItem::Header { .. } => Ok(Vec::new()),
        ScheduleItem::Clock { title } => Ok(vec![SlideContent {
            label: title.clone(),
            part: String::new(),
            kind: SlideKind::Clock,
            ..Default::default()
        }]),
        ScheduleItem::Slideshow { paths, title, .. } => {
            let slides: Vec<SlideContent> = paths
                .iter()
                .filter(|p| p.exists())
                .map(|p| SlideContent {
                    label: p
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    part: String::new(),
                    kind: SlideKind::Image(p.clone()),
                    ..Default::default()
                })
                .collect();
            if slides.is_empty() {
                return Err(CoreError::format(
                    title.clone(),
                    "Keine der Bilddateien gefunden",
                ));
            }
            Ok(slides)
        }
        ScheduleItem::Video {
            path,
            title,
            looped,
            muted,
            ..
        } => {
            require_file(path, title)?;
            Ok(vec![SlideContent {
                label: title.clone(),
                kind: SlideKind::Video {
                    path: path.clone(),
                    looped: *looped,
                    muted: *muted,
                },
                ..Default::default()
            }])
        }
        ScheduleItem::Audio {
            path,
            title,
            looped,
        } => {
            require_file(path, title)?;
            Ok(vec![SlideContent {
                label: title.clone(),
                kind: SlideKind::Audio {
                    path: path.clone(),
                    looped: *looped,
                },
                ..Default::default()
            }])
        }
        ScheduleItem::Countdown {
            title,
            until,
            minutes,
            ..
        } => Ok(vec![SlideContent {
            label: title.clone(),
            kind: SlideKind::Countdown {
                until: until.clone(),
                minutes: *minutes,
            },
            ..Default::default()
        }]),
        ScheduleItem::Design { slides, .. } => Ok(slides
            .iter()
            .enumerate()
            .map(|(i, s)| SlideContent {
                label: match s.name.trim() {
                    "" => format!("Folie {}", i + 1),
                    n => n.to_string(),
                },
                kind: SlideKind::Design(s.clone()),
                ..Default::default()
            })
            .collect()),
        ScheduleItem::Camera { device, title } => Ok(vec![SlideContent {
            label: title.clone(),
            part: String::new(),
            kind: SlideKind::Camera(device.clone()),
            ..Default::default()
        }]),
        ScheduleItem::Web { url, title } => Ok(vec![SlideContent {
            label: title.clone(),
            kind: SlideKind::Web(url.clone()),
            ..Default::default()
        }]),
        ScheduleItem::Document { path, title } => {
            if !path.exists() {
                return Err(CoreError::format(
                    title.clone(),
                    format!("Datei fehlt: {}", path.display()),
                ));
            }
            let pages = crate::documents::cached_pages(src.cache_dir, path)
                .ok_or_else(|| CoreError::Pending("Wird vorbereitet …".into()))?;
            let n = pages.len();
            Ok(pages
                .into_iter()
                .enumerate()
                .map(|(i, page)| SlideContent {
                    label: format!("Seite {} von {n}", i + 1),
                    part: String::new(),
                    kind: SlideKind::Image(page),
                    ..Default::default()
                })
                .collect())
        }
    }
}

fn require_file(path: &Path, title: &str) -> Result<()> {
    if path.exists() {
        Ok(())
    } else {
        Err(CoreError::format(
            title,
            format!("Datei fehlt: {}", path.display()),
        ))
    }
}

/// Copyright line: "Titel · Autor · © … · CCLI-Liednummer …".
pub fn song_footer(song: &Song, main_language: u8) -> String {
    let main = song.title_in(main_language);
    let other = song.title_in(if main_language == 1 { 2 } else { 1 });
    let mut parts = vec![if song.lang_count() >= 2 && other != main {
        format!("{main} ({other})")
    } else {
        main
    }];
    if let Some(a) = song.author() {
        parts.push(a.trim().to_string());
    }
    if let Some(t) = song.header("Translation").filter(|t| !t.trim().is_empty()) {
        parts.push(format!("Übers.: {}", t.trim()));
    }
    let nat = song
        .header("NatCopyright")
        .map(str::trim)
        .filter(|c| !c.is_empty());
    match (song.copyright().map(str::trim), nat) {
        (Some(c), Some(n)) => parts.push(format!("© {c}, dt. © {n}")),
        (Some(c), None) => parts.push(format!("© {c}")),
        (None, Some(n)) => parts.push(format!("© {n}")),
        (None, None) => {}
    }
    if let Some(n) = song.ccli() {
        parts.push(format!("CCLI-Liednummer {}", n.trim()));
    }
    parts.join(" · ")
}

pub fn song_slides(
    song: &Song,
    settings: &Settings,
    arrangement: Option<&str>,
) -> Vec<SlideContent> {
    let background = song
        .header("BackgroundImage")
        .filter(|s| !s.trim().is_empty())
        .map(|s| settings.resolve(s.trim()))
        .filter(|p| p.exists());
    let footer = song_footer(song, settings.main_language);
    let mut out = Vec::new();
    for (pi, part) in song.parts_for(arrangement).into_iter().enumerate() {
        let n = part.slides.len();
        for (si, slide) in part.slides.iter().enumerate() {
            let d = song.display_lines(slide, settings.main_language);
            let base = if part.label.is_empty() {
                format!("Teil {}", pi + 1)
            } else {
                part.label.clone()
            };
            let label = if n > 1 {
                format!("{base} ({}/{n})", si + 1)
            } else {
                base
            };
            out.push(SlideContent {
                label,
                part: part.label.clone(),
                kind: SlideKind::Text {
                    primary: d.primary,
                    translation: if settings.show_translation {
                        d.translation
                    } else {
                        vec![]
                    },
                },
                footer: None,
                background: background.clone(),
                chords: song.chord_lines(slide, settings.main_language),
                ..Default::default()
            });
        }
    }
    if let Some(first) = out.first_mut() {
        first.footer = Some(footer);
    }
    out
}

/// Free text: blank lines separate slides.
pub fn text_slides(title: &str, body: &str) -> Vec<SlideContent> {
    let chunks: Vec<Vec<String>> = body
        .replace("\r\n", "\n")
        .split("\n\n")
        .map(|c| c.lines().map(str::to_string).collect::<Vec<_>>())
        .filter(|c| c.iter().any(|l| !l.trim().is_empty()))
        .collect();
    let n = chunks.len();
    chunks
        .into_iter()
        .enumerate()
        .map(|(i, lines)| SlideContent {
            label: if n > 1 {
                format!("{title} ({}/{n})", i + 1)
            } else {
                title.to_string()
            },
            part: String::new(),
            kind: SlideKind::Text {
                primary: lines,
                translation: vec![],
            },
            ..Default::default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_slides_follow_order_and_footer() {
        let song = sng::parse_str(
            "#Title=T\n#Author=A\n#CCLI=42\n#VerseOrder=Refrain,Strophe 1,Refrain\n---\nStrophe 1\na\n--\nb\n---\nRefrain\nr\n",
        );
        let slides = song_slides(&song, &Settings::default(), None);
        let labels: Vec<_> = slides.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["Refrain", "Strophe 1 (1/2)", "Strophe 1 (2/2)", "Refrain"]
        );
        assert_eq!(
            slides[0].footer.as_deref(),
            Some("T · A · CCLI-Liednummer 42")
        );
        assert!(slides[1].footer.is_none());
        let mut song = song;
        song.set_arrangements("Kurz: Refrain\nunbrauchbar\nLang: Strophe 1, Refrain, Refrain");
        assert_eq!(song.arrangements().len(), 2);
        let kurz = song_slides(&song, &Settings::default(), Some("Kurz"));
        assert_eq!(kurz.len(), 1);
        // Unknown arrangement: the song's own order.
        assert_eq!(song_slides(&song, &Settings::default(), Some("?")).len(), 4);
    }

    #[test]
    fn text_splits_on_blank_lines() {
        let s = text_slides("Info", "Zeile 1\nZeile 2\n\n\nZweite Folie\n");
        assert_eq!(s.len(), 2);
        assert_eq!(s[1].label, "Info (2/2)");
    }
}
