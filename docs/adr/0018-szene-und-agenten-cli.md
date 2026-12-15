# ADR 0018 – Szene als Text, Profil `stealth`, Agenten-Kommandozeile

**Status:** angenommen (2026-11-25) – Stufe 1 umgesetzt. Auftrag von Manuel: „Szene als Datei plus Kommandozeile für Agenten“. Die Einzelentscheidungen unten hat Claude getroffen; Manuel hat sie noch nicht einzeln bestätigt.
**Datum:** 2026-11-25
**Bezug:** Plan 8 (Agenten-Architektur), Plan Phase 3, ADR 0001, 0004, 0009, 0010

## Kontext

Bis hierher war die Wachmann-Szene Rust-Code in einem Beispiel: Hofgröße, Mauer, Posten und Lampe standen als Konstanten im Quelltext. Ein Agent konnte nichts daran ändern, ohne Engine-Code anzufassen. Plan 8 verlangt das Gegenteil: Szenen als Daten, Änderungen als geprüfte Transaktionen, eine Schema-Quelle für alle Zugänge, CLI zuerst.

## Entscheidung

### 1. Drei Schichten, drei Crates

| Crate | Aufgabe | kennt |
|---|---|---|
| `knorke-scene` | Authoring State: Szene als Text, Komponenten-Registry, Change-Sets mit Undo | nur `knorke-types` (+ `serde`, `serde_json`, `schemars`) |
| `knorke-integration`, Feature `stealth` | Profil: Komponententypen und Regeln der Wachmann-Welt; baut aus einer Szene eine `Simulation` | Szene, Laufzeit, Navigation, Wahrnehmung, KI |
| `knorke-agent` | Operationen `discover`, `inspect`, `validate`, `mutate`, `execute` als Funktionen und als Kommandozeile `knorke` | Szene, Profil, Laufzeit |

Authoring ist nicht Runtime (Plan 8.2): Die Szene wird genau einmal gelesen, in `stealth::build`. Ein Tick fasst sie nie an; im Hot Path läuft kein JSON.

### 2. Szenenformat

- JSON, Kennung `knorke.scene/1`. Eine Szene ist `revision` + Entities; eine Entity ist eine Menge von Komponenten; eine Komponente ist ein JSON-Wert unter ihrer versionierten Id (`knorke.stealth.guard/1`).
- Sortierte Schlüssel (`BTreeMap`), eingerückt, Zeilenende am Schluss: der Text ist stabil und diff-bar.
- JSON statt einer eigenen Notation (Plan 17.11 Nr. 18): Agenten schreiben es fehlerfrei, es braucht keinen eigenen Parser, und JSON Schema beschreibt es. Eine kompaktere Notation bleibt möglich, solange sie auf dasselbe Modell abbildet.

### 3. Eine Schema-Quelle: der Rust-Typ

Eine Komponente ist ein Rust-Typ, der `knorke_scene::Component` implementiert. Aus ihm entstehen:

- Lesen und Schreiben (`serde`),
- das JSON Schema für `discover` (`schemars`, wie in ADR 0004 vorgeschlagen),
- die Prüfungen, die der Typ nicht ausdrücken kann (`Component::check`), und Regeln über die ganze Szene (`Registry::rule`), jeweils als `Diagnostic` mit stabilem Code und Pfad.

Nichts davon wird von Hand doppelt gepflegt. Damit ist der in ADR 0004 vorgeschlagene Teil „Schemaformat“ angenommen; das Capability-Manifest pro Modul (ADR 0004, Plan 8.3) bleibt offen.

### 4. Änderungen nur als Change-Set

- Ein `ChangeSet` nennt die Revision, für die es geschrieben wurde (`base_revision`), und eine Folge von Schritten: `entity.create`, `entity.remove`, `component.set`, `component.remove`.
- `Scene::apply` wendet es **ganz oder gar nicht** an: erst auf eine Kopie, dann wird die ganze Szene geprüft; bei einem Fehler bleibt die Szene unverändert.
- Passt `base_revision` nicht zur Szene, wird abgelehnt (`knorke.scene.revision_mismatch`). So überschreibt kein Agent unbemerkt die Arbeit eines anderen.
- Die Antwort ist das Change-Set, das die Änderung zurücknimmt. Undo ist damit eine ganz normale Änderung (die Revision zählt weiter), kein Sonderweg.

### 5. Kommandozeile `knorke`

- Jeder Aufruf antwortet mit **einem JSON-Objekt** auf stdout: `{"ok": true, …}` oder `{"ok": false, "diagnostics": […]}`. Exit-Code 0, 1 (Fehler mit Diagnosen) oder 2 (Aufruf nicht verstanden).
- Antworten sind klein: `inspect` nennt ohne Entity-Namen nur Entities und ihre Komponenten-Ids; `execute` liefert Ereignisse, Endpositionen und eine Prüfsumme des Endzustands, keinen State-Dump.
- `execute` läuft headless und deterministisch; gleiche Szene und gleiche Eingaben geben dieselbe Prüfsumme.
- Die Kommandozeile ist nur eine Hülle um `knorke_agent::run` und die Funktionen dahinter. Ein MCP-Adapter ruft dieselben Funktionen.

### 6. Abhängigkeiten

- `serde`, `serde_json`, `schemars` dürfen nur in `knorke-scene`, `knorke-integration` (Feature `stealth`) und der Agenten-Ebene vorkommen. Fachmodule (Navigation, Wahrnehmung, KI, Grid, Render, Licht, Post) und die Laufzeit bleiben frei davon; `xtask/src/deps.rs` prüft das.
- `knorke-scene` kennt außer `knorke-types` keine Knorke-Crate.
- `knorke-integration` und `knorke-scene` hängen nie an der Agenten-Ebene.

## Konsequenzen

- Die Wachmann-Logik liegt jetzt als Bibliothek in `knorke_integration::stealth` (vorher Beispielcode in `knorke-runtime`); das Beispiel ist nur noch der Host. Mehrere Wachen sind möglich, Ereignisse nennen die Wache.
- Ein Snapshot passt nur zu der Szene, aus der die Simulation gebaut wurde: Was die Szene festlegt (Mauern, Posten, Namen), steht nicht im Snapshot. `restore` lehnt eine andere Zahl von Wachen und Positionen außerhalb des Hofs ab. Eine Kennung der Szene im Replay-Kopf fehlt noch.
- Diagnose-Codes dieser Stufe sind Vertrag: `knorke.scene.*` (malformed, unknown_schema, unknown_component, invalid_component, revision_mismatch, unknown_entity, duplicate_entity, missing_component), `knorke.stealth.*` (yard_count, yard_size, intruder_count, off_grid, in_wall, lamp_range), `knorke.agent.*` (io, malformed, usage, unknown_entity).

## Stufe 2 (2026-11-25): `render`

- `knorke render <scene> --out <bild.png> [--ticks n] [--orders datei] [--shaders verzeichnis]` spielt die Szene wie `execute` und schreibt das Bild nach dem letzten Tick als PNG (ohne `--ticks`: die Szene, wie sie startet). Antwort: Pfad, Breite, Höhe, Tick.
- Das Zeichnen liegt als Bibliothek in `knorke_integration::stealth_view` (Features `stealth` + `gpu`, zusammen `stealth-view`); vorher war es Beispielcode. Die Kommandozeile spielt den Host (ADR 0002): Sie legt das Gerät an, submitted und liest zurück.
- GPU ist ein Cargo-Feature von `knorke-agent` (`gpu`, `sdl-build-static`). Ohne das Feature, ohne Vulkan-Gerät oder ohne Shader-Paket antwortet `render` mit `knorke.agent.no_gpu` bzw. `knorke.agent.no_shaders`; alle anderen Operationen laufen ohne GPU.
- Die Shader-Pakete (`knorke-gpu`, `knorke-light2d`, `knorke-post` als `*.spirv.kpak`, ADR 0014 §3) kommen aus dem Verzeichnis `--shaders`, sonst `KNORKE_SHADERS`, sonst `target/shaders` (`cargo xtask shaders`). Sie sind SPIR-V, also wird ein Vulkan-Gerät verlangt. (Geändert 2026-11-30: vorher ein gemeinsames Paket `knorke-chiaro`.)
- Neue Codes: `knorke.agent.no_gpu`, `knorke.agent.no_shaders`, `knorke.stealth.view.invalid_scene`.

## Replay und Invarianten (2026-12-15)

- `execute <szene> --record <datei>` schreibt zusätzlich ein Replay (`knorke-replay`, Prüfsummen je Tick). Der Kopf nennt Spiel und Szene über die Prüfsumme des kanonischen Szenentexts (`knorke_game::replay_header`); ein Replay einer anderen Szene lehnt `read_replay` mit `knorke.game.replay_scene` ab.
- `verify <szene> <replay>` baut die Simulation neu, spielt das Replay ab und antwortet `{"ok": true, "ticks", "checked", "commands"}` oder mit `knorke.agent.replay_diverged` (Pfad `tick/<n>`, Meldung nennt die abweichenden Abschnitte) bzw. `knorke.agent.replay_restore` (Startzustand lässt sich in diesem Build nicht wiederherstellen, Snapshot-Format geändert?).
- `Profile::check(sim, tick, out)` meldet verletzte Invarianten nach jedem Tick; `execute` legt sie als `diagnostics` in die Antwort (nur wenn es welche gibt; je Code der erste Befund plus eine Zählmeldung für die übrigen; `check` darf nichts ändern, was `step` oder `save` sehen). Standard ist leer; `stealth` prüft „kein Körper in der Wand“ (`knorke.collision.in_wall`).

## Seek und Minimize (2026-12-15)

- `seek <szene> <replay> <tick>` stellt den aufgezeichneten Lauf zum Beginn von `<tick>` wieder her (`knorke_replay::seek`, Keyframes) und antwortet im Format des Endzustands von `execute`: `tick`, `checksum` und `Profile::report_state` (Laufzeitzustand ist kein Szenenzustand, darum nicht in der Entity/Komponenten-Form von `inspect`). `seek … 0` ist die Szene beim Start, `seek … k` hat dieselbe Prüfsumme wie `execute --ticks k`. Außerhalb der Aufnahme: `knorke.agent.tick_range`.
- `minimize <szene> <orders> --until <code> [--ticks n]` verkleinert die Auftragsliste (ddmin, 1-minimal, Reihenfolge bleibt) auf die wenigsten Aufträge, mit denen `execute` weiterhin den Code liefert, als Befund (`diagnostics[].code`, z. B. `knorke.collision.in_wall`) oder als Ereignisart (`events[].kind`). Antwort: `{"code", "before", "after", "orders"}`. Liefert schon die volle Liste den Code nicht: `knorke.agent.not_reproduced`. `knorke_replay::ddmin` ist der Kern von `minimize` auf Indizes; Aufträge sind kein Replay-Log (ein Auftrag ist nicht aus seinem Command rückrechenbar), darum läuft die Minimierung über die Auftragsliste und nicht über das Log. `Profile::Order` muss dafür `Clone` sein.

## Bewusst nicht umgesetzt

- **Mehrere Profile / Registrierung durch Module.** `knorke-agent` kennt fest das Profil `stealth`. Sobald es ein zweites gibt, melden Profile sich an (Capability-Manifest, ADR 0004).
- **`query`, `observe`, `checkpoint`/`diff`** (Plan 8.1), `replay.seek` und `minimize` als Operation, Agenten-Skripte als ein Batch, `ProgressWatch` (Festhänger) in `execute`.
- **Prefabs, Assets, Referenzen zwischen Entities**, Migration zwischen Schema-Versionen.
- **Änderungen an einer laufenden Simulation** (Hot-Reload): heute baut `execute` die Simulation jedes Mal neu aus der Szene.
