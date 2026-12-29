# ADR 0043 – Materialsimulation und sichtbare Details

- Status angenommen am 29.12.2026 auf Wunsch von Manuel
- Bezug ADR 0032, 0033, 0034, 0037, 0038 und 0040

## Kontext

Sand soll einen Haufen bilden und sich eindrücken lassen. Ein Tuch soll die Last der Körner spüren. Eine Wand soll am Einschlag reißen. Die Zahl der dargestellten Körner und Splitter darf weder die Last noch das Ergebnis eines Replays verändern. Erste Verbraucher sind das [Materiallabor](../3d/granularity.md) und die Wand und Spritzer im 3D-Physiklabor.

## Entscheidung

`knorke_physics::grains::Grains` verwaltet gleich große Kollisionskugeln, räumliches Raster, Haftkontakte und elastische Verbindungen getrennt von `World`. Der Host reserviert Speicher und übergibt die Bewegung von Werkzeugen je Tick. Bruchereignisse und Gegenimpulse liest er nach dem Schritt aus. Bestehende Starrkörper können auch ohne Körnersystem überdehnte Abstandsgelenke lösen.

`knorke_integration::physics::detail` erzeugt rein sichtbare Teilchen aus dem Zustand oder einem Bruchereignis mit stabilem Startwert. Der Renderer kann die Anzahl frei ändern oder eine Oberfläche über zusammenhängenden Punkten zeichnen. Ausschließlich die Simulation entscheidet über Lasten, Kollisionen und Brüche.

Für große Mengen rein sichtbaren Schüttguts erprobt der Browser einen separaten WebGPU-Solver. Eingaben und Zeitsteuerung bleiben auf der CPU. Die GPU erstellt die Nachbarschaft, berechnet Kontakte und zeichnet direkt aus demselben Speicher. Es fließen keine GPU-Teilchen in die Spielphysik oder den Replay-Zustand zurück. Die Reihenfolge paralleler Kontakte darf hier schwanken. Für spielentscheidende Kontakte bleibt das reproduzierbare CPU-Verfahren maßgeblich.

## Konsequenzen

Spiele ohne Schüttgut brauchen keine zusätzlichen Physikpuffer. Die Zeichendetails erfordern weder Simulationskennungen noch Platz im Snapshot. Alte Replays mit Rollwiderstand an statischen oder kinematischen Flächen können durch die Korrektur des Hebelarms abweichen. Die sichtbaren Details besitzen keine einzeln greifbaren Körper. Für feineres physisches Verhalten müssen Radius und Zeitschritt verkleinert und die Kapazitäten angepasst werden. Die GPU teilt ihre Zeit mit der Grafik. Vor einer Übernahme in einen Spielhost muss die gemeinsame Last gemessen werden.
