# ADR 0031: Spielwelt und Profile – Figuren in `Slots`, Spiel als eigene Crate, Profil-Vertrag `knorke-game`

Status: angenommen 2026-11-30 (vorgeschlagen von Claude; Entscheidung von Manuel an Claude delegiert), Schritte 1–4 umgesetzt · Datum: 2026-11-30 · Bezug: ADR 0001, 0008, 0009, 0010, 0018, 0022, 0030 (Punkt 8), Plan 17.15 (A4, B3, B4), 17.17

## Kontext

Das erste Spiel (Stealth-Hof) ist bis 2026-11-30 als Profil `stealth` in `knorke-integration` gewachsen; die Crate-Grenzen und die Art, wie eine Spielwelt gebaut wird, hat niemand ausdrücklich entschieden:

- **Feste Figurenzahl.** `stealth::Actors` hält die Wachen als `Vec<GuardState>` in Szenen-Reihenfolge; Ereignisse, Kollisionskörper und Wahrnehmung benutzen den Vec-Index als Kennung. `restore` lehnt eine andere Anzahl ab (`"knorke.stealth: another number of guards"`). Eine Wache kann also weder entstehen noch verschwinden – A4 braucht genau das (Schießen schaltet eine Wache aus).
- **Spiel und Klebecode vermischt.** `knorke-integration` enthält den wiederverwendbaren Klebecode zwischen Fachcrates (Wahrnehmung, 2D-Licht, Pixel-Renderer) und zugleich das Spiel (`stealth`, `stealth_view`). Das Fenster-Programm des Spiels liegt als Beispiel in `knorke-host`, seine Tests in `knorke-host` und `knorke-runtime`.
- **Agenten-Ebene fest verdrahtet.** `knorke-agent` ruft `stealth::build`, `stealth::registry`, `stealth::Command` und kennt die Zustandsnamen der Wachen. Ein zweites Spiel hieße: `knorke-agent` ändern (Plan 17.15, B4).
- **Replay-Kopf pro Profil.** `replay_header`/`read_replay` (Szenen-Prüfsumme im Kopf) stehen in `stealth`, sind aber für jedes Spiel gleich.

Plan-Prinzip 9 schließt ein erzwungenes ECS aus; Plan 13 „Großes generisches ECS: nicht beginnen“. Gesucht ist das kleinste feste Muster.

## Entscheidung

1. **Figuren leben in `knorke_types::Slots<T>`**, eine Sammlung je Art (Wachen, später Geschosse). Kennung einer Figur ist ihr `Handle<T>` – in Ereignissen, Kollisionskörpern (`Body(handle.index())`) und Wahrnehmung (`Eye::id`). Daten, die ein anderes System pro Figur führt, liegen in `HandleMap<T, V>` (ADR 0006), nicht in einer zweiten Vec-Reihenfolge.
   - Der Snapshot einer `Slots`-Sammlung sichert Einträge, Generationen und Freiliste exakt (`SnapshotValue for Slots<T>`, ADR 0010): nach `restore` gelten dieselben Handles, auch wenn sich die Zahl der Figuren seit dem Start geändert hat.
   - Was die Szene festlegt (Name, Posten), steht in einer festen Tabelle der Welt (`GuardSpec`, nicht im Snapshot); die Figur verweist mit einem Index darauf. Der Abschnitt bleibt beim Besitzer der Welt (ADR 0030 Punkt 3).
2. **Entstehen und Verschwinden nur am Sync-Punkt.** Von außen als Command des Ticks (ADR 0008, Eingabegrenze); aus einem System heraus als Eintrag in einen `CommandBuffer` der Welt, den der Tick nach dem letzten System anwendet. Kein System entfernt während der Iteration.
3. **Ein Spiel ist eine eigene Crate** (`knorke-stealth` für den Stealth-Hof). Sie enthält Komponenten und Regeln, Welt, Systeme, Commands, Ereignisse, ihr Bild (Feature `view`) und ihr Fenster-Programm als Beispiel, dazu ihre Tests. `knorke-integration` behält nur Klebecode zwischen Fachcrates, den auch andere Spiele benutzen. Diagnose-Codes einer Spiel-Crate folgen der Crate (`knorke.stealth.*`) – das ersetzt die Sonderregel „Profile zählen als Modul“ aus ADR 0030 Punkt 2. Abhängigkeitsregeln: eine Spiel-Crate darf alles außer Host und Agenten-Ebene (`knorke-host` nur als Dev-Abhängigkeit für das Fenster-Programm, wie bisher, ADR 0022).
4. **Profil-Vertrag `knorke-game`.** Eine kleine Crate mit dem Trait `Profile`, über den Agenten-Ebene und Werkzeuge ein Spiel bedienen, ohne es zu kennen:
   - `NAME`, `registry()`, `build(&Scene) -> Result<Sim, Vec<Diagnostic>>`, `Sim: Simulation`;
   - `Order` (serde + JsonSchema): eine Eingabe eines Laufs, wie ein Agent sie schreibt; `command(&Order) -> Command`. Eine Auftragsdatei ist `Vec<Timed<Order>>` (`{"tick": n, …}`);
   - `report_events` und `report_state`: was seit einem `EventCursor` geschah und wo alle stehen, als JSON für die Antwort;
   - `render` (Standard: „kein Bild“): das Bild nach dem Lauf, wenn die Spiel-Crate es mitbringt;
   - dazu der allgemeine Replay-Kopf mit Szenen-Prüfsumme (`replay_header`, `read_replay`, Codes `knorke.game.replay_*`).
   `knorke-agent` ist generisch über `P: Profile` (`run::<P>`); das Programm `knorke` setzt das eingebaute Profil ein. Ein weiteres Spiel bekommt sein Agenten-Programm mit einer Zeile (`knorke_agent::run::<MeinSpiel>`), ohne Änderung an `knorke-agent`.
   `knorke-game` hängt nur an `knorke-types`, `knorke-scene`, `knorke-replay`, serde, schemars und serde_json – keine Fachcrate, kein GPU.

## Konsequenzen

- Schritt 1 ändert das Snapshot-Format von `knorke.stealth.actors` (Version 2) und die Ereignisse (`guard` ist ein `Handle` statt eines Index). Fingerprint unberührt (er enthält das Profil nicht); alte Replays des Hofs sind ungültig (keine Rückwärtskompatibilität nötig, Plan 17.17).
- `knorke-integration` verliert die Features `stealth` und `stealth-view`; `knorke-runtime` und `knorke-host` verlieren ihre Dev-Abhängigkeit auf das Spiel (Beispiele und Tests ziehen in die Spiel-Crate).
- Replay-Codes wandern von `knorke.stealth.replay_*` nach `knorke.game.replay_*` (Breaking Change, erlaubt).
- Die Kommandozeile bleibt im Format gleich (`{"tick", "goto"}`); `discover` liefert das Schema der Aufträge aus dem Profil.
- Offen bleibt, ob Systeme selbst Figuren erzeugen (Punkt 2, `CommandBuffer`) – der erste Verbraucher ist A4; bis dahin gibt es nur `World::remove_guard` am Sync-Punkt und den Test, dass ein Snapshot mit weniger Wachen zurückgespielt wird.
