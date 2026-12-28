// SPDX-License-Identifier: GPL-3.0-or-later
//! User settings and the projection theme, stored as JSON.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HAlign {
    Left,
    #[default]
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub background_color: [u8; 3],
    pub background_image: Option<PathBuf>,
    pub text_color: [u8; 3],
    pub translation_color: [u8; 3],
    pub outline_color: [u8; 3],
    pub outline: bool,
    pub shadow: bool,
    /// Font size in pixels relative to a 1080 px high output.
    pub font_size: f32,
    /// Translation size relative to the main text.
    pub translation_scale: f32,
    /// Margin as a fraction of the output width.
    pub margin: f32,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub show_footer: bool,
    pub transition_ms: u32,
    pub logo_image: Option<PathBuf>,
    pub logo_text: String,
    /// Clock overlay: position, size (px @1080p), date and seconds.
    pub clock_corner: Corner,
    pub clock_size: f32,
    pub clock_show_date: bool,
    pub clock_seconds: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            background_color: [10, 20, 45],
            background_image: None,
            text_color: [255, 255, 255],
            translation_color: [200, 210, 230],
            outline_color: [0, 0, 0],
            outline: true,
            shadow: true,
            font_size: 72.0,
            translation_scale: 0.7,
            margin: 0.06,
            h_align: HAlign::Center,
            v_align: VAlign::Center,
            show_footer: true,
            transition_ms: 250,
            logo_image: None,
            logo_text: "Herzlich willkommen".into(),
            clock_corner: Corner::TopRight,
            clock_size: 44.0,
            clock_show_date: true,
            clock_seconds: false,
        }
    }
}

/// A named look that can be chosen per schedule item or per output.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Template {
    pub name: String,
    pub theme: Theme,
}

/// What the stage monitor shows besides the current slide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StageLayout {
    pub chords: bool,
    pub next: bool,
    pub notes: bool,
    pub clock: bool,
    pub countdown: bool,
    /// Largest text size in percent of the standard size.
    pub text_percent: u16,
    /// Width of the current slide in percent (the rest is for the next one).
    pub split_percent: u8,
}

impl Default for StageLayout {
    fn default() -> Self {
        StageLayout {
            chords: true,
            next: true,
            notes: true,
            clock: true,
            countdown: true,
            text_percent: 100,
            split_percent: 64,
        }
    }
}

/// Where an output goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OutputKind {
    /// A window, usually fullscreen on a projector or TV.
    #[default]
    Window,
    /// A network video source (NDI®), e.g. for OBS or a video mixer.
    Ndi,
    /// A web page showing the picture, e.g. for a TV, tablet or OBS browser source.
    Web,
}

impl OutputKind {
    /// Rendered without a window.
    pub fn is_offscreen(self) -> bool {
        self != OutputKind::Window
    }
}

/// What an output shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OutputContent {
    /// Everything, exactly like the projector.
    #[default]
    Full,
    /// Only the text, on a transparent background (for keying in a stream).
    TextOnly,
    /// Text in a band at the bottom ("Bauchbinde"), transparent above.
    LowerThird,
    /// The stage view: current and next slide, clock, countdown, messages.
    Stage,
}

impl OutputContent {
    pub const ALL: [OutputContent; 4] = [
        OutputContent::Full,
        OutputContent::TextOnly,
        OutputContent::LowerThird,
        OutputContent::Stage,
    ];
    pub fn label(self) -> &'static str {
        match self {
            OutputContent::Full => "Alles (wie Beamer)",
            OutputContent::TextOnly => "Nur Text, transparent",
            OutputContent::LowerThird => "Bauchbinde unten",
            OutputContent::Stage => "Stage-Monitor (Bühne)",
        }
    }
}

/// One output: a projector window or an NDI source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputConfig {
    pub name: String,
    pub kind: OutputKind,
    pub content: OutputContent,
    /// Projection size in percent of the output (shrinks the picture if the projector
    /// image is too large).
    pub scale_percent: u8,
    /// Shift of the picture in percent of the output size (x, y).
    pub offset_percent: [i8; 2],
    /// Resolution of NDI sources and web pages.
    pub resolution: [u32; 2],
    /// Leave out background images (only the plain background colour), e.g. when the
    /// stream already has its own background.
    pub hide_background_image: bool,
    /// Layers of this output that can be left out.
    pub show_slide: bool,
    pub show_messages: bool,
    pub show_clock: bool,
    /// Design template of this output; replaces the ones chosen in the schedule.
    pub template: Option<String>,
    /// Screen for window outputs (1-based, in the order of the screen list); None = where
    /// the window was last.
    pub monitor: Option<usize>,
    /// Window outputs go fullscreen (no frame) when switched on.
    pub fullscreen: bool,
    /// Remembered window position/size (logical pixels).
    pub rect: Option<[f32; 4]>,
}

impl Default for OutputConfig {
    fn default() -> Self {
        OutputConfig {
            name: "Beamer".into(),
            kind: OutputKind::Window,
            content: OutputContent::Full,
            scale_percent: 100,
            offset_percent: [0, 0],
            resolution: [1920, 1080],
            hide_background_image: false,
            show_slide: true,
            show_messages: true,
            show_clock: true,
            template: None,
            monitor: None,
            fullscreen: false,
            rect: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub data_dir: PathBuf,
    pub theme: Theme,
    pub templates: Vec<Template>,
    /// Default bible for new bible items.
    pub bible: Option<PathBuf>,
    pub show_translation: bool,
    /// Which language of multilingual songs is the main text (1 or 2).
    pub main_language: u8,
    /// At the last slide of an item, "next" moves to the next schedule item.
    pub auto_advance_item: bool,
    pub bible_slide_chars: usize,
    pub custom_font: Option<PathBuf>,
    pub last_schedule: Option<PathBuf>,
    /// Recently used schedules, newest first.
    pub recent_schedules: Vec<PathBuf>,
    /// Remembered output window position/size (logical pixels).
    pub output_rect: Option<[f32; 4]>,
    /// Remembered stage monitor window position/size (logical pixels).
    pub stage_rect: Option<[f32; 4]>,
    pub stage: StageLayout,
    /// Message templates with placeholders in braces.
    pub messages: Vec<String>,
    /// Hide messages after this many seconds; 0 = by hand.
    pub message_seconds: u32,
    /// ChurchTools address and login token.
    pub churchtools_url: String,
    pub churchtools_token: String,
    /// All outputs (projector windows and NDI sources).
    pub outputs: Vec<OutputConfig>,
    /// Text file that always contains the live slide text (for OBS "Text from file").
    pub text_file: Option<PathBuf>,
    /// Remote control via OSC (UDP).
    pub osc_enabled: bool,
    pub osc_port: u16,
    /// Remote control via MIDI (first input device, notes/CC see docs).
    pub midi_enabled: bool,
    /// Record which songs were shown (for CCLI and VG Musikedition reports).
    pub usage_log: bool,
    /// Speaker view in the browser (phone/tablet in the same network).
    pub web_enabled: bool,
    pub web_port: u16,
    /// Empty = no password.
    pub web_password: String,
    /// The browser may switch slides, show photos etc. (otherwise view only).
    pub web_allow_control: bool,
    /// Port and password (empty = none) of the outputs shown as web pages.
    pub web_output_port: u16,
    pub web_output_password: String,
    /// Import SongSelect lyric downloads from the Downloads folder automatically.
    pub songselect_watch: bool,
    /// Put automatically imported SongSelect songs into the schedule.
    pub songselect_add_to_schedule: bool,
    /// Ask GitHub for a newer version at every start.
    pub update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            data_dir: PathBuf::new(),
            theme: Theme::default(),
            templates: Vec::new(),
            bible: None,
            show_translation: true,
            main_language: 1,
            auto_advance_item: true,
            bible_slide_chars: 350,
            custom_font: None,
            last_schedule: None,
            recent_schedules: Vec::new(),
            output_rect: None,
            stage_rect: None,
            stage: StageLayout::default(),
            messages: vec![
                "Die Eltern von {Nummer} bitte zum Kindergottesdienst".into(),
                "Bitte das Auto mit dem Kennzeichen {Kennzeichen} umparken".into(),
                "Bitte die Handys lautlos stellen".into(),
            ],
            message_seconds: 0,
            churchtools_url: String::new(),
            churchtools_token: String::new(),
            outputs: Vec::new(),
            text_file: None,
            osc_enabled: false,
            osc_port: 8000,
            midi_enabled: false,
            usage_log: true,
            web_enabled: false,
            web_port: 8080,
            web_password: String::new(),
            web_allow_control: true,
            web_output_port: 8090,
            web_output_password: String::new(),
            songselect_watch: true,
            songselect_add_to_schedule: false,
            update_check: true,
        }
    }
}

impl Settings {
    /// Remember the schedule for the next start and the list of recent ones.
    pub fn remember_schedule(&mut self, path: &Path) {
        self.last_schedule = Some(path.to_path_buf());
        self.recent_schedules.retain(|p| p != path);
        self.recent_schedules.insert(0, path.to_path_buf());
        self.recent_schedules.truncate(10);
    }

    pub fn songs_dir(&self) -> PathBuf {
        self.data_dir.join("Songs")
    }
    pub fn bibles_dir(&self) -> PathBuf {
        self.data_dir.join("Bibles")
    }
    pub fn backgrounds_dir(&self) -> PathBuf {
        self.data_dir.join("Backgrounds")
    }
    pub fn plans_dir(&self) -> PathBuf {
        self.data_dir.join("Plans")
    }

    pub fn reports_dir(&self) -> PathBuf {
        self.data_dir.join("Reports")
    }

    /// Load settings; a missing file yields defaults.
    pub fn load(path: &Path) -> Result<Settings> {
        let mut settings = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(e) => return Err(CoreError::io(path, e)),
        };
        settings.ensure_outputs();
        Ok(settings)
    }

    /// There is always at least one output; older settings had a single output window.
    pub fn ensure_outputs(&mut self) {
        if self.outputs.is_empty() {
            self.outputs.push(OutputConfig {
                rect: self.output_rect.take(),
                ..OutputConfig::default()
            });
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
            .map_err(|e| CoreError::io(path, e))
    }

    /// The look for a template name; unknown names fall back to the standard look.
    pub fn theme_for(&self, template: Option<&str>) -> &Theme {
        template
            .and_then(|n| self.templates.iter().find(|t| t.name == n))
            .map_or(&self.theme, |t| &t.theme)
    }

    /// Resolve a possibly relative (and possibly Windows-style) path against the data folder.
    pub fn resolve(&self, path: &str) -> PathBuf {
        let p = PathBuf::from(path.replace('\\', "/"));
        if p.is_absolute() {
            p
        } else {
            self.data_dir.join(p)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"show_translation": false}"#).unwrap();
        assert!(!s.show_translation);
        assert_eq!(s.theme, Theme::default());
    }

    #[test]
    fn templates_and_layers() {
        let mut s = Settings::default();
        s.templates.push(Template {
            name: "Predigt".into(),
            theme: Theme {
                font_size: 50.0,
                ..Theme::default()
            },
        });
        assert_eq!(s.theme_for(Some("Predigt")).font_size, 50.0);
        assert_eq!(s.theme_for(Some("gelöscht")), &s.theme);
        assert_eq!(s.theme_for(None), &s.theme);
        // Outputs saved by older versions show all layers.
        let o: OutputConfig = serde_json::from_str(r#"{"name":"Alt"}"#).unwrap();
        assert!(o.show_slide && o.show_messages && o.show_clock);
    }

    #[test]
    fn old_output_window_becomes_first_output() {
        let mut s: Settings =
            serde_json::from_str(r#"{"output_rect": [10.0, 20.0, 800.0, 450.0]}"#).unwrap();
        s.ensure_outputs();
        assert_eq!(s.outputs.len(), 1);
        assert_eq!(s.outputs[0].rect, Some([10.0, 20.0, 800.0, 450.0]));
        assert_eq!(s.outputs[0].kind, OutputKind::Window);
    }
}
