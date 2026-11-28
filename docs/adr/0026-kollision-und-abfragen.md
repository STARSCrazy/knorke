# ADR 0026: Kollision und Abfrage-Vertrag – Raycast, Shape-Cast, Überlappung

Status: angenommen · Datum: 2026-11-28 · Bezug: ADR 0001, 0003, 0006, 0008, 0010, 0011, Plan 17.1, 17.8, Einschätzung 2026-11-28 Punkt B1

## Kontext

Das erste Spiel (A4) braucht Schüsse: Trifft ein Strahl eine Wache oder zuerst eine Wand? Heute beantwortet jedes Modul solche Fragen selbst: Navigation prüft begehbare Zellen, Wahrnehmung läuft Sichtlinien über `SenseMap`, der Hof prüft Wände mit `yard.walls.contains`. Die Grundformen samt Schnitt-Tests liegen schon in `knorke-math` (`Aabb2`, `Circle`, `Capsule2`, `Segment2`, `Ray2::cast_*`, ADR 0010). Plan 17.8 führt den **Abfrage-Vertrag „Physik-Welt“** als offen: ein Trait, das KI und Spielfigur nutzen, ohne die Physik-Engine zu kennen.

Prinzip 9 (Plan 1): Knorke erzwingt keine Physik-Engine. Rapier o. Ä. soll später hinter denselben Vertrag passen.

## Entscheidung (Vorschlag)

1. **Neue Crate `knorke-collision`** (`no_std` + `alloc`; Abhängigkeiten `knorke-types`, `knorke-math`). Sie kennt weder KI, Navigation, Szene noch GPU.
2. **Vertrag `Query`** (Trait), nur lesend:
   - `raycast(ray, max_t, filter) -> Option<Hit>` – erster Treffer.
   - `shape_cast(shape, dir, max_t, filter) -> Option<Hit>` – erster Treffer einer bewegten Form (Kreis, `Aabb2`).
   - `overlap(shape, filter, out: &mut Vec<Body>)` – alle Körper in einer Form; `out` wird geleert und gehört dem Aufrufer (keine Allokation im Steady State, keine Callbacks, ADR 0008).
   - `Hit { what: Body | Wall(Cell), t, point, normal }`. Körper sind **Handles** des Aufrufers (`Body(u32)`), keine Zeiger.
   - `Filter` = Bitmaske Ebenen (z. B. Wand, Figur, Geschoss) plus ein Körper, der sich selbst nicht trifft.
3. **Eigene Umsetzung `GridWorld`:** statische Wände aus einem Raster (Zelle belegt/frei, Raster-DDA für Strahlen) plus bewegte Körper (Kreis oder `Aabb2`) in einer dichten Liste mit festem Bucket-Raster als Breitphase. Der Spielcode baut sie **einmal pro Tick** aus den Positionen neu (`clear` + `insert`, Kapazität bleibt): abgeleitete Daten, daher **kein eigener Snapshot** – nach `restore` wird sie einfach neu gebaut.
4. **Determinismus (ADR 0003, 0011):** nur Grundrechenarten und `sqrt`; gleiche Abstände werden nach Körper-Handle entschieden, `overlap` liefert sortiert nach Handle. Keine Hash-Tabellen.
5. **Einheiten:** Welt-Einheiten als `At<World2, Vec2>`; im Hof ist eine Einheit eine Zelle.
6. **Invarianten (ADR 0010):** `knorke-collision` bringt `Invariants`-Prüfung „kein Körper der Ebene X steckt in einer Wand“ mit stabilem Code `knorke.collision.in_wall`.
7. **Rapier später:** Ein Adapter implementiert `Query` in `knorke-integration` (Feature), sobald ein Spiel echte Physik (Kräfte, Stöße) braucht. Bis dahin kein Rapier.
8. **Nicht in B1:** Kräfte, Impulse, Auflösung von Durchdringung, Kollisionsereignisse (Beginn/Ende), Kapsel- und Polygon-Casts. Das bleibt in Plan 17.8.

## Konsequenzen

- KI, Spielfigur und später Geschosse fragen dasselbe Objekt; Wände sind an einer Stelle definiert.
- Wahrnehmung (`SenseMap`) bleibt wie sie ist: Sicht hängt dort an Licht und Medium, nicht nur an Wänden. Eine Zusammenlegung ist eine spätere Entscheidung.
- Neuaufbau pro Tick kostet bei vielen Körpern Zeit; für den Hof (eine Handvoll Figuren) vernachlässigbar. Bei Bedarf später inkrementell (Plan 17.1, gemeinsamer Raum-Index).

## Umsetzungsplan

1. **Regeln zuerst.** Crate mit `Query`, `Hit`, `Body`, `Filter`; Regeln in `xtask/src/deps.rs` (nur `knorke-types`, `knorke-math`; Fachmodule KI/Navigation/Wahrnehmung hängen nicht an ihr, die Verbindung macht `knorke-integration`).
2. **`GridWorld`:** Raycast (DDA), Shape-Cast und Überlappung für Kreis und `Aabb2` gegen Wände und Körper. Tests mit Kanten- und Eckfällen (Strahl genau durch eine Ecke, Start in der Wand, Länge 0), Vertragstest ohne Allokation, Test „Ergebnis unabhängig von Einfüge-Reihenfolge“.
3. **Invariante** `in_wall` und Test.
4. **Hof benutzt sie:** Eindringling und Wachen bewegen sich über dieselbe `GridWorld` (Schritt nur, wenn `overlap` am Ziel keine Wand meldet). Replay-Test bleibt grün; Determinismus-Fingerprint unverändert (die Simulation des Fingerprints berührt den Hof nicht – wird geprüft).
5. **Abschluss.** Volle Prüfliste, Plan 16/17, ADR auf „angenommen“.

## Offene Fragen

1. **Bewegung im Hof zellweise lassen oder frei (Kreise mit Kommapositionen)?** Vorschlag: in B1 zellweise lassen – das Spiel ist rasterbasiert, und die Abfrage funktioniert für beides. Freie Bewegung erst, wenn ein Spiel sie braucht.
2. **Geschosse als eigener Körper mit Flugzeit oder sofortiger Strahl (Hitscan)?** Vorschlag: Hitscan per `raycast` in A4 – einfacher, und der Knall lockt die Wachen ohnehin über den Klang an.

## Abweichungen bei der Umsetzung (2026-11-28)

- Zusätzliche Abhängigkeit `knorke-observe` (ohne Features, `no_std`) für die Invariante `check_in_wall`.
- `Hit.target` statt `Hit.what`; `Target::Wall([i32; 2])` statt `Wall(Cell)`, damit die Crate `knorke-grid` nicht braucht.
- Noch kein Eimer-Raster für Körper: Körper werden einzeln geprüft (genug für einen Hof). Breitphase kommt mit Plan 17.1, wenn ein Spiel viele Körper hat.
