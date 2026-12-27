# SongStreamer – Konzept

SongStreamer ist eine freie, plattformübergreifende Präsentationssoftware für Gottesdienste,
geschrieben in Rust. Funktionsumfang und Bedienung orientieren sich an **SongBeamer**.
SongStreamer ist eine eigenständige Software: eigener Name, eigenes Aussehen, kein Code oder Material
von SongBeamer. Kompatibel ist sie beim **Dateiformat**: vorhandene `.sng`-Liederdateien und
`.col`-Ablaufpläne lassen sich weiterverwenden.

## 1. Ziel und Zielgruppe

| Rolle | Bedürfnis |
|---|---|
| **Techniker / Beamer-Bediener** | Gottesdienst vorbereiten (Ablaufplan), live schnell und fehlerfrei Folien weiterschalten, im Notfall sofort schwarz/leer schalten |
| **Lobpreisleiter** | Lieder anlegen, Strophenfolge festlegen, mehrsprachige Lieder pflegen |
| **Gemeinde** | gut lesbarer Text auf dem Beamer, ruhige Übergänge, Quellenangabe (Copyright/CCLI) |
| **Band / Sprecher** | Stage-Monitor mit aktueller und nächster Folie, Uhr (Phase 2) |

Plattformen: macOS, Windows, Linux (ein Code-Stand).

## 2. Kernbegriffe

- **Lied (Song)**: Titel, Metadaten (Autor, Melodie, Copyright, CCLI-Nr.) und **Teile**
  (Strophe 1, Refrain, Bridge …). Jeder Teil hat eine oder mehrere **Folien**.
- **Strophenfolge (VerseOrder)**: Reihenfolge, in der die Teile gezeigt werden, z. B.
  `Strophe 1, Refrain, Strophe 2, Refrain`.
- **Folie (Slide)**: ein Bildschirm Text (wenige Zeilen), optional mit Übersetzung.
- **Ablaufplan (Schedule)**: geordnete Liste der Gottesdienst-Elemente: Lieder, Bibelstellen,
  Bilder, Textfolien, Trenner/Überschriften.
- **Ausgabe**: das Vollbildfenster auf dem Beamer.
- **Live / Vorschau**: Was gerade *live* ist und was der Bediener als Nächstes *ansieht*.

## 3. Funktionsumfang

### MVP (Version 0.1, diese Umsetzung)

1. **Liederdatenbank**
   - Ordner mit `.sng`-Dateien einlesen (SongBeamer-Format, UTF-8 und Windows-1252)
   - Volltextsuche über Titel und Liedtext, Ergebnisse sofort beim Tippen
2. **Liededitor**
   - Metadaten und Text bearbeiten, Teile mit `---` und Folien mit `--` trennen (wie im Original)
   - Strophenfolge bearbeiten, Speichern als `.sng`
3. **Ablaufplan**
   - Lieder, Bibelstellen, Bilder, freie Textfolien, Überschriften hinzufügen
   - Sortieren (hoch/runter), entfernen
   - Speichern/Laden (eigenes JSON-Format `.ssplan`), Import von SongBeamer-`.col`
4. **Live-Steuerung**
   - Folienliste des gewählten Elements, Klick oder Tastatur (←/→, Bild↑/↓, Leertaste) schaltet live
   - Direktsprung auf Teile per Taste (z. B. `R` = Refrain, `1`–`9` = Strophe)
   - **Schwarz** (`B`), **Nur Hintergrund / Text aus** (`T`), **Logo** (`L`)
5. **Ausgabefenster**
   - eigenes Fenster, auf Beamer-Monitor verschiebbar, Vollbild per Knopf/`F11`
   - Automatische Schriftgröße, Kontur und Schatten für Lesbarkeit
   - Hintergrund: Farbe oder Bild, pro Lied überschreibbar
   - Fußzeile mit Titel/Copyright auf der ersten Folie eines Liedes (CCLI-konform)
   - Weiche Überblendung zwischen Folien
6. **Mehrsprachige Lieder**: 2 Sprachen, Übersetzung kleiner/kursiv darunter, umschaltbar
7. **Bibel**
   - Zefania-XML-Bibeln (frei verfügbar) laden
   - Stellenangabe tippen: `Joh 3,16`, `Ps 23,1-4`, `1. Kor 13` → Folien automatisch aufteilen
8. **Einblendung (Kurznachricht)**: Text unten einblenden, z. B. „Eltern von Max bitte in den
   Kinderraum“, ohne die aktuelle Folie zu verlassen
9. **Einstellungen**: Schriftart-Größe, Farben, Ränder, Datenordner; gespeichert als JSON

### Phase 2 (bis auf die in der README genannten Punkte in 2.0 bis 3.0 umgesetzt)

- Stage-Monitor (aktuelle + nächste Folie, Uhr, Countdown)
- Fernsteuerung im LAN per Browser (Handy als Fernbedienung), OSC/MIDI
- Video als Folie und als Hintergrund
- PDF-Folien
- CCLI-/VG-Musik-Nutzungsbericht (CSV-Export aus einem Protokoll der gezeigten Lieder)
- Import weiterer Formate (OpenLyrics, ChordPro)

### Bewusst ausgelassen

- PowerPoint-Steuerung (benötigt Office-Automatisierung, nicht plattformübergreifend)
- CCLI-SongSelect-Online-Import (benötigt Vertrag/API-Zugang)
- Kommerzielle Bibelübersetzungen (Lizenz); eigene Zefania-Dateien sind ladbar

## 4. Bedienkonzept

Ein Hauptfenster für den Bediener, ein Ausgabefenster für den Beamer.

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ Datei  Ablauf  Ausgabe  Extras                        [● LIVE] [B] [T] [L]    │
├───────────────┬──────────────────────────────────┬───────────────────────────┤
│ Ablaufplan    │ Folien des gewählten Elements    │ Live-Bild (klein)         │
│  ▸ Begrüßung  │ ┌────────┐ ┌────────┐ ┌────────┐ │ ┌───────────────────────┐ │
│  ♪ Lied A     │ │Str. 1  │ │Refrain │ │Str. 2  │ │ │                       │ │
│  ♪ Lied B     │ └────────┘ └────────┘ └────────┘ │ └───────────────────────┘ │
│  📖 Joh 3,16  │                                  │ Nächste Folie             │
│  🖼 Bild      │                                  │ ┌───────────────────────┐ │
├───────────────┤                                  │ └───────────────────────┘ │
│ Lieder-Suche  │                                  │ Einblendung: [______] [▶] │
│ [suchen...]   │                                  │                           │
│  Lied C   [+] │                                  │                           │
└───────────────┴──────────────────────────────────┴───────────────────────────┘
```

Grundsätze:
- **Ein Klick = live.** Wer eine Folie anklickt, schaltet sie auf den Beamer, wie im Original.
- **Notfalltasten** sind immer sichtbar und per Taste erreichbar.
- **Tastatur zuerst**: Der Bediener kann den ganzen Gottesdienst mit Tastatur fahren.
- **Die Vorschau stimmt mit dem Beamerbild überein**: Vorschau und Ausgabe nutzen denselben Renderer.

## 5. Qualitätsziele

| Ziel | Messbar als |
|---|---|
| Reaktionszeit | Folienwechsel < 50 ms nach Tastendruck |
| Robustheit | Fehlerhafte `.sng`-Dateien werden übersprungen und gemeldet, kein Absturz |
| Kompatibilität | vorhandene SongBeamer-Lieder öffnen und unverändert wieder speichern |
| Start | < 2 s mit 2 000 Liedern |
| Testbarkeit | Kernlogik (Parser, Bibel, Ablauf) ohne GUI getestet |

## 6. Risiken

- **Monitorwahl**: Das GUI-Framework gibt die Monitorliste nicht auf allen Systemen heraus →
  Lösung: Ausgabefenster auf den Beamer ziehen und dort Vollbild schalten (funktioniert überall).
- **Zeichenkodierung alter `.sng`-Dateien** (Windows-1252) → automatische Erkennung, UTF-8 beim Speichern
  nur, wenn die Datei schon UTF-8 war.
- **Schriften**: Systemschriften sind plattformabhängig → eingebaute Standardschrift, eigene TTF ladbar.
