# Knorkes Materiallabor

29.12.2026 · Erste Fassung im Labor · [ADR 0043](../adr/0043-materiallabor.md)

## Ausprobieren

```sh
cargo build --target wasm32-unknown-unknown --release -p knorke-wasm-probe --example grain_live
cargo run --release -p knorke-integration --no-default-features --features physics --example grain_lab -- target/grain-lab target/wasm32-unknown-unknown/release/examples/grain_live.wasm
```

Danach `target/grain-lab/index.html` lokal öffnen. Die Datei enthält alles für die Wiedergabe und die Live-Simulation. Ohne installiertes Rust-Ziel `wasm32-unknown-unknown` genügt der zweite Befehl ohne den letzten Dateipfad für die Aufzeichnungen.

1. **Schüttkegel** anhalten und zwischen 1 und 512 Körnern je Teilchen wechseln. Die Mittelpunkte bleiben gleich. Beim **freien Rollen** fällt derselbe Strom mit ausgeschaltetem Rollwiderstand.
2. **Feuchter Sand** zeigt nach dem Abheben des Werkzeugs eine Mulde. **Live starten** und mit der Kugel selbst eine Spur ziehen. Die Höhe lässt sich einstellen. Das Werkzeug zum Streuen fügt echten trockenen Sand hinzu. Nach einer Minute Simulationszeit erneut starten.
3. **Fangtuch** und **Weichkörper** zwischen Oberfläche und Einzelpunkten umschalten. **Schlamm** zeigt eine nachgebende Säule. **Bruchwand**, **Glasbruch** und **Reißprobe** zeigen dauerhaft getrennte Verbindungen. Bei Glasbruch sind Behälter und Füllung gemeinsam simuliert.
4. **GPU-Test** öffnet `target/grain-lab/gpu.html`. Auf **Start** fällt ein Block aus losem Sand in einen quadratischen Behälter. Unter **Kugel schieben** im Bild gedrückt halten. Der Test braucht einen Browser mit Hardwarezugriff über WebGPU. Beide HTML-Dateien im selben Ordner lassen.

## Bewegung und Oberflächen

Die alte Quelle setzte alle zwei Ticks 16 Körner mit gleicher Anfangsgeschwindigkeit frei. Dadurch wiederholte jede gespeicherte Aufnahme das gleiche Muster nahe der Quelle. Jetzt entstehen pro Tick acht Körner an versetzten Orten mit variierender Geschwindigkeit und Drall. Schüttkegel und freies Rollen nutzen dieselben Startwerte. Gespeicherte Drehungen und Positionen werden zwischen Bildern interpoliert. Auf Stufe 1 zeigt ein Streifen die Drehung an.

Bei trockenem Sand erhalten die gezeichneten Körner stabile, unregelmäßige Abstände und matte Farben. Dieselbe Verteilung gilt beim Fallen und beim Aufprall. Auf dem Boden fächern die sichtbaren Bahnen beim Ausrollen auf. Das dient der Darstellung. Für Abfragen und Impulse zählt der simulierte Mittelpunkt.

Die Bruchwand im Materiallabor ist ein Modell für eingespanntes Mauerwerk mit drei Lagen, starren Abstandsvorgaben und einer Bruchgrenze von 2,9 % Dehnung. Unterste Reihe und Seiten bleiben fest. Die Wand ruht bis zur Annäherung des Geschosses oder einer Eingabe. Nach 44 Ticks betrug die größte Auslenkung quer zur Wand bei mehr als 85 cm seitlichem Abstand zur Mitte 24 mm. Gleichzeitig befanden sich 220 Punkte mehr als 25 cm hinter der Mittelebene. Der [Regressionstest](../../crates/knorke-integration/examples/grain_lab/main.rs) begrenzt die äußere Auslenkung auf 35 mm. Der Versuch bildet keine freistehende Natursteinmauer ab.

Beim **Fangtuch** fallen 448 simulierte Körner in 112 Ticks aus einer runden Öffnung. Pro Tick starten drei bis fünf Körner mit unterschiedlichen Geschwindigkeiten. Die [Materialdarstellung](../../crates/knorke-integration/examples/grain_lab/viewer.html) nutzt die Geschwindigkeit für versetzte Flugzeiten und die lokale Neigung des Tuchs für die Streuung beim Kontakt. Das Tuch hat eine gemeinsame Normale je Knoten und interpolierte Beleuchtung.

Beim Fangtuch und bei der Glasfüllung ist die gewählte Detailstufe eine Obergrenze. Wie bei [Granularitys Verteilung der Detailkörner](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/split.cu#L353-L453) hängt die Streuung vom Umfeld ab. Knorke verringert zusätzlich die Anzahl sichtbarer Körner bei geringer Dichte. Auf Stufe 512 fällt am Saum ein isoliertes Korn einzeln weiter. Zum Prüfen in der Aufnahme bei 1,43 s den linken Tuchrand und bei 2,13 s die hintere Ecke ansehen. Der Detailwechsel ändert weder die Masse noch die Anzahl der Simulationspunkte.

Für **Schlamm** und beide Geleekörper entsteht aus dem Dichtefeld ein [geglättetes räumliches Netz](../../crates/knorke-integration/examples/grain_lab/materials.js) mit dem Verfahren Surface Nets. Die Schlammsäule besteht aus 17 versetzt gefüllten runden Schichten. Wie bei [Granularitys Flüssigkeitsoberfläche](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/surface.cu#L1-L7) wird das Volumen auf einem räumlichen Raster geglättet. Knorke hält den Abstand der Rasterpunkte bei 46 mm und passt die Abmessungen des belegten Bereichs an. So verschiebt ein entfernter Tropfen die Abtastung der Pfütze nicht. Die Beleuchtung folgt dem Gradienten des Dichtefelds. Bei der Reißprobe löst sich das Netz entlang einer vorgegebenen welligen Schwachstelle. Zeitpunkt und Verlauf hängen von der Belastung ab.

Beim **Glasbruch** sind unregelmäßige Regionen im [Behälter](../../crates/knorke-integration/examples/grain_lab/scenes.rs) innen stärker verstrebt. Die Aufzeichnung und der Live-Modus melden jedes getrennte Punktepaar. Wie bei [Granularitys Bruchflächen](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/solids.cuh#L1-L23) entscheiden verbleibende Verbindungen darüber, welche Ecken zusammengehören. Der Betrachter passt eine gemeinsame Ebene an verbundene Voronoi-Zellen derselben Scheibe an. Liegende Stücke richten sich am Boden aus. Bei fast senkrechten Scherben nimmt diese Korrektur ab. Die Kollisionen beruhen weiterhin auf kugelförmigen Kontakten. Form und Reflexe sind Näherungen.

Für **feuchten Sand** erzeugt WebGL aus der Vorderseite überlappender Kugeln ein Tiefenbild. Der Filter glättet benachbarte Tiefen. Materialfarbe, Glanz und Körnung hängen von der rekonstruierten Fläche ab. An den Außenkanten bleibt die grobe Auflösung teilweise erkennbar. Die Fläche existiert nur aus Sicht der Kamera. Bei sehr weit auseinanderliegenden Teilen dient sie auch als Ersatz für die räumlichen Netze von Gelee und Schlamm. Die Option **Oberfläche zeigen** ausschalten, um die tragenden Teilchen zu sehen.

## GPU-Versuch mit trockenem Sand

Der [Browserhost](../../crates/knorke-integration/examples/grain_lab/gpu.html) gibt Eingaben und feste Zeitschritte vor. Der [Compute-Shader](../../crates/knorke-integration/examples/grain_lab/sand.wgsl) integriert die Bewegung, erstellt das Zellraster und berechnet die Kontakte parallel aus gemeinsamen Ausgangspositionen. Die Grafik liest die Ergebnisse direkt. Bei Zeitmessung liest die CPU über einen separaten Puffer vier Zeitstempel je Stichprobe. Spielzustand und Replays bleiben auf der CPU. Die parallele Reihenfolge der GPU-Kontakte kann abweichen.

**Messung am 29.12.2026** auf Radeon RX 6700 XT, i7-12700F, Windows, Chromium über Playwright mit Hardwarezugriff, Fenster 1296 × 820. Nach vier Sekunden Simulationszeit wurden die Mediane der letzten 41 Stichproben im laufenden Browser erfasst. Eine Stichprobe alle fünf Schritte, vier Teilschritte pro Schritt, gleiche Behältergröße, variabler Kornradius. GPU-Zeitstempel vom Beginn der Rasterarbeit bis zum Renderpass und für den Renderpass selbst. Die Werte enthalten weder den Aufbau einer Spielwelt noch die Bildausgabe des Betriebssystems.

| Simulierte Körner | Gezeichnete Körner | Physik pro Schritt | Zeichnen pro Bild |
|---:|---:|---:|---:|
| 8.000 | 72.000 | 0,79 ms | 0,46 ms |
| 32.768 | 294.912 | 2,10 ms | 1,77 ms |
| 110.592 | 442.368 | 8,39 ms | 2,62 ms |

32.768 ist die Voreinstellung. Das gewählte Ziel von 4 ms für Physik lässt bei 60 Bildern/s Spielraum für Grafik. Das Labor warnt bei Überschreitung. Es ändert die Teilchenzahl während eines Durchlaufs nicht. Für die spätere Spielintegration zuerst das gesamte Bild unter Last messen. Bei Engpässen zuerst rein sichtbare Details reduzieren.

In einem separaten Kontrolllauf mit direkt aufeinanderfolgenden Schritten wurden die Positionen und Geschwindigkeiten ausgelesen. Nach 240 Schritten lag kein Korn unter dem Boden. Die mittlere Geschwindigkeit betrug etwa 1,6 / 1,3 / 2,6 cm/s in aufsteigender Größenreihenfolge. Die GPU-Variante ist ein vereinfachtes Kontaktmodell mit Dämpfung und Reibung. Eigenrotation, Haftung, rückwirkende Werkzeugimpulse und Bruch bleiben im CPU-Verfahren.

Der native Vergleich ist über `cargo bench -p knorke-contract-tests --bench physics` reproduzierbar. Am selben Tag und Rechner kostete der Schüttkegel im Median über die 240 Ticks 2,12 ms auf der CPU, der feuchte Sand 12,46 ms. Szenen, Teilschritte und Kontaktmodelle unterscheiden sich vom GPU-Versuch. Daraus lässt sich kein Beschleunigungsfaktor ableiten.

## Was unabhängig vom Labor nutzbar ist

| Baustein | Einsatz und Grenzen |
|---|---|
| [Grains](../../crates/knorke-physics/src/grains.rs) | Separates Teilchensystem in Metern mit +Z nach oben und Boden bei z = 0. Gleicher Radius je System. Vorab Platz für Körner, Verbindungen und haftende Paare reservieren. Keine Speicheranforderungen im laufenden Physikschritt. |
| [Kontakte](../../crates/knorke-physics/src/grains/contacts.rs) | Räumliches Zellraster, Rotation, Gleiten, Rollwiderstand. Erst Berührung erzeugt Haftung. Die Feder speichert begrenzte Scherung. Bei vollem Speicher behandelt der Solver weitere Kontakte trocken und zählt sie in `stats().overflow`. |
| Verbindungen | `link` verbindet zwei Punkte, `lattice` ein Gitter mit Diagonalen. Zwei gegenläufige XPBD-Durchläufe je Teilschritt. `drive` bewegt Aufhängungen. `fractures` meldet jeden Bruch einmal im betreffenden Tick. `components` bestimmt die verbleibenden Gruppen. Kein garantierter Volumenerhalt. |
| Werkzeuge | `Tool` bewegt eine Knorke-Form bei fester Orientierung. Der Host kann Gegenimpuls und Drehimpuls auf einen Starrkörper anwenden. Keine automatische Kopplung aller Körper. Teilbewegungen relativ zum Nachbarn kürzer als einen Radius halten, da die Kontakte diskret sind. |
| [Speichern](../../crates/knorke-physics/src/grains/snapshot.rs) | Radius, Kapazitäten, Teilchen, Verbindungen und Haftkontakte gehören zum Zustand. Beim Laden gleiche Kapazitäten und gleichen Radius bereitstellen. Werkzeuge und Eingaben im Replay wieder zuführen. Ausgaben je Tick sofort abholen. |
| [Zeichendetails](../../crates/knorke-integration/src/physics/detail.rs) | `cluster` erzeugt bis zu 512 kleine Kugeln aus einem Mittelpunkt und einem stabilen Startwert. `chips` liefert kurzlebige Splitter ab Bruchort und -zeit. Im [3D-Physiklabor](../../crates/knorke-integration/examples/physics_lab/view.rs) bekommen schnelle große Tropfen acht sichtbare Teile. Die Wasserbilanz und die Kollisionsereignisse bleiben gleich. |
| [Starrkörper](../../crates/knorke-physics/src/world.rs) | `World::break_stretched` prüft die Dehnung eines vorgegebenen Abstandsgelenks am Synchronisationspunkt und gibt beim Trennen die Mitte zurück. Die Laborwand nutzt 512 Fugenanker an 140 Klötzen. Beim starken Treffer reißen 126, beim schwachen keiner. |

## Nachweis und Grenzen

Die [neun Versuche](../../crates/knorke-integration/examples/grain_lab/scenes.rs) verwenden 60 Ticks pro Sekunde, sechs Teilschritte und 4,5 cm Radius. Bei 1.344 Teilchen erreicht der Haufen nach vier Sekunden 39,0 cm Höhe, ohne Rollwiderstand 14,6 cm. Beim Weichkörper sank der Abstand zweier gegenüberliegender Gitterpunkte von 83,4 auf 47,4 cm und stieg bis Tick 234 wieder auf 82,6 cm. Für alle neun Aufnahmen stimmten die Teilchenzahlen, Brüche und Haftkontakte mit dem [WebAssembly-Lauf](../../bindings/knorke-wasm-probe/examples/grain_live.rs) überein. Verglichen wurden je 120 gespeicherte Bilder über 240 Ticks. Die Positionen wichen je Achse höchstens um die Rundung auf ganze Millimeter ab.

Der [Browser](../../crates/knorke-integration/examples/grain_lab/viewer.html) zeichnet bei feuchtem Sand bis zu 2.500 × 512 = 1.280.000 Punkte mit WebGL 2. Verdeckte und außerhalb liegende Punkte zählen mit. Bei aktivierter Oberfläche zählen nur die separat gezeichneten Körner. Ohne WebGL 2 gibt es eine vereinfachte Punktansicht bis 64. Die neun Aufnahmen und der Live-Modus verwenden CPU-Physik. Die Vorlagen für Glas, Stoff und Schlamm veranschaulichen Verhalten, ohne Messdaten realer Werkstoffe nachzubilden. Offen bleiben GPU-Simulation im Millionenbereich, beliebige importierte Netze, Blender-Ausgabe und der Vergleich an einem konkreten Spiel.

```sh
cargo test -p knorke-physics --test grains
cargo test -p knorke-contract-tests --test no_alloc_grains --test determinism_physics
cargo test --release -p knorke-integration --example grain_lab --example physics_lab
cargo run --release -p knorke-integration --example physics_lab -- target/grain-lab --wall-only
```

## Recherche und Ausgangslage am 28.12.2026

Ausgangsstand Knorke `beb0aec0`. Reife der externen Referenz E (Alpha).

Im [Video bei 0:05](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=5s) ist Granularity 0.2.2 zu sehen. Die Einblendung bezeichnet 700.000 Körner als Echtzeit. Bei [fünf Millionen](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=10s) läuft die Aufnahme 13-fach beschleunigt. Der Brunnen wechselt [ab 0:20](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=20s) von der App zum fertigen Blender-Bild. Der Autor nennt eine RTX 4090. Das Video liefert keinen Leistungswert für Knorke.

Geprüft wurden die Bildspur, die Beschreibung und der neuere [Quellstand 0.3.5](https://github.com/msa206/Granularity/tree/cbdf62260417525539e553c23d2a40378c68aca9). Lokal liefen nur Knorke und die folgenden Vergleichsversuche.

## Ein Material sollte auf großen und kleinen Bodenplatten gleich bremsen

Für den Kontrollversuch rollt eine Kugel mit 0,5 m Radius ohne Schlupf bei 2 m/s und 4 rad/s über die Mitte eines festen Quaders. Keine Luftdämpfung, Schwerkraft 9,81 m/s², Reibung 0,6, Boden 1 m dick. Nach 60 Schritten bei 60 Hz und vier Teilschritten liegt die Kugel in beiden Fällen noch vor dem Rand.

| Wo ist der Rollwiderstand 0,01 gesetzt? | Geschwindigkeit auf 8 × 8 m | Auf 80 × 80 m |
|---|---:|---:|
| Nur am Boden | 1,207 m/s | 0,000 m/s |
| Nur an der Kugel | 1,930 m/s | 1,930 m/s |
| Nirgends | 2,000 m/s | 2,000 m/s |

[Knorke](../../crates/knorke-physics/src/world/narrowphase.rs) multiplizierte damals jeden Materialwert mit der Ausdehnung seines Körpers und nahm das größere Produkt. Für einen [Quader](../../crates/knorke-physics/src/shape3.rs) zählt die halbe Raumdiagonale. Sie begrenzt damit über den [Rollimpuls](../../crates/knorke-physics/src/solver.rs) das Bremsmoment. Das machte Bodenmaterial von der Aufteilung des Levels abhängig. Bei [Granularity](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/sim.cu#L415-L445) geht die Breite der Ebene nicht in die Bremse ein.

**Korrigiert.** Bei festen und kinematischen Flächen verwenden beide Materialwerte nun die Ausdehnung des beweglichen Körpers. Nur am Boden gesetzter Rollwiderstand ergibt auf beiden Plattengrößen 1,930 m/s. Das prüft der [Test für 2D und 3D](../../crates/knorke-physics/tests/grains.rs). Bei zwei dynamischen Körpern gilt die bisherige Regel. Ältere Aufzeichnungen mit Rollwiderstand an passiven Flächen können abweichen.

## Wie viel bleibt vom Haufen?

Der [Schüttversuch bei 0:30](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=30s) variiert nur den Rollwiderstand. Granularity speichert [Gleiten und Rollen je Kontakt](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/sim.cu#L623-L655). Knorke speichert bereits Kontaktimpulse. Ob das Ergebnis hält, lässt sich an beiden Verfahren gleich prüfen.

Frühere Probe mit `World<D3>`, Release, Standardwerten und −9,81 m/s². Alle drei Ticks fällt eine von 200 Kugeln aus 2 m Höhe mit 3,3 m/s abwärts. Radius 8 cm, Dichte 1, Reibung 0,6, Rückprall 0. Start in x und y jeweils um höchstens 4,5 cm gestreut. Pro Startfolge identische Positionen für alle Materialwerte. Der Boden misst 128 × 128 m und hat keinen Rollwiderstand. Nach 10 s endet der Zufluss. Gemessen nach 16 s, jeweils die Spanne über drei Startfolgen.

| Rollwiderstand der Kugeln | Mittelpunkte im 1-m-Kreis | Höchste Oberkante | Radius, der 90 % umfasst |
|---|---:|---:|---:|
| 0 | 0 | 0,16 m | 17,73–18,59 m |
| 0,1 | 171–181 | 0,51–0,59 m | 0,99–1,22 m |
| 1,0 | 187–190 | 0,92–1,05 m | 0,88–0,90 m |

Bei 0,1 und 1,0 war der 90-Prozent-Radius nach 13 und 16 Sekunden auf Millimeter gerundet gleich. Das galt auch in allen sechs Gegenläufen dieser beiden Einstellungen mit abgeschaltetem Schlafen. 1,0 ist ein Extremwert aus dem Video. Die Probe belegt den Effekt bei groben Kugeln. Sie sagt nichts über echten Sand im Millimeterbereich oder die Kosten von Millionen Kontakten.

Der neue Test vergleicht Höhe und Ausbreitung. [Böschungswinkel bei verschiedenen Korngrößen](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/rolling_test.cpp#L166-L221) bleiben gesondert zu prüfen.

## Weitere Vorbilder

[Granularity](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/sim.cu#L282-L321) prüft die relative Dehnung einer Verbindung vor der Korrektur. Bei Überschreitung der Materialgrenze fällt die Verbindung dauerhaft weg. Der [Bruchtest](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/fracture_test.cpp#L24-L56) prüft doppelte Meldungen und ermittelt aus den übrigen Verbindungen die zusammenhängenden Teile.

Das Trennen von [zusätzlich gezeichneten Körnern](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/split.h#L1-L5) und Physik lässt sich auf andere Materialien übertragen. Weitere Vorbilder sind der [Stempel](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=18s), [Haftung nach Kontakt](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/sim.cu#L574-L619), das [belastete Tuch](https://www.youtube.com/watch?v=AgJ2MdbUCdE&t=39s) und die [Fließgrenze](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/constitutive.h#L20-L42). Granularity nutzt [Nachbarlisten](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/src/sim.cu#L1-L24) über mehrere Teilschritte. Knorke baut das Zellraster in jedem Teilschritt neu auf.

## Lizenz und Nachweis

[Granularitys Lizenz](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/LICENSING.md) umfasst Solver, Shader, Skripte und Tests mit GPL-3.0-only. Die Ausnahme gilt für bestimmte Laufzeitbibliotheken. Die genannten Beispiel-Assets wie [wall.json](https://github.com/msa206/Granularity/blob/cbdf62260417525539e553c23d2a40378c68aca9/examples/wall.json) sind CC0. Knorkes Umsetzung entstand eigenständig in Rust und WebGL. Es wurde kein Granularity-Code oder Asset übernommen.
