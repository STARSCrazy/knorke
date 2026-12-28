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
