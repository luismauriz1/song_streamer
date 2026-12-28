# SongStreamer

Freie Präsentationssoftware für Gottesdienste in Rust: Liedtexte, Bibelstellen, Bilder und
Einblendungen auf dem Beamer. Funktionsumfang und Bedienung sind an SongBeamer angelehnt.
Vorhandene SongBeamer-Lieder (`.sng`) und -Abläufe (`.col`) lassen sich öffnen.

- **Bedienungsanleitung: [docs/ANLEITUNG.md](docs/ANLEITUNG.md)**
- Konzept: [docs/01_KONZEPT.md](docs/01_KONZEPT.md)
- Technisches Design: [docs/02_DESIGN.md](docs/02_DESIGN.md)

![Hauptfenster](docs/bilder/hauptfenster.png)

**Download:** [fertige Versionen für Windows, Mac und Linux](https://github.com/luismauriz1/song_streamer/releases)

## Mac-App

```sh
packaging/macos/build_app.sh             # erzeugt target/macos/SongStreamer.zip
packaging/macos/build_app.sh --install   # installiert zusätzlich nach /Applications
```

Die App ist nur ad hoc signiert, nicht von Apple beglaubigt. Wenn macOS beim ersten Öffnen einer
heruntergeladenen Zip-Datei warnt: Rechtsklick auf die App → „Öffnen“.

## Bauen und starten

```sh
cargo run --release -p songstreamer     # App starten
cargo test --workspace                  # Tests des Kerns
```

Beim ersten Start wird `~/Documents/SongStreamer/` mit den Unterordnern `Songs`, `Bibles`,
`Backgrounds` und `Plans` angelegt. Dorthin kommen drei Beispiellieder und eine kleine Demo-Bibel.
Eigene Lieder: vorhandene `.sng`-Dateien in `Songs` kopieren oder „Datei → Lieder importieren…“
wählen. Bibeln: Zefania-XML-Dateien in `Bibles` legen.

Für Videos wird zusätzlich [FFmpeg](https://ffmpeg.org) gebraucht (Mac `brew install ffmpeg`, Windows
`winget install Gyan.FFmpeg`, Linux `apt install ffmpeg`). Es wird als eigenes Programm aufgerufen und
nicht mitgeliefert.

## Bedienung in Kürze

1. Links unten ein Lied suchen und mit **+** (oder Doppelklick) in den Ablaufplan übernehmen.
   Bibelstellen, Textfolien, Bilder und mehr stehen im Menü **Einfügen**.
2. Ein Element im Ablaufplan anklicken: In der Mitte erscheinen seine Folien.
   **Ein Klick auf eine Folie schaltet sie live.**
3. **📺 Ausgabe** öffnet das Beamerfenster. Fenster auf den Beamer ziehen, dann **F11** oder Doppelklick
   für Vollbild.

| Taste | Aktion |
|---|---|
| → ↓ Bild↓ Leertaste / ← ↑ Bild↑ | nächste / vorherige Folie |
| Strg/⌘ + ↓ / ↑ | nächstes / vorheriges Element |
| 1–9, 0 | Folie 1–9, 0 = Folie 10 (wie SongBeamer) |
| R · G | Refrain · Bridge (nächstes Vorkommen) |
| B · T · L | Schwarz · Text aus · Logo |
| U | Uhrzeit/Datum auf dem Beamer ein/aus |
| Esc | alles normal, Einblendung aus |
| F11 / Doppelklick | Vollbild des Fensters (Beamer oder Stage-Monitor) |

### Uhr, PDF, PowerPoint und Kamera

- **Uhr:** „◷ Uhr“ (Taste U) blendet Uhrzeit und Datum in einer Ecke des Beamerbilds ein. „Einfügen → Uhr“ fügt
  eine bildschirmfüllende Uhr in den Ablauf ein, z. B. vor Gottesdienstbeginn. Position, Größe, Datum und
  Sekunden stellst du unter Datei → Einstellungen → Uhr ein.
- **PDF / PowerPoint:** „Einfügen → PDF / PowerPoint“ nimmt PDF, `.pptx`/`.ppt`/`.pps(x)`, Keynote (`.key`) und
  Impress (`.odp`) auf. Jede Seite wird eine Folie. PDFs rendert SongStreamer selbst. Präsentationen werden
  zuerst in PDF umgewandelt: mit LibreOffice, falls installiert, auf dem Mac sonst mit Keynote oder
  PowerPoint, unter Windows mit PowerPoint. Die Seiten werden zwischengespeichert. Animationen und
  Videos in Präsentationen werden nicht abgespielt.
- **Kamera:** „Einfügen → Kamera“ bindet Webcams, Capture-Karten oder die **OBS Virtual Camera** ein (in OBS
  „Virtuelle Kamera starten“). Das Live-Bild läuft nur, solange die Kamera live, als nächste Folie oder in
  der Vorschau gebraucht wird. `cargo run -p songstreamer --example list_cameras` listet die gefundenen
  Kameras.

### Mehrere Ausgaben und NDI®

Unter **Datei → Einstellungen → Ausgaben** lassen sich beliebig viele Ausgaben anlegen:
Fenster (Beamer, Fernseher, zweiter Beamer) und **NDI-Quellen** für OBS Studio, vMix oder
Videomischer. Jede Ausgabe hat einen Inhalt – *Alles (wie Beamer)*, *Nur Text, transparent*
(zum Einblenden über ein Kamerabild) oder *Bauchbinde unten*; bei *Alles* wahlweise
*ohne Hintergrundbild* (nur die Hintergrundfarbe) – oder den *Stage-Monitor* (Bühnenansicht) sowie Projektionsgröße und
Verschiebung, falls das Beamerbild zu groß ist. Fenster-Ausgaben lassen sich einem **Bildschirm**
fest zuordnen und mit **„Beim Einschalten Vollbild“** ohne Fensterrahmen öffnen – z. B. Ausgabe 1 =
Bildschirm 3 (Beamer), Ausgabe 2 = NDI, Ausgabe 3 = Stage-Monitor auf Bildschirm 2. Ein- und ausschalten im Menü **Ausgabe**; der
Knopf „📺 Ausgabe“ schaltet alle gleichzeitig.

NDI braucht die kostenlose NDI-Laufzeit (in den „NDI Tools“ von ndi.video oder im NDI SDK).
SongStreamer liefert sie nicht mit, sondern lädt sie beim Start einer NDI-Ausgabe, wenn sie
installiert ist. NDI® ist eine eingetragene Marke der Vizrt NDI AB.

### Referentenansicht auf Handy oder Tablet

Unter **Datei → Einstellungen → Livestream & Fernsteuerung → Referentenansicht** einschalten,
Passwort festlegen und die angezeigte Adresse (oder den QR-Code) auf dem Handy im selben WLAN
öffnen. Die Seite zeigt Uhr, Countdown, Bühnen-Nachrichten, aktuelle und nächste Folie und den
Ablauf. Wenn „Darf steuern“ an ist, kann der Referent weiterschalten, jede Folie des Ablaufs
antippen, Schwarz/Text aus/Logo/Uhr schalten und ein **Foto vom Handy** zeigen (es wird hinter dem
Live-Element in den Ablauf eingefügt und in `Backgrounds/Handy` gespeichert).

### Lieder aus CCLI SongSelect

**Datei → CCLI SongSelect → Im Browser öffnen** öffnet songselect.ccli.com im Browser. Dort mit dem CCLI-Konto
anmelden, Lied suchen und **Herunterladen → Liedtext** (Textdatei) oder das SongSelect-Format (`.usr`)
wählen. Solange **„SongSelect-Downloads automatisch importieren“** an ist (Datei → CCLI SongSelect), übernimmt
SongStreamer die Datei aus dem Download-Ordner von selbst: Titel, Autoren, Copyright und
CCLI-Liednummer, Strophen/Refrain/Bridge (als „Vers“, „Refrain“, „Bridge“), lange Teile auf Folien
mit höchstens vier Zeilen verteilt. Das Lied wird als `.sng` im Liederordner gespeichert und taucht
damit auch im Liedbericht mit seiner CCLI-Nummer auf. Ist ein Lied mit derselben CCLI-Nummer schon
da, wird keine Kopie angelegt. Optional kommt das Lied gleich in den Ablauf.

Andere Wege: **Datei → Lieder importieren…** (`.sng`, `.txt`, `.usr`) oder die Datei einfach auf das
Fenster ziehen – dann kommt sie auch gleich in den Ablauf. Der Download-Ordner wird nur auf neue
Dateien seit dem Programmstart geprüft, andere Textdateien werden ignoriert.

Eine direkte Suche in SongSelect innerhalb des Programms und die automatische CCLI-Meldung gibt es
nur für offizielle CCLI-Partner über deren Schnittstelle; ohne diese bleibt es beim Download-Weg.

### Livestream, Fernsteuerung, Berichte

- **Textdatei für OBS:** enthält immer den Text der Live-Folie (Einstellungen → Livestream).
- **OSC** (UDP, Port einstellbar): `/next`, `/prev`, `/next_item`, `/prev_item`, `/slide <n>`,
  `/item <n>`, `/black`, `/textoff`, `/logo`, `/normal`, `/clock`, `/chorus`
  (wahlweise mit Präfix `/songstreamer`). Tasten von Bitfocus Companion, TouchOSC usw.
- **MIDI** (alle Eingänge): Note 60 weiter, 59 zurück, 62/57 nächstes/voriges Element,
  64 Schwarz, 65 Text aus, 67 Logo, 69 normal, 71 Uhr, 72 Refrain; Program Change 0–99 = Folie 1–100.
- **Liedbericht:** gezeigte Lieder werden einmal pro Tag protokolliert
  (`Reports/Liednutzung.csv`). **Datei → Liedbericht** speichert ein Quartal als Tabelle
  für die CCLI-Meldung und die VG Musikedition.
- **Bibel:** Volltextsuche über Wörter und eine zweite Übersetzung parallel unter dem Text.
- **Diashow:** mehrere Bilder als ein Element, auf Wunsch automatisch weiter (in Schleife).
- **USB-Stick (portabel):** Liegt neben dem Programm (auf dem Mac neben `SongStreamer.app`)
  ein Ordner `SongStreamer-Daten`, stehen Einstellungen und alle Daten dort.

### Stage-Monitor

**🎤 Stage-Monitor** öffnet einen Bühnenbildschirm für Band und Sprecher. Er zeigt die aktuelle Folie groß,
daneben die nächste Folie, außerdem Uhrzeit, Liedtitel und einen Countdown (grün, ab der letzten Minute
orange, bei Überziehung rot). Steht der Beamer auf Schwarz, Text aus oder Logo, zeigt der Stage-Monitor
das als Warnung an. Rechts im Hauptfenster stellst du den Countdown ein und schickst Nachrichten an die
Bühne („Noch 5 Minuten“). Die Gemeinde sieht davon nichts.

## Aufbau

```
crates/core   GUI-freier Kern: .sng, Bibliothek, Bibel, Ablaufplan, Folien, Live-Logik (mit Tests)
crates/app    egui-Oberfläche: Panels, Dialoge, Renderer, Beamerfenster
assets/       Beispiellieder und Demo-Bibel (werden beim ersten Start kopiert)
```

## Stand (Version 3.7.0)

- **0.1:** Liederdatenbank mit Volltextsuche und Editor, Ablaufplan, `.col`-Import, Live-Steuerung,
  Beamerfenster, zweisprachige Lieder, Zefania-Bibeln, Einblendungen
- **2.0:** mehrere Ausgaben, NDI, Bauchbinde, Textdatei für OBS, OSC und MIDI, Liedbericht,
  Bibel-Volltextsuche, Diashow, portabler Betrieb, Referentenansicht im Browser, SongSelect-Import
- **2.1:** Videos als Folie und bewegter Hintergrund, Musik
- **2.2:** Akkorde, Transponieren, ChordPro- und OpenLyrics-Import, Liedblätter und Ablauf als PDF
- **2.3:** Ablauf aus ChurchTools, Arrangements, Countdown für die Gemeinde, Vorlagen für Einblendungen
  (Kinderruf), Lauftext, Notizen, Web-Schnittstelle für Companion
- **3.0:** Folien-Designer, Darstellungs-Vorlagen je Element und Ausgabe, Ebenen je Ausgabe,
  Hintergrundwechsel live, Bedienungsanleitung
- **3.1:** Menü „Einfügen“, automatisches Sichern des Ablaufs, Downloads als GitHub-Release
- **3.2:** Uhr als Element im Folien-Designer
- **3.3:** Fenster „Über“ mit Version, Projektseite und Update-Suche
- **3.4:** Ausgaben als Webseite (Beamerbild, Stage-Monitor) für Fernseher, Tablets und OBS
- **3.5:** Neue Menüs (auf dem Mac in der Systemleiste), Rückgängig, Drucken, Ablauf als Paket mit allen Dateien
- **3.6:** Internetseiten und YouTube-Videos live auf dem Beamer, bedienbar aus dem Hauptfenster
- **3.7:** Abspielen, Pause, Stopp und Zeitleiste für Videos, YouTube und Musik, auch in der Referentenansicht

Noch offen: Planning Center, XPS, Liedimport aus PowerPoint, gemeinsame Liederdatenbank im Netzwerk,
Suche in SongSelect direkt im Programm und automatische CCLI-Meldung (beides nur als CCLI-Partner).

### Entwicklerhilfe

`SONGSTREAMER_SCREENSHOT=<ordner> cargo run -p songstreamer` baut einen Demo-Ablauf auf, schaltet ihn live,
speichert `main.png` und `output.png` und beendet sich. Damit lässt sich die Darstellung ohne
Bildschirmaufnahme-Berechtigung prüfen. Optional sind `SONGSTREAMER_DEMO_ITEM`, `SONGSTREAMER_DEMO_SLIDE`,
`SONGSTREAMER_DEMO_OVERLAY`, `SONGSTREAMER_DEMO_STAGE=1` (zusätzlich `stage.png`),
`SONGSTREAMER_DEMO_CLOCK=1`, `SONGSTREAMER_DEMO_DOC=<datei>`, `SONGSTREAMER_DEMO_SELECT` und
`SONGSTREAMER_SHOT_DELAY` (Sekunden bis zum Screenshot, Standard 3).
`SONGSTREAMER_DEMO_OUTPUT=stage` zeigt die erste Ausgabe als Stage-Monitor im Vollbild auf Bildschirm 1.
`SONGSTREAMER_DEMO_NDI=full,plain,text,lower` legt NDI-Ausgaben an, `SONGSTREAMER_NDI_DUMP=<ordner>` speichert
deren Bild als `ndi<n>.png` (auch ohne NDI-Laufzeit), `SONGSTREAMER_DEMO_PARALLEL=<bibel.xml>` zeigt den
Demo-Psalm mit zweiter Übersetzung. `SONGSTREAMER_DOWNLOAD_DIR=<ordner>` ersetzt den Download-Ordner,
den der SongSelect-Import beobachtet.

`SONGSTREAMER_DEMO_PLAN=<datei.ssplan>` zeigt einen eigenen Ablauf, `SONGSTREAMER_DEMO_BACKGROUND=<datei>`
setzt den Hintergrund, `SONGSTREAMER_DEMO_OPEN=designer|settings|outputs|bible|song|churchtools|about` öffnet ein
Fenster (Bilder der Anleitung), `SONGSTREAMER_DEMO_TICKER=1` zeigt die Demo-Einblendung als Lauftext.

## CI/CD (Jenkins → Artifactory)

Das [Jenkinsfile](Jenkinsfile) baut bei jedem Push auf einem Ubuntu-24.04-Agent:
Tests, Linux-Version (`.tar.gz`) und Windows-Version (`.zip` mit `SongStreamer.exe`,
per Cross-Compiling mit MinGW). Builds von `main` werden nach Artifactory hochgeladen:
`songstreamer/<Version>/<Build-Nr>/`. Die Mac-App lässt sich nur auf einem Mac bauen
(`packaging/macos/build_app.sh`).

Läuft Jenkins im Docker-Container, gehören die Build-Werkzeuge ins Jenkins-Image:

```dockerfile
FROM jenkins/jenkins:lts-jdk21
USER root
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config curl zip nasm mingw-w64 \
        clang libclang-dev libfontconfig1-dev libasound2-dev libxcb1-dev libxcb-randr0-dev \
    && rm -rf /var/lib/apt/lists/*
USER jenkins
```

Rust installiert die Pipeline beim ersten Lauf selbst (nach `$HOME/.cargo`, im Container also ins Jenkins-Volume). In Jenkins werden ein
Credential `artifactory` (Benutzername + Zugangs-Token) und ein Multibranch-Pipeline-Job
auf dieses Repository gebraucht; GitHub meldet Pushes per Webhook an `/github-webhook/`.

### Releases auf GitHub

Trägt ein Commit auf `main` das Tag `v<Version aus Cargo.toml>`, baut die Pipeline zusätzlich die
Mac-App und stellt alle Dateien unter
[Releases](https://github.com/luismauriz1/song_streamer/releases) bereit:

```sh
git tag -a v3.7.0 -m "Was ist neu" && git push origin main v3.7.0
```

Dafür braucht Jenkins einmalig:

1. **Credential** `github-release`, Typ „Secret text“: ein Fine-grained Token von GitHub, nur für dieses
   Repository, mit dem Recht *Contents: Read and write*.
2. **Mac-Agent** (optional, sonst fehlt nur die Mac-App): unter *Jenkins verwalten → Nodes* einen
   Node `mac-mini` anlegen: *Permanent Agent*, Label `macos`, Nutzung *Only build jobs with label
   expressions matching this node*, Startmethode *Launch agent by connecting it to the controller* mit
   *WebSocket*, Remote-Verzeichnis `~/.jenkins-agent` als voller Pfad. Danach auf dem Mac:

   ```sh
   brew install openjdk@21
   packaging/jenkins/mac_agent.sh            # fragt nach dem Secret des Nodes
   packaging/jenkins/mac_agent.sh --remove   # entfernt den Dienst wieder
   ```

Der Agent führt Code aus dem Repository auf dem Mac aus. Deshalb im Multibranch-Job keine
Pull Requests aus Forks bauen lassen. Fehlt beim Lauf etwas, wird der Build „instabil“; derselbe
Commit kann erneut gebaut werden, dann ergänzt die Pipeline die fehlenden Dateien.

## Lizenz

SongStreamer ist freie Software unter der **GNU General Public License v3.0 oder neuer**
(GPL-3.0-or-later), siehe [LICENSE](LICENSE). Du darfst das Programm nutzen, untersuchen,
verändern und weitergeben. Veränderte Versionen müssen wieder unter der GPL mit Quelltext
veröffentlicht werden.

Die Beispiellieder in `assets/songs` sind gemeinfrei bzw. für dieses Projekt geschrieben. Die
Demo-Bibel enthält einen kurzen Auszug der gemeinfreien Lutherbibel 1912. SongBeamer ist ein
Produkt eines anderen Herstellers. SongStreamer ist ein unabhängiges Projekt und nur mit dessen
Dateiformaten kompatibel.
