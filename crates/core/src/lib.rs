// SPDX-License-Identifier: GPL-3.0-or-later
//! SongStreamer core: data model, file formats and presentation logic.
//! Contains no GUI code so everything here can be unit-tested.

pub mod autosave;
pub mod bible;
pub mod chords;
pub mod churchtools;
pub mod clock;
pub mod design;
pub mod documents;
pub mod history;
pub mod import;
pub mod library;
pub mod messages;
pub mod package;
pub mod presentation;
pub mod schedule;
pub mod settings;
pub mod sheets;
pub mod slides;
pub mod sng;
pub mod song;
pub mod songselect;
pub mod update;
pub mod usage;
pub mod webpage;

use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("Datei {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("Ungültiges Format in {context}: {message}")]
    Format { context: String, message: String },
    #[error("Bibelstelle nicht verstanden: {0}")]
    Reference(String),
    /// Not an error: the item is still being prepared (e.g. a document is rendering).
    #[error("{0}")]
    Pending(String),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl CoreError {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        CoreError::Io {
            path: path.into(),
            source,
        }
    }
    pub fn format(context: impl Into<String>, message: impl Into<String>) -> Self {
        CoreError::Format {
            context: context.into(),
            message: message.into(),
        }
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
