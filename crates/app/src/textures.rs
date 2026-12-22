// SPDX-License-Identifier: GPL-3.0-or-later
//! Image cache: file path → GPU texture. Failed loads are remembered so we do not retry every frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};

#[derive(Default)]
pub struct TextureCache {
    textures: HashMap<PathBuf, Option<TextureHandle>>,
}

impl TextureCache {
    pub fn get(&mut self, ctx: &Context, path: &Path) -> Option<TextureHandle> {
        self.textures
            .entry(path.to_path_buf())
            .or_insert_with(|| load(ctx, path))
            .clone()
    }

    pub fn clear(&mut self) {
        self.textures.clear();
    }
}

fn load(ctx: &Context, path: &Path) -> Option<TextureHandle> {
    let img = image::open(path).ok()?;
    // Limit size so huge photos do not exhaust GPU memory.
    let img = if img.width() > 3840 || img.height() > 2160 {
        img.resize(3840, 2160, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(path.to_string_lossy(), color, TextureOptions::LINEAR))
}
