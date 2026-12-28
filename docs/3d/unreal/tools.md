# Werkzeuge des GPU-Renderers

Vorbild ist das, was die Unreal Engine 5.8 dafür mitbringt. Tests: `crates/knorke-integration/tests/gpu_scene3d_tools.rs`, je auf Vulkan und D3D12.

## Pipelines vorab bauen (Unreal: PSO Precaching)

- **Angabe:** `Renderer3d::warm(&options, format, viele)` baut bis zu `viele` Pipelines und meldet, ob alle da sind; `Renderer3d::pipelines()` zählt sie.
- **Verfahren:** Erst die Compute-Programme aus der Liste `KERNELS`, dann bereitet ein zweiter, leerer Renderer ein leeres Bild von 1 x 1 mit denselben Angaben vor und leiht dafür Shader und Pipelines des ersten. So gibt es keine Liste der Grafik-Pipelines, die veralten könnte. Was erst eine bestimmte Szene braucht (Flecken), liegt in der leeren Szene; neue Compute-Programme gehören in `KERNELS`.
- **Verbraucher:** `knorke-range` baut vor dem ersten Bild auch, was erst ein nahes Gesicht oder der Strand braucht.
- **Zwischenspeicher:** SDL 3.4 gibt keinen her. Unter Vulkan legt es Pipelines ohne `VkPipelineCache` an, unter D3D12 bleibt `CachedPSO` leer. Es bleibt der Zwischenspeicher des Treibers auf der Platte; der hält über Programmstarts, solange sich Shader und Treiber nicht ändern.
- **Test:** Nach `warm` in Schritten zu vier bauen Sonde und ein Bild mit allen Angaben keine einzige der 50 Pipelines mehr, das Bild gleicht dem eines neuen Renderers Bit für Bit, und mitten im Spiel gehen keine hochgeladenen Netze verloren.
- **Messung** (RX 6700 XT, 2026-12-28, Debug, 320 x 200, der Rechner baute nebenher anderes, die Werte schwanken also stark): Vulkan mit leerem Zwischenspeicher des Treibers: erstes Bild 31 s und 37 s, unter Last 104 s und 142 s; `warm` braucht ebenso lange (63 s und 122 s), das erste Bild danach noch 0,41 s und 0,54 s. Eine einzelne Pipeline kann dabei Sekunden dauern. Mit vollem Zwischenspeicher kostet das Bauen fast nichts: erstes Bild 33 ms ohne und 36 ms mit `warm` unter Vulkan, 71 ms und 105 ms unter D3D12, dort also kein Gewinn. D3D12 mit leerem Zwischenspeicher wurde nicht gemessen.
- **Grenzen:** `warm` baut im Aufruf, nicht auf einem anderen Thread. Ein Programm, das beim ersten Start nicht minutenlang stehen soll, ruft es mit `viele = 1` je Bild eines Ladebildschirms.

## Liste des GPU-Speichers (Unreal: Render Resource Viewer)

- **Angabe:** `Renderer3d::memory()` liefert jede Textur und jeden Puffer mit Name, Größe, Format und Bytes, das Größte zuerst; `staging` sind die Bytes des Puffers im Hauptspeicher, aus dem er gefüllt wird.
- **Verfahren:** Der Aufruf geht die Felder des Renderers und seiner Module ab, eine zweite Buchhaltung gibt es nicht. Wer einem Modul eine Karte gibt, trägt sie in dessen `memory` ein.
- **Test:** Die Zahl der Einträge ist genau das, um was der Zähler lebender GPU-Objekte beim Zeichnen wächst; Tiefe, HDR-Bild und Schattenkarte haben die erwarteten Bytes. Für virtuelle Geometrie prüft das `virtual_geometry.rs`; die Tiefenpyramide prüft kein Test.
- **Grenzen:** Bytes sind dicht gepackte Texel. Was der Treiber aufrundet, seine Pipelines, SDLs Kopien wechselnder Puffer (eine je Bild in Arbeit) und die Ziele des Spiels stehen nicht darin.

## Weitere Prüfansichten (Unreal: Buffer Visualization, Nanite-, Light-Complexity- und Quad-Overdraw-Ansicht)

- **Angabe:** `Options3d::inspect` kennt neu `Lamps` (wie viele Punktlichter einen Pixel erreichen), `Surfaces` (Rauheit grün, Metall blau, dunkelrot ohne `Surface`), `Geometry` (Detailstufe virtueller Geometrie von Blau, grob, bis Rot, fein) und `Overdraw` (wie oft durchscheinende Teile einen Pixel schattieren). Im Schießstand schaltet F1 durch, das Beispiel `yard_pictures` schreibt alle als Dateien.
- **Verfahren:** Farbe statt Licht im Oberflächen-Shader. Für `Geometry` wird jede Seite einzeln gezeichnet und bekommt ihre Tiefe im Baum mit. Wo zwei Stufen ineinander überblenden, zeigt die Ansicht nur eine, die mit dem mittleren der 16 Ränge; für `Overdraw` zeichnen alle durchscheinenden Teile additiv 1/4, 1/16 und 1/64 auf Schwarz.
- **Test:** `gpu_scene3d_inspect.rs` rechnet Lampen, Oberflächen und Lagen je Pixel auf der CPU nach, `virtual_geometry.rs` prüft die feinste und die gröbste Stufe und dass beim Überblenden keine Pixel der einen in der anderen liegen; das Bild danach ist Bit für Bit das alte.
- **Grenzen:** `Lamps` zählt Reichweite und Kegel, nicht den Schatten. `Overdraw` zeigt nur durchscheinende Teile und ohne das, was undurchsichtig davor liegt. `Geometry` braucht einen Zeichenaufruf je Seite und ist damit langsam.

## Standbilder in höchster Güte (Unreal: Movie Render Queue)

- **Angabe:** `Still { samples, aperture, focus, shutter }` liefert je Teilbild `view(k, &view)` und `time(k)`; `Stills` sammelt mit `begin`, `picture`, `add` und `mean`. Der Host zeichnet jedes Teilbild mit seinem `Renderer3d` in `picture()` und reicht es einzeln ein.
- **Verfahren:** Die Teilbilder verschieben die Projektion um Bruchteile eines Pixels (Halton-Folge), die Linse um Punkte einer Sonnenblumen-Spirale und die Zeit um goldene Schnitte des offenen Verschlusses. Sie werden in ein Ziel aus 32-Bit-Zahlen aufaddiert und am Ende durch ihre Anzahl geteilt. Damit entstehen echte Tiefenschärfe und Bewegungsunschärfe: Was hinter einer unscharfen Kante steht, kommt zum Vorschein.
- **Test:** Ein Teilbild allein ist Bit für Bit das Bild selbst, das Mittel von 16 gleicht dem auf der CPU gerechneten, und eine schräge Kante hat danach alle 15 Zwischenstufen.
- **Grenzen:** Ein Bild kostet so viele Bilder, wie es Teilbilder hat. Muster, die am Bildschirm haften (die Rasterung der Schatten durchscheinender Teile), bleiben stehen, Filmkorn mittelt sich weg. Belichtung und Spiegelungen lesen das Teilbild davor. Ecken liegen auf Sechzehntel-Pixeln, mehr als 256 Teilbilder glätten Kanten also nicht weiter.

## Nachgerechnetes Referenzbild (Unreal: Path Tracer)

- **Angabe:** `knorke_render::path` (Feature `path-trace` von `knorke-render`): `PathTracer::new(&scene, &list, zeit)`, dann `trace(&view, breite, &PathOptions { samples, bounces, around }, seed, &pool, &mut bild)` auf der CPU.
- **Verfahren:** Dreiecke aus Netzen und Rasterräumen in einem Baum aus Kästen (Surface Area Heuristic, 16 Fächer je Achse). Jeder Weg fragt an jeder Fläche Sonne und Lampen direkt ab, wird nach dem Material (Lambert, GGX über die sichtbaren Normalen) weitergeworfen und endet per Russischem Roulette. Die Einheiten sind die der Renderer. Jeder Pixel würfelt aus seinem eigenen `Seed`, 64 Pixel sind ein Arbeitsstück.
- **Material:** Was eine Fläche spiegelt, geht dem matten Licht verloren. Der GPU-Renderer zieht das nicht ab, seine nichtmetallischen Flächen mit `Surface` sind also etwas zu hell.
- **Test:** Weiße matte Szene in weißem Licht ist auf 0,001 genau unsichtbar, glänzende verlieren höchstens, was das Einfach-Streumodell verliert (bis 15 % bei rauem Metall). Matter Boden unter der Sonne trifft die geschlossene Formel, der Baum findet dasselbe wie die Suche über alle Dreiecke, 1 und 8 Threads liefern dieselben Bits. `gpu_scene3d_path.rs`: Das reine Lampenlicht eines Raums gleicht dem des GPU-Renderers bis auf 2,6 % der Pixel, die alle an Kanten von Flächen, Texeln und Schatten liegen (Abweichung über 3 von 255).
- **Ansehen:** `KNORKE_LOOK=1` legt `path_gpu.png` und `path_traced.png` nebeneinander. Die Bilder liegen nah beieinander. Dem GPU-Bild fehlen das farbige Licht der Wände auf den Kisten und das vom Metall geworfene Licht, und die Sonde zeigt im Metall einen Glanzfleck des Bodens, den es von dort aus nicht gibt.
- **Grenzen:** Ohne Sprites, Partikel, Hintergründe, Flecken, Haare, Nebel, Meer, Figuren mit Pose, die Zusätze von `Finish` und additive Teile. Schatten sind hart, weil Lampen keine Größe haben. Licht, das glattes Metall wirft, rauscht noch mit 256 Wegen je Pixel. Nur ein Prüfwerkzeug, kein Laufzeitpfad.

## Zeitmessung auf der GPU (Unreal: stat gpu)

Nicht gebaut: SDL_GPU 3.4 kennt weder Zeitstempel noch Abfragen, und einen Weg daran vorbei gibt es nicht ohne eigenen Zugriff auf Vulkan und D3D12.
