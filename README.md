# Knorke Engine

**Spiele zuerst.** Wir entwickeln den Rust-Kern am Bedarf konkreter Spiele weiter. Vorrang haben echte Spiele als Verbraucher (zuerst Syndicate), schnelle Änderungen und reproduzierbare Fehlersuche durch Agenten. Der Browser ist ein geplantes Vergleichsexperiment. [Arbeitsauftrag und Abnahme](docs/plan.md#1719-arbeitsreihenfolge) · [Strategie ab 13.12.2026](docs/adr/0040-spiele-zuerst.md)

Rust-first, agent-native, kompositionelle Game Engine. Fachmodule (Rendering, Beleuchtung, Navigation, KI, Wahrnehmung) sind einzeln nutzbar und werden über explizite Integrationsprofile verbunden. Herkunft: [Sagax](https://github.com/STARSCrazy/sagax) (KI/Navigation) und [Chiaro](https://github.com/STARSCrazy/chiaro) (Beleuchtung).

**3D ist der Standard für neue räumliche Hosts.** Das Standardprofil enthält den 3D-Software-Renderer, Starrkörperphysik und den Flüssigkeits- und Nebelpass. Planare Spiele können ihre 2D-Module gezielt wählen. [ADR 0038](docs/adr/0038-3d-standard.md)

**Stand (2026-11-30):** Grundlagen, KI-Module, Software-Renderer, GPU-2D-Licht (Chiaro-Port abgeschlossen), Nachbearbeitung, Audio, Szene als Text, Agenten-Kommandozeile, Fenster mit Echtzeit-Schleife und Eingabe, Asset-System (Bilder, Klänge, Meshes), Schrift und einfache Oberfläche, Kollision sowie eine C-Schnittstelle für den Pixel-Renderer stehen.

- Plan: [`docs/plan.md`](docs/plan.md)
- Entscheidungen: [`docs/adr/`](docs/adr/README.md) (Index mit Status)
- Stand mit ausführlichen Berichten: [`docs/stand.md`](docs/stand.md)
- Bestandsaufnahme: [`docs/inventory/`](docs/inventory/)

## Crates

| Crate | Inhalt |
|---|---|
| `knorke-types` | Datenverträge: `Handle`/`Slots`/`HandleMap`/`BitSet`, `Column`/`project`, `EventQueue`/`CommandBuffer`/`Revision`, `Parallel`/`Serial`, `Tick`/`Seed`/`StableHasher`, `Snapshot`/`Checksum`, `Diagnostic`. Ohne Abhängigkeiten, `no_std` + `alloc` |
| `knorke-math` | `Vec2/3/4`, `IVec2/3`, `Affine2`, `Mat4`, `LinearRgba`, `Srgba8`, Geometrie `Aabb2`/`Circle`/`Segment2`/`Capsule2`/`Ray2`, plattformunabhängige Mathematik `det` (inkl. `min`/`max`), Koordinatenräume `At<Space, V>` – festes Layout, ohne Kopie umdeutbar (`bytemuck`), optional `mint` |
| `knorke-observe` | Debugging-Verträge `Sink`, `Probe`, `Inspect`, Fehlererkennung `Invariants`, `ProgressWatch`, Bildheuristiken, begrenzter `Collector` (`no_std`); mit `std`: `Recorder`, Export nach Perfetto/Chrome-Trace und JSON |
| `knorke-grid` | Raumtypen der KI-Module: `Cell`, `Pos`, `HexLayout`, ganzzahlige Richtungstabellen `sine` (`no_std`) |
| `knorke-navigation` | Wegsuche: A*/Dijkstra (`Search`), D* Lite, Flow Fields, Glättung, Formationen, `Navigator` mit Budget; quadratisch und hex, mit Ebenen |
| `knorke-perception` | Wahrnehmung: Sichtkegel, exakte Sichtlinien mit Nebel und Licht, Hören, Aufmerksamkeit, `Awareness`, `Contagion` |
| `knorke-ai` | Entscheidungen: Utility-`Decider`, `StateMachine`, Gedächtnis (`Knowledge`, `Alertness`, `GoalGuess`), Missionen, Gruppen (`Crew`, `Squad`) |
| `knorke-render` | CPU-Software-Renderer im Pixel-Look (aus pixelraum): Raster, Kamera, Gitter, Texturen, Sprites, Picking, Palette, Blending; liefert G-Buffer-Samples ans Licht, sRGB-Ausgabe einmal am Ende |
| `knorke-render3d` | GPU-Renderer für `Scene3d` mit Licht, Schatten und Pixel-Look. Für große statische Meshes bieten `gpu` und `virtual-geometry` zusammen [automatische Detailauswahl und Nachladen](docs/3d/virtualisierte-geometrie.md). |
| `knorke-lighting` | CPU-Licht und Schatten für `knorke-render` (Punktlichter, Sonne, Schattenkarten), linear gerechnet; eingefroren, neues Licht entsteht auf der GPU (ADR 0014) |
| `knorke-gpu` | Sichere Hülle um SDL3 GPU: Handles mit Leck-Zähler, Render-Ziele, Sampler, Upload-Puffer, Shader-Pakete (`kpak`, `ShaderPacks`: je Crate ein Paket, eigenes mit `fullscreen.vert` und `common.hlsli`); der Host besitzt Gerät, Swapchain und Submit (ADR 0002, 0014). Ohne Feature `sdl` nur GPU-freie Logik |
| `knorke-light2d` | 2D-Licht aus Chiaro auf der GPU (ADR 0014, 0019): Licht-Store mit Handles und Snapshots, Projektion, Codecs, Lichtmathematik; mit Feature `gpu` Licht aus Schatten-Zeilen (Punkt, Spot, Linie, Fläche, Sonne, Medium) |
| `knorke-post` | Nachbearbeitung aus Chiaro: Farbübertragung, Tonemap, Grading, Bloom, CRT, Schockwellen; Bloom- und Ausgabe-Pässe auf `knorke-gpu` hinter Feature `gpu` (ADR 0014) |
| `knorke-integration` | Verbindungscode zwischen den Modulen: `ai` (Wahrnehmung → Gedächtnis → Navigation), `pixel` (Renderer + Licht), `gpu` (2D-Licht + Nachbearbeitung, Sprites, Medium, Flächen; eigenes Shader-Paket); Prelude, Szenario- und Bildtests |
| `knorke-game` | Profil-Vertrag zwischen einem Spiel und Werkzeugen, die es nicht kennen: `Profile` (Szenenregeln, Aufbau, Aufträge, Berichte, Bild), `Timed`, Replay-Kopf mit Szenen-Prüfsumme (ADR 0031) |
| `knorke-stealth` | Erstes Spiel: der Stealth-Hof (Wachen in `Slots`, Eindringling), Profil `stealth`, Bild mit 2D-Licht (Feature `view`), Fenster-Programm (Beispiel `stealth_yard`, Feature `window`) (ADR 0031) |
| `knorke-figure` | Spielbare Figur für jedes Spiel: Steuerung, Klettern, Sturz; mit Feature `body` Körper, Kleidung, Mimik, Kamera sowie eine Puppe und 236 Bewegungen (Mesh2Motion und Quaternius, CC0) (Plan 17.4) |
| `knorke-range` | Zweites Spiel: der Schießstand in der Ich-Ansicht (Laufen mit Kollision, Mausblick, Scheiben, Einschussmarken, Wachen mit Skelett-Animation, die zurückschießen), Bild auf dem GPU-3D-Renderer (Feature `view`), Fenster-Programm (Beispiel `shooting_range`, Feature `window`) ([3D-5](docs/3d/3d-5-shooter.md)) |
| `knorke-integration` mit `touch` | [Berührungen an 3D-Modellen](docs/3d/touch.md) aus Kontaktpunkten der Physik oder eigenen Eingaben. Starre und animierte Netze, Gelenke und frei zuweisbare Zonen. |
| `knorke-touch` | Was eine Figur bei Berührung fühlt: Wohlfühlen, Kitzeln, Schmerz, Stress, Gewöhnung und Erregungsverlauf mit ihren Wechselwirkungen (Port von TouchLab, unkalibrierte Annahmen). `Feeling` nimmt Berührungen und gibt je Tick eine `Reaction`; kennt keine Figur und kein Bild (Plan 17.18) |
| `knorke-runtime` | Laufzeit: fester Tick aus Host-Zeit (`FixedStep`), Frame-Ablauf um eine `Simulation` mit Commands am Tick-Anfang (`Runtime`), Systeme als Tabelle in fester Reihenfolge (ADR 0009) |
| `knorke-scene` | Authoring: Szene als Text (`knorke.scene/1`), Komponenten als Rust-Typen mit JSON Schema, Änderungen nur als Change-Set (ganz oder gar nicht, mit Undo) (ADR 0018) |
| `knorke-agent` | Agenten-Ebene, generisch über `Profile`: `discover`, `inspect`, `validate`, `mutate`, `execute`, `render` (PNG, Feature `gpu`) als Funktionen und als Kommandozeile `knorke` für den Stealth-Hof, Antworten in JSON (ADR 0018, 0031) |
| `knorke-audio` | Mischpult ohne Gerät: Stimmen, Busse mit Ducking und Filtern, Raumklang mit Entfernung, Wänden und Laufzeit, sample-genauer Start; der Host stellt Gerät und Thread (ADR 0020) |
| `knorke-audio-sdl` | Ausgabe von `knorke-audio` über SDL3: Standard-Ausgabegerät, Mischer im Audio-Rückruf, Commands über festen Eingang |
| `knorke-host` | Fenster-Host auf SDL3: Fenster, Ereignisschleife, Uhr, GPU-Gerät, Swapchain und Shader-Pakete; oberste, abnehmbare Schicht, das Spiel besitzt die Schleife (ADR 0022) |
| `knorke-input` | Geräteneutrale Eingabe: Tastatur, Maus, Gamepad, Flanken pro Tick und Bindung Eingabe → Aktion (ADR 0022) |
| `knorke-assets` | Kleines Asset-System: Bilder (PNG), Klänge (WAV) und Meshes (`knorke-mesh/1`) über groß-/kleinschreibungsgenaue IDs aus einem Ordner (ADR 0023, 0028) |
| `knorke-text` | Text: Bitmap- und TrueType-Schrift in einer Atlas-Form, Layout ohne Allokation, Zeichnen auf der CPU, kleine Oberfläche (ADR 0025) |
| `knorke-animation` | Skelett-Animation: Skelett, Clips aus Schlüsselbildern, Überblenden zwischen Clips, Skinning auf der CPU; kennt keinen Renderer und kein Dateiformat – Skelett und Clips aus GLB liest `knorke-assets` (Plan 17.4) |
| `knorke-collision` | Kollisionsabfragen: Raycast, Shape-Cast und Überlappung gegen Rasterwände und Körper hinter einem Abfrage-Vertrag (ADR 0026) |
| `knorke-replay` | Replays: Aufzeichnung, Verifikation mit abweichendem Tick und Modul, Sprung zu Tick, Flight Recorder, Minimierung fehlerauslösender Commands |
| `knorke-exec` | Executoren für `Parallel` auf Host-Seite: `Rayon` (Work-Stealing, Standard), `ScopedThreads` (ohne Abhängigkeit, nur für grobe Arbeit) |
| `knorke-pixel-c` (`bindings/`) | C-Schnittstelle des Pixel-Renderers, Ersatz für `pixelraum.h`; Randpaket, nichts im Workspace hängt davon ab (ADR 0024) |
| `knorke-nav-c` (`bindings/`) | C-Schnittstelle für Wegsuche und Entscheidungen (`knorke_nav.dll`, `sx_*` wie `sagax.h`), Ersatz für `sagax.dll` in Syndicate; Randpaket (ADR 0035) |
| `knorke-contract-tests` | crate-übergreifende Vertragstests (kein Kopieren, 0 Allokationen, Layouts), nicht ausgeliefert |
| `xtask` | Repo-Automatisierung, nicht ausgeliefert |

Wie Module Daten austauschen: [ADR 0006](docs/adr/0006-data-exchange.md). Debugging und Analyse: [ADR 0007](docs/adr/0007-observability.md). Events, Commands, Parallelität: [ADR 0008](docs/adr/0008-events-commands-parallelism.md). Frame-Ablauf: [ADR 0009](docs/adr/0009-frame-schedule.md). Snapshots, Replay, Fehlererkennung: [ADR 0010](docs/adr/0010-snapshot-replay-bug-detection.md). Plattformübergreifender Determinismus und abschaltbare Zusatzfeatures: [ADR 0011](docs/adr/0011-cross-platform-determinism-and-optional-features.md). Sagax-Neuschnitt: [ADR 0012](docs/adr/0012-sagax-split.md).

Regeln für die Arbeit am Projekt: [`CLAUDE.md`](CLAUDE.md). Plan, Stand und Ideen-Backlog: Abschnitte 16 (Kurzstand) und 17 (Backlog) im Plan, Berichte in `docs/stand.md`.

Weitere Crates entstehen erst mit Code und Verbraucher (ADR 0001 §8).

## Entwickeln

### 3D-Flüssigkeitsdemo

```sh
cargo run --release -p knorke-integration --example liquid -- target/liquid3.png
```

Das Beispiel rendert zwei übereinanderliegende Wasserbecken, Tropfen, Regen und Nebel. Das Höhenfeld ist über das Beispiel `liquid_heightfield` erreichbar. Die Optik dafür liefert `knorke_lighting::optics`.

### Eimer und Nassreibung

Zwei abspielbare 3D-Versuche vergleichen je drei Eimer mit gleicher Öffnung
über parallelen Rampenspuren. Die erste Szene zeigt Wasser, Erdöl und
Pflanzenöl, die zweite Wasser, Pech und Gleitgel. Die Anschübe sind für alle
Würfel gleich. Ausfluss und Nassreibung verwenden separate illustrative
Materialparameter. Die Clips liegen nach dem Lauf in
`target/physics-liquid-lab/index.html`.

```sh
cargo run --release -p knorke-integration --example physics_lab -- target/physics-liquid-lab --liquids-only
```

Dieselbe Galerie enthält den Kippbecher und die Becherwand. Eine geworfene
Kugel löst den Einsturz aus. Tropfen werden in tieferen Bechern aufgefangen
oder verteilen sich als Pfütze auf dem Boden.

Die Spritzversuche vergleichen Wasserpistole, Schlauch und einen zähen Strahl
sowie Einschläge bei unterschiedlicher Viskosität und Schwerkraft. Der
3D-Transport mit Trägheit, Aufprallspritzer und Trocknung sind konfigurierbar.

Der Dreifachvergleich zur Benetzung zeigt Gummischlauch und anatomischen
Beckenschnitt jeweils trocken, mit aufbauendem Eigenfilm und mit aufgetragenem
Gleitmittel. Die Messwerte zeigen den Vorschub bei gleicher Antriebskraft.
Im interaktiven Beckenschnitt lassen sich Wandfeuchte, Feuchte an der Spitze
und aufgetragenes Gleitmittel separat einstellen. Jede Stellung wählt einen
von 27 vorab berechneten Läufen.

```sh
cargo run --release -p knorke-integration --example physics_lab -- target/physics-lubrication-lab --lubrication-only
```

### Materiallabor

Im [Materiallabor](docs/3d/granularity.md) lassen sich neun 3D-Versuche mit Sand, Schlamm, Stoff, Weichkörpern und Bruch vergleichen. Die Detailstufe ändert nur die Darstellung. Für die Live-Werkzeuge mit installiertem Rust-Ziel `wasm32-unknown-unknown` beide Befehle ausführen. Für reine Wiedergabe reicht der zweite ohne den letzten Dateipfad. Anschließend `target/grain-lab/index.html` lokal öffnen.

```sh
cargo build --target wasm32-unknown-unknown --release -p knorke-wasm-probe --example grain_live
cargo run --release -p knorke-integration --no-default-features --features physics --example grain_lab -- target/grain-lab target/wasm32-unknown-unknown/release/examples/grain_live.wasm
```

Der **GPU-Test** in der Navigation öffnet die zweite Datei `target/grain-lab/gpu.html`. Mit WebGPU berechnet sie bis zu 110.592 trockene Körner und zeigt bei unterstützter Zeitmessung den Aufwand für Physik und Darstellung getrennt an.

### 3D-Physiklabor

Das Beispiel erzeugt 15 einzeln abspielbare Szenen mit Knorkes 3D-Physik und Software-Renderer. Die elastischen Versuche zeigen Spitzstab, Kugelkopf sowie eine anatomische Skizze mit Penis, Vulva und Vaginalkanal. **Kontakt → Direktvergleich** zeigt trockene und gleitfähige Kontakte bei derselben begrenzten Antriebskraft im selben Simulationsschritt nebeneinander. In der anatomischen Szene zeigt **Beckenschnitt · Direktvergleich** den Kanal und seine Lage zu den Nachbarorganen. Danach `target/physics-lab/index.html` im Browser öffnen. **Vergrößern** öffnet die aktive Szene in einer Großansicht, **Escape** schließt sie.

```sh
cargo run -p knorke-integration --example physics_lab --release
```

Ein optionales Argument nach `--` wählt das Ausgabeverzeichnis. Die Galerie funktioniert lokal ohne Server, SDL oder Shader-Pakete.

### Prüfungen

Für einen schnellen lokalen Check den Workspace bauen und die Unit-Tests der Bibliotheken ausführen:

```sh
cargo build --workspace
cargo test --workspace --lib
```

Integrationstests gezielt mit `cargo test -p <crate> --test <ziel>` ausführen. Die Aufrufe für die Beispiele stehen bei den jeweiligen Demos.

Für die vollständige Abnahme gelten die [Projektregeln](CLAUDE.md#fertig-heißt).

```sh
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features
cargo xtask deps         # verbotene Abhängigkeitskanten (ADR 0001)
cargo xtask standalone   # jede Bibliothek einzeln, ohne Default-Features
cargo bench -p knorke-contract-tests   # Zugriff, Lookups, Events, Instrumentierung, Parallel-Frame

# Determinismus-Fingerprint auf WASM ohne wasmtime (braucht Node ≥ 20 und `rustup target add wasm32-wasip1`):
cargo test -p knorke-contract-tests --test determinism --target wasm32-wasip1 --no-run
node xtask/wasi-run.mjs target/wasm32-wasip1/debug/deps/determinism-*.wasm
```

Referenz-Repos für Portierung/Vergleich liegen unversioniert unter `reference/`:

```sh
git clone https://github.com/STARSCrazy/sagax  reference/sagax   # fab00c0
git clone https://github.com/STARSCrazy/chiaro reference/chiaro  # 9bc5b9b
```

## Lizenz

Wahlweise [MIT](LICENSE-MIT) oder [Apache 2.0](LICENSE-APACHE), wie im Rust-Ökosystem üblich und wie Sagax. Beiträge stehen unter beiden Lizenzen, sofern nicht anders angegeben.
