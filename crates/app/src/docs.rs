// SPDX-License-Identifier: GPL-3.0-or-later
//! Background preparation of documents: presentations are converted to PDF
//! (LibreOffice, Keynote or PowerPoint), PDF pages are rendered to PNG with `hayro`.
//! Results land in the cache folder described by `songstreamer_core::documents`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use songstreamer_core::documents::{cache_dir_for, cached_pages, needs_conversion, write_manifest};

/// Pages are rendered to fit this box (enough for 1440p projectors).
const MAX_W: f32 = 2560.0;
const MAX_H: f32 = 1440.0;

pub struct DocumentWorker {
    cache_root: PathBuf,
    tx: Sender<(PathBuf, Result<(), String>)>,
    rx: Receiver<(PathBuf, Result<(), String>)>,
    running: HashSet<PathBuf>,
    /// Documents that could not be prepared, with the reason.
    pub errors: HashMap<PathBuf, String>,
}

impl DocumentWorker {
    pub fn new(cache_root: PathBuf) -> Self {
        let (tx, rx) = channel();
        DocumentWorker {
            cache_root,
            tx,
            rx,
            running: HashSet::new(),
            errors: HashMap::new(),
        }
    }

    pub fn cache_root(&self) -> &Path {
        &self.cache_root
    }

    /// Start preparing `doc` unless it is ready, running or failed before.
    pub fn ensure(&mut self, ctx: &egui::Context, doc: &Path) {
        if self.running.contains(doc)
            || self.errors.contains_key(doc)
            || cached_pages(&self.cache_root, doc).is_some()
        {
            return;
        }
        self.running.insert(doc.to_path_buf());
        let (root, doc, tx, ctx) = (
            self.cache_root.clone(),
            doc.to_path_buf(),
            self.tx.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let result = prepare(&root, &doc);
            let _ = tx.send((doc, result));
            ctx.request_repaint();
        });
    }

    /// Forget an error so the next `ensure` tries again.
    pub fn retry(&mut self, doc: &Path) {
        self.errors.remove(doc);
    }

    /// Collect finished jobs. Returns true if anything finished.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((doc, result)) = self.rx.try_recv() {
            self.running.remove(&doc);
            if let Err(e) = result {
                self.errors.insert(doc, e);
            }
            changed = true;
        }
        changed
    }
}

fn prepare(cache_root: &Path, doc: &Path) -> Result<(), String> {
    let dir = cache_dir_for(cache_root, doc);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cache-Ordner: {e}"))?;
    let pdf = if needs_conversion(doc) {
        let out = dir.join("source.pdf");
        if !out.exists() {
            convert_to_pdf(doc, &out)?;
        }
        out
    } else {
        doc.to_path_buf()
    };
    render_pages(&pdf, &dir)
}

/// Render every page of a PDF into `dir/page-NNN.png` and write the manifest last.
pub fn render_pages(pdf_path: &Path, dir: &Path) -> Result<(), String> {
    let data = std::fs::read(pdf_path).map_err(|e| format!("PDF nicht lesbar: {e}"))?;
    let pdf = Pdf::new(data).map_err(|e| format!("PDF ungültig: {e:?}"))?;
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let mut files = Vec::new();
    for (i, page) in pdf.pages().iter().enumerate() {
        let (w, h) = page.render_dimensions();
        let scale = (MAX_W / w.max(1.0)).min(MAX_H / h.max(1.0)).max(0.1);
        let pixmap = render(
            page,
            &cache,
            &settings,
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let png = pixmap
            .into_png()
            .map_err(|e| format!("Seite {}: {e}", i + 1))?;
        let name = format!("page-{:03}.png", i + 1);
        std::fs::write(dir.join(&name), png).map_err(|e| format!("Seite {}: {e}", i + 1))?;
        files.push(name);
    }
    if files.is_empty() {
        return Err("Das PDF enthält keine Seiten.".into());
    }
    write_manifest(dir, &files).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ conversion

fn convert_to_pdf(src: &Path, out: &Path) -> Result<(), String> {
    let mut tried = Vec::new();
    if let Some(soffice) = find_libreoffice() {
        match convert_libreoffice(&soffice, src, out) {
            Ok(()) => return Ok(()),
            Err(e) => tried.push(format!("LibreOffice: {e}")),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let is_keynote = src
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("key"));
        let apps: &[&str] = if is_keynote {
            &["Keynote"]
        } else {
            &["Keynote", "Microsoft PowerPoint"]
        };
        for app in apps {
            if !Path::new(&format!("/Applications/{app}.app")).exists() {
                continue;
            }
            match convert_with_mac_app(app, src, out) {
                Ok(()) => return Ok(()),
                Err(e) => tried.push(format!("{app}: {e}")),
            }
        }
    }
    #[cfg(target_os = "windows")]
    match convert_powerpoint_windows(src, out) {
        Ok(()) => return Ok(()),
        Err(e) => tried.push(format!("PowerPoint: {e}")),
    }
    if tried.is_empty() {
        Err(
            "Zum Umwandeln wird LibreOffice, Keynote oder PowerPoint benötigt. \
             Alternativ die Präsentation selbst als PDF exportieren."
                .into(),
        )
    } else {
        Err(format!(
            "Umwandeln in PDF fehlgeschlagen. {}",
            tried.join(" · ")
        ))
    }
}

fn find_libreoffice() -> Option<PathBuf> {
    let candidates = [
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "C:\\Program Files\\LibreOffice\\program\\soffice.exe",
        "C:\\Program Files (x86)\\LibreOffice\\program\\soffice.exe",
        "/usr/bin/soffice",
        "/usr/bin/libreoffice",
        "/usr/local/bin/soffice",
        "/opt/homebrew/bin/soffice",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.exists())
}

fn convert_libreoffice(soffice: &Path, src: &Path, out: &Path) -> Result<(), String> {
    let tmp = out.with_extension("lo-tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let status = Command::new(soffice)
        .args(["--headless", "--convert-to", "pdf", "--outdir"])
        .arg(&tmp)
        .arg(src)
        .status()
        .map_err(|e| e.to_string())?;
    let produced = tmp.join(src.with_extension("pdf").file_name().unwrap_or_default());
    let result = if status.success() && produced.exists() {
        std::fs::rename(&produced, out).map_err(|e| e.to_string())
    } else {
        Err(format!("Rückgabewert {status}"))
    };
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// AppleScript string literal.
#[cfg(target_os = "macos")]
fn applescript_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(target_os = "macos")]
fn convert_with_mac_app(app: &str, src: &Path, out: &Path) -> Result<(), String> {
    // Sandboxed apps may only write to their own temp folder reliably; export there, then move.
    let unique = out
        .parent()
        .and_then(|p| p.file_name())
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let tmp_out = std::env::temp_dir().join(format!("songstreamer-{unique}.pdf"));
    let _ = std::fs::remove_file(&tmp_out);
    let (src_s, out_s) = (
        applescript_str(&src.to_string_lossy()),
        applescript_str(&tmp_out.to_string_lossy()),
    );
    let script = if app == "Keynote" {
        format!(
            "tell application \"Keynote\"\n\
             set theDoc to open (POSIX file {src_s})\n\
             export theDoc to (POSIX file {out_s}) as PDF\n\
             close theDoc saving no\n\
             end tell"
        )
    } else {
        format!(
            "tell application \"Microsoft PowerPoint\"\n\
             open (POSIX file {src_s})\n\
             set thePres to active presentation\n\
             save thePres in (POSIX file {out_s}) as save as PDF\n\
             close thePres saving no\n\
             end tell"
        )
    };
    let output = Command::new("osascript")
        .arg("-e")
        .arg(&script)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    if !tmp_out.exists() {
        return Err("keine PDF-Datei erzeugt".into());
    }
    std::fs::copy(&tmp_out, out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp_out);
    Ok(())
}

#[cfg(target_os = "windows")]
fn convert_powerpoint_windows(src: &Path, out: &Path) -> Result<(), String> {
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$pp = New-Object -ComObject PowerPoint.Application; \
         $p = $pp.Presentations.Open('{}', $true, $false, $false); \
         $p.SaveAs('{}', 32); $p.Close(); $pp.Quit()",
        q(src),
        q(out)
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() && out.exists() {
        Ok(())
    } else {
        Err(format!("Rückgabewert {status}"))
    }
}
