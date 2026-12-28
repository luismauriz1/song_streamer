// SPDX-License-Identifier: GPL-3.0-or-later
//! Update check: read the latest GitHub release and compare versions.

use serde_json::Value;

pub const REPO_URL: &str = "https://github.com/luismauriz1/song_streamer";
pub const LATEST_URL: &str =
    "https://api.github.com/repos/luismauriz1/song_streamer/releases/latest";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Without the leading "v".
    pub version: String,
    pub page: String,
    /// What is new, without the list of files.
    pub notes: String,
    /// Direct download for this computer, if the release has one.
    pub download: Option<String>,
}

/// "v3.2.0" → [3, 2, 0]. None if it is not a plain version number.
fn parse_version(v: &str) -> Option<[u32; 3]> {
    let v = v.trim();
    let mut parts = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut out = [0; 3];
    for (i, o) in out.iter_mut().enumerate() {
        match parts.next() {
            Some(p) => *o = p.parse().ok()?,
            None if i > 0 => {}
            None => return None,
        }
    }
    parts.next().is_none().then_some(out)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Part of the file name that marks the build for a system (names as in `std::env::consts`).
fn asset_marker(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        // Windows on ARM runs the x86_64 program as well.
        ("windows", _) => Some("-windows-x86_64."),
        ("macos", "aarch64") => Some("-macos-arm64."),
        ("macos", "x86_64") => Some("-macos-x86_64."),
        ("linux", "x86_64") => Some("-linux-x86_64."),
        _ => None,
    }
}

/// Read GitHub's answer. Links that do not lead to the project are ignored.
pub fn parse_release(json: &str, os: &str, arch: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let tag = v["tag_name"].as_str()?;
    parse_version(tag)?;
    let ours = |url: &&str| url.starts_with(&format!("{REPO_URL}/releases/"));
    let download = asset_marker(os, arch).and_then(|marker| {
        v["assets"]
            .as_array()?
            .iter()
            .filter(|a| a["name"].as_str().is_some_and(|n| n.contains(marker)))
            .find_map(|a| a["browser_download_url"].as_str().filter(ours))
            .map(str::to_string)
    });
    let notes = v["body"].as_str().unwrap_or("").replace('\r', "");
    let notes = notes.split("**Welche Datei?**").next().unwrap_or("");
    Some(Release {
        version: tag.trim_start_matches('v').to_string(),
        page: v["html_url"]
            .as_str()
            .filter(ours)
            .map_or_else(|| format!("{REPO_URL}/releases"), str::to_string),
        notes: notes.trim().to_string(),
        download,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(is_newer("v3.10.0", "3.9.1"));
        assert!(is_newer("4.0", "3.9.1"));
        assert!(!is_newer("v3.2.0", "3.2.0"));
        assert!(!is_newer("v3.1.9", "3.2.0"));
        assert!(!is_newer("neu", "3.2.0"));
        assert!(!is_newer("v3.3.0-beta", "3.2.0"));
    }

    const JSON: &str = r#"{
        "tag_name": "v3.4.0",
        "html_url": "https://github.com/luismauriz1/song_streamer/releases/tag/v3.4.0",
        "body": "Neues\r\n\r\n**Welche Datei?**\r\n- Windows",
        "assets": [
            {"name": "SongStreamer-3.4.0-linux-x86_64.tar.gz",
             "browser_download_url": "https://github.com/luismauriz1/song_streamer/releases/download/v3.4.0/l.tar.gz"},
            {"name": "SongStreamer-3.4.0-windows-x86_64.zip",
             "browser_download_url": "https://example.com/w.zip"},
            {"name": "SongStreamer-3.4.0-macos-arm64.zip",
             "browser_download_url": "https://github.com/luismauriz1/song_streamer/releases/download/v3.4.0/m.zip"}
        ]}"#;

    #[test]
    fn picks_the_file_for_this_system() {
        let mac = parse_release(JSON, "macos", "aarch64").unwrap();
        assert_eq!(mac.version, "3.4.0");
        assert_eq!(mac.notes, "Neues");
        assert!(mac.download.unwrap().ends_with("/m.zip"));
        let linux = parse_release(JSON, "linux", "x86_64").unwrap();
        assert!(linux.download.unwrap().ends_with("/l.tar.gz"));
        // No build for Intel Macs, and never a foreign address.
        assert_eq!(
            parse_release(JSON, "macos", "x86_64").unwrap().download,
            None
        );
        assert_eq!(
            parse_release(JSON, "windows", "x86_64").unwrap().download,
            None
        );
        assert_eq!(parse_release("{}", "linux", "x86_64"), None);
    }
}
