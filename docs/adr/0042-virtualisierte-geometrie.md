# ADR 0042 – Virtualisierte Geometrie im 3D-Renderer

- Status angenommen am 18.12.2026, Ziel C laut Manuel
- Bezug ADR 0002, 0005, 0006, 0011, 0014, 0021 und 0040

## Kontext

Die Kamera soll innerhalb eines großen statischen Modells gleichzeitig nahe Details und grobe Fernbereiche zeigen können. Bisher zeichnet der Renderer das ganze Modell. Der erste Verbraucher ist die [Reliefwand mit Kamerafahrt](../3d/virtualisierte-geometrie.md) für die Shooter-Demo.

## Entscheidung

Das optionale Feature `virtual-geometry` von `knorke-render3d` verwendet `meshopt-pure` (MIT, Rust, ohne zusätzliche Laufzeitabhängigkeiten) für Vereinfachung und Seitenkompression. Die Aufbereitung läuft beim Import. Die Dateiquelle ist austauschbar. Der Host entscheidet, wann er Daten anfordert und wie viel Speicher er jedem Modell gibt.

`knorke-scene3d` enthält weiter gewöhnliche Meshes. Ein vollständiges grobes Mesh bleibt für CPU, die Standardschatten und Transparenz erhalten. Optional wählt der Renderer für opake Schatten verfügbare Seiten aus Sicht des Lichts. Die Kamera hat beim Nachladen Vorrang. Im opaken GPU-Farbpass wählt ein Compute-Shader aus den verfügbaren Seiten. Er schreibt indizierte indirekte Zeichenbefehle mit Basisvertex null. Ein gemeinsamer Indexpuffer sorgt dafür, dass Vulkan und D3D12 dieselben Vertices adressieren. Texturen, Materialparameter, Licht und Bildnachbearbeitung folgen dem bisherigen Weg.

`knorke-gpu` kapselt SDL, Geräteprüfung, Teilkopien, Compute und indirektes Zeichnen. Shaderpakete unterstützen zusätzlich die Stufe `.comp` (Wert 2). Die erste Kernel-Schnittstelle hat 64 Threads je Gruppe, einen lesbaren Speicherpuffer, einen beschreibbaren Befehlspuffer und einen Uniform-Puffer. Nur der Host darf Befehle abschicken oder zum Messen zurücklesen.

## Konsequenzen

Bestehende Meshes und die Abhängigkeiten der Szenenbibliothek bleiben unverändert. Der Host kann Modelle ohne Zugriff auf ihre volle Auflösung laden. Das festgelegte Seitenbudget begrenzt die Geometriedaten. Der gemeinsame Indexpuffer, Metadaten, Transferpuffer und die grobe Darstellung kommen hinzu. Fehlende Detailseiten verringern vorübergehend die Qualität. Für Standardschatten und Picking gilt die Genauigkeit der groben Darstellung. Die GPU-Auswahl setzt die neuen Shaderpakete voraus.
