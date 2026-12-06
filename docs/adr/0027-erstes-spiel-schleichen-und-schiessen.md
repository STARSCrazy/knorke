# ADR 0027: Erstes Spiel – Schleichen und Schießen im Hof

Status: Vorschlag · Datum: 2026-11-29 · Bezug: ADR 0003, 0008, 0010, 0018, 0022, 0023, 0025, 0026, Plan 17.1, 17.15, Einschätzung 2026-11-28 Punkt A4

## Kontext

Der Hof der Wachmann-Szene läuft schon: Eindringling per Pfeiltasten (ADR 0022), Bilder und Klänge aus Dateien (ADR 0023), HUD und Neustart-Menü (ADR 0025), Kollisionsabfragen (ADR 0026). Was zum Spiel fehlt:

- **Kein Sieg.** Man kann nur erwischt werden.
- **Kein Schießen.** Entschieden (Manuel, 2026-11-28): Schüsse sind sofortige Strahlen (`raycast`), Bewegung bleibt zellweise.
- **Kein Hören.** `knorke-perception` kann hören (`hear`), der Hof nutzt es nicht.
- **Licht wirkt nicht auf das Sehen.** Die Lampen der Wachen werden nur gezeichnet; `SenseMap::light` ist überall gleich (Plan 17.1, offen).

Fertig heißt laut Einschätzung: fünf Minuten spielbar, ohne dass etwas fehlt, und ein Agent kann dasselbe Spiel über die CLI (`knorke execute`, ADR 0018) starten, verändern und prüfen.

## Entscheidung (Vorschlag)

Alles bleibt im Profil `stealth` (`knorke-integration`) und im Beispiel `stealth_yard`. Keine neue Crate.

1. **Ausgang = Sieg.** Neue Komponente `knorke.stealth.exit/1` mit einer Zelle. Steht der Eindringling darauf, kommt `Event::Escaped`, die Simulation hält an wie beim Erwischtwerden. HUD zeigt „Entkommen“ und das Menü (Neustart, Beenden).
2. **Schießen.** Neuer Command `Command::Shoot(Dir)` (Taste: Leertaste + Richtung der letzten Bewegung). Am Sync-Punkt ein `raycast` über `World::collision()` vom Eindringling aus, Filter ohne ihn selbst, Reichweite aus der Szene (`knorke.stealth.gun/1`: `range`, `shots`, `cooldown` in Ticks).
   - Trifft der Strahl zuerst eine Wache: sie wechselt in den neuen Zustand `DOWN` (sieht, hört, läuft nicht mehr, kein Körper mehr in der Kollision). `Event::Shot { hit }`.
   - Trifft er eine Wand oder nichts: nur der Lärm.
   - Begrenzte Schüsse; leer → Command wird ignoriert (Diagnose nur im Trace, kein Fehler).
3. **Lärm lockt.** Jeder Schuss ist ein Geräusch an der Position des Eindringlings. Wachen hören es über `knorke_perception::hear` (Wände dämpfen über die vorhandene `SenseMap`). Wer es hört, bekommt einen Hinweis (`clue`) auf die Zelle und wechselt nach `CHASE` (bzw. ein neuer Zustand `SEARCH`, falls der Test zeigt, dass Hingehen-und-Umschauen nötig ist). Schritte machen vorerst keinen Lärm.
4. **Licht beeinflusst das Sehen.** `SenseMap::light` wird beim Aufbau aus den Lampen der Szene gefüllt, auf der CPU, ganzzahlig und deterministisch (Kegel aus `Lamp`-Winkeln, Abfall mit Entfernung, Wände werfen Schatten über dieselbe Sichtlinie). Lampen bewegen sich mit den Wachen → pro Tick neu, aber nur über die Zellen im Lampenkegel. Im Dunkeln wird man später erkannt; der Grundwert („Nacht“) kommt aus der Szene.
   - Das Bild (GPU-Licht) und diese Zahl müssen nicht pixelgleich sein, aber dasselbe zeigen: Ein Test vergleicht „hell/dunkel“ pro Zelle grob mit dem gerenderten Bild (Bilddiff-Orakel, ADR 0010).
5. **Agent.** `knorke execute` bekommt die neuen Commands und Events ohne Extracode (Schema aus den Rust-Typen). Ein CLI-Test: Szene laden, Ausgang per `mutate` verschieben, Lauf mit Schüssen ausführen, `Escaped` bzw. `Shot` im Bericht.
6. **Klang.** Schuss und „Entkommen“ als zwei neue Klänge in `knorke.stealth.assets/1` (Dateien wie die anderen, mit Herkunft).

Determinismus: alles bleibt Command eines Ticks; der Fingerprint und alte Replays ändern sich **bewusst** (neue Zustände, Licht im Sehen) – das kommt in die Commit-Message.

## Konsequenzen

- Das Hof-Verhalten ändert sich sichtbar (Licht macht Wachen im Dunkeln schwächer). Golden Images und Replay-Tests werden neu gesetzt, mit Vorher/Nachher-Bild.
- Snapshots: neue Felder (Schüsse, Abkühlung, `DOWN`) kommen in den bestehenden Abschnitt `knorke.stealth` mit erhöhter Version.
- Was dabei klemmt, wird in Plan 17 notiert – das ist der eigentliche Zweck von A4.

## Umsetzungsschritte

1. Ausgang und Sieg (Sim, HUD, Test).
2. Schießen mit `raycast`, Zustand `DOWN`, Schuss-Klang (Tests: Treffer, Wand davor, leer, Replay).
3. Lärm über `hear` (Test: Wache hinter der Wand hört leiser / gar nicht).
4. Licht in `SenseMap::light` (Test: gleiche Lage, dunkel später erkannt als hell; Bild-Abgleich).
5. CLI-Test, ein automatischer Lauf über fünf Minuten Spielzeit (Invarianten grün), danach spielt Manuel selbst; Plan 16/17, ADR auf „angenommen“.
