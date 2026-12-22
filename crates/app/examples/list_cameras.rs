// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists the cameras SongStreamer can see (webcams, capture cards, OBS Virtual Camera).
//!
//! cargo run -p songstreamer --example list_cameras

fn main() {
    match nokhwa::query(nokhwa::utils::ApiBackend::Auto) {
        Ok(list) if list.is_empty() => println!("Keine Kamera gefunden."),
        Ok(list) => {
            for c in list {
                println!("• {}  ({})", c.human_name(), c.description());
            }
        }
        Err(e) => println!("Fehler bei der Abfrage: {e}"),
    }
}
