# Texturen auf der Grafikkarte

Paket `textures`: Fotos als echte Texturen der Grafikkarte. Aufbau wie [surface.md](surface.md). Alles gibt es nur auf der GPU, und ohne Angabe ändert sich kein Bildpunkt.

## Scharf bei flachem Blick

Stand 2026-12-28.

- **Angabe:** Zwei Dinge gehören zusammen.
  - An der Textur: `Texture::as_photo(Photo::Color | Normal | Data)` statt `smoothed()`. `Color` sind Farben, `Normal` ist eine Normal-Map ohne Höhe, `Data` sind Zahlen in allen vier Kanälen, also auch eine Normal-Map mit Höhe im Alpha.
  - Am Bild: `Options3d::photos: Some(Photos { anisotropy, upload })`. `anisotropy` sagt, wie viel länger als breit der Boden unter einem Pixel sein darf, bevor er verschwimmt (1 bis 16, Vorgabe 8). `upload` sind die Bytes, die ein Bild höchstens hochlädt.
- **Aus:** Ohne die Option sind Fotos gewöhnliche weiche Texturen im Texel-Pool. Ohne Fotos tut die Option nichts. Beides ist bitgleich zu vorher und kostet nichts.
- **Größen:** quadratisch mit 512, 1024, 2048 oder 4096 Texeln. Von größeren liegt die Stufe mit 4096 auf der Karte. Alles andere bleibt im Pool.
- **Verfahren** (`renderer/photos.rs`, `scene3d_photo.hlsli`): Je Art und Größe gibt es ein `Texture2DArray` mit allen Stufen bis 4 x 4, zusammen zwölf. Zwei Abtaster dazu, einer wiederholt, einer hält am Rand an. Die Farben liegen in einem sRGB-Format, das die Karte beim Lesen vor dem Mischen umrechnet, die Zahlen nicht. In welcher Schicht ein Foto liegt, steht in den freien Bits der Höhe in seiner Zeile der Texturtabelle.
- **Bindungen:** Die Flächenprogramme hatten noch keinen Abtaster. SDL erlaubt 16 je Stufe, jetzt sind 12 belegt. Deshalb gibt es sie ein drittes Mal (`…_photo.frag`), neben der einfachen und der reichen Fassung. Nur Szenen mit Fotos nehmen sie, und sie können alles, was die reiche kann.
- **Der Pool behält den Rest:** die Stufen ab 256 Texeln. Ihn zeigt eine Fläche, bis ihr Foto da ist, und ihn lesen alle anderen: Schatten, durchsichtige Flächen, Hintergründe, Teilchen, Lampenmasken.
- **Reihenfolge:** Mit Fotos kommen die deckenden Flächen nach Programmen sortiert. SDL 3.4 schreibt auf D3D12 bei jedem Programmwechsel alle Abtaster neu und hat je Befehlspuffer Platz für 2048. Liegen die eines Aufrufs über dem Ende, schreibt es darüber hinaus.
- **Neu in `knorke-gpu`:** `TextureDesc::array(layers, levels)`, `Sampler::trilinear`, `CopyPass::upload_to_level_region`, `TextureDesc::is_supported`.
- **Test** (`gpu_scene3d_textures.rs`, Vulkan und D3D12):
  - `ground_at_a_flat_angle_stays_sharp`: ein Pflaster mit feinen Fugen, verglichen mit dem Mittel aus 256 Strahlen je Pixel. Von dem, was sich entlang einer Bildzeile ändert, bleiben 71 % statt 16 % (D3D12: 70 %). Der mittlere Fehler sinkt von 25,7 auf 16,8 Stufen. Mit `anisotropy: 1` ist es wie ohne Fotos.
  - `layers_and_levels_keep_their_colours`: vier einfarbige Fotos in Größen von 512 bis 2048, zwei davon in Nachbarschichten. Von nah bis ganz fern ist jeder Pixel auf eine Stufe genau seine Farbe, bis zum Rand.
  - `a_normal_map_stands_for_the_same_relief`: Als `Normal` und als `Data` sieht das Relief aus wie aus dem Pool, auch mit Tiefe.
  - `a_map_of_the_shine_is_as_sharp_as_the_colour`: Eine Karte für Rauheit und Metall (`set_surface_map`) mit Linien von einem Texel sieht als `Data` aus wie aus dem vollen Pool.
  - `photos_come_in_steps_and_then_cost_nothing`: Das Bild wird von Frame zu Frame nur besser. Danach legt kein Frame mehr Speicher an. Ein ersetztes Foto lädt allein neu.
- **Grenzen:**
  - Durchsichtige und brechende Flächen, Haare und alles aus dem Pool sehen höchstens die Stufe mit 256 Texeln.
  - Eine Karte mit Höhe für `set_depth` muss `Data` sein. `Normal` hat keine Höhe, dann gilt die aus dem Pool.
  - Liegen zwei deckende Flächen genau aufeinander, kann mit Fotos die andere gewinnen als ohne.
  - Eine Textur, in die `draw_into_texture` malt, liegt ab dann ganz im Pool.
  - Je Art und Größe passen 1024 Fotos. Weitere bleiben bei 256 Texeln.

## Ein Viertel des Speichers

Stand 2026-12-28.

- **Angabe:** `Photos { compressed: true, .. }`, das ist die Vorgabe. `false` hält die Texel genau.
- **Verfahren** (`knorke-scene3d/src/block.rs`): `as_photo` verdichtet jede Stufe auf der CPU, 4 x 4 Texel in 16 Byte. Der Verdichter ist selbst geschrieben und braucht keine neue Abhängigkeit. Kennt die Grafikkarte die Formate nicht, liegen die Texel dort unverdichtet.
  - Farben werden BC7, davon nur Art 6: eine Linie durch alle vier Kanäle mit 16 Schritten.
  - Normal-Maps werden BC5: Rot und Grün je für sich mit 8 Schritten, Blau rechnet der Shader aus.
  - Zahlen (`Data`) sind zweimal BC5 in zwei Schichten, Rot mit Grün und Blau mit Alpha. In BC7 kam eine Normal-Map mit Höhe nur auf 30 dB, weil sich Neigung und Höhe nicht auf einer Linie ändern.
- **Speicher:** Gegenüber vier Byte je Texel brauchen Farben und Normal-Maps ein Viertel, Zahlen die Hälfte. Ein Farbfoto mit 1024 Texeln belegt 1,33 MiB statt 5,33. Dazu kommen je Foto 0,33 MiB im Pool für die Stufen bis 256.
- **Güte:** An den 96 Texturen des Sun Temple gemessen (2026-12-28) sind es bei den Farben im Mittel 46,2 dB (schlechteste 32,7), bei den Normal-Maps 47,0 dB (schlechteste 36,7).
- **Dauer:** 1024 x 1024 Farbtexel brauchten auf einem Kern 0,43 s, Normalen 0,22 s (Release, Rechner nebenher belegt). Wer viele lädt, verteilt `as_photo` auf mehrere Threads.
- **Test:** `photos_lose_little` und `blocks_hold_what_they_were_given` lesen die Blöcke mit einem eigenen Leser zurück: Stein 51 dB, Normalen 47 dB, Normalen mit Höhe 40 dB. Ein beleuchtetes Relief liegt mit Blöcken 1,1 Stufen neben dem aus dem Pool, ohne 0,6. `blocks_look_like_texels_and_take_a_quarter` vergleicht auf Vulkan und D3D12 dasselbe Bild mit und ohne Verdichtung: 0,65 Stufen daneben, 1 398 544 statt 5 592 832 Byte.
- **Grenzen:**
  - Bunte Kanten in einem Block verlieren am meisten, weil Art 6 nur eine Linie kennt.
  - Fertige Blöcke aus einer Datei (DDS, KTX) nimmt `as_photo` nicht an.
  - Wer `Texture::texels` danach ändert, muss `as_photo` noch einmal rufen.

## Nur so fein wie nötig

Stand 2026-12-28.

- **Angabe:** `Photos { budget: 512 << 20, upload: 16 << 20, .. }`. `budget` ist der Platz auf der Grafikkarte in Byte, `upload` das Meiste, was ein Frame dorthin bringt.
- **Verfahren** (`renderer/photos.rs`, `renderer/need.rs`):
  - Passen alle Fotos in voller Größe ins Budget, liegen sie so da und nichts wird gerechnet.
  - Sonst bekommt jedes Foto Platz bei 512 Texeln, und die feineren Größen teilen sich den Rest. Die Arrays entstehen mit der Szene und bleiben.
  - Wie fein ein Foto sein muss, rechnet die CPU in jedem Frame: Texel je Meter auf dem Netz, Abstand und Brennweite, für je 128 Dreiecke eines Netzes einzeln. Was außerhalb des Bilds liegt, zählt ein Viertel. Relief-, Leucht-, Glanz- und Schichtkarten zählen mit ihrer Fläche. Von der Grafikkarte wird nichts zurückgelesen.
  - Jedes Foto zeigt erst seine Stufe mit 256 Texeln, dann die mit 512, dann die nötige. Ist nichts frei, gibt das Foto seinen Platz her, das ihn am wenigsten braucht. Es muss deutlich weniger brauchen (Faktor 1,25), sonst würden zwei sich abwechseln.
- **Zahlen:** `Stats3d::photos_waiting` zählt Fotos, die gröber sind als nötig, `photo_bytes` die Bytes dieses Frames.
- **Test:** `a_budget_holds_what_the_picture_needs` geht auf Vulkan und D3D12 an sechs Wänden mit je einem Foto von 1024 Texeln entlang. Das Budget lässt eine davon in voller Größe zu. Nach 8 Frames mit höchstens 256 KiB ist die Wand vor dem Auge gleich der ohne Grenze (0,00 Stufen, im ersten Frame 24,4). Belegt sind 3,5 von 8,4 MB, und unterwegs legt kein Frame Speicher an. Unit-Tests prüfen die Verteilung des Budgets, die Verdrängung und den Bedarf.
- **Grenzen:**
  - Verdeckte Flächen zählen wie sichtbare.
  - Was nur Raster oder Sprites zeigen, sagt keinen Bedarf an. Es will seine volle Größe, aber mit dem niedrigsten Rang.
  - Die Größen sind Zweierstufen ab 512. Ein Foto von 4096 Texeln braucht als Schritt nach 2048 dessen Platz zusätzlich.
  - Die Texel selbst bleiben im Hauptspeicher. Nachladen von der Platte gibt es nicht.

## Gemessen am Sun Temple

RX 6700 XT, Vulkan, 1200 x 643, Release, 2026-12-28. 96 Texturen mit 1024 Texeln, vier Kameraplätze, 120 Frames je Art im Wechsel. Der Rechner war nebenher mit anderen Builds belegt, darum zählt nur das schnellste Zehntel. Die Zeit läuft bis `submit_and_wait` zurückkommt.

| | ohne Fotos | alle in voller Größe | Budget 64 MiB |
|---|---|---|---|
| Fotos auf der Grafikkarte | – | 128 MiB | 64 MiB |
| Pool-Puffer | 1024 MiB | 128 MiB | 128 MiB |
| Frame, Platz 1 | 10,9 ms | 11,5 ms | 12,8 ms |
| Frame, Platz 2 | 9,9 ms | 10,0 ms | 10,6 ms |
| Frame, Platz 3 | 20,3 ms | 20,2 ms | 21,5 ms |
| Frame, Platz 4 | 21,3 ms | 21,5 ms | 21,1 ms |
| `prepare` (CPU) | 0,06 ms | 0,07 ms | 0,19–0,23 ms |

- Der Pool-Puffer wächst in Zweierpotenzen. Darin liegt auch das Himmelsbild.
- Schneller wird das Bild durch Fotos hier nicht. Der Gewinn sind Speicher und Schärfe: Die Fugen der schräg gesehenen Wände bleiben Linien.
- Mit 64 MiB sind je nach Platz 12 bis 36 Fotos gröber als nötig. An Platz 1 und 2 liegt das Bild höchstens 0,4 Stufen neben dem mit allen.
- `as_photo` für alle 96 Texturen nacheinander gehört zu den 87 s, die der Aufbau der Szene auf dem belegten Rechner brauchte. Ein Spiel sollte das auf mehrere Threads verteilen.
