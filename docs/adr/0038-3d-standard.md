# ADR 0038 – 3D als Engine-Standard

- Status: angenommen
- Datum: 2026-12-03
- Bezug: ADR 0001, 0031, 0033, 0037

## Entscheidung

Neue räumliche Hosts und die allgemeinen Engine-Beispiele starten in 3D.
Physik und Flüssigkeit verwenden +Z als Höhe. Der 3D-Software-Renderer hat
seine eigene Y-up-Konvention, die der Integrationspass an der Modulgrenze
umrechnet.

`knorke-integration` aktiviert im Standardprofil `ai`, `pixel` und `physics`.
Damit stehen `physics::World`, `physics::Liquid` und der 3D-Flüssigkeitspass
direkt zur Verfügung. `knorke_physics::World::default()` startet eine leere
3D-Welt mit Schwerkraft nach −Z. `knorke_physics::Liquid` bezeichnet das
räumliche Flüssigkeitsvolumen.

Explizite Profile für planare Spiele und fachlich zweidimensionale Module
bleiben verfügbar. Der generische Starrkörpersolver verwendet weiterhin
denselben Algorithmus und dieselben Snapshot-Abschnitte für `World2` und
`World3`. Das Höhenfeld bleibt für große, überwiegend flache Gewässer wählbar.
Der Standard legt weder einen GPU-Renderer noch eine bestimmte Spielform fest.

## Einstieg

```powershell
cargo run --release -p knorke-physics --example liquid -- target/liquid3.png
```

Das Höhenfeld-Beispiel heißt `liquid_heightfield`.
