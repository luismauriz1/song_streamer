// SPDX-License-Identifier: GPL-3.0-or-later
//! Prints the slides of a song or bible passage, for checking real files.
//!
//! cargo run -p songstreamer-core --example inspect -- lied.sng [hauptsprache]
//! cargo run -p songstreamer-core --example inspect -- bibel.xml "Joh 3,16-18"

use std::path::Path;

use songstreamer_core::settings::Settings;
use songstreamer_core::slides::{SlideKind, song_slides};
use songstreamer_core::{bible, sng};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first().map(Path::new) else {
        eprintln!("Aufruf: inspect <datei.sng|bibel.xml> [hauptsprache|bibelstelle]");
        std::process::exit(2);
    };
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sng"))
    {
        let song = sng::load(path).unwrap_or_else(|e| panic!("{e}"));
        let settings = Settings {
            main_language: args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1),
            ..Default::default()
        };
        println!(
            "Titel: {} | Kodierung: {:?} | Sprachen: {}",
            song.title(),
            song.encoding,
            song.lang_count()
        );
        for (i, s) in song_slides(&song, &settings, None).iter().enumerate() {
            println!("\n[{}] {}", i + 1, s.label);
            if let SlideKind::Text {
                primary,
                translation,
            } = &s.kind
            {
                for l in primary {
                    println!("    {l}");
                }
                for l in translation {
                    println!("      ~ {l}");
                }
            }
            if let Some(f) = &s.footer {
                println!("    (Fußzeile: {f})");
            }
        }
        let original = std::fs::read(path).unwrap();
        let written = sng::write(&song);
        let trim = |b: &[u8]| {
            b.iter()
                .rposition(|c| !b"\r\n".contains(c))
                .map_or(0, |i| i + 1)
        };
        let same = written[..trim(&written)] == original[..trim(&original)];
        if let Some(dump) = std::env::var_os("INSPECT_DUMP") {
            std::fs::write(dump, &written).unwrap();
        }
        println!(
            "\nZurückschreiben verlustfrei: {}",
            if same {
                "ja (bis auf Leerzeilen am Ende)"
            } else {
                "nein"
            }
        );
    } else {
        let t = std::time::Instant::now();
        let b = bible::Bible::load(path).unwrap_or_else(|e| panic!("{e}"));
        let verses: usize = b
            .books
            .iter()
            .flat_map(|bk| &bk.chapters)
            .map(|(_, v)| v.len())
            .sum();
        println!(
            "Bibel: {} | {} Bücher | {verses} Verse | geladen in {:?}",
            b.name,
            b.books.len(),
            t.elapsed()
        );
        let reference = args.get(1).map_or("Joh 3,16", String::as_str);
        let r = bible::parse_reference(reference).unwrap_or_else(|e| panic!("{e}"));
        let vs = b.lookup(&r).unwrap_or_else(|e| panic!("{e}"));
        for s in bible::split_into_slides(r.book, &vs, 350) {
            println!("\n[{}]\n    {}", s.label, s.text);
        }
    }
}
