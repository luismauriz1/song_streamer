// SPDX-License-Identifier: GPL-3.0-or-later
//! Data folders and bundled example content for the first start.

use songstreamer_core::settings::Settings;

const SAMPLE_SONGS: &[(&str, &[u8])] = &[
    (
        "Großer Gott, wir loben dich.sng",
        include_bytes!("../../../assets/songs/grosser_gott.sng"),
    ),
    (
        "Amazing Grace.sng",
        include_bytes!("../../../assets/songs/amazing_grace.sng"),
    ),
    (
        "Demo-Lied mit Refrain.sng",
        include_bytes!("../../../assets/songs/demo_refrain.sng"),
    ),
];
const DEMO_BIBLE: &[u8] = include_bytes!("../../../assets/bibles/demo_bibel.xml");

/// Create the data folders. On first start (empty folders) copy the examples.
/// Returns a status message if something noteworthy happened.
pub fn ensure_data_dirs(settings: &Settings) -> Option<String> {
    let dirs = [
        settings.songs_dir(),
        settings.bibles_dir(),
        settings.backgrounds_dir(),
        settings.plans_dir(),
    ];
    for d in &dirs {
        if let Err(e) = std::fs::create_dir_all(d) {
            return Some(format!(
                "Ordner {} konnte nicht angelegt werden: {e}",
                d.display()
            ));
        }
    }
    let is_empty = |d: &std::path::Path| {
        std::fs::read_dir(d)
            .map(|mut r| r.next().is_none())
            .unwrap_or(false)
    };
    let mut copied = false;
    if is_empty(&settings.songs_dir()) {
        for (name, bytes) in SAMPLE_SONGS {
            let _ = std::fs::write(settings.songs_dir().join(name), bytes);
        }
        copied = true;
    }
    if is_empty(&settings.bibles_dir()) {
        let _ = std::fs::write(settings.bibles_dir().join("Demo-Bibel.xml"), DEMO_BIBLE);
        copied = true;
    }
    copied.then(|| {
        format!(
            "Willkommen! Beispieldaten wurden in {} angelegt.",
            settings.data_dir.display()
        )
    })
}
