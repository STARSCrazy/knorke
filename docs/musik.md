# Sample-Musik mit `knorke-music`

Entscheidung: [ADR 0041](adr/0041-musik-sampler.md). Plan: [17.6](plan.md#176-sound). Messwerte der Probe: [stand.md](stand.md#musik-probe-2026-12-16).

## Was die Crate kann

- **Sampler** (`Sampler`): feste Stimmenzahl, Tonhöhe durch Resampling (kubische Hermite-Interpolation), Zonen nach Taste und Anschlagstärke, Loops, ADSR-Hüllkurve, Lautstärke, Expression, Pan, Haltepedal, Pitch Bend, exklusive Gruppen (Hi-Hat), Keyswitches, Controller-Bedingungen, Round Robin und Zufallsschichten. Zufall kommt aus `splitmix64` über einen Notenzähler, nicht aus der Uhr.
- **Formate:** WAV (8/16/24/32 Bit, Float, Loop-Chunk) und FLAC (selbst geschrieben, keine Fremd-Crate), SFZ (Teilmenge, siehe Rustdoc `knorke_music::sfz`), Standard-MIDI Typ 0 und 1.
- **Sequenzer** (`Player`): rechnet MIDI-Ticks mit Tempowechseln ganzzahlig auf Ausgabe-Frames und startet jede Note sample-genau.
- **Laden nach Bedarf:** `Kit::load` liest nur die Samples der Tasten und Anschlagstärken, die das Stück spielt.
- **Bitgleich und ohne Allokation:** Das Ergebnis hängt nicht von der Puffergröße ab. Nach dem Laden alloziert das Rendern nichts (Vertragstest `no_alloc_music`).

## So hört ein Spiel die Musik

Die Crate kennt kein Gerät und nicht den Mixer. Heute gibt es zwei Wege:

1. **Vorrendern beim Laden** (heute der Weg für Spiele): `Player::bake` rendert das ganze Stück in einen Stereo-Puffer. Das Spiel gibt ihn dem Mixer als `Pcm { stereo: true }` und spielt ihn auf dem Musik-Bus, auch geloopt und mit Ducking. Der Vertragstest `music_in_mixer` zeigt das. Kosten: Speicher (eine Minute Stereo bei 48 kHz ≈ 23 MB als `f32`).
2. **Live im Audio-Rückruf:** `Player::render` in jeden Rückruf. Das geht technisch (keine Allokation), aber der Mixer hat noch keine Datenstrom-Quelle. Das kommt mit den Musikbefehlen (Plan 17.6).

## Werkzeuge

```sh
# zwei kurze, eigene Probestücke als MIDI
cargo run -p knorke-music --example demo_midi -- D:/AIPC/knorke-samples/demos
# Bibliotheken laden (nur Python-Standardbibliothek), nach D:\AIPC, nie ins Repo
python crates/knorke-music/tools/fetch_libs.py D:/AIPC/knorke-samples orchestra|rock|piano|all
# MIDI + SFZ-Satz -> WAV, mit Pegelbericht
cargo run --release -p knorke-music --example render -- song.mid --sfz <datei.sfz|kit-ordner> out.wav
```

Ein Kit-Ordner hat eine `kit.txt`, die GM-Programme und das Schlagzeug (Kanal 10) SFZ-Dateien zuordnet (Format im Rustdoc von `Kit`). `fetch_libs.py` legt sie für Orchester und Rock an.

Der Pegelbericht von `render` nennt den Rohpegel vor dem Normalisieren (Spitze, Anzahl Werte ≥ 1,0 = Übersteuern), dann Spitze, RMS, größten Sprung zwischen zwei Frames und den größten „Knick“ (zweite Differenz). Bei auffälligen Knicken die einzelnen Spuren messen und die Originalaufnahme anhören.

**Ältere Rock-Kits:** Das GitHub-Quellarchiv der Gitarre enthält durch Zeilenumbruch-Konvertierung beschädigte WAVs. Bei Rauschen oder `knorke.music.wav` den Rock-Satz mit dem aktuellen `fetch_libs.py` in einem neuen Ordner anlegen und die MIDI-Beispiele neu erzeugen. Das Skript lädt das [Release v1.000](https://github.com/sfzinstruments/karoryfer.black-and-green-guitars/releases/tag/v1.000) und prüft dessen SHA-256. Die neue MIDI-Datei passt die Gitarrenpegel an diese Aufnahmen an.

## Bibliotheken und Lizenzen

Geprüft an der Originalquelle am 2026-12-16. Samples liegen nie im Repository; `fetch_libs.py` schreibt je Bibliothek eine `SOURCES.txt`.

| Bibliothek | Einsatz | Lizenz | Namensnennung | Quelle |
|---|---|---|---|---|
| VSCO 2 Community Edition (Versilian Studios) | Orchester: Streicher, Holz, Blech, Pauke, Harfe, Glockenspiel | CC0 1.0 („you can do whatever you want with these samples“) | nein | github.com/sgossner/VSCO-2-CE (Branch `SFZ`, Datei `LICENSE`), versilian-studios.com/vsco-community |
| Karoryfer Big Rusty Drums | Rock-Schlagzeug | CC0 1.0 | nein | github.com/sfzinstruments/karoryfer.big-rusty-drums (`LICENSE`) |
| Karoryfer SneakyBass | Rock-Bass | CC0 1.0 („Royalty-free for all commercial and non-commercial use“) | nein | github.com/sfzinstruments/karoryfer.sneakybass |
| Karoryfer Black and Green Guitars | E-Gitarre (Teil „green“) | CC0 1.0 | nein | github.com/sfzinstruments/karoryfer.black-and-green-guitars |
| Salamander Grand Piano V3 (Alexander Holm), SFZ von kinwie | Klavier | CC BY 3.0 | **ja**: „Salamander Grand Piano V3 von Alexander Holm, CC BY 3.0“. Die SFZ-Fassung bittet zusätzlich um einen Hinweis auf github.com/sfzinstruments/SalamanderGrandPiano | archive.org/details/SalamanderGrandPianoV3, github.com/sfzinstruments/SalamanderGrandPiano |
| FluidR3_GM (nur Vergleich, nicht genutzt) | kompletter GM-Satz als SF2 | MIT (Hinweis muss mitgeliefert werden) | ja (Lizenztext) | MuseScore `share/sound/FluidR3Mono_License.md`. Achtung: `MS_General.sf2` dort hat eine ungeklärte Lizenz |

Nicht geprüft: die Händlerseiten von Karoryfer (Weiterleitung auf den Shop). Die Lizenzdateien in den Repositories sind eindeutig CC0.

## Warum kein SF2 in diesem Schritt

Ein GM-Satz als SF2 (FluidR3_GM) wäre der bequemste Weg zu allen 128 Instrumenten. SF2 ist aber ein eigenes Binärformat mit Generatoren und Modulatoren. Für Orchester und Rock reichen die SFZ-Bibliotheken oben, und sie klingen besser als ein GM-Satz. Ein SF2-Lader füllt später dieselben `Region`-Daten; der Sampler ändert sich dafür nicht.

## Grenzen

- SFZ: Filter, LFOs, Effekte und Controller-Modulation werden übergangen (unbekannte Opcodes ändern nichts, nichts wird falsch laut).
- Salamander lädt, nutzt aber ARIA-Erweiterungen (Pedal- und Resonanzschichten, Veltrack-Kurven), die fehlen. Es klingt schlichter als in einem ARIA-Player.
- Keine Datenstrom-Quelle im Mixer, keine Musikbefehle (Überblenden auf den Takt, Schichten).
