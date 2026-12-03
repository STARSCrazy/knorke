# ADR 0034: Physik-Abfragen, Sensoren, CCD, Figurensteuerung und Gelenke

Status: angenommen · Datum: 2026-12-01 · Bezug: ADR 0026, 0033, 0032, 0008, 0010, Plan 17.8

## Kontext

ADR 0033 hat den Schritt gebaut: Kontakte, Solver, Schlafen, Snapshot. Spiele brauchen darüber hinaus Fragen an die Welt (Wer steht im Weg? Wohin trifft der Schuss?), Zonen ohne Stoß, eine Spielfigur, die an Wänden entlanggleitet, Gegenstände, die man trägt und wirft, und Seile. Dazu kam die gemessene Grenze aus ADR 0033: schnelle Körper dringen für einen Tick ein.

## Entscheidung

1. **Ein Abstandsverfahren für alles:** Jede Form ist ein konvexer Kern (Punkt, Strecke, Polygon, Quader) plus Rundungsradius (`ShapeOps::core_support`, `core_radius`). GJK liefert den Kernabstand, generisch über `Dim` (Ericson: Simplex-Nächstpunkte nur mit Skalarprodukten; Tetraeder über `Dim::closest_tetrahedron`). Casts laufen per *Conservative Advancement*: Der Abstand entlang einer Translation ist konvex, Schritte `Lücke / Annäherung` überspringen die erste Berührung nie. Ein Strahl ist der Cast eines Punktes. Feste Iterationsgrenzen (32), deterministisch.
2. **Abfragen** an `World<D>`: `raycast`, `shape_cast`, `overlap`, `bodies_at` mit `QueryFilter` (Maske, ausgenommener Körper, Sensoren ja/nein, nur statisch). Ergebnisse in Puffer des Aufrufers, Gleichstand nach Körperindex. Noch ohne gemeinsamen Raum-Index: ein Bounds-Test je Körper.
3. **Sensoren:** `BodyDesc::sensor`. Kontakte mit Sensor-Flag gehen nicht in Solver und Inseln; Ereignisse `Event::Entered`/`Left` (Sensor, Besucher). Ein Sensor sieht dynamische und kinematische Körper, keine Wände und keine anderen Sensoren. Abfragen überspringen Sensoren, außer der Filter will sie.
4. **CCD gegen statische Körper:** Nach dem Solver wird jeder dynamische Körper, der weiter als seine halbe dünnste Breite (`inner_extent`) gekommen ist, vom Startpunkt aus gegen statische Körper gecastet und an der ersten Berührung angehalten (Geschwindigkeit bleibt; der Kontakt im nächsten Schritt löst den Stoß). Wie Box2D: nur gegen statische Körper.
5. **Figurensteuerung:** `move_character` (nur lesend: Shape-Cast, Gleiten an Flächen, begehbare Neigung, Stufen bis `step_height`, Bodentest) und `drive_character` (setzt die Geschwindigkeit eines kinematischen Körpers für den nächsten Schritt; so schiebt die Figur, was ihr Filter nicht als Hindernis sieht). Generisch: 2D und 3D.
6. **Gelenke** in `Slots<Joint<D>>`, Teil des Snapshots (mit akkumulierten Impulsen): **Greifen** (weicher Punktzug zum Ziel mit Kraftgrenze, immer weich auch im Relax-Durchgang, Drehdämpfung) und **Abstand** (Stab starr, Seil = Grenzen ohne Federkraft, Feder mit Grenzen). Weiche Constraints nach Box2D v3. Befehle `InsertJoint`, `RemoveJoint`, `SetGrabTarget`; `World::apply` liefert `Created`.
7. **Kleinere Teile:** `Explosion::occluded` (ein Strahl gegen statische Körper je getroffenem Körper), `Pose::lerp` für die Darstellung zwischen zwei Ticks, `World<D2>::insert_cells` fasst Rasterwände über `GridFrame` zu wenigen Rechtecken zusammen (ADR 0032), `knorke-integration` Feature `physics`: `PhysicsQuery` stellt eine `World<D2>` hinter `knorke-collision::Query` (ADR 0026 Punkt 7). `knorke-math`: `Mat3::inverse`, `determinant`.

## Konsequenzen

- KI, Wahrnehmung und Spielcode fragen Physik-Welt oder Raster über denselben Vertrag.
- Neue Diagnosecode `knorke.physics.unknown_joint`; `check_penetration` überspringt Sensoren.
- Snapshot-Format von `knorke.physics.*` hat sich geändert (Gelenke, Sensor-Flags); der Physik-Fingerprint ist neu eingefroren.
- Befund beim Allokationsvertrag: Die Narrowphase-Puffer je Chunk wuchsen einzeln, sobald ein Chunk mehr Kontakte sah als je zuvor (selten, auch nach 1800 Ticks). Sie werden jetzt gleich mit Chunk-Länge angelegt.

## Nicht in dieser ADR

Scharniere und Gelenkgrenzen in Winkeln, Ragdolls, konvexe Hüllen und Dreiecksnetze in 3D, gemeinsamer Raum-Index (BVH), paralleler Solver, Bewegung auf bewegten Plattformen in der Figurensteuerung, Explosion nach Angriffsfläche, Klebecode zu Audio und Wahrnehmung.
