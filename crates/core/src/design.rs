// SPDX-License-Identifier: GPL-3.0-or-later
//! Freely designed slides: text boxes, shapes and pictures at any position.
//! Positions and sizes are fractions of the slide (0–1), text sizes are pixels of a
//! 1080 px high picture, so a slide looks the same on every output.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// What a clock element shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ClockShow {
    #[default]
    Time,
    Date,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ElementKind {
    Text {
        text: String,
        size: f32,
        color: [u8; 3],
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        shadow: bool,
    },
    Rect {
        color: [u8; 3],
        /// Corner radius in pixels @1080p.
        #[serde(default)]
        radius: f32,
    },
    Ellipse {
        color: [u8; 3],
    },
    Image {
        path: PathBuf,
        /// Fill the frame (cropping) instead of showing the whole picture.
        #[serde(default)]
        cover: bool,
    },
    /// Running clock; the date is smaller when it stands below the time.
    Clock {
        #[serde(default)]
        show: ClockShow,
        #[serde(default)]
        seconds: bool,
        size: f32,
        color: [u8; 3],
        #[serde(default)]
        align: TextAlign,
        #[serde(default)]
        shadow: bool,
    },
}

impl ElementKind {
    pub fn name(&self) -> &'static str {
        match self {
            ElementKind::Text { .. } => "Text",
            ElementKind::Rect { .. } => "Rechteck",
            ElementKind::Ellipse { .. } => "Ellipse",
            ElementKind::Image { .. } => "Bild",
            ElementKind::Clock { .. } => "Uhr",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// x, y, width, height as fractions of the slide.
    pub rect: [f32; 4],
    /// 0 = invisible, 1 = solid.
    #[serde(default = "one")]
    pub opacity: f32,
    #[serde(flatten)]
    pub kind: ElementKind,
}

fn one() -> f32 {
    1.0
}

impl Element {
    pub fn new(rect: [f32; 4], kind: ElementKind) -> Self {
        Element {
            rect,
            opacity: 1.0,
            kind,
        }
    }

    pub fn text(rect: [f32; 4], text: &str, size: f32, align: TextAlign) -> Self {
        Element::new(
            rect,
            ElementKind::Text {
                text: text.into(),
                size,
                color: [255, 255, 255],
                align,
                shadow: true,
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesignSlide {
    pub name: String,
    pub background: [u8; 3],
    /// Picture or video behind all elements.
    pub background_image: Option<PathBuf>,
    /// Painted in this order: the last one is on top.
    pub elements: Vec<Element>,
}

impl Default for DesignSlide {
    fn default() -> Self {
        DesignSlide {
            name: String::new(),
            background: [10, 20, 45],
            background_image: None,
            elements: Vec::new(),
        }
    }
}

impl DesignSlide {
    /// Something on the slide changes with the time of day.
    pub fn has_clock(&self) -> bool {
        self.elements.iter().any(|e| match &e.kind {
            ElementKind::Clock { .. } => true,
            ElementKind::Text { text, .. } => {
                text.contains("{Uhrzeit}") || text.contains("{Datum}")
            }
            _ => false,
        })
    }

    /// All text of the slide, top to bottom (stage view, web view, text file).
    pub fn plain_text(&self) -> String {
        let mut texts: Vec<(f32, &str)> = self
            .elements
            .iter()
            .filter_map(|e| match &e.kind {
                ElementKind::Text { text, .. } if !text.trim().is_empty() => {
                    Some((e.rect[1], text.trim()))
                }
                _ => None,
            })
            .collect();
        texts.sort_by(|a, b| a.0.total_cmp(&b.0));
        texts
            .into_iter()
            .map(|(_, t)| t)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Starting points offered by the designer.
    pub fn presets() -> Vec<(&'static str, DesignSlide)> {
        let slide = |elements| DesignSlide {
            elements,
            ..Default::default()
        };
        let bar = |rect| {
            Element::new(
                rect,
                ElementKind::Rect {
                    color: [230, 160, 50],
                    radius: 0.0,
                },
            )
        };
        vec![
            ("Leer", slide(vec![])),
            (
                "Titel",
                slide(vec![
                    Element::text([0.08, 0.32, 0.84, 0.2], "Titel", 130.0, TextAlign::Center),
                    bar([0.42, 0.55, 0.16, 0.008]),
                    Element::text(
                        [0.08, 0.6, 0.84, 0.12],
                        "Untertitel",
                        60.0,
                        TextAlign::Center,
                    ),
                ]),
            ),
            (
                "Titel und Text",
                slide(vec![
                    Element::text(
                        [0.07, 0.08, 0.86, 0.14],
                        "Überschrift",
                        90.0,
                        TextAlign::Left,
                    ),
                    bar([0.07, 0.23, 0.12, 0.008]),
                    Element::text(
                        [0.07, 0.29, 0.86, 0.6],
                        "• Erster Punkt\n• Zweiter Punkt\n• Dritter Punkt",
                        60.0,
                        TextAlign::Left,
                    ),
                ]),
            ),
            (
                "Text neben Fläche",
                slide(vec![
                    Element::new(
                        [0.0, 0.0, 0.38, 1.0],
                        ElementKind::Rect {
                            color: [35, 70, 120],
                            radius: 0.0,
                        },
                    ),
                    Element::text([0.03, 0.4, 0.32, 0.2], "Thema", 90.0, TextAlign::Center),
                    Element::text([0.43, 0.3, 0.52, 0.5], "Text", 60.0, TextAlign::Left),
                ]),
            ),
        ]
    }
}

/// Round a coordinate to a guide line (edges, centre, thirds) if it is close to one.
pub fn snap(value: f32, guides: &[f32], tolerance: f32) -> f32 {
    guides
        .iter()
        .copied()
        .filter(|g| (g - value).abs() <= tolerance)
        .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
        .unwrap_or(value)
}

/// Move a frame and snap its left edge, centre or right edge to the slide.
pub fn snap_axis(start: f32, len: f32) -> f32 {
    const T: f32 = 0.012;
    let guides = [0.0, 0.5, 1.0];
    for (offset, at) in [(len / 2.0, 0.5f32), (0.0, 0.0), (len, 1.0)] {
        if (start + offset - at).abs() <= T {
            return at - offset;
        }
    }
    snap(start, &guides, T)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_defaults() {
        for (_, s) in DesignSlide::presets() {
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(serde_json::from_str::<DesignSlide>(&json).unwrap(), s);
        }
        let e: Element =
            serde_json::from_str(r#"{"rect":[0,0,1,1],"kind":"ellipse","color":[1,2,3]}"#).unwrap();
        assert_eq!(e.opacity, 1.0);
    }

    #[test]
    fn clock_element() {
        let e: Element = serde_json::from_str(
            r#"{"rect":[0,0,1,1],"kind":"clock","size":100.0,"color":[1,2,3]}"#,
        )
        .unwrap();
        assert!(matches!(
            e.kind,
            ElementKind::Clock {
                show: ClockShow::Time,
                seconds: false,
                ..
            }
        ));
        let mut s = DesignSlide::default();
        assert!(!s.has_clock());
        s.elements.push(e);
        assert!(s.has_clock());
        assert_eq!(s.plain_text(), "");
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<DesignSlide>(&json).unwrap(), s);
    }

    #[test]
    fn text_is_read_from_top_to_bottom() {
        let s = DesignSlide {
            elements: vec![
                Element::text([0.0, 0.5, 1.0, 0.1], "unten", 10.0, TextAlign::Left),
                Element::text([0.0, 0.1, 1.0, 0.1], "oben", 10.0, TextAlign::Left),
            ],
            ..Default::default()
        };
        assert_eq!(s.plain_text(), "oben\nunten");
    }

    #[test]
    fn snapping() {
        assert!((snap_axis(0.255, 0.5) - 0.25).abs() < 1e-6); // centred
        assert_eq!(snap_axis(0.005, 0.3), 0.0);
        assert!((snap_axis(0.695, 0.3) - 0.7).abs() < 1e-6);
        assert_eq!(snap_axis(0.13, 0.3), 0.13);
    }
}
