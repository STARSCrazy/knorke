# ADR 0030: Querschnitts-Konventionen – Fehler, Codes, Snapshots, Features, Farben, Hash, Determinismus in Mischcrates

Status: angenommen 2026-11-30 (vorgeschlagen von Claude; Entscheidung von Manuel an Claude delegiert) · Datum: 2026-11-30 · Bezug: ADR 0001, 0003, 0004, 0006, 0010, 0011, 0013, 0024, Plan 17.17

## Kontext

In sechs Tagen sind 25 Crates entstanden, zum Teil aus Sagax, Chiaro und pixelraum portiert, zum Teil neu. Die Grundsatz-ADRs (0001–0011) gelten, lassen aber Einzelfragen offen, die jede Crate anders beantwortet hat. Eine Durchsicht am 2026-11-30 (Plan 17.17) fand:

- **Fehler:** drei Stile – `Result<_, Diagnostic>` (gpu, host, integration, assets), eigenes Enum mit `to_diagnostic` (ai, light2d, post) und `Result<_, String>` in öffentlicher API (`knorke-audio-sdl`).
- **Codes:** `knorke-integration` vergibt `knorke.stealth.*`; die Texte von `SnapshotError::Invalid` sind teils mit Präfix (`knorke.ai…`), teils ohne (`"obstacle"`, `"stealth: …"`).
- **Snapshots:** Die Regel „jedes Modul mit Simulationszustand implementiert `Snapshot`“ wird unterschiedlich gelesen. KI und Wahrnehmung liefern nur `SnapshotValue`; ihr Zustand steckt in Komponenten, die der Host besitzt.
- **Features:** Das Backend-Feature heißt in gpu, host und audio-sdl `sdl`, sonst `gpu`.
- **Farben:** neben `Srgba8`/`LinearRgba` auch `u32 0xRRGGBB`, `[f32; 3]`, `[u8; 4]`.
- **Hash und Zufall:** Der SplitMix64-Finalizer steht dreimal im Code, FxHash zweimal, die sRGB-Kurve fünfmal.
- **Determinismus-Lücke:** `knorke-integration/clippy.toml` lockert das Verbot plattformabhängiger Float-Funktionen für die ganze Crate, weil sie auch Darstellung enthält – damit auch für die Simulation des Stealth-Hofs und den KI-Klebecode.

## Entscheidung

1. **Fehler.** Öffentliche fehlbare Funktionen liefern nie `String`. Erlaubt sind:
   - `Result<_, Diagnostic>`, wenn der Aufrufer den Fehler nur meldet (I/O, Geräte, Laden, Validieren, Host- und Integrationsgrenzen);
   - ein eigenes Fehler-Enum mit `to_diagnostic()` (stabiler Code), wenn der Aufrufer nach Fehlerart verzweigt.
   Interne Hilfsfunktionen (`pub(crate)`) sind frei.
2. **Diagnostic-Codes.** `knorke.<modul>.<…>`, wobei `<modul>` der Crate-Name ohne `knorke-` ist (Bindestrich → Unterstrich). **Profile in `knorke-integration` zählen als eigenes Modul:** `knorke.<profil>.<…>` (heute `knorke.stealth.*`). Texte von `SnapshotError::Invalid` beginnen mit demselben Präfix (`"knorke.light2d.obstacle: …"`), damit ein fehlgeschlagenes Restore dem Modul zugeordnet werden kann.
3. **`Snapshot` vs. `SnapshotValue`.** Präzisierung von ADR 0010:
   - Eine Crate, die Simulationszustand **besitzt** (Store, Welt, Navigator), implementiert `Snapshot` mit eigenem Abschnitt und Versionsnummer.
   - Eine Crate, deren Zustand in **Werten liegt, die der Host besitzt** (Komponenten wie `Knowledge`, `Awareness`, `StateMachine`), implementiert `SnapshotValue` für diese Typen; der Abschnitt gehört dem Besitzer (z. B. Profil `stealth`).
   - Kein Snapshot für Daten, die aus der Szene folgen (Wände) oder jeden Tick neu gebaut werden (Kollisionskörper, Eingabeflanken). Das steht im Rustdoc des Typs.
4. **Feature-Namen.**
   - `sdl`: Die Crate linkt SDL3 selbst (`knorke-gpu`, `knorke-host`, `knorke-audio-sdl`).
   - `gpu`: Die Crate hat GPU-Pfade über `knorke-gpu` (light2d, post, integration, runtime, agent, contract-tests).
   - `sdl-build-static`: in jeder Crate, deren Tests oder Beispiele ein Gerät öffnen; leitet an `knorke-gpu/sdl-build-static` bzw. `sdl3-sys/build-from-source-static` weiter.
   - `std`: in Crates, die auch `no_std` laufen.
   Neue Crates folgen diesem Schema; Umbenennen bestehender Features ist nicht nötig, weil sie ihm schon folgen.
5. **Farben an Crate-Grenzen.** Öffentliche Rust-APIs nehmen und liefern `knorke_math::{Srgba8, LinearRgba}`, auch `knorke-render`, `knorke-lighting` und `knorke-integration` (Partikel- und Lichtfarben, Hintergrund, Nebel, Umriss, Umgebungslicht, Himmelstönung, Tageslicht). `u32 0xRRGGBB` gibt es nur noch in der C-Schnittstelle `knorke-pixel-c` (ADR 0024); sie rechnet an ihrer Grenze mit `Srgba8::from_rgb_u32`/`to_rgb_u32` um (oberstes Byte ignoriert wie bisher). Wo die alte API kein Alpha hatte, wird das Alpha von `Srgba8` ignoriert; das steht im Rustdoc. Innen dürfen Hot Paths gepackte Werte behalten, umgerechnet wird einmal an der API-Kante, nicht pro Pixel. Bilder und Goldens bleiben bitgleich.
6. **Hash, Zufall, Farbkurven aus einer Quelle.**
   - `knorke_types::{splitmix64, unit_f32}` für ganzzahliges Hashen zu Zufallswerten, `knorke_types::StableHasher` für FxHash. Keine eigenen Kopien mehr.
   - Bestehende Funktionen mit **anderer Eingabemischung** (z. B. `hash01` in Licht und Partikeln, MurmurHash-Finalizer in `knorke-lighting`) behalten ihre Mischung, damit Bilder, Goldens und der Determinismus-Fingerprint gleich bleiben; sie benutzen aber die gemeinsamen Bausteine.
   - sRGB-Kurve (`srgb_to_linear`, `linear_to_srgb` für `f32`) und `BAYER4` nur aus `knorke-math`.
   - Luma-Gewichte: Rec. 709 (`knorke_math::LUMA_709`) für lineares Licht. Rec. 601 bleibt in `knorke-render` (Palettenwahl, Pixelate, Texturen), weil es dort auf sRGB-Werten arbeitet und die Bilder davon abhängen; der Code nennt das ausdrücklich.
7. **Determinismus in Mischcrates.** Enthält eine Crate Simulation **und** Darstellung, gilt die Workspace-`clippy.toml`. Darstellungsmodule lockern **pro Modul** mit `#[allow(clippy::disallowed_methods)]` und Begründung an der `mod`-Zeile, nicht crate-weit. Eine crate-eigene `clippy.toml` mit gelockerten Float-Regeln ist nur für reine Darstellungs-Crates erlaubt (`knorke-render`, `knorke-lighting`).
8. **Profile.** ~~Bleiben bis zum zweiten Spiel als Features in `knorke-integration`.~~ Ersetzt durch ADR 0031 (2026-11-30): ein Spiel ist eine eigene Crate (`knorke-stealth`), seine Codes folgen dem Crate-Namen.

## Konsequenzen

- `knorke-audio-sdl` liefert `Diagnostic` statt `String` (Code `knorke.audio_sdl.open`).
- `SnapshotError::Invalid`-Texte in `knorke-light2d` und Profil `stealth` bekommen das Präfix. Das ändert nur Fehlertexte, keine Snapshot-Formate.
- `knorke-integration/clippy.toml` entfällt; die Darstellungsmodule bekommen Modul-`allow`. Verstöße in Simulationsmodulen werden behoben, ohne den Determinismus-Fingerprint zu ändern, oder mit Begründung lokal erlaubt.
- `knorke-navigation` benutzt `StableHasher` statt eigener FxHash-Kopie (gleiche Werte für Ganzzahl-Schlüssel; die Tabelle ist nur ein Index, ihre Werte erscheinen nirgends).
- Farben in render, lighting und integration sind `Srgba8` (breaking); `knorke-pixel-c` behält `u32` in seinen C-Strukturen.
- CLAUDE.md nennt die Regeln 1–7 in Kurzform.
