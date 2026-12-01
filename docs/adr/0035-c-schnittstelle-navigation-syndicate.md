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
