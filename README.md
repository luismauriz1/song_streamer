# SongStreamer

Freie Präsentationssoftware für Gottesdienste in Rust: Liedtexte, Bibelstellen, Bilder und
Einblendungen auf dem Beamer. Funktionsumfang und Bedienung sind an SongBeamer angelehnt.
Vorhandene SongBeamer-Lieder (`.sng`) und -Abläufe (`.col`) lassen sich öffnen.

- Konzept: [docs/01_KONZEPT.md](docs/01_KONZEPT.md)
- Technisches Design: [docs/02_DESIGN.md](docs/02_DESIGN.md)

## Bauen und starten

```sh
cargo run --release -p songstreamer     # App starten
cargo test --workspace                  # Tests des Kerns
```

Beim ersten Start wird `~/Documents/SongStreamer/` mit den Unterordnern `Songs`, `Bibles`,
`Backgrounds` und `Plans` angelegt. Dorthin kommen drei Beispiellieder und eine kleine Demo-Bibel.
Eigene Lieder: vorhandene `.sng`-Dateien in `Songs` kopieren oder „Lieder → SongBeamer-Lieder importieren“
wählen. Bibeln: Zefania-XML-Dateien in `Bibles` legen.

## Bedienung in Kürze

1. Links unten ein Lied suchen und mit **+** (oder Doppelklick) in den Ablaufplan übernehmen.
   Bibelstellen, Textfolien, Bilder und Überschriften fügen die Knöpfe über dem Ablaufplan hinzu.
2. Ein Element im Ablaufplan anklicken: In der Mitte erscheinen seine Folien.
   **Ein Klick auf eine Folie schaltet sie live.**
3. **📺 Ausgabe** öffnet das Beamerfenster. Fenster auf den Beamer ziehen, dann **F11** oder Doppelklick
   für Vollbild.

| Taste | Aktion |
|---|---|
| → ↓ Bild↓ Leertaste / ← ↑ Bild↑ | nächste / vorherige Folie |
| Strg/⌘ + ↓ / ↑ | nächstes / vorheriges Element |
| 1–9 · R · G | Strophe n · Refrain · Bridge |
| B · T · L | Schwarz · Text aus · Logo |
| Esc | alles normal, Einblendung aus |

## Aufbau

```
crates/core   GUI-freier Kern: .sng, Bibliothek, Bibel, Ablaufplan, Folien, Live-Logik (mit Tests)
crates/app    egui-Oberfläche: Panels, Dialoge, Renderer, Beamerfenster
assets/       Beispiellieder und Demo-Bibel (werden beim ersten Start kopiert)
```

## Stand (Version 0.1)

Umgesetzt ist der MVP aus dem Konzept:
- Liederdatenbank und Volltextsuche
- Liededitor
- Ablaufplan mit Speichern, Laden und `.col`-Import
- Live-Steuerung mit Tastatur, Schwarz, Text aus und Logo
- Beamerfenster mit automatischer Schriftgröße, Kontur, Schatten und Überblendung
- zweisprachige Lieder
- Zefania-Bibeln mit Stellenparser
- Einblendungen
- Einstellungen

Geplant für Phase 2: Stage-Monitor, Fernsteuerung per Browser/OSC, Video, PDF, CCLI-Bericht.

### Entwicklerhilfe

`SONGSTREAMER_SCREENSHOT=<ordner> cargo run -p songstreamer` baut einen Demo-Ablauf auf, schaltet ihn live,
speichert `main.png` und `output.png` und beendet sich. Damit lässt sich die Darstellung ohne
Bildschirmaufnahme-Berechtigung prüfen. Optional sind `SONGSTREAMER_DEMO_ITEM`, `SONGSTREAMER_DEMO_SLIDE`
und `SONGSTREAMER_DEMO_OVERLAY`.

## Lizenz

SongStreamer ist freie Software unter der **GNU General Public License v3.0 oder neuer**
(GPL-3.0-or-later), siehe [LICENSE](LICENSE). Du darfst das Programm nutzen, untersuchen,
verändern und weitergeben. Veränderte Versionen müssen wieder unter der GPL mit Quelltext
veröffentlicht werden.

Die Beispiellieder in `assets/songs` sind gemeinfrei bzw. für dieses Projekt geschrieben. Die
Demo-Bibel enthält einen kurzen Auszug der gemeinfreien Lutherbibel 1912. SongBeamer ist ein
Produkt eines anderen Herstellers. SongStreamer ist ein unabhängiges Projekt und nur mit dessen
Dateiformaten kompatibel.
