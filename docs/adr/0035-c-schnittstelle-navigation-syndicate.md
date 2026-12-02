# ADR 0035: C-Schnittstelle für Wegsuche und Entscheidungen (Ersatz für `sagax.dll` in Syndicate)

Status: angenommen 2026-12-01 (Auftrag an Claude) · Datum: 2026-12-01 · Bezug: ADR 0001, 0005, 0012, 0024, 0030, Plan 17.1, 17.5

## Kontext

Das Spiel Syndicate (C, Windows/MSVC, 64 bit) lädt zur Laufzeit per `SDL_LoadObject` die alte `sagax.dll` und ruft daraus Wegsuche (`sx_nav_*`) und Utility-KI (`sx_decider_*`). Der Rust-Kern dahinter ist längst nach Knorke portiert (`knorke-navigation`, `knorke-ai::decide`, ADR 0012); die C-Schnittstelle `sagax-ffi` (23,8 kLOC mit `sagax-abi`) wurde bewusst nicht mitgenommen (Plan 17.5: „nur für einen konkreten Verbraucher“). Mit Syndicate ist dieser Verbraucher jetzt da. Er nutzt nur einen kleinen Teil der API.

## Entscheidung

1. **Neues Randpaket `knorke-nav-c`** unter `bindings/knorke-nav-c/`, wie `knorke-pixel-c` (ADR 0024): Workspace-Mitglied, `crate-type = ["cdylib", "staticlib", "rlib"]`, Bibliotheksname `knorke_nav` → `knorke_nav.dll`. Abhängigkeiten nur `knorke-navigation`, `knorke-ai`, `knorke-observe`, `knorke-types` (transitiv `knorke-grid`, `knorke-math`); kein SDL, keine GPU.
2. **Erst kompatibel, nur die Teilmenge.** Gleiche Namen (`sx_*`), Strukturen und Zahlenwerte wie `sagax.h`, `SX_API_VERSION` bleibt 16, damit Syndicates Prüfung (`>= 10`) besteht. Header `include/knorke_nav.h` enthält nur, was Syndicate ruft: `sx_api_version`, `sx_rules_default`, `sx_nav_new/free/find_path`, `sx_decider_new/free/add_option/add_consideration/set_rank/set_current/set_trace/decide`. Alles andere (Flow-Felder, D* Lite, Formationen, `sx_grid`, Wahrnehmung, Gedächtnis, Crew, Squad, Mission) kommt erst, wenn ein Verbraucher es braucht. Wie bei ADR 0024 eine bewusste Ausnahme von ADR 0005 Punkt 6; der Neuentwurf bleibt `knorke-abi` (Plan 17.1).
3. **Grenze:** Callbacks laufen auf dem aufrufenden Thread, innerhalb des Aufrufs. Keine Panik über die Grenze (`catch_unwind` → `SX_ERROR_INTERNAL` bzw. NULL). Nullzeiger und Zählwerte werden geprüft. `unsafe` nur in diesem Paket: Lint-Tabelle mit `deny`, lokales `allow`, jede Stelle mit `// SAFETY:` und Verweis auf den Vertrag in der Crate-Doku.
4. **Fehler an der C-Grenze** sind die negativen `SX_ERROR_*`-Zahlen, wie in `sagax.h`; `Diagnostic` (ADR 0030) gilt für Rust-APIs, nicht für diese.
5. **Abhängigkeitsregeln** (`xtask deps`): Kein Workspace-Paket hängt von `knorke-nav-c` ab; `knorke-nav-c` hängt nur an den oben genannten Paketen.

## Konsequenzen

- Syndicate tauscht DLL und Header; der Name im `SDL_LoadObject`-Aufruf ändert sich von `sagax.dll` auf `knorke_nav.dll`.
- Die Teilmenge ist eingefroren, bis `knorke-abi` kommt; neue Funktionen nur auf Wunsch von Syndicate.
- `SX_RUNNING` liefert den besten Weg bisher; `sx_nav_continue` fehlt in der Teilmenge, Syndicate sucht dann neu.
- Allokation: `sx_nav_new` reserviert die Suche für `node_capacity` Zellen. Der erste `sx_nav_find_path` je Handle alloziert im Kern zweimal (Zielliste u. a.), danach 0 (Test `no_alloc.rs`). Zu große `node_capacity` kann bei Speichermangel abbrechen statt NULL zu liefern (Rust bricht bei fehlgeschlagener Allokation ab).
- Herkunft im Code: Sagax `fab00c0`, `crates/sagax-ffi` (`include/sagax.h`, `src/lib.rs`, `src/decide.rs`) und `crates/sagax-abi/src/convert.rs`.

## Nachtrag 2026-12-02: Gedächtnis-Bausteine (Stufe 1, `SX_API_VERSION` 17)

Syndicate baut seine Polizei-KI auf Sagax' Gedächtnis-Bausteine um (Lückenliste `D:\AIPC\syndicate-knorke-licht\polizei-ki-luecken.md`). Damit gibt es einen Verbraucher, und Punkt 2 öffnet sich für diesen Teil.

1. **Umfang:** `sx_sine`, `sx_points_around`, `sx_sweep_heading`, `sx_progress_*`, `sx_interval_*`, `sx_timers_*` (mit `sx_timers_set_trace`), `sx_knowledge_*` (mit `sx_knowledge_set_trace`), `sx_outbox_*` (mit `sx_outbox_set_trace`), `sx_route`, `sx_alertness_*`; Namen, Strukturen und Werte wie `sagax.h` (Sagax `fab00c0`, `crates/sagax-ffi/src/memory.rs`). Nicht dabei: `sx_machine_*` (Syndicate behält seine Zustandsmaschine), `sx_inbox_*`, `sx_areas_*`, Snapshots über C (die Werte-Structs gehören dem Spiel; Handles hält Syndicate nicht über Spielstände).
2. **Version 17.** `SX_API_VERSION` steigt von 16 auf 17, weil es Funktionen gibt, die Sagax 16 nicht hat, und `sx_alert_config` ein Feld mehr hat. Syndicates Prüfung (`>= 10`) besteht weiter; wer die Gedächtnis-Funktionen nutzt, prüft `>= 17`.
3. **Zwei Ergänzungen über Sagax hinaus**, beide allgemein und abschaltbar: `SX_ROUTE_CLOSER` (4, „echt näher als r“, `<` statt `<=` bei `SX_ROUTE_IN_RANGE`) und `sx_alert_config.decay_every` (angehängt, Offset 52; 0 und 1 = jeden Tick wie Sagax; N = ein Abklingschritt alle N Ticks, gezählt ab Ende der Haltezeit, also unabhängig davon, wie oft `update` läuft). Im Rust-Kern: `Route::Closer` (Snapshot-Tag 4), `AlertConfig::decay_every`; Zustand von `Alertness` und sein Snapshot bleiben unverändert.
4. **Keine Spielregeln in der Bibliothek.** Syndicates Zahlen (drei Verluste in 15 s, 5 s Festhalten, Rang Schuss < Treffer < Polizei, Wachen 12 Zellen / Höhe 0x200, 6 s Funkverzug) stehen nur in `crates/knorke-ai/examples/officer.rs` (als Beispiel markiert) und in Tests. Der Kern bekommt nur die allgemeinen Bausteine dahinter: `Streak` (Ereignisse je Ziel in Folge innerhalb eines Fensters zählen; Snapshot-Wert), `supersedes` (Eintrag eine Mindestzeit halten, früher nur bei höherer Stärke ersetzen), `route_into` (Auswahl in einen festen Puffer, ohne Allokation). `Streak`/`supersedes` haben vorerst keine C-Form – Syndicate rechnet das mit zwei Zahlen selbst; erst bei Bedarf.
5. **Zeit:** C-Zeiten sind `uint32_t` wie in Sagax und werden zu `Tick` (u64) erweitert. Solange kein Stempel nach `now` liegt, gleichen die Alter Sagax' 32-Bit-Wraparound-Rechnung; Unterschiede erst nach 2^32 Ticks (bei 17 Ticks/s gut acht Jahre) oder mit Stempeln aus der Zukunft (Knorke: Alter 0, Sagax: riesig). Steht im Header unter „Time“.
6. **Allokation:** nur in `sx_*_new` (ganze Kapazität auf einmal). `sx_outbox_due`, `sx_knowledge_expire*` und `sx_route` schreiben direkt in die Puffer des Aufrufers; belegt durch `tests/no_alloc.rs` (C) und `tests/contracts/tests/no_alloc_ai_memory.rs` (Kern).
7. **Bitgleichheit belegt** gegen die echte `sagax.dll` (API 16): `tests/sagax_compare.rs` lädt sie zur Laufzeit (`KNORKE_SAGAX_DLL`, sonst übersprungen mit Hinweis) und vergleicht zufällige, deterministische Aufruffolgen aller gemeinsamen Funktionen (95 000 Runden, beide Verdrängungsregeln, alle vier Metriken, Teiler ≤ 0, NULL-Muster) – keine Abweichung. `deps.rs` bleibt unverändert (keine neue Abhängigkeit).
