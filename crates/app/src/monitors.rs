// SPDX-License-Identifier: GPL-3.0-or-later
//! The connected screens, so an output can be pinned to "Bildschirm 3".

use egui::{Pos2, Vec2, pos2, vec2};

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// "Bildschirm 2: DELL U2719D (2560 × 1440)"
    pub label: String,
    /// Centre of the screen in logical (desktop) coordinates.
    pub center: Pos2,
    /// Size in logical points.
    pub size: Vec2,
}

/// All screens: the primary one first, then from left to right.
pub fn list() -> Vec<Monitor> {
    let Ok(mut all) = display_info::DisplayInfo::all() else {
        return Vec::new();
    };
    all.sort_by_key(|d| (!d.is_primary, d.x, d.y));
    // macOS reports points; Windows and Linux report pixels, which winit expects in
    // logical units of the primary screen.
    let primary_scale = all
        .iter()
        .find(|d| d.is_primary)
        .map_or(1.0, |d| d.scale_factor.max(0.5));
    all.iter()
        .enumerate()
        .map(|(i, d)| {
            let to_logical = if cfg!(target_os = "macos") {
                1.0
            } else {
                1.0 / primary_scale
            };
            let size_px = vec2(d.width as f32, d.height as f32);
            let size = size_px * to_logical;
            let min = pos2(d.x as f32, d.y as f32) * to_logical;
            let name = if d.friendly_name.trim().is_empty() {
                d.name.trim()
            } else {
                d.friendly_name.trim()
            };
            let pixels = if cfg!(target_os = "macos") {
                size_px * d.scale_factor
            } else {
                size_px
            };
            let mut label = format!("Bildschirm {}", i + 1);
            if !name.is_empty() {
                label.push_str(&format!(": {name}"));
            }
            label.push_str(&format!(" ({} × {})", pixels.x.round(), pixels.y.round()));
            if d.is_primary {
                label.push_str(" – Hauptbildschirm");
            }
            Monitor {
                label,
                center: min + size / 2.0,
                size,
            }
        })
        .collect()
}
