# Architekturentscheidungen (ADR)

Bindend für alle Änderungen (`CLAUDE.md`). Neue Grundsatzentscheidung → neue Datei `NNNN-titel.md` mit Status, Datum, Kontext, Entscheidung, Konsequenzen; hier eintragen.

| Nr. | Titel | Status |
|---|---|---|
| [0000](0000-name-knorke.md) | Produktname „Knorke Engine“ und Namensschema | angenommen; Marken-/Crate-Prüfung offen |
| [0001](0001-modularity.md) | Modularität: eigenständige Crates, erzwungene Abhängigkeitsgrenzen | angenommen |
| [0002](0002-gpu-and-render-lifecycle.md) | GPU-Ownership und Render-Lifecycle | angenommen (Spike A durch ADR 0014/0015 bestätigt; Status nachgezogen 2026-11-30) |
| [0003](0003-simulation-and-time.md) | Simulationszeit, Determinismus und Seeds | angenommen |
| [0004](0004-schema-and-capabilities.md) | Schemas, Capabilities und Diagnosen | teilweise angenommen |
| [0005](0005-rust-rewrite-policy.md) | Rust-Rewrite-Policy | angenommen |
| [0006](0006-data-exchange.md) | Datenaustausch ohne Kopien | angenommen |
| [0007](0007-observability.md) | Gemeinsames Debugging und Analyse | angenommen |
| [0008](0008-events-commands-parallelism.md) | Events, Commands und Parallelität ohne Broker | angenommen |
| [0009](0009-frame-schedule.md) | Frame-Ablauf und Scheduler | angenommen; Stufe 1 in `knorke-runtime` |
| [0010](0010-snapshot-replay-bug-detection.md) | Snapshots, Replay und automatische Fehlererkennung | angenommen |
| [0011](0011-cross-platform-determinism-and-optional-features.md) | Plattformübergreifender Determinismus und abschaltbare Zusatzfeatures | angenommen (Windows und WASM lokal belegt; CI-Bestätigung Linux/ARM offen) |
| [0012](0012-sagax-split.md) | Sagax-Neuschnitt: Grid, Navigation, Perception, AI, Integration | angenommen |
| [0013](0013-cpu-rendering.md) | CPU-Rendering: pixelraum als `knorke-render` + `knorke-lighting` | angenommen (lineares Licht umgesetzt) |
| [0014](0014-chiaro-port-split.md) | Chiaro-Port: Schnitt in `knorke-gpu`/`-post`/`-light2d`, Shader als getrennte Pakete pro Format (Vulkan Standard, D3D12 optional), GPU als Hauptweg | angenommen (`sdl3-sys`-Prüfung offen; ein Paket je Crate seit 2026-11-30 umgesetzt) |
| [0015](0015-chiaro-gate-rust.md) | Chiaro-Gate bestanden: Rust wird Zielimplementierung, sichere Pass-API vor Welle 2 | angenommen |
| [0016](0016-settings-und-warnungen.md) | Settings und Warnungen im Chiaro-Port (P18, P19) | angenommen |
| [0017](0017-pass-plan-2d-licht.md) | Pass-Plan des 2D-Lichts, GPU-Profil in `knorke-integration` (P31) | angenommen (umgesetzt: `knorke_light2d::stages::pass_plan`; Status nachgezogen 2026-11-30) |
| [0018](0018-szene-und-agenten-cli.md) | Szene als Text, Profil `stealth`, Agenten-Kommandozeile | angenommen; Stufe 1 umgesetzt |
| [0019](0019-lichtzeilen-2d-licht.md) | 2D-Licht neu: eine Lichtzeile pro Lampe statt Strahl-Marsch pro Pixel | angenommen 2026-11-27 (umgesetzt, Plan 17.13 L1–L7) |
| [0020](0020-audio.md) | Audio: `knorke-audio` als Mischpult ohne Gerät, Steuerung über Commands, Raumklang Stufe 1 | angenommen (Stufe 1 umgesetzt) |
| [0021](0021-3d-engine-aus-pixelraum.md) | 3D-Engine aus pixelraum: eine Szene, zwei Renderwege (CPU/GPU), Einsatzprofile Dungeon und Shooter | angenommen 2026-11-27 |
| [0022](0022-fenster-echtzeit-eingabe-sdl3.md) | Fenster, Echtzeit-Schleife und Eingabe auf SDL3: `knorke-host` und `knorke-input` als oberste, abnehmbare Schicht | angenommen 2026-11-28 (Schritte 1–8 umgesetzt) |
| [0023](0023-kleines-asset-system.md) | Kleines Asset-System: PNG und WAV über IDs aus einem Ordner | angenommen, umgesetzt 2026-11-28 (`knorke-assets`) |
| [0024](0024-c-schnittstelle-pixel.md) | C-Schnittstelle für den Pixel-Renderer (Ersatz für `pixelraum.h`): `knorke-pixel-c` | angenommen 2026-11-28 |
| [0025](0025-schrift-und-oberflaeche.md) | Schrift und einfache Oberfläche: Bitmap- und TrueType-Schrift, `knorke-text` | angenommen, umgesetzt 2026-11-28 |
| [0026](0026-kollision-und-abfragen.md) | Kollision und Abfrage-Vertrag: Raycast, Shape-Cast, Überlappung, `knorke-collision` | angenommen, umgesetzt 2026-11-29 |
| 0027 | – | Nummer nicht vergeben (übersprungen) |
| [0028](0028-meshes-als-assets-aus-relicforge.md) | Meshes als Assets: GLB-Teilmenge `knorke-mesh/1` aus RelicForge, `Folder::mesh` | angenommen 2026-11-29, Schritte 1–2 umgesetzt (Schritt 3 mit 3D-1) |
| [0029](0029-handgezeichneter-pixel-look-fuer-meshes.md) | Handgezeichneter Pixel-Look für detaillierte Meshes: groß rendern, `knorke_render::pixelate` verkleinert mit Kontrast, Merkmalen, Palette | angenommen 2026-11-29, umgesetzt |
| [0030](0030-querschnitts-konventionen.md) | Querschnitts-Konventionen: Fehler, Codes, Snapshot vs. `SnapshotValue`, Features, Farben, Hash, Determinismus in Mischcrates | angenommen 2026-11-30 (Entscheidung an Claude delegiert) |
| [0031](0031-spielwelt-und-profile.md) | Spielwelt und Profile: Figuren in `Slots`, Spiel als eigene Crate (`knorke-stealth`), Profil-Vertrag `knorke-game` | angenommen 2026-11-30 (Entscheidung an Claude delegiert), Schritte 1–4 umgesetzt |
| [0032](0032-koordinatenraeume-und-raster.md) | Koordinatenräume und Raster: `GridFrame` als einzige Abbildung Raster ↔ Welt, `At` an Raumgrenzen | angenommen 2026-11-30 |
| [0033](0033-starrkoerper-physik.md) | Starrkörper-Physik: `knorke-physics`, ein Solver für 2D und 3D (2.5D = 3D), Snapshot mit Warm-Start-Cache, Befehle und Ereignisse | angenommen 2026-12-01 |
| [0034](0034-physik-abfragen-gelenke-figur.md) | Physik-Abfragen (GJK, Casts), Sensoren, CCD gegen statische Körper, Figurensteuerung, Gelenke (Greifen, Seil, Stab, Feder) | angenommen 2026-12-01 |
| [0035](0035-c-schnittstelle-navigation-syndicate.md) | C-Schnittstelle für Wegsuche und Entscheidungen (Ersatz für `sagax.dll` in Syndicate): `knorke-nav-c` | angenommen 2026-12-01 (Auftrag an Claude), umgesetzt |
| [0036](0036-c-schnittstelle-licht-syndicate.md) | C-Schnittstelle für das 2D-Licht (Ersatz für `Chiaro.dll` in Syndicate): `knorke-light2d-c`, `CHI_*` und `CHI_Api` wie Chiaro 0.5.3 | angenommen 2026-12-01 (Auftrag an Claude), umgesetzt |
| [0037](0037-fluessigkeiten.md) | 2,5D-Flüssigkeit als Höhenfeld mit Tropfen, Benetzung und optischer Referenz | angenommen 2026-12-03 |
| [0038](0038-3d-standard.md) | 3D als Standard für räumliche Hosts, Physik und Flüssigkeitsbeispiel | angenommen 2026-12-03 |
| [0039](0039-fehlerbericht.md) | Fehlerbericht ohne Absturz | angenommen 2026-12-05 |
| [0040](0040-spiele-zuerst.md) | Spiele zuerst, Rust-Kern nach Bedarf, Browser im Vergleich | angenommen 2026-12-13 |
| [0041](0041-musik-sampler.md) | Sample-Musik: SFZ-Sampler, MIDI-Leser und Sequenzer in `knorke-music` | angenommen 2026-12-16 |
| [0042](0042-virtualisierte-geometrie.md) | Virtualisierte Geometrie, GPU-Auswahl und bedarfsgesteuertes Nachladen | angenommen 2026-12-18 |
| [0043](0043-materiallabor.md) | Materialsimulation, brechbare Verbindungen und getrennte Zeichendetails | angenommen 2026-12-29 |
