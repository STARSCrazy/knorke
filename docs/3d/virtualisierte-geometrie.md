# Virtualisierte Geometrie (knorke-1)

Manuel hat am 18.12.2026 Ziel C festgelegt. Hoch aufgelöste statische Modelle sollen ohne handgebaute Detailstufen in den 3D-Renderer passen, auch wenn ihre volle Geometrie das vorgegebene GPU-Budget übersteigt. Maßstab ist [Epics Nanite](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-virtualized-geometry-in-unreal-engine). Gleichstand mit Unreal erfordert einen gesonderten Vergleich bei gleicher Szene, Hardware, Auflösung und Bildqualität.

## Ausgangslage und Reihenfolge

1. Grundlagen prüfen. Die gemeinsame Kamera hat Sichtgrenzen einschließlich Linsenversatz. Meshes enthalten Dreiecke mit UVs und Flächennormalen. Änderungen melden sich per Revision. Der bisherige Renderer lädt alles zusammen hoch. Compute, indirektes Zeichnen und Teilkopien fehlen. Die bisherigen Szenen- und Renderer-Tests sowie der GPU-Bildvergleich dienen als Ausgangspunkt.
2. Beim Aufbereiten eine räumliche Hierarchie bauen, gemeinsame Grenzen erhalten, Geometrie seitenweise komprimieren. Das Verzeichnis muss unabhängig von den Detaildaten lesbar sein.
3. Detailseiten unter einem festen Budget nachladen. Eine grobe Darstellung bleibt verfügbar, bis beide Kinder bereit sind. Der Host steuert das Lesen. Keine Dateizugriffe beim Aufzeichnen der GPU-Befehle.
4. Die GPU entscheidet anhand der Kamera, Sichtgrenzen und Fehlerschätzung in Pixeln über die sichtbaren Gruppen. Indirekt in den bestehenden Material- und Lichtpass zeichnen. Der CPU-Pfad und andere Szenen bleiben nutzbar.
5. Als erster Verbraucher dient eine frei bewegliche 3D-Kamera an einer Reliefwand für die Shooter-Demo (3D-5). Gleiche Kamerafahrt und Einstellungen für den bisherigen und den neuen Weg verwenden.

## Abnahme

- Nahaufnahme, Entfernung, seitlicher Blick, Nahgrenze, Linsenversatz, unsichtbare Wand, Rückkehr und knappes Budget prüfen. Keine Löcher bei gemischten Stufen oder fehlenden Seiten. Umriss, Textur, Beleuchtung und Änderung beim Stufenwechsel gegen die vollständige Geometrie prüfen.
- Fehlerhafte Eingaben melden. Austausch eines Meshes, wiederverwendete Handles, mehrere Zeichenbefehle und abgeschaltete Funktion prüfen. Die GPU bekommt keine ungültigen Bereiche.
- GPU-Puffer, Übertragungsmenge, Dreiecke, Median und 95. Perzentil der Bildzeiten im Release-Build erfassen. Warme Bilder ohne erneutes Laden und ohne Rust-Heap-Allokation. Kaltes Nachladen separat prüfen. Fernansichten sollen messbar profitieren.
- Vulkan und D3D12 prüfen, bestehende Bildtests und Abhängigkeitsregeln erhalten. Ergebnisse und offene Grenzen in [stand.md](../stand.md) dokumentieren.

## Ausbau nach Ziel C

Grobe Aufwandsschätzungen in Entwicklungstagen, Stand 18.12.2026. Vor jedem Ausbau den Nutzen am Verbraucher prüfen. Für den späteren Vergleich schon bei C2 exportierbare Szenendaten und eine wiederholbare Kamerafahrt vorsehen.

| Schritt | Nutzen und Aufwand | Prüfung und Risiko |
|---|---|---|
| C1 · Seitenpuffer, umgesetzt | Schätzung 1–3 Tage. Seltene große Gruppen erhalten bei Bedarf eigene Plätze. | [Messung an der Reliefwand](../stand.md#c1-seitenpuffer). Bei gleichem Budget und Pixelfehler passen 936 statt 127 Seiten in den Puffer. Mehr sichtbare Details erhöhen die Arbeit pro Bild. |
| C2 · Mehrere Modelle, [umgesetzt](../stand.md#c2-innenhof) | 5–10 Tage. Ein begehbarer Innenhof mit Durchgängen, wiederholten Bauteilen und konkurrierenden Detailanforderungen prüft Kosten einer ganzen Szene. | Eine gemeinsame Speichergrenze auch bei Drehung und Teleport einhalten. Pro Modell eine lückenlose Ansicht sichern. Ausbleibende Verfeinerung, verdrängte und erneut geladene Seiten ausweisen. |
| C3 · Verdeckung, [GPU-Tiefenpyramide](../stand.md#c3-gpu-tiefenpyramide) | 7–15 Tage. Mit einer Tiefenpyramide verdeckte Gruppen überspringen, wenn die Messung im Hof genügend verdeckte Arbeit zeigt. | Geschlossene und geöffnete Tür, schneller Schwenk, sprunghafte Kamera. Keine fehlenden Flächen gegenüber abgeschalteter Verdeckung. Im freien Blick die Zusatzkosten messen. |
| C4 · Licht und Bewegung, [Schatten und Übergänge](#schatten-und-detailwechsel) | 8–15 Tage. Schatten aus Sicht der Lichtquelle auswählen und störende Wechsel der Oberflächendetails verringern. | Bewegte Sonne und Punktlicht, Werfer außerhalb des Bilds, schräges Streiflicht. Abweichung zur Vollgeometrie über die Bildfolge messen. Zusätzliche Seiten für Licht dürfen die Kamerasicht nicht verdrängen. |
| C5 · [Knorke-Messlauf](#vergleichsdaten-für-unreal), Unreal offen | 3–8 Tage bei verfügbaren Werkzeugen und Szenendaten. Identische Spielszene in Knorke und Unreal prüfen. | Gleiche Hardware, Auflösung, Kamerafahrt und vergleichbare Material- und Lichteinstellungen. Kaltstart, warme Bildzeit, P95, Speicher und Unterschiede der Bildfolgen getrennt berichten. Ohne passenden Vergleich bleibt Gleichwertigkeit offen. |

Die Reihenfolge beginnt mit der nachgewiesenen Platzverschwendung. Verdeckung kann in großen Innenräumen mehr Arbeit einsparen, benötigt aber zuerst eine geeignete Szene. Schatten erhöhen den Bedarf an Detailseiten und folgen deshalb erst auf ein gemeinsames Budget.

### Maßstab für die Spielszene

Die [Nanite-Übersicht von Epic zu Unreal Engine 5.9](https://dev.epicgames.com/documentation/unreal-engine/nanite-virtualized-geometry-in-unreal-engine) beschreibt unter anderem Instanzen, eine eigene Zeichenphase, Diagnoseansichten, verschiedene Materialien und lückenlose Übergänge innerhalb eines Modells. Knorke zeichnet bisher indirekt im vorhandenen Materialpass. Ob dieser Weg bei vielen Objekten ausreicht, muss C2 zeigen.

- **C2** baut den Hof aus unterschiedlichen Modellen und wiederholten Bauteilen auf. Dasselbe Bauteil einmal nah und einmal fern platzieren. Die beiden Instanzen sollen unterschiedliche Detailstufen wählen und gemeinsame Geometrieseiten nur einmal laden. Bei 1, 100 und 1.000 Instanzen CPU-Zeit, GPU-Zeit, Zeichenbefehle, Speicher und Nachladen erfassen. Eine Ansicht nach Detailstufe und Seitenbelegung soll die Auswahl nachvollziehbar machen.
- **C3 und C4** prüfen auch überlappende Flächen, ein Gitter mit ausgeschnittenen Öffnungen und angrenzende Bauteile im Streiflicht. Hinter den Öffnungen sichtbare Geometrie darf nie verschwinden. Dafür die Unterstützung maskierter Materialien oder einen ausdrücklich getesteten Ersatzweg nachweisen.
- **C5** vergleicht dieselben Kamerapositionen bei 720p, 1080p und 2160p. Instanzenzahl, Dreiecke pro Modell und Materialaufwand einzeln variieren. Einen Vorteil nur für die tatsächlich vermessenen Szenen und Geräte ausweisen. Landschaft, animierte Vegetation und verformte Modelle erfordern eigene Tests außerhalb dieser ersten Abnahme für statische Szenen.

## Innenhof starten

Im Projektverzeichnis in PowerShell mit aktuellen Shaderpaketen starten. Die Kamera bewegt sich mit WASD und dreht sich mit den Pfeiltasten. E öffnet und schließt die Testtür vor der Startposition. Escape schließt das Fenster. Sie bleibt auf Augenhöhe und hat keine Kollision.

```powershell
$env:KNORKE_SHADER_DIR = "$PWD/target/shaders"
$env:KNORKE_COURTYARD = 'walk'
cargo bench -p knorke-contract-tests --all-features --bench geometry
```

Für die Messfahrt `$env:KNORKE_COURTYARD = 'bench'` setzen und denselben Befehl ausführen. Optional unter Windows mit PowerShell 7 über `$env:KNORKE_GPU_COUNTERS = '1'` die Prozesszähler des 3D-Motors erfassen. Für die einzelne Reliefwand `$env:KNORKE_COURTYARD = $null` setzen.

Unter `target/geometry/courtyard` liegen Modelle im Knorke-Format, Platzierungen und Kamerastationen als CSV sowie Bilder für beide Grafiktreiber. `quality-*` zeigt links alle angeforderten Originaldreiecke und rechts das Ergebnis mit Budget. `levels-*` markiert rechts die Mittelpunkte der ausgewählten Gruppen. Die obere Farbe steht für die Baumtiefe von grob bis fein (Blau, Grün, Gelb, Rot, Rosa). Der schmale Streifen darunter kennzeichnet die Adresse im Seitenpuffer. Gleiche Adressen teilen Daten. Auch verdeckte Gruppen können markiert sein. Die Farben gelten innerhalb derselben Aufnahme.

## Verdeckung prüfen

Mit `$env:KNORKE_COURTYARD = 'depth'` und dem obigen Benchmark-Befehl elf Ansichten mit und ohne Verdeckung vergleichen. Nach Änderungen am Shaderpaket zuerst `cargo xtask shaders` ausführen. Bilder liegen neben den C2-Aufnahmen. Links ist die Prüfung aus, rechts an.

### GPU-Tiefenpyramide

Im Host `renderer.prepare_depth_occluded(&frame, target)` statt `prepare` verwenden. Große Hindernisse vor den zu prüfenden virtuellen Modellen in die Zeichenliste eintragen. Der Renderer behält die Reihenfolge bei und unterbricht den Farbpass vor dem ersten virtuellen Modell, wenn davor bereits gewöhnliche Meshes oder Gitter liegen. Steht ein virtuelles Modell zuerst, zeichnet er es mit der normalen Detailauswahl und unterbricht vor dem nächsten eigenständigen virtuellen Handle. Bei nur einem virtuellen Handle ohne Vordergrund entfällt die Prüfung. Kopien innerhalb eines Handles verdecken einander auf diesem Weg nicht.

Zwei Compute-Durchläufe lesen die aktuelle Tiefe und verdichten sie auf 32 × 16, 16 × 8, 8 × 4 und 4 × 2 Felder. Sie prüfen alle Pixel einschließlich der Ränder bei ungeraden Auflösungen. Unbedeckte Pixel und Werte an der Nahgrenze halten das Feld offen. Die Auswahl der nachfolgenden Gruppen liest diese Pyramide direkt auf der GPU. Der Farbpass setzt mit derselben Farbe und Tiefe fort. Kein erneutes Zeichnen der Hindernisse, kein Rücklesen und keine Abhängigkeit vom vorigen Bild.

Die begehbare Szene nutzt diesen Weg für die mit E schaltbare Relief-Tür. Sie ist ein eigenes virtuelles Modell mit eigenem Seitenbudget von bis zu 2 MiB zusätzlich zum Hof. Im begrenzten Fenstertest mit `KNORKE_WALK_FRAMES` schaltet die Tür nach einem und zwei Dritteln automatisch um. [Messwerte und Grenzen](../stand.md#c3-gpu-tiefenpyramide).

### Einfache Flächenprüfung

Für den bisherigen Vergleich `$env:KNORKE_COURTYARD = 'occlusion'` setzen. Hier zeichnet der Benchmark wie bisher zuerst den Hof. Im Host pro Bild `renderer.prepare_occluded(&frame, target)` aufrufen. Das normale `prepare` schaltet die Prüfung wieder aus. Die CPU erzeugt aus der aktuellen Zeichenliste ein Tiefenraster mit 32 × 16 Feldern und drei gröberen Stufen. Als Sichtschutz dienen ausschließlich zweiseitige, opake, gewöhnliche Meshes mit höchstens 128 Dreiecken, ohne eigene Texturdetailstufen. Zwei aufeinanderfolgende Dreiecke ABC und ACD oder ACB und ADC müssen ein in der Projektion konvexes Viereck bilden. Jede Zelle muss einschließlich zwei Pixeln Rand durch ein einzelnes Viereck gedeckt sein. Die gröberen Stufen speichern jeweils die entfernteste Tiefe ihrer vier Kinder. Lücken bleiben offen.

Die GPU projiziert die acht Ecken jeder infrage kommenden Gruppe. Sie verwirft die Gruppe nur, wenn alle überlappten Zellen vor deren nächstem Punkt liegen. An der Nahgrenze bleibt sie sichtbar. Der Test verändert weder Schatten noch die Nachladepriorität. Virtuelle Modelle können verdeckt werden, liefern selbst aber noch keine Tiefenwerte. Bei freier Sicht ohne belegte Zellen läuft der bisherige Shader.

## Schatten und Detailwechsel

In PowerShell mit `$env:KNORKE_COURTYARD = 'light'` und dem obigen Benchmark-Befehl die bewegte Sonne, das bewegte Punktlicht und die Kamerabewegung über eine Detailgrenze prüfen. Die Bilder `shadow-sun-*` und `shadow-point-*` zeigen links die grobe Grundform und rechts die Auswahl aus Sicht der Lichtquelle. Die Messwerte vergleichen beide Seiten getrennt mit der vollständigen Geometrie.

Im begehbaren Hof sind die stabilisierte Kameraauswahl und die feineren Sonnenschatten für den Hof und die Relief-Tür aktiv. Im eigenen Host die Optionen einmal nach dem Einfügen je Handle setzen.

```rust
renderer.set_geometry_detail(handle, GeometryDetail {
    shadow_texels: Some(0.75),
    stable: true,
})?;
renderer.set_geometry_fade(handle, true)?;
```

Vor dem Vorbereiten des Bilds `renderer.prefetch_geometry_lit(handle, &frame)` anstelle von `prefetch_geometry` aufrufen. Der synchrone Lader arbeitet zuerst die Kameraanfragen ab. Falls noch eine Verfeinerung der Kamera aussteht, erhalten die Lichter keine zusätzlichen Seiten. Bei freiem Platz können sie auch Details außerhalb des Kamerabilds anfordern. Das bisherige Limit für Bytes und geladene Seiten gilt gemeinsam. Ohne den neuen Aufruf verwenden Lichtquellen nur bereits geladene Seiten. Der ausgeliehene Hintergrundlader sagt weiterhin nur die Kamerasicht voraus.

Die CPU wählt für die Schattenkarte die verfügbaren Gruppen anhand der geschätzten Abweichung in Schattentexeln aus. Die Sonne verwendet die Breite ihrer Karte in Weltkoordinaten, das Punktlicht einen gemeinsamen Abstand für alle sechs Würfelseiten. Die GPU zeichnet direkt aus dem Seitenpuffer. `Some(0.)` wählt die feinste verfügbare Stufe, `None` behält die grobe Schattenform. Änderungen an der Seitenauswahl und am Grenzwert entwerten die gespeicherten Schattenkarten. Transparente Zeichenbefehle behalten die Grundform.

Mit `stable` bleibt eine verfeinerte Gruppe beim Zurückweichen bis zu 80 % des ursprünglichen Grenzwerts erhalten. So löst leichtes Pendeln um die Schwelle seltener Wechsel aus. Ohne Überblendung bleibt der Wechsel diskret. Beim Neuaufbau des Baums nach dem Nachladen wird die Entscheidung neu getroffen. Alle Optionen sind standardmäßig aus.

Mit `set_geometry_fade` teilt die CPU pro Gruppe 16 Positionen eines 4×4-Bayer-Musters zwischen den Detailstufen auf. Die Kinder erhalten nur die Positionen, die der Elternknoten abgibt. Fehlt ein Kind, behält der Elternknoten seinen ganzen Anteil. Ohne Stabilisierung erfolgt der Übergang bei 80 bis 100 % des Fehlergrenzwerts. Mit Stabilisierung beginnt die Verfeinerung bei 86 % und der Rückweg bei 94 %. Die GPU prüft weiter den Sichtbereich und gegebenenfalls die Verdeckung. Schattenkarten bleiben bei ihrer eigenen Auswahl. Im Hof ist die Überblendung aktiv.

Der Übergang kostet zusätzliche Zeichenbefehle und kann ein sichtbares Raster erzeugen. Silhouetten und Ausschnitte können sich zwischen den Stufen unterscheiden. Kamerasprünge oder verdrängte Seiten können die Zwischenstufen überspringen. `KNORKE_COURTYARD=motion` prüft die bewegte Wand gegen die Vollgeometrie bei drei Budgets. [Ergebnisse](../stand.md#c4-detailübergänge)

## Vergleichsdaten für Unreal

```powershell
$env:KNORKE_REQUIRE_GPU = '1'
$env:KNORKE_COURTYARD = 'compare'
cargo bench --offline -p knorke-contract-tests --all-features --bench geometry
```

Der Lauf erzeugt unter `target/geometry/courtyard` die folgenden Eingaben und Ergebnisse. Die Dateien lassen sich nach einem neuen Build wiederherstellen.

- `grid64-0.obj` bis `grid64-3.obj` enthalten zwei Wände, Säule und Bodenplatte als lokale Dreieckslisten in Metern. `grid32-*.obj` viertelt die Dreieckszahl. Beim Import die lokalen Koordinaten einmal in Zentimeter umrechnen mit `(X,Y,Z) = 100 · (−z,x,y)`. Flächennormalen erhalten, Vorzeichen der Achsen und Vorderseiten am Referenzbild prüfen. Die OBJ-Texturkoordinate ist `(u,1−v)`.
- `instances-cm.csv` enthält bereits umgerechnete Translationen. Für die drei Szenen jeweils die ersten 1, 100 oder 1.000 Zeilen verwenden. Bei einer Instanz liegt das Modell in zwei Ansichten außerhalb des Bilds. Die beiden dort gemessenen Leerbilder separat beurteilen.
- `cameras-cm.csv` gibt fünf Positionen einschließlich Rückkehr mit horizontalem Sichtwinkel, Nahgrenze und Drehwinkeln vor. Je Position 30 Bilder ohne Bewegung rendern. Die Auflösungen sind 1280×720, 1920×1080 und 3840×2160 bei 100 % Skalierung. Dynamische Auflösung und zeitliche Filter abschalten.
- `atlas.png` ist die opake Farbtextur. Die Basis verwendet Textur-LOD, Hintergrund #99c3dc und das einfache Richtungslicht des Hofs mit Richtung (0,5 / −0,7 / −0,5) im Knorke-System und Stärke 0,65. Die Variante ohne Textur-LOD prüft einen Teil der Materialkosten. Es gibt keine Schatten, Tür, Überblendung oder zusätzliche Verdeckungsprüfung in dieser Basismessung.
- `frames-*.csv` enthält jedes Bild mit CPU-Zeit bis zum Abschicken, Gesamtzeit bis zum Ende der GPU-Arbeit und hochgeladenen Vertexbytes. `measure-*.csv` enthält die Zusammenfassung je Position, inklusive Einrichtungszeit je Variante, erstem Bild der jeweiligen Position, Median und P95 der Bilder 10 bis 29 (ab null), reserviertem Seitenpuffer und kumulierten Verdrängungen. Die Referenz wird erst nach der Zeitmessung je Variante gezeichnet. Die PNG-Paare `full` und `stream` zeigen die Basis bei 1.000 Instanzen.
- Für Unreal dieselben Eingaben mit Nanite und mit voller Geometrie auf derselben Karte messen. Zuerst Kamerabild, Material, Beleuchtung und Import gegen die Vollbilder prüfen. Abweichungen protokollieren. Prozessstart, Datei-I/O, reinen GPU-Zeitstempel und gesamten Grafikspeicher separat erheben. Der aktuelle Knorke-Lauf beginnt mit bereits aufbereiteten Daten im RAM und misst diese Größen noch nicht. [Messprotokoll](../stand.md#c5-innenhof)


## Einbindung

Für den Import reicht das Feature `virtual-geometry` von `knorke-render3d`. Für die Darstellung zusätzlich `gpu` aktivieren. Wenn SDL im Projekt statisch gebaut wird, enthält `sdl-build-static` bereits `gpu`. Die Shaderpakete mit `cargo xtask shaders` aktualisieren. Die aufbereitete Datei enthält Geometrie in Weltkoordinaten. Textur und Zeichenparameter bleiben wie bisher in der Szene.

1. Beim Import `geometry::cook(&mesh)` aufrufen und die zurückgegebenen Bytes als `.knvg` speichern. Die Quelldaten werden zur Laufzeit nicht gebraucht.
2. `geometry::Geometry::open(file)` liest das Verzeichnis und die Wurzel. Die Quelle muss `Read + Seek + Send` unterstützen. `page_bytes()` gibt den GPU-Platzbedarf der größten Seite an. Dieser Betrag reicht für die Wurzel, das Dreifache für die erste Verfeinerung. `GeometryBudget` legt Bytes, maximale Seiten pro Ladevorgang und geschätzten Pixelfehler fest. Null Pixel fordert die feinste verfügbare Stufe an.
3. `renderer.insert_geometry(&mut scene, asset, budget)` liefert ein gewöhnliches Mesh-Handle. Wie bisher `DrawItem::Mesh(handle, draw)` in die Zeichenliste einfügen. Pro Renderer dieselbe Szene verwenden. Änderungen mit `Mesh::set_vertices` lösen die Verbindung beim nächsten Zeichnen und verwenden das geänderte Mesh.
   Für den Hof stattdessen `renderer.insert_geometry_scene(&mut scene, assets, &instances, budget)` verwenden. Die Positionen der Modelle sind dann lokal. Jedes `GeometryInstance` enthält den nullbasierten Modellindex und eine Verschiebung in Weltkoordinaten. Alle Modelle brauchen mindestens eine Platzierung. Das gemeinsame Handle übernimmt Textur und Zeichenparameter. Das Budget muss alle Wurzeln aufnehmen. Die höchste Anforderung aller Kopien einer Seite bestimmt ihren Platz in der gemeinsamen Warteschlange. Die GPU wählt die Stufen pro Kopie. `geometry_candidates` liefert zu den indirekten Befehlen Mittelpunkt, Baumtiefe und ersten Vertex.
4. Für den einfachen synchronen Betrieb vor `prepare` die Methode `renderer.prefetch_geometry(handle, &view)` aufrufen. Ohne Aufruf bleibt die aktuelle Geometrie verwendbar. Die GPU trifft ihre Wahl in jedem Bild neu.
5. Für Hintergrundbetrieb nach dem ersten `record` den Lader mit `take_geometry_loader` ausleihen. Der Host ruft auf seinem Arbeitsthread `loader.prefetch(&view)` auf. Vor einem späteren `prepare` den fertigen Lader mit `return_geometry_loader` zurückgeben, auch bei Lesefehlern. Der Renderer wartet nicht auf ihn. Ein verspäteter Lader kann kein anderes Modell überschreiben. Ein vollständiges Beispiel steht im [Messprogramm](../../tests/contracts/benches/geometry.rs).

## Funktionsweise und Grenzen

Die Aufbereitung halbiert die Dreiecke räumlich bis auf höchstens 512 je Blatt. Beim Vereinfachen zweier Kinder bleiben offene Ränder gesperrt. UVs fließen in die Vereinfachung ein. Das Binärformat `KNVG0001` verwendet Little Endian, eine Prüfsumme über das Verzeichnis und je eine über jede komprimierte Seite. Die Prüfsummen erkennen Beschädigungen. Das Format ist für eigene aufbereitete Inhalte vorgesehen.

Die CPU priorisiert die Leseanforderungen nach projiziertem Fehler und Sichtbereich. Sie fordert ab 80 Prozent des Grenzwerts an und bevorzugt bei ähnlichen Werten bereits geladene Geschwister um 15 Prozent. Die GPU entscheidet mit der tatsächlichen Kamera und dem eingestellten Grenzwert. Sie zeichnet jeweils die gröbste ausreichende Stufe. Die Reihenfolge der indirekten Befehle ist fest. Eine unvollständige Verfeinerung bleibt beim Elternknoten. Der Host kann über `residency` die Belegung prüfen und mit `geometry_commands` die Befehle gezielt auslesen.

Die erste Ausführung gilt für opake statische Meshes. Zusätzlich zur Sichtkegelprüfung gibt es zwei optionale Verdeckungsprüfungen. Die Detailstufen wechseln standardmäßig diskret. Der Pixelfehler ist eine Schätzung, keine garantierte Grenze für Helligkeits- und Texturunterschiede. Bei engem Budget oder einem Kamerasprung können Details sichtbar nachladen. Die grobe Darstellung bleibt für transparente Zeichenbefehle, CPU-Picking und standardmäßig für Schatten maßgeblich. Verformte Meshes und Metal sind nicht erprobt. Unvereinfachbare Seiten mit mehr als 65.536 Dreiecken weist der Import mit einer Diagnose zurück.

## Seitenpuffer pro Modell

Beim Einfügen reserviert der Renderer die genaue Größe der Wurzel und sortiert die übrigen Seiten nach absteigender Größe. Er prüft, wie viele der größten Seiten eigene Plätze brauchen, damit möglichst viele frei austauschbare Plätze übrig bleiben. Diese bilden einen Ring. Passt das ganze Modell, erhält jede Seite genau ihren Platz. Das Dateiformat bleibt gleich. Der Lader muss bei Kamerawechseln keine Geometrie verschieben. Ein reservierter Platz wird erst beim Laden belegt.

`residency(handle)` zeigt die reservierten Vertexbytes unter `bytes`, die verfügbaren Plätze unter `capacity` und die geladenen Seiten unter `pages`. Wie viele Knoten die GPU tatsächlich prüft, steht unter `candidates`. Bei fehlenden Geschwisterseiten kann dieser Wert kleiner sein als die Belegung. Das Bytebudget gilt pro Modell für den Vertexpuffer. Indizes, Metadaten, indirekte Befehle, Transferpuffer und die grobe Darstellung kommen hinzu.

## Reproduktion unter Windows

```powershell
cargo xtask shaders
$env:KNORKE_REQUIRE_GPU = '1'
cargo test -p knorke-render3d --features virtual-geometry
cargo test --release -p knorke-contract-tests --all-features --test virtual_geometry
cargo bench -p knorke-contract-tests --all-features --bench geometry
```

`KNORKE_WALL` legt die Anzahl der Vierecke je Achse fest, standardmäßig 1024. Ohne Vorgabe beträgt die Speichergrenze das 127-Fache der größten Seite. Für den kleineren Vergleich vor dem erneuten Aufruf von `cargo bench` die Variable `$env:KNORKE_GEOMETRY_MIB = '22'` setzen. Unter `target/geometry` liegen die aufbereitete Datei und je Backend die Bilder mit der vollständigen Geometrie links und der virtualisierten Variante rechts. Das Messprogramm benötigt die vollständige Geometrie zusätzlich für den Vergleich. Die letzte Fernaufnahme überschreibt die erste.
