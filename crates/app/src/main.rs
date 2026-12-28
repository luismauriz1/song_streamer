// SPDX-License-Identifier: GPL-3.0-or-later
//! SongStreamer: presentation software for church services.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod app;
mod assets;
mod browser;
mod camera;
mod churchtools;
mod devshot;
mod docs;
mod extras;
mod fonts;
mod media;
mod menu;
mod menu_actions;
mod monitors;
mod ndi;
mod offscreen;
mod outputs;
mod playback;
mod remote;
mod render;
mod songselect;
mod stage;
mod textures;
mod ui;
mod web;
mod web_output;
mod webview;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SongStreamer")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "SongStreamer",
        options,
        Box::new(|cc| Ok(Box::new(app::SongStreamerApp::new(cc)))),
    )
}
