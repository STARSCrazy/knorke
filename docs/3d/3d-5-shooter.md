# Schritt 3D-5: Shooter-Grundlagen und Schießstand

Stand: 2026-12-20 (erster Schnitt erledigt: Schießstand ohne Gegner, Entscheidung Manuel 2026-12-20 für Weg A, Weg B danach) · Bezug: ADR 0021 Nr. 5, ADR 0031, ADR 0022, ADR 0026, Plan 17.14

## Entscheidung

Zur Wahl standen zwei Schnitte:

- **A: Schießstand im Hof.** Laufen mit Kollision, Umsehen mit der Maus, Schießen auf Scheiben. Schnell spielbar, nutzt die virtualisierte Geometrie und die Materialien. Keine Gegner.
- **B: Kleines Level mit Gegnern.** Ein echtes Spiel, aber deutlich größer. Animierte 3D-Figuren fehlen noch.

Manuel hat A gewählt, B folgt darauf.

## Was es gibt

Das Spiel ist die Crate `knorke-range` (ADR 0031).

- **Hof als Zahlen** (`arena`): vier Wände mit Relief, 56 Säulen, flacher Boden. `clearance(p)` sagt, wie weit ein Punkt von der nächsten Fläche weg ist. Schüsse und Bild nutzen dieselben Funktionen. Eine Einschussmarke sitzt deshalb auf der Fläche, die gezeichnet wird.
- **Spiel** (`Sim`): 60 Ticks je Sekunde, ein `Command` je Tick (Laufen, Drehen, Neigen, Schießen, Zurücksetzen). Deterministisch über `knorke_math::det`, mit `Snapshot`.
- **Laufen:** Der Körper ist ein Kreis in `knorke-collision` (`GridWorld::shape_cast`). Er gleitet an Wänden und Säulen entlang. Das ist der erste 3D-Verbraucher der Kollisionsabfragen (Plan 17.8).
- **Schießen:** Ein Strahl vom Auge. Scheiben werden als Rechtecke getroffen, der Hof durch Abtasten von `clearance` in Schritten von 4 cm und Halbieren. Eine getroffene Scheibe fällt vom Schützen weg. Ein Treffer am Hof hinterlässt eine Marke. Die 32 neuesten Einschläge bleiben.
- **Bild** (Feature `view`): Hof als virtualisierte Geometrie (5 Modelle, 224 Instanzen), Sonne mit Schatten, glänzender Boden und glänzende Scheiben (3D-3 C7), Marken als kleine Flächen dicht über der Oberfläche, Funken und Mündungsfeuer als Partikel, Mündungslicht als Punktlicht, Fadenkreuz und ein Punkt je Scheibe.
- **Fenster** (Beispiel `shooting_range`, Feature `window`): WASD, Maus, linke Maustaste, R stellt die Scheiben wieder auf, Esc beendet. Der Blick läuft der Maus zwischen zwei Ticks voraus, die Position wird zwischen zwei Ticks gemischt.

Neu im Host und in der Eingabe:

- `Host::capture_mouse` hält den Mauszeiger im Fenster fest.
- `InputEvent::MouseMove` meldet die Bewegung der Maus, `InputState::motion` sammelt sie bis zum nächsten Tick.

## Starten

```sh
cargo xtask shaders
KNORKE_SHADER_DIR=target/shaders cargo run --release -p knorke-range --features window,sdl-build-static --example shooting_range
```

Eine Zahl am Ende beendet das Programm nach so vielen Sekunden.

## Tests

- `crates/knorke-range/tests/range.rs`: Laufen endet an Wand und Säule, Schüsse fällen jede Scheibe, Marken an Wand, Boden und Säule mit passender Richtung, Schuss über die Mauer, Aufzeichnung mit `verify` und `seek`, kaputter Snapshot wird abgelehnt.
- `crates/knorke-range/tests/gpu_range.rs`: Bilder auf Vulkan und D3D12. Die gefallene Scheibe, die Marke und das Mündungsfeuer ändern das Bild in der erwarteten Richtung. Mit `KNORKE_SAVE=1` liegen die Bilder unter `target/tmp/range_*.png`.

Gemessen am 2026-12-20 (AMD Radeon RX 6700 XT, Windows 11): Das Fenster braucht vom Aufruf bis zum Ende eines Laufs von 0,1 s etwa 5,5 s. Den Anteil von Geometrie-Aufbereitung und Shader-Aufbau habe ich nicht getrennt. Bildzeiten sind nicht gemessen.

## Grenzen

- Keine Gegner, kein Ton, keine Waffe im Bild.
- Die Scheiben stehen fest im Code, es gibt kein Level-Format (offene Frage in ADR 0021).
- Kein `Profile` für die CLI: Agenten können das Spiel nur über Rust-Tests bedienen.
- Die Anzeige besteht aus Punkten. Text im 3D-Bild gibt es nicht.
- Die Kollision beim Laufen ist 2D. Springen und Höhenstufen gibt es nicht.
- Sichtbarkeit und Skelett-Animation aus 3D-5 fehlen. Der Hof braucht beides nicht.
- Von Hand gespielt habe ich nicht. Geprüft sind die Tests, die Bilder und ein kurzer Fensterlauf ohne Eingabe.

## Nächster Schritt

Weg B: Gegner im Hof. Offen ist, ob sie zuerst flache Bilder sind (Sprites, vorhanden) oder ob vorher die Skelett-Animation (Plan 17.4) entsteht. Wegsuche, Wahrnehmung und KI gibt es.
