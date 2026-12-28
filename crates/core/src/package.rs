// SPDX-License-Identifier: GPL-3.0-or-later
//! A schedule with all its files in one `.sspaket` (zip), to take it to another computer.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::design::ElementKind;
use crate::schedule::{Schedule, ScheduleItem};
use crate::{CoreError, Result};

pub const EXTENSION: &str = "sspaket";
const PLAN: &str = "ablauf.ssplan";
const SONGS: &str = "Lieder";
const FILES: &str = "Dateien";
/// Largest schedule file accepted from a package.
const MAX_PLAN: u64 = 64 * 1024 * 1024;

/// Every file the schedule needs; `true` marks songs. Bibles stay out: they are large and
/// usually protected by copyright.
fn for_each_path(schedule: &mut Schedule, mut f: impl FnMut(&mut PathBuf, bool)) {
    for entry in &mut schedule.items {
        match &mut entry.item {
            ScheduleItem::Song { path, .. } => f(path, true),
            ScheduleItem::Image { path, .. }
            | ScheduleItem::Document { path, .. }
            | ScheduleItem::Video { path, .. }
            | ScheduleItem::Audio { path, .. } => f(path, false),
            ScheduleItem::Slideshow { paths, .. } => paths.iter_mut().for_each(|p| f(p, false)),
            ScheduleItem::Design { slides, .. } => {
                for slide in slides {
                    if let Some(p) = &mut slide.background_image {
                        f(p, false);
                    }
                    for el in &mut slide.elements {
                        if let ElementKind::Image { path, .. } = &mut el.kind {
                            f(path, false);
                        }
                    }
                }
            }
            ScheduleItem::Bible { .. }
            | ScheduleItem::Text { .. }
            | ScheduleItem::Header { .. }
            | ScheduleItem::Clock { .. }
            | ScheduleItem::Camera { .. }
            | ScheduleItem::Web { .. }
            | ScheduleItem::Countdown { .. } => {}
        }
    }
}

fn zip_error(path: &Path, e: impl std::fmt::Display) -> CoreError {
    CoreError::format(path.display().to_string(), e.to_string())
}

/// "bild.jpg" → "Dateien/bild (2).jpg" until the name is free (ignoring case, as Windows does).
fn free_name(folder: &str, name: &str, used: &mut HashSet<String>) -> String {
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut candidate = format!("{folder}/{name}");
    let mut n = 2;
    while !used.insert(candidate.to_lowercase()) {
        candidate = format!("{folder}/{stem} ({n}){ext}");
        n += 1;
    }
    candidate
}

/// Write the package. Returns files that were missing and are therefore not included.
pub fn export(schedule: &Schedule, target: &Path) -> Result<Vec<PathBuf>> {
    let tmp = target.with_extension("sspaket.neu");
    let result = write_package(schedule, &tmp).and_then(|missing| {
        std::fs::rename(&tmp, target).map_err(|e| CoreError::io(target, e))?;
        Ok(missing)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_package(schedule: &Schedule, target: &Path) -> Result<Vec<PathBuf>> {
    let mut plan = schedule.clone();
    plan.version = 1;
    let mut names: HashMap<PathBuf, String> = HashMap::new();
    let mut used = HashSet::new();
    let mut files = Vec::new();
    let mut missing = Vec::new();
    for_each_path(&mut plan, |path, song| {
        if !path.is_file() {
            if !missing.contains(path) {
                missing.push(path.clone());
            }
            return;
        }
        let inside = names.entry(path.clone()).or_insert_with(|| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let folder = if song { SONGS } else { FILES };
            let inside = free_name(folder, &name, &mut used);
            files.push((path.clone(), inside.clone()));
            inside
        });
        *path = PathBuf::from(inside.as_str());
    });

    let out = File::create(target).map_err(|e| CoreError::io(target, e))?;
    let mut zip = ZipWriter::new(BufWriter::new(out));
    let packed = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true);
    zip.start_file(PLAN, packed)
        .map_err(|e| zip_error(target, e))?;
    zip.write_all(serde_json::to_string_pretty(&plan)?.as_bytes())
        .map_err(|e| CoreError::io(target, e))?;
    for (path, inside) in files {
        // Pictures, videos and music are compressed already.
        let options = if inside.starts_with(SONGS) {
            packed
        } else {
            packed.compression_method(CompressionMethod::Stored)
        };
        let mut source = File::open(&path).map_err(|e| CoreError::io(&path, e))?;
        zip.start_file(inside, options)
            .map_err(|e| zip_error(target, e))?;
        std::io::copy(&mut source, &mut zip).map_err(|e| CoreError::io(&path, e))?;
    }
    let mut out = zip.finish().map_err(|e| zip_error(target, e))?;
    out.flush().map_err(|e| CoreError::io(target, e))?;
    Ok(missing)
}

/// Unpack a package: songs go to `songs` (songs already there are kept), everything else to
/// `media`. Returns the schedule with the new paths.
pub fn import(package: &Path, songs: &Path, media: &Path) -> Result<Schedule> {
    let file = File::open(package).map_err(|e| CoreError::io(package, e))?;
    let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| zip_error(package, e))?;
    let mut text = String::new();
    zip.by_name(PLAN)
        .map_err(|_| zip_error(package, "kein SongStreamer-Paket"))?
        .take(MAX_PLAN)
        .read_to_string(&mut text)
        .map_err(|e| CoreError::io(package, e))?;
    let mut schedule: Schedule = serde_json::from_str(&text)?;

    let mut placed: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut error = None;
    for_each_path(&mut schedule, |path, song| {
        if error.is_some() {
            return;
        }
        if let Some(p) = placed.get(path) {
            *path = p.clone();
            return;
        }
        // Only the bare file name is used, so a package can never write outside the folders.
        let folder = if song { SONGS } else { FILES };
        let inside = path.to_string_lossy().into_owned();
        let Some(name) = inside
            .strip_prefix(folder)
            .and_then(|n| n.strip_prefix('/'))
            .filter(|n| !n.is_empty() && *n != ".." && !n.contains(['/', '\\', ':']))
        else {
            return; // was missing when the package was made
        };
        let dir = if song { songs } else { media };
        let target = dir.join(name);
        if !(song && target.exists())
            && let Err(e) = unpack(&mut zip, package, &inside, &target)
        {
            error = Some(e);
            return;
        }
        placed.insert(path.clone(), target.clone());
        *path = target;
    });
    match error {
        Some(e) => Err(e),
        None => Ok(schedule),
    }
}

fn unpack(
    zip: &mut ZipArchive<BufReader<File>>,
    package: &Path,
    inside: &str,
    target: &Path,
) -> Result<()> {
    let mut source = zip.by_name(inside).map_err(|e| zip_error(package, e))?;
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| CoreError::io(dir, e))?;
    }
    let mut out = File::create(target).map_err(|e| CoreError::io(target, e))?;
    std::io::copy(&mut source, &mut out).map_err(|e| CoreError::io(target, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ss-paket-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn image(path: PathBuf) -> ScheduleItem {
        ScheduleItem::Image {
            path,
            title: "Bild".into(),
        }
    }

    #[test]
    fn package_round_trip() {
        let d = folder("a");
        std::fs::create_dir_all(d.join("x")).unwrap();
        std::fs::write(d.join("lied.sng"), "original").unwrap();
        std::fs::write(d.join("bild.png"), "eins").unwrap();
        std::fs::write(d.join("x/Bild.png"), "zwei").unwrap();
        let mut plan = Schedule::default();
        for item in [
            ScheduleItem::Song {
                path: d.join("lied.sng"),
                title: "Lied".into(),
            },
            image(d.join("bild.png")),
            ScheduleItem::Slideshow {
                paths: vec![d.join("x/Bild.png"), d.join("bild.png")],
                title: "Dias".into(),
                seconds: 3,
            },
            image(d.join("fehlt.png")),
        ] {
            plan.items.push(item.into());
        }
        let package = d.join("plan.sspaket");
        assert_eq!(export(&plan, &package).unwrap(), [d.join("fehlt.png")]);

        let (songs, media) = (d.join("songs"), d.join("media"));
        let back = import(&package, &songs, &media).unwrap();
        let ScheduleItem::Slideshow { paths, .. } = &back.items[2].item else {
            panic!("slideshow expected");
        };
        assert_eq!(std::fs::read_to_string(&paths[0]).unwrap(), "zwei");
        assert_eq!(std::fs::read_to_string(&paths[1]).unwrap(), "eins");
        assert_eq!(back.items[1].item, image(paths[1].clone()));
        assert_eq!(back.items[3].item, image(d.join("fehlt.png")));

        // An edited song in the library is never overwritten.
        std::fs::write(songs.join("lied.sng"), "bearbeitet").unwrap();
        import(&package, &songs, &media).unwrap();
        assert_eq!(
            std::fs::read_to_string(songs.join("lied.sng")).unwrap(),
            "bearbeitet"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn package_cannot_write_elsewhere() {
        let d = folder("b");
        let package = d.join("boese.sspaket");
        let mut plan = Schedule::default();
        plan.items
            .push(image("Dateien/../../raus.png".into()).into());
        plan.items.push(image("Dateien/..".into()).into());
        let mut zip = ZipWriter::new(File::create(&package).unwrap());
        let o = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file(PLAN, o).unwrap();
        zip.write_all(serde_json::to_string(&plan).unwrap().as_bytes())
            .unwrap();
        zip.start_file("Dateien/../../raus.png", o).unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
        let back = import(&package, &d.join("s"), &d.join("m/n")).unwrap();
        assert_eq!(back.items, plan.items);
        assert!(!d.join("raus.png").exists() && !d.join("m").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
