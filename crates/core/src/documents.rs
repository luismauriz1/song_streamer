// SPDX-License-Identifier: GPL-3.0-or-later
//! Documents (PDF, PowerPoint, Keynote, Impress) are shown as page images.
//! The app renders the pages into a cache folder; this module only knows the cache layout,
//! so the core stays free of rendering libraries.

use std::path::{Path, PathBuf};

pub const DOCUMENT_EXTENSIONS: &[&str] = &["pdf", "ppt", "pptx", "pps", "ppsx", "odp", "key"];
const MANIFEST: &str = "pages.txt";

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_document_path(path: &Path) -> bool {
    DOCUMENT_EXTENSIONS.contains(&extension(path).as_str())
}

/// Everything except PDF must first be converted to PDF.
pub fn needs_conversion(path: &Path) -> bool {
    is_document_path(path) && extension(path) != "pdf"
}

/// FNV-1a: a stable hash, so cache folders survive app updates.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}

/// Cache folder for a document. Changes to the file (size or modification time) give a new folder.
pub fn cache_dir_for(cache_root: &Path, doc: &Path) -> PathBuf {
    let meta = std::fs::metadata(doc).ok();
    let size = meta.as_ref().map_or(0, |m| m.len());
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let key = format!("{}|{size}|{mtime}", doc.display());
    cache_root.join(format!("{:016x}", fnv1a(key.as_bytes())))
}

/// Rendered pages, or `None` while the document has not been rendered yet.
pub fn cached_pages(cache_root: &Path, doc: &Path) -> Option<Vec<PathBuf>> {
    let dir = cache_dir_for(cache_root, doc);
    let manifest = std::fs::read_to_string(dir.join(MANIFEST)).ok()?;
    let pages: Vec<PathBuf> = manifest
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| dir.join(l.trim()))
        .collect();
    pages.iter().all(|p| p.exists()).then_some(pages)
}

/// Written last, after all pages exist, so a half-finished render is never used.
pub fn write_manifest(dir: &Path, page_files: &[String]) -> std::io::Result<()> {
    std::fs::write(dir.join(MANIFEST), page_files.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_documents() {
        assert!(is_document_path(Path::new("a/Predigt.PDF")));
        assert!(is_document_path(Path::new("b.pptx")));
        assert!(!needs_conversion(Path::new("b.pdf")));
        assert!(needs_conversion(Path::new("b.key")));
        assert!(!is_document_path(Path::new("b.png")));
    }

    #[test]
    fn manifest_round_trip() {
        let root = std::env::temp_dir().join(format!("ss-doc-test-{}", std::process::id()));
        let doc = root.join("x.pdf");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&doc, b"%PDF").unwrap();
        assert!(cached_pages(&root, &doc).is_none());
        let dir = cache_dir_for(&root, &doc);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("page-001.png"), b"x").unwrap();
        write_manifest(&dir, &["page-001.png".into()]).unwrap();
        assert_eq!(cached_pages(&root, &doc).unwrap().len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
