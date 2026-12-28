# SongStreamer – Technisches Design

Baut auf [01_KONZEPT.md](01_KONZEPT.md) auf.

## 1. Technologiewahl

| Bereich | Wahl | Begründung |
|---|---|---|
| Sprache | Rust (Edition 2024) | schnell, sicher, ein Binary pro Plattform |
| GUI | `eframe`/`egui` 0.38 | plattformübergreifend, **mehrere Fenster (Viewports)** im selben Prozess, GPU-Rendering, einfache eigene Zeichenroutinen |
| Kodierung | `encoding_rs` | Windows-1252-`.sng`-Dateien |
| XML | `quick-xml` | Zefania-Bibeln |
| Bilder | `image` | Hintergründe, Bildfolien |
| Persistenz | `serde` + `serde_json` | Einstellungen, Ablaufplan |
| Dateidialoge | `rfd` | native Dialoge |
| Pfade | `directories` | Konfig-/Dokumentordner pro Betriebssystem |
| Fehler | `thiserror` (Kern), `anyhow` (App) | |

## 2. Architektur

Cargo-Workspace mit zwei Crates. Der Kern hat **keine GUI-Abhängigkeit**, damit er voll testbar ist.

```
song_streamer/
├── Cargo.toml                    (Workspace)
├── crates/
│   ├── core/  (songstreamer-core)
│   │   └── src/
│   │       ├── song.rs           Datenmodell Lied, Teil, Folie
│   │       ├── sng.rs            .sng lesen/schreiben (SongBeamer-Format)
│   │       ├── library.rs        Liederordner scannen, Volltextsuche
│   │       ├── bible.rs          Zefania-XML, Bücher, Stellenangaben
│   │       ├── schedule.rs       Ablaufplan (JSON) + .col-Import
│   │       ├── slides.rs         Element → Liste darstellbarer Folien
│   │       ├── presentation.rs   Live-Zustand, Navigation, Modi
│   │       └── settings.rs       Theme & Einstellungen
│   └── app/   (songstreamer, Binary)
│       └── src/
│           ├── main.rs           Start, Fenster
│           ├── app.rs            Zustand, Tastatur, Fensteraufbau
│           ├── render.rs         EIN Renderer für Vorschau, Thumbnails und Beamer
│           ├── textures.rs       Bild-Cache (Pfad → GPU-Textur)
│           └── ui/               Panels: Ablauf, Bibliothek, Folien, Live, Editor, Bibel, Einstellungen
├── assets/                       Beispiellieder, Demo-Bibel
└── docs/
```

### Datenfluss

```
 .sng/.xml/.ssplan ──▶ core (Parser) ──▶ Song / Bible / Schedule
                                              │
                                   slides::build(item) ──▶ Vec<SlideContent>
                                              │
 Tastatur/Maus ──▶ Presentation (Live-Zustand: Element, Folie, Modus, Einblendung)
                                              │
                                   RenderFrame (was ist sichtbar?)
                                   ┌──────────┴──────────┐
                          render::paint (Vorschau)   render::paint (Beamer-Viewport)
```

Die App läuft in **einem Thread**. Das Ausgabefenster ist ein egui-*immediate viewport*: Es teilt sich
den Zustand ohne Locks mit dem Hauptfenster und wird im selben Frame gezeichnet. So zeigen Vorschau und
Beamer immer denselben Zustand.

## 3. Datenmodell (core)

```rust
struct Song {
    path: Option<PathBuf>,
    headers: Vec<(String, String)>,   // alle #Key=Value in Originalreihenfolge (Round-Trip!)
    parts: Vec<SongPart>,
    encoding: SngEncoding,            // Utf8Bom | Utf8 | Windows1252
}
// Bequeme Zugriffe: title(), author(), copyright(), ccli(), verse_order(), lang_count()

struct SongPart { label: String, slides: Vec<SongSlide> }   // „Strophe 1“, „Refrain“ …
struct SongSlide { lines: Vec<String> }                     // Rohzeilen inkl. Übersetzungszeilen

enum ScheduleItem {
    Song   { path: PathBuf, title: String },
    Bible  { reference: String, translation: PathBuf },
    Image  { path: PathBuf, title: String },
    Text   { title: String, body: String },      // freie Textfolien, \n\n = neue Folie
    Header { title: String },                    // Überschrift/Trenner, nicht präsentierbar
}

struct SlideContent {                // Ergebnis von slides::build – GUI-unabhängig
    label: String,                   // „Strophe 1“, „Joh 3,16“
    kind: SlideKind,                 // Text { lines, translation } | Image(path) | Empty
    footer: Option<String>,          // „Titel – Autor © … CCLI 123“
    background: Option<PathBuf>,     // Lied-spezifischer Hintergrund
}

struct Presentation {
    item: Option<usize>, slide: usize,       // was ist LIVE
    mode: Normal | Black | BackgroundOnly | Logo,
    overlay: Option<String>,                 // Einblendung
    changed_at: Instant, previous: Option<RenderFrame>   // Überblendung
}
```

## 4. Dateiformate

### 4.1 `.sng` (SongBeamer-kompatibel)

```
#LangCount=2
#Title=Großer Gott, wir loben dich
#Author=Ignaz Franz
#(c)=Public Domain
#VerseOrder=Strophe 1,Strophe 2
---
Strophe 1
#1 Großer Gott, wir loben dich,
#2 Holy God, we praise thy name,
#12
--A
Strophe 1
#1 Herr, wir preisen deine Stärke.
---
Strophe 2
…
```

Regeln:
- Kopfzeilen `#Key=Value` bis zur ersten Trennzeile.
- `---` beginnt einen neuen **Teil**. Ist seine erste Zeile eine bekannte Teilbezeichnung
  (Vers/Verse/Strophe/Refrain/Chorus/Bridge/Pre-Chorus/Intro/Outro/Coda/Misc/Teil/…, optional mit
  Nummer oder Buchstabe), wird sie zum Namen des Teils.
- `--` (auch mit Zusatz wie `--A`) = neue Folie innerhalb desselben Teils. Steht danach der Teilname
  erneut, wird er als Wiederholung erkannt und beim Speichern wieder geschrieben.
- Sprachen (geprüft an einer echten SongBeamer-4.20-Datei): Präfix `#1 ` = Sprache 1, `#2 ` = Sprache 2,
  `#12` = beide Sprachen (z. B. Leerzeile). Zeilen ohne Präfix zählen als Sprache 1. Fehlen Präfixe ganz
  und ist `#LangCount=2`, wechseln sich die Zeilen ab. Welche Sprache Haupttext ist, legt die Einstellung
  „Haupttext zweisprachiger Lieder“ fest. `#TitleLang2` liefert den Titel in Sprache 2.
- Fußzeile: Titel, Autor, `#Translation` (Übersetzer), `#(c)` und `#NatCopyright`, CCLI-Nummer.
- Formatierungs-Tags wie `<b>`, `<i>`, `<color=…>` werden für die Anzeige entfernt, bleiben in der Datei.
- Unbekannte Kopfzeilen (z. B. `#Chords`) bleiben beim Speichern erhalten.
- Kodierung: BOM → UTF-8; gültiges UTF-8 → UTF-8; sonst Windows-1252. Gespeichert wird in der
  ursprünglichen Kodierung. Neue Lieder werden als UTF-8 mit BOM gespeichert.

### 4.2 `.col` (SongBeamer-Ablaufplan, nur Import)

Delphi-Objektnotation:
```
object AblaufPlanItems: TAblaufPlanItems
  items = <
    item
      Caption = 'Gr'#252'n'      ← Delphi-Strings: '…', '' = ', #252 = Zeichencode, + verbindet
      FileName = 'Lieder\Lied.sng'
    end>
end
```
Zuordnung: `.sng` → Lied (über den Dateinamen in der Bibliothek gesucht), Bildendung → Bild,
sonst → Überschrift.

### 4.3 `.ssplan` (eigener Ablaufplan)

JSON: `{ "version": 1, "items": [ { "type": "song", "path": "…", "title": "…" }, … ] }`

### 4.4 Zefania-XML (Bibel)

`XMLBIBLE[biblename] > BIBLEBOOK[bnumber,bname,bsname] > CHAPTER[cnumber] > VERS[vnumber]`.
Bücher werden über die Nummer 1–66 erkannt. Eine eingebaute Tabelle deutscher und englischer
Namen/Abkürzungen erlaubt `Joh`, `Johannes`, `John`, `1Kor`, `1. Kor`, `Ps`, `Psalm` …

Stellenangaben: `Buch Kapitel[,|:Vers[-Vers]]`, auch `Buch Kapitel,Vers-Kapitel,Vers` über Kapitelgrenzen.
Aufteilung auf Folien: höchstens ~350 Zeichen pro Folie, Verse werden nicht zerteilt.

## 4.5 Dokumente, Uhr, Kamera

- **Dokumente** (`ScheduleItem::Document`): Präsentationen werden im Hintergrund in PDF umgewandelt
  (LibreOffice → Keynote → PowerPoint per AppleScript, unter Windows PowerPoint per COM). PDF-Seiten rendert
  `hayro` (reines Rust) als PNG in `<cache>/documents/<hash>/page-NNN.png`. `pages.txt` wird zuletzt
  geschrieben, damit nie ein halb fertiger Stand benutzt wird. Der Hash berücksichtigt Pfad, Größe und
  Änderungszeit. Solange gerendert wird, meldet der Kern `CoreError::Pending`.
- **Uhr**: Einblendung (`Presentation::clock_overlay`) und eigene Folienart `SlideKind::Clock`. Die Uhrzeit
  wird einmal pro Frame formatiert, das Datum auf Deutsch ohne Locale-Datenbank.
- **Kamera** (`SlideKind::Camera(gerät)`): `nokhwa` liest in einem Thread pro Gerät. Das neueste Bild wird pro
  Frame als Textur hochgeladen. Kameras laufen nur, solange sie live, als nächste Folie, in der Vorschau
  oder im Kamera-Dialog gebraucht werden.

## 4.6 Ausgaben, NDI und Fernsteuerung (Version 2)

- `Settings.outputs: Vec<OutputConfig>` ersetzt das einzelne Ausgabefenster (alte Einstellungen werden
  übernommen). Jede Ausgabe: Name, Art (`Window` | `Ndi`), Inhalt (`Full` | `TextOnly` | `LowerThird`),
  Projektionsgröße, Verschiebung, NDI-Auflösung, Fensterposition.
- Fenster-Ausgaben sind eigene egui-Viewports. NDI-Ausgaben haben kein Fenster: Die Szene wird in eine
  versteckte Ebene gemalt, die Formen werden wieder entnommen und im nächsten Frame (damit neue Glyphen
  schon hochgeladen sind) mit egui-wgpus Renderer in eine Textur gerendert. Das Bild wird asynchron
  zurückgelesen (drei Puffer) und von einem eigenen Thread per NDI gesendet.
- Die NDI-Laufzeit wird zur Laufzeit geladen (`libloading`, nur die stabilen C-Funktionen
  `NDIlib_send_*`); SongStreamer enthält keinen NDI-Code.
- Fernsteuerung: OSC-Thread (UDP, `rosc`) und MIDI-Eingänge (`midir`) schicken `remote::Command`s über
  einen Kanal; die App führt sie im nächsten Frame aus.
- Liednutzung: `core::usage` protokolliert gezeigte Lieder einmal pro Tag und erstellt Quartalsberichte
  als CSV.

## 4.7 SongSelect-Import (Version 2.0.2)

- `core::songselect` liest die beiden Liedtext-Downloads von CCLI SongSelect: die Textdatei
  (Titel, Abschnitte mit Überschrift, Fußzeile mit „CCLI Song #“/„CCLI-Liednummer“, Autoren und ©)
  und die Importdatei `.usr` (`[S A<nummer>]`, `Title=`, `Author=`, `Fields=`/`Words=` mit `/t`
  zwischen Abschnitten und `/n` zwischen Zeilen). Lizenzhinweis und Lizenznummer der Gemeinde werden
  verworfen, Akkorde in `[…]` entfernt.
- Abschnittsnamen werden übersetzt (Verse → Vers, Chorus → Refrain, Pre-Chorus → Pre-Refrain),
  Abschnitte mit mehr als vier Zeilen gleichmäßig auf Folien verteilt.
- Ergebnis ist ein normales `Song`, das als `.sng` (UTF-8 mit BOM) gespeichert wird; Kopfzeilen
  `Title`, `Author`, `(c)`, `CCLI`, ggf. `Key`.
- App (`songselect.rs`): Importdialog, Ziehen und Ablegen, und `DownloadWatch`, der alle 2 s den
  Download-Ordner nach neuen `.txt`/`.usr`-Dateien seit Programmstart durchsucht, nur echte
  SongSelect-Dateien übernimmt und bei gleicher CCLI-Nummer keine Kopie anlegt.
- Kein Login, kein Auslesen der SongSelect-Website: das ist nach den CCLI-Bedingungen nur Partnern
  über die offizielle Schnittstelle erlaubt.

## 4.8 Medien, Akkorde, Planung und Gestaltung (Version 2.1 bis 3.0)

- **Video:** ein FFmpeg-Prozess liefert Einzelbilder (PAM, RGBA, 30 Bilder/s, höchstens 1080p), ein
  zweiter den Ton. Die Uhr folgt den abgespielten Tonabschnitten, ohne Ton der Systemzeit.
- **Akkorde:** im Text als `[G]`, in der `.sng`-Datei als SongBeamer-Kopfzeile `#Chords` (Base64 aus
  Spalte, Zeile, Akkord). `#Transpose` zählt Halbtöne. Nicht zuordenbare Tabellen bleiben unverändert.
- **Arrangements:** Kopfzeile `#Arrangement=Name:Teil,Teil`, eine je Arrangement.
- **Ablauf-Eintrag:** `ScheduleEntry` ergänzt jedes Element um `note`, `arrangement` und `template`.
- **ChurchTools:** nur lesend über `/api/events`, `/agenda` und `/agenda/songs`, Kopfzeile
  `Authorization: Login <Token>`, nur https, keine Weiterleitungen. Token im Klartext in `settings.json`.
- **Eigene Folien:** `design::DesignSlide` mit Elementen (Text, Rechteck, Ellipse, Bild, Uhr). Lage und Größe
  sind Anteile der Folie, Schriftgrößen beziehen sich auf 1080 Pixel Höhe.
- **Vorlagen:** `Settings::templates` (Name + `Theme`). Reihenfolge: Ausgabe, Element, Standard.
- **Webausgaben:** `OutputKind::Web` nutzt dieselben Bilder ohne Fenster wie NDI (`offscreen.rs`).
  `web_output.rs` komprimiert sie (JPEG, mit Transparenz PNG) und liefert unter `/<Nr>` eine Seite, die über
  `/<Nr>/bild?nach=<Folge>` auf das nächste geänderte Bild wartet. Eigener Port, nur lesend, Passwort über
  HTTP Basic. Ohne Zuschauer wird seltener gezeichnet.
- **Ebenen:** `OutputConfig::show_slide`, `show_messages`, `show_clock`; der Renderer bekommt sie als `Look`.

## 5. Rendering

`render::paint(painter, rect, frame, theme, textures)` zeichnet ein 16:9-Bild in jedes Rechteck:

1. Hintergrund: Farbe → Bild (cover-skaliert)
2. Modus Black → alles schwarz; BackgroundOnly → nur Hintergrund; Logo → Logobild/Titel
3. Text: Basisgröße als Anteil der Höhe (Vorschau und Beamer sehen proportional gleich aus).
   Schrift wird verkleinert, bis Text **und** Übersetzung in den Bereich passen (binäre Suche über
   die Galley-Höhe). Kontur durch 8-fach versetztes Zeichnen, danach Schatten.
4. Fußzeile (Copyright) unten links, klein
5. Einblendung: halbtransparenter Balken unten
6. Überblendung: altes Bild mit Deckkraft `1-t`, neues mit `t` (t über 250 ms)

## 6. Benutzeroberfläche

- Internetseiten: `browser.rs` startet Chrome, Edge oder Chromium ohne Fenster und holt das Bild über das
  DevTools-Protokoll; es wird wie ein Kamerabild gemalt. YouTube läuft im eingebetteten Player
  (`web/youtube.html`). Test mit echtem Browser: `cargo test -p songstreamer -- --ignored page_can`
- Menüs: einmal beschrieben in `menu.rs`, ausgeführt in `menu_actions.rs`. Auf dem Mac stehen sie in der
  Systemleiste (Crate `muda`), sonst im Fenster. `SONGSTREAMER_MENU=window` zeigt die Fensterfassung auch dort
- Oben: Menüleiste + Live-Werkzeugleiste (Ausgabe an/aus, Vollbild, Schwarz, Text aus, Logo)
- Links: Ablaufplan (oben), Liedersuche (unten)
- Mitte: Folien des gewählten Elements als Kacheln. Klick = live. Die Live-Folie ist rot umrandet.
- Rechts: Live-Bild, nächste Folie, Einblendungsfeld
- Dialoge: Liededitor, Bibelstelle einfügen, Einstellungen

### Tastenbelegung (wenn kein Textfeld aktiv ist)

| Taste | Aktion |
|---|---|
| → / ↓ / Bild↓ / Leertaste | nächste Folie (am Ende: nächstes Element) |
| ← / ↑ / Bild↑ | vorherige Folie |
| Pos1 / Ende | erste / letzte Folie |
| Strg+↓ / Strg+↑ | nächstes / vorheriges Ablaufplan-Element |
| `1`–`9`, `0` | Folie 1–9, `0` = Folie 10 des Live-Elements (wie SongBeamer) |
| `R` | Refrain/Chorus |
| `B` | Schwarz an/aus |
| `T` | Text aus (nur Hintergrund) an/aus |
| `L` | Logo an/aus |
| `Esc` | alles zurück auf Normal, Einblendung aus |
| `F11` | Vollbild des Ausgabefensters |

## 7. Einstellungen und Speicherorte

- Konfiguration: `<config_dir>/songstreamer/settings.json` (macOS: `~/Library/Application Support/…`)
- Daten (Standard, änderbar): `~/Documents/SongStreamer/{Songs,Bibles,Backgrounds,Plans}`
- Beim ersten Start werden die Ordner angelegt und Beispiellieder und die Demo-Bibel hineinkopiert.

## 8. Fehlerbehandlung

- Kern liefert `Result<_, CoreError>`. Fehlerhafte Lieder landen in `Library::errors` und werden in
  der Statusleiste gemeldet.
- Die GUI zeigt Fehler als Hinweis (Toast/Statuszeile). Ein Fehler beendet nie die laufende Präsentation.

## 9. Tests

- `sng`: Parsen (Teile, `--`, Übersetzung beider Varianten, Tags), Kodierung, Round-Trip
- `col`: Delphi-Strings (`''`, `#252`, `+`-Verkettung)
- `bible`: Buchnamen, Stellenparser, Zefania-Parsing, Folienaufteilung
- `presentation`: Navigation über Elementgrenzen, Modi
- `slides`: Strophenfolge, Fußzeile auf erster Folie
