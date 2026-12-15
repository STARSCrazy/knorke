# ADR 0040 – Spiele zuerst entwickeln

- Status: angenommen
- Datum: 2026-12-13, Verbraucher präzisiert 2026-12-15
- Bezug: ADR 0001, 0010, 0012, 0018, 0031, 0038 und [Plan 17.19](../plan.md#1719-arbeitsreihenfolge)

## Kontext

Ein Agent kann einen kleinen Prototyp direkt schreiben. Ob Knorke Zeit spart, zeigt sich beim Ändern, bei der Fehlersuche und beim nächsten Spiel. Dem Nutzen gemeinsamer Bausteine stehen Bauzeiten, Schnittstellen und laufende Pflege gegenüber. Der Vergleich steht aus.

## Entscheidung

Knorke soll die Zeit bis zum spielbaren Ergebnis verkürzen und Agenten ermöglichen, Änderungen selbstständig zu überprüfen. Als grobe Orientierung über mehrere Aufgaben hinweg dienen 70 % Spielentwicklung, 20 % wiederverwendbare Verbesserungen aus diesen Spielen und 10 % Experimente. Einzelaufträge haben Vorrang. Es gibt keine Stundenquote.

1. **Beim Spiel beginnen.** Regeln und Inhalte bleiben zunächst beim Spiel. Für eine kleine Demo darf der direkte Weg ohne Knorke sinnvoll sein. Vorhandene Bibliotheken und einzelne Knorke-Module dürfen gezielt kombiniert werden. Neue Knorke-Arbeit kommt aus echten Projekten. Erster Verbraucher ist Syndicate (`D:\Entwicklung\Syndicate`, KI-Testspieler, Physik, Zerstörung). Danach folgen Wizardry 7 (3D, Licht, Audio), UltraRPG (Referenzspiel) und gegebenenfalls Foundry/Ilaris über WASM. Ilaris setzt Knorke nicht voraus. Der Stealth-Hof (`knorke-stealth`) dient nur als Testsystem für Engine-Änderungen.
2. **Den Rust-Kern gezielt pflegen.** Simulation, KI, Navigation, Physik, Replay und Diagnostik bleiben unabhängig nutzbar. Neue gemeinsame Funktionen brauchen einen konkreten Verbraucher, nachvollziehbaren Nutzen und einen Test. Erst verallgemeinern, wenn der gemeinsame Bedarf klar ist. Bei Abhängigkeiten Integration, Bauzeit und Update-Pflege gegen die Eigenentwicklung abwägen.
3. **Häufige Änderungen vereinfachen.** Szenen, Inhalte und Balancing möglichst ohne erneuten Rust-Build ändern. Zuerst vorhandene Datenformate und CLI nutzen. Hot-Reload und Agentenwerkzeuge dort erweitern, wo eine wiederholte Änderung oder Fehleranalyse stockt. Skriptsprache, Editor und MCP-Ausbau bleiben bedarfsabhängig.
4. **Nativ bleibt der Standard.** Wir öffnen die Browserfrage aus Plan 16 und ADR 0012 für einen begrenzten Vergleich. Ein konkretes Testspiel darf einen kleinen WASM-Adapter erhalten. Die bisherigen WASI-Tests belegen keinen Browser-Port. Auslieferungsziel, Web-Renderer und dauerhafte Bindings bleiben offen. ADR 0038 gilt weiter.

## Konsequenzen

Die Reihenfolge im [Arbeitsplan](../plan.md#1719-arbeitsreihenfolge) hat Vorrang vor älteren Phasenlisten. Dringende Fehler in genutzten Modulen bleiben Teil der Spielarbeit. Wir verschieben allgemeine Erweiterungen ohne Verbraucher. Ein Browser-Port braucht eine Folgeentscheidung mit Messwerten, benanntem Spiel und vertretbarem Pflegeaufwand. Auch ein Ergebnis zugunsten eigenständiger Webspiele ist brauchbar.
