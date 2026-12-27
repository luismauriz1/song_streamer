// SPDX-License-Identifier: GPL-3.0-or-later
//! Files for the automatic saving of schedules.

use std::path::{Path, PathBuf};

use crate::{CoreError, Result};

/// Copies kept in the backup folder.
const KEEP: usize = 30;

/// A free file name for a schedule that was never saved by hand.
pub fn new_plan_path(plans: &Path, date: &str) -> PathBuf {
    let first = plans.join(format!("Ablauf {date}.ssplan"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| plans.join(format!("Ablauf {date} ({n}).ssplan")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Copy a schedule into `Sicherungen` before it is changed; old copies are removed.
pub fn backup(plans: &Path, file: &Path, stamp: &str) -> Result<()> {
    if !file.exists() {
        return Ok(());
    }
    let dir = plans.join("Sicherungen");
    std::fs::create_dir_all(&dir).map_err(|e| CoreError::io(&dir, e))?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let target = dir.join(format!("{stamp} {stem}.ssplan"));
    std::fs::copy(file, &target).map_err(|e| CoreError::io(&target, e))?;
    // Only files this function created: they start with the time stamp.
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| CoreError::io(&dir, e))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "ssplan")
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("20"))
        })
        .collect();
    old.sort();
    for p in old.iter().rev().skip(KEEP) {
        let _ = std::fs::remove_file(p);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_free_and_backups_limited() {
        let dir = std::env::temp_dir().join(format!("ss-autosave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = new_plan_path(&dir, "2026-12-28");
        assert!(a.ends_with("Ablauf 2026-12-28.ssplan"));
        std::fs::write(&a, "x").unwrap();
        assert!(new_plan_path(&dir, "2026-12-28").ends_with("Ablauf 2026-12-28 (2).ssplan"));
        for i in 0..KEEP + 5 {
            backup(&dir, &a, &format!("2026-12-28 10-00-{i:02}")).unwrap();
        }
        let left: Vec<_> = std::fs::read_dir(dir.join("Sicherungen"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("20"))
            .collect();
        assert_eq!(left.len(), KEEP);
        assert!(left.iter().any(|n| n.starts_with("2026-12-28 10-00-34")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
