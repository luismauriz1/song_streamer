// SPDX-License-Identifier: GPL-3.0-or-later
//! Font setup: a user-chosen TTF/OTF, otherwise a well readable system sans-serif.

use std::path::Path;

use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{FontData, FontFamily};

const SYSTEM_FONTS: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
];

/// Install the projection font. Falls back to egui's built-in font if nothing is found.
pub fn apply(ctx: &egui::Context, custom: Option<&Path>) {
    let candidates = custom
        .into_iter()
        .map(Path::to_path_buf)
        .chain(SYSTEM_FONTS.iter().map(Into::into));
    for path in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            ctx.add_font(FontInsert::new(
                "projection",
                FontData::from_owned(bytes),
                vec![InsertFontFamily {
                    family: FontFamily::Proportional,
                    priority: FontPriority::Highest,
                }],
            ));
            return;
        }
    }
}
