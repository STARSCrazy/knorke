# ADR 0033: Starrkörper-Physik – `knorke-physics` für 2D, 3D und 2.5D

Status: angenommen · Datum: 2026-12-01 · Bezug: ADR 0001, 0003, 0006, 0008, 0010, 0011, 0026, 0030, Plan 17.8

## Kontext

ADR 0026 hat den Abfrage-Vertrag gebaut und echte Physik (Kräfte, Stöße) vertagt. Gewünscht (Manuel, 2026-12-01): Grundphysik, mit der man Gegenstände werfen, fallen lassen und sprengen kann – und zwar in **allen drei Räumen**: 2D (Seitenansicht oder Draufsicht), 3D (Shooter, ADR 0021) und 2.5D (Draufsicht mit Höhe, z. B. ein Stein fliegt im Bogen über den Hof).

Fremd-Engines (Rapier) passen schlecht zu den Verträgen: `enhanced-determinism` schaltet SIMD und Parallelität ab, der Snapshot geht über serde und alloziert, die Daten liegen in eigenen Mengen statt in `Slots`. Der Prüfweg „Prototyp gegen Rapier“ (Plan 17.8) bleibt offen; diese ADR baut die eigene Umsetzung.

## Entscheidung

1. **Eine Crate `knorke-physics`** (`no_std` + `alloc`; Abhängigkeiten nur `knorke-types`, `knorke-math`, `knorke-observe`). Kennt weder KI, Navigation, Kollisionsraster, Szene noch GPU.
2. **Ein Solver, zwei Räume.** Der Solver, die Breitphase, Schlafen, Snapshot und Befehle sind generisch über ein Trait `Dim` mit zwei Umsetzungen `D2` und `D3` (Vektor, Rotation, Winkelgeschwindigkeit, Trägheit). Nur die Formen und die Kontakterzeugung sind je Raum eigen. Öffentlich: `World<D2>` und `World<D3>` (Standard, kurz `World`). *Geändert 2026-12-03:* Die Aliase `World2`/`World3` entfallen, weil sie mit den Räumen `knorke_math::World2`/`World3` kollidierten (ADR 0032 Nachtrag).
3. **2.5D ist 3D.** Draufsicht mit Höhe ist eine 3D-Welt mit Schwerkraft entlang −z; die Darstellung projiziert. Kein dritter Solver. Eine Draufsicht ohne Höhe ist 2D mit Schwerkraft 0 und Dämpfung.
4. **Formen:** 2D Kreis und konvexes Polygon mit Rundungsradius (Box und Kapsel sind Sonderfälle); 3D Kugel, Kapsel, Quader. Körperarten: dynamisch, kinematisch, statisch. Boden und Wände sind statische Körper.
5. **Solver:** Soft-Step nach Box2D v3 (Erin Catto, „Solver2D“, 2024): Sub-Steps, weiche Kontakte, Warm-Start, Relax-Durchgang, Rückprall am Ende, Coulomb-Reibung. Spekulative Kontakte, deren Rand mit der Relativgeschwindigkeit wächst, verhindern das Durchtunneln geworfener Gegenstände ohne eigenes CCD.
6. **Determinismus (ADR 0003, 0011):** Grundrechenarten, `sqrt`, `det::*`; Rotationen als Einheitskomplexzahl bzw. Quaternion ohne Winkelfunktionen im Schritt. Breitphase sortiert mit totaler Ordnung (Koordinate, dann Index); Kontaktpaare, Inseln und Ereignisse nach Körperindex. Der Solver läuft seriell in Paarreihenfolge; Parallelität erst über Inseln/Färbung mit fester Chunk-Aufteilung (Plan 17.8).
7. **Zustand und Snapshot (ADR 0010):** `World` besitzt die Körper (`Slots<Body<D>>`, Kennung `Handle`) und implementiert `Snapshot` (`knorke.physics.2d` / `knorke.physics.3d`). Zum Zustand gehören neben Lage und Geschwindigkeit **der Kontakt-Cache mit den Warm-Start-Impulsen und der Schlafzustand** – ohne sie weicht die Simulation nach `restore` ab. Die Breitphase ist abgeleitet und wird bei jedem Schritt neu sortiert.
8. **Eingabegrenze (ADR 0008):** Werfen, Fallenlassen, Explosion, Teleport, Entfernen sind Methoden am Sync-Punkt und zugleich als `Command<D>` formulierbar (Replay, Agenten). Ausgaben sind Ereignisse (`Event<D>`: Berührung beginnt/endet, Aufprall mit Impuls für Klang und Wahrnehmung) in einer `EventQueue` des Hosts – keine Callbacks.
9. **Explosion:** radialer Impuls mit linearem Abfall, angesetzt am nächsten Punkt der Form (so drehen sich Kisten), weckt die Getroffenen. Verdeckung durch Wände ist nicht Teil der Grundlage.
10. **Beobachtung:** `Probe`-Bereiche je Stufe (Breitphase, Kontakte, Solver, Schlafen); `Inspect`; Invarianten mit stabilen Codes `knorke.physics.*` (nicht endlich, Eindringtiefe, Geschwindigkeitsgrenze).

## Konsequenzen

Seit [ADR 0038](0038-3d-standard.md) ist `World` ohne Dimensionsparameter
eine 3D-Welt. Planare Anwendungen wählen weiterhin explizit `World<D2>`.

- Würfe, Stapel und Explosionen in allen drei Räumen über eine API; Spiele wählen `World<D2>` oder `World` (3D).
- Generischer Code kostet Lesbarkeit; dafür gibt es einen Solver statt zwei, die auseinanderlaufen.
- Ohne echtes CCD können sehr schnelle, kleine Körper an Kanten „Geisterkontakte“ bekommen (spekulativer Rand). Für Würfe ausreichend; Geschosse bleiben Hitscan (ADR 0026).
- Die Kollisionsabfrage (`knorke-collision::Query`) und die Physik-Welt sind getrennt; ein Adapter in `knorke-integration` folgt mit dem ersten Spiel, das beide braucht.

## Abweichungen und Befunde bei der Umsetzung (2026-12-01)

- **Rollwiderstand** dazugekommen (`BodyDesc::rolling_resistance`, Winkelreibung nach Box2D v3.1, Voreinstellung 0): ohne ihn rollen Kugeln und Kapseln auf ebenem Boden nie aus, eine Szene schläft dann nicht ein. Der Rollimpuls gehört zum Kontakt-Cache und damit zum Snapshot.
- **Grenze der spekulativen Kontakte, gemessen:** Gleiten zwei leichte Körper (0,1 kg) mit mehr als 20 m/s aneinander vorbei (Explosion direkt daneben), dringen sie für einen Tick bis 0,22 m ein, weil die Kontaktgeometrie einmal pro Schritt entsteht. Die Eindringung wird danach mit `max_push_velocity` aufgelöst; die Invariante `knorke.physics.deep_penetration` meldet sie. Bei spielnahen Explosionen (Δv ≈ 10 m/s) bleibt sie still.
- Kapsel gegen Kapsel liefert zwei Punkte, wenn die Achsen weniger als ~6° auseinander liegen; enger gefasst kippen liegende Kapseln übereinander.
- Kapsel gegen Quader tastet die Achse ab (beide Enden und der tiefste Punkt per Goldenem Schnitt mit fester Schrittzahl) statt eines geschlossenen Verfahrens.

## Nicht in dieser ADR

Gelenke, Fahrzeuge, Ragdolls, konvexe Hüllen und Dreiecksnetze in 3D, Raycast gegen die Physik-Welt, paralleler Solver, Verdeckung bei Explosionen, Figurensteuerung (Plan 17.8).
