# ADR 0039: Fehlerbericht ohne Absturz (`knorke-report`, C-Hülle für Syndicate)

Status: angenommen 2026-12-05 (Auftrag Manuel an Claude) · Datum: 2026-12-05 · Bezug: ADR 0001, 0002, 0005, 0024, 0030, 0035, Plan 17 („Fehlerbericht ohne Absturz“)

## Kontext

Wunsch Manuel (2026-11-25, erneut 2026-12-05): mitten im Spiel eine Taste drücken, das Spiel hält an, ein Screenshot
entsteht von selbst, man markiert Stellen auf dem Bild, schreibt in ein Fenster, was falsch ist, und alles landet in
einer Issueliste. Erster Verbraucher ist Syndicate (C, SDL3).

## Entscheidung

1. **`knorke-report`** (Rust) enthält, was jedes Spiel teilt: den Bericht als Daten (Text, Markierungen mit Notiz,
   Meta-Paare, RGBA-Bild) und das Schreiben. Ein Bericht wird der Ordner `<dir>/<id>/` mit `screenshot.png`,
   `marked.png` (Markierungen rot und nummeriert eingezeichnet) und `report.md`, dazu eine Zeile `- [ ] …` in
   `<dir>/issues.md`. Ids zählen ab `0001` aus den vorhandenen Ordnern weiter.
2. **Das Spiel behält Fenster, Pause und Eingabe** (ADR 0002): Knorke öffnet kein Fenster und liest den Bildschirm
   nicht. Das Datum gibt der Aufrufer (keine eigenen Uhren in Knorke).
3. **`knorke-report-c`** ist ein Randpaket (`knorke_report_c.dll`, Header `knorke_report.h`, `kr_*`), wie ADR 0035.
   Fehler als Rückgabe 0 und Text mit stabilem Code `knorke.report.*` über `kr_last_error`. Keine Panik über die
   Grenze.
4. Abhängigkeiten: `knorke-report` nur `knorke-types` und `png`; nichts hängt an `knorke-report-c`.

## Konsequenzen

- Markdown statt JSON: Menschen und Agenten lesen dieselbe Datei; das Format ist klein und stabil (Überschrift,
  Text, „Marks“, „Meta“).
- Noch nicht drin (Plan 17): Snapshot, Replay-Spur und `Inspect`-Auszug im Bericht, gemeinsames Format mit der
  Crash-Datei. Das kommt, wenn ein Spiel die ganze Engine nutzt; Syndicate gibt eigene Meta-Daten mit.
