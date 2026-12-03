# ADR 0032: Koordinatenräume und Raster – `GridFrame` als einzige Abbildung Raster ↔ Welt, `At` an Raumgrenzen

Status: angenommen 2026-11-30 (vorgeschlagen von Claude; Rahmen von Manuel: allgemeine Engine, Teile einzeln nutzbar) · Datum: 2026-11-30 · Bezug: ADR 0001, 0006 (Abschnitt 2, präzisiert), 0012 (geschlossene Liste von `knorke-grid`, geändert), 0026

## Kontext

ADR 0006 legt fest: „Koordinatenräume sind Typen (`At<World2, Vec2>`, `At<Tile, IVec2>`), Übergänge über `Transform2<A, B>`.“ Der Stand am 2026-11-30:

- `At` und `Transform2` nutzen nur `knorke-light2d` und `knorke-audio`. Navigation, Wahrnehmung und KI rechnen in `knorke_grid::Cell`/`Pos` (ganze Zahlen, aus Sagax), Kollision in rohem `Vec2` und `[i32; 2]`.
- Die Abbildung Raster → Welt steht dreimal unabhängig da: `GridWorld::new(w, h, cell)` (Kollision, Zellgröße ohne Ursprung), `TileGridDesc::cell_size` (2D-Licht), `Vec2::new(c.x as f32 + 0.5, …)` zweimal im Stealth-Hof. Jedes weitere Spiel schreibt sie neu, und jede Kopie kann eine andere Zellmitte, Rundung oder Achsenrichtung haben.
- `knorke_math::Tile` ist definiert, aber unbenutzt; dasselbe Raster heißt in den KI-Crates `Cell`.

Die Engine soll allgemein sein (mehrere Spiele, Teile einzeln nutzbar). Ein Host, der nur Kollision und Navigation nutzt, muss Raster und Welt ohne eigenen Klebecode zusammenbringen können.

## Entscheidung

1. **Räume.**
   - `World2`: stetige Welt in Welteinheiten, die das Spiel festlegt (z. B. Meter). y-Richtung legt das Spiel fest; Module nehmen keine an.
   - `Tile`: stetige **Rasterkoordinaten** eines Rechteckrasters. Zelle `(x, y)` deckt `[x, x+1) × [y, y+1)`, ihre Mitte ist `(x + 0.5, y + 0.5)`. Eine Zelle als Ganzzahl ist `At<Tile, IVec2>`.
   - `Screen`: Pixel eines Renderziels, Ursprung oben links, y nach unten.
   - Eigene Räume über `trait Space` (z. B. axiale Hex-Koordinaten).
2. **`knorke_math::GridFrame`** ist die einzige Abbildung Rechteckraster ↔ Welt: Ursprung (Welt-Ecke der Zelle `(0, 0)`) und Zellgröße je Achse, achsparallel, `Pod`, `SnapshotValue`. Es liefert `to_world() -> Transform2<Tile, World2>`, `center(cell) -> At<World2, Vec2>`, `cell_of(point) -> At<Tile, IVec2>` (abrunden, auch negativ) und die Gegenrichtung. Wer ein Raster in die Welt legt, nimmt ein `GridFrame` entgegen, keine eigene Zellgröße.
3. **`knorke_grid::Cell` bleibt die Rasterzelle der KI-Crates** (mit `level`); `Cell::tile()` gibt `At<Tile, IVec2>`, `Cell::on_level(At<Tile, IVec2>, level)` die Umkehrung. Dafür darf `knorke-grid` von `knorke-math` abhängen (Änderung der geschlossenen Liste aus ADR 0012). `Pos` (drei ganze Zahlen in Einheiten des Spiels) und die ganzzahlige Rechnung der KI bleiben: deterministisch ohne Float, aus Sagax übernommen. `knorke_perception::World` rechnet ganzzahlig in Feineinheiten (`cell_size` = Feineinheiten je Zelle, `cell_centre`/`cell_of`); das ist das ganzzahlige Gegenstück, nach `World2` über ein `GridFrame` mit Zellgröße `Welteinheiten je Zelle`. Hex-Raster bilden über `HexLayout` in axiale Koordinaten ab; eine Hex-Welt-Abbildung kommt mit dem ersten Hex-Verbraucher.
4. **`At` an Raumgrenzen, nicht überall.** Ein öffentlicher Wert trägt seinen Raum als Typ, wenn die Funktion mehr als einen Raum kennt oder einen Raum wechselt (Raster ↔ Welt, Welt ↔ Bild, Eingabe → Welt). Ein Modul, dessen ganze API in einem Raum liegt, darf rohe Werttypen und raumlose Geometrie (`Aabb2`, `Circle`, …) nehmen und nennt den Raum im Rustdoc der Crate („alle Positionen in `World2`“). ADR 0006 Abschnitt 2 ist damit präzisiert, nicht aufgehoben.
5. **Kollision** nimmt für `GridWorld` ein `GridFrame` (Ursprung und Zellgröße je Achse statt einer Zahl); `cell_at` und `cell_center` rechnen über das Frame. Körper und Treffer bleiben in `World2` (Punkt 4). Zellen bleiben dort `[i32; 2]`, weil Treffer nach Zelle sortiert werden (`Target: Ord`, Plan 17.17) und `IVec2` keine Ordnung bekommt.

## Konsequenzen

- Breaking Change (erlaubt, Plan 17.17): `GridWorld::new` nimmt ein `GridFrame`. Ergebnisse des Stealth-Hofs unverändert (`stealth::FRAME = GridFrame::UNIT`, `stealth::world_centre` ersetzt die zwei Kopien von `+ 0.5`).
- Abhängigkeitsregel `knorke-grid` in `xtask/src/deps.rs`: zusätzlich `knorke-math` (und dessen geschlossene Liste).
- `TileGridDesc` (2D-Licht) legt sein Raster über die Lage des Hindernisses und `cell_size`; Umstellung auf `GridFrame` mit dem nächsten Eingriff in `obstacle` (Plan 17.17, light2d durchsehen), weil das Snapshot- und GPU-Format betrifft.
- Ein 3D-Raum (`World3`) kommt mit ADR 0021 Schritt 3D-1, nach demselben Muster. *Vorgezogen 2026-12-03, siehe Nachtrag.*

## Nachtrag 2026-12-03: 3D-Raster

Das Flüssigkeitsvolumen in `knorke-physics` kennt Voxel und Weltpunkte, also zwei Räume, und baute sein Raster aus einem 2D-`GridFrame` plus eigener Höhe `origin_z`. Das verletzte Punkt 2 und 4. Deshalb kommt der 3D-Teil vor Schritt 3D-1 (entschieden: Manuel):

- **Räume** `World3` (3D-Welt, +Z oben, ADR 0038) und `Voxel` (Rasterkoordinaten eines Quaderrasters; Voxel `(x, y, z)` deckt `[x, x+1) × [y, y+1) × [z, z+1)`, als Ganzzahl `At<Voxel, IVec3>`).
- **`knorke_math::GridFrame3`** ist die einzige Abbildung Quaderraster ↔ 3D-Welt, gebaut wie `GridFrame`: Ursprung und Zellgröße je Achse, `Pod`, `SnapshotValue`, `world`/`voxel`, `center`, `corner`, `cell_of` (abrunden), dazu `is_cubic` und `plane()` (das XY-Raster derselben Bodenebene als `GridFrame`).
- Punkt 4 gilt unverändert: Nur APIs, die neben der Welt einen zweiten Raum kennen, tragen `At<World3, Vec3>`. Der Starrkörperteil von `knorke-physics` bleibt bei rohen `Vec3`; `knorke_physics::liquid` typisiert Weltpunkte, Voxel und Bodenzellen.
- Eine `Transform3` gibt es noch nicht; sie kommt mit dem ersten Verbraucher, der Räume wechselt, ohne ein Raster zu haben (z. B. Kamera in 3D-1).

