# ADR 0041 – Sample-Musik: SFZ-Sampler, MIDI-Leser und Sequenzer in `knorke-music`

- Status: angenommen
- Datum: 2026-12-16
- Bezug: ADR 0001, 0006, 0008, 0011, 0020 und [Plan 17.6](../plan.md#176-sound)

## Kontext

`knorke-audio` (ADR 0020) ist ein Mischpult für PCM. Musik kam bisher nur aus dem Retro-Synthesizer (`chip`) und dem OPL-Emulator. Echte Instrumente (Orchester, Klavier, Rock-Band) brauchen aufgenommene Samples, die nach Tonhöhe und Anschlagstärke gewählt, geloopt, mit Hüllkurve gespielt und von einer MIDI-Datei gesteuert werden. Es gibt freie Bibliotheken dafür (VSCO 2 CE, Salamander Grand Piano, Karoryfer-Samples; Lizenzen in [docs/musik.md](../musik.md)).

Plan 17.6 sagt: Lader für alte Formate gehören ins Spiel, die Engine kennt nur PCM. Das gilt weiter für VOC, SND und ähnliche Spielformate. SFZ, WAV, FLAC und Standard-MIDI sind offene, spielübergreifende Formate; ein Lader pro Spiel brächte nur Kopien.

Die Eigenentwicklung statt `rustysynth` o. Ä. hat Manuel entschieden: gleiche Determinismus-Regeln wie der Mixer (bitgleich, keine Allokation beim Rendern) und volle Kontrolle für das spätere SNES-Verfahren.

## Entscheidung

1. **Neue Crate `knorke-music`**, nicht Teil von `knorke-audio`. `knorke-audio` bleibt klein und ohne Dateiformate. Abhängigkeiten: nur `knorke-math` und `knorke-types` (`Diagnostic`). Eintrag in `xtask/src/deps.rs`; kein Dekoder-Crate: WAV und FLAC sind selbst geschrieben (rund 400 Zeilen), damit die Liste geschlossen bleibt.
2. **Zuschnitt wie der Mixer:** kein Gerät, kein Thread. Der Host leiht einen Stereo-`f32`-Puffer (`Player::render`, `Sampler::render`). Laden allokiert und liest Dateien; danach allokiert das Rendern nie (Vertragstest `no_alloc_music`). Aller Zustand rückt pro Ausgabe-Frame vor (Hüllkurve, Glättung, Abspielposition), daher hängt das Ergebnis nicht von der Puffergröße ab; Mathematik nur über `knorke_math::det`.
3. **Sampler:** feste Stimmenzahl, Tonhöhe durch Resampling mit kubischer Hermite-Interpolation, Zonen nach Taste und Anschlagstärke, Loops (`loop_continuous`, `loop_sustain`, `one_shot`), ADSR, Lautstärke, Expression, Pan, Haltepedal, Pitch Bend mit RPN-Bereich, exklusive Gruppen (Hi-Hat), Stimmenklau (freie, dann leiseste ausklingende, dann älteste Stimme). Zufall (`lorand`/`hirand`) und Round Robin (`seq_*`) kommen aus `splitmix64` über einen Notenzähler, nicht aus einer Uhr.
4. **Format SFZ** (Teilmenge, siehe Rustdoc von `knorke_music::sfz`): Header, `#define`, `#include`, Regionen mit Zonen, Loop, Hüllkurve, Controller-Bedingungen (`loccN`/`hiccN`, `set_ccN`) und Keyswitches. Alles andere (Filter, LFO, Effekte, Controller-Modulation) wird ohne Fehler übergangen. Das reicht für VSCO 2 CE und die Karoryfer-Instrumente; Salamander-V3-SFZ lädt, nutzt aber ARIA-Erweiterungen, die hier fehlen (Pedal- und Resonanzschichten, Veltrack-Kurven).
5. **SF2 nicht jetzt.** FluidR3_GM (SF2) wäre der bequeme GM-Satz für Rock. SF2 ist ein eigenes Binärformat mit Generatoren und Modulatoren (rund 400 Zeilen, wenn man Zonen, Loops und Hüllkurven abdeckt). Für diesen Schritt reichen die CC0-SFZ-Instrumente von Karoryfer (Schlagzeug, Bass, E-Gitarre), mit denen ein Rock-Demo entsteht. SF2 steht als eigener, späterer Schritt (Plan 17.6); er füllt dieselben `Region`-Typen, der Sampler ändert sich nicht.
6. **Samples nur auf Anfrage laden:** `Usage` (gespielte Tasten und Anschlagstärken aus dem MIDI-Stück) begrenzt, welche Dateien gelesen werden. Eine Klavierbibliothek hat Gigabytes, ein Stück braucht einen Bruchteil.
7. **MIDI:** Standard-MIDI-Datei Format 0 und 1. `Song::from_smf` rechnet Ticks mit ganzzahliger Arithmetik (`u128`) und Tempowechseln auf Ausgabe-Frames; `Player` zerlegt jeden `render`-Aufruf an den Ereignis-Frames, damit Noten sample-genau beginnen. Gleiche Ticks: Controller und Programme vor Note-aus vor Note-an.
8. **Kit:** Eine Textdatei `kit.txt` ordnet GM-Programmbereiche und das Schlagzeug (Kanal 10) SFZ-Dateien zu. Eine einzelne `.sfz` spielt alle Kanäle.
9. **Mischpult:** Heute rendert der Host (oder das Beispiel) Musik in einen Puffer; ein Spiel kann einen gerenderten Abschnitt als `Pcm { stereo: true }` an `knorke_audio::Mixer` übergeben. Eine Datenstrom-Quelle im Mixer (Musik live statt vorgerendert) und Musikbefehle im Spiel (Start, Überblenden auf den Takt, Schichten) folgen mit einer eigenen Entscheidung.
10. **Lizenzen:** Samples gehören nicht ins Repository. `tools/fetch_libs.py` lädt sie in einen Ordner außerhalb, mit `SOURCES.txt` je Bibliothek. Aufgenommene Lizenzen: [docs/musik.md](../musik.md).

## Konsequenzen

- Plan 17.6, „Alte Formate“: Lader für Spielformate bleiben pro Spiel; offene Musikformate (SFZ, MIDI, WAV, FLAC) liegen in `knorke-music`.
- Weitere Stufen (Plan 17.6): SNES-Modus (32 kHz, BRR-artige 4-Bit-Kompression, Gauß-Interpolation, Echo mit FIR wie der S-DSP), SF2, Musikbefehle im Spiel, ARIA-Erweiterungen für das Klavier.
- Die FLAC-Prüfsummen werden nicht geprüft; Proben stammen aus Dateien, die der Nutzer selbst wählt.
- Ein Format, das der Sampler nicht kennt, spielt schlichter, nie falsch laut: unbekannte Opcodes ändern nichts.
