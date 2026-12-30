# Reichere Oberflächen

Paket `surface` der Arbeitsliste aus [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Aufbau wie [3D-3 C16 bis C22](../3d-3-gpu-licht.md). Alles gibt es nur auf der GPU, und ohne Angabe ändert sich kein Bildpunkt.

## Normal-Maps überall

Stand 2026-12-28.

- **Angabe:** `Textures::set_relief` wie bisher. Es wirkt jetzt auf jedes Netz und jedes Raster, auch auf durchsichtige, und auf Pixel-Texturen. Vorher ging es nur mit weichen Texturen auf Netzen mit Normalen je Punkt.
- **Verfahren** (`scene3d_relief.hlsli`): Wie u und v in der Welt laufen, folgt aus der Änderung zum Nachbarpixel, also ohne Tangenten in den Daten. Die Karte wird gelesen wie ihre Textur: gemischt oder Texel für Texel, mit derselben Wahl der Verkleinerung.
- **Schatten** fallen auf die ebene Fläche, nicht auf das Relief, sonst beschattet sie sich selbst. Was der Fläche im Rücken liegt, beleuchtet auch ihr Relief nicht.
- **Test** (`a_normal_map_leans_every_surface`, Vulkan und D3D12): deckendes, rundes und durchsichtiges Netz und Raster, je weich und pixelig. Nach rechts oder oben geneigt wird die Wand heller, andersherum dunkler. Zwischen zwei Texeln ist die Kante hart. Hat eine andere Textur der Szene die Karte, ist das Bild bitgleich.
- **Grenzen:** Aufsteller, die sich zum Auge drehen, haben kein Relief. Pixel-Texturen flimmern in der Ferne, wenn Textur und Karte keine kleineren Stufen haben.

## Eigenes Leuchten

Stand 2026-12-28.

- **Angabe:** `Textures::set_glow(id, Some(Glow { map, strength }))`. Die Karte sagt, welche Farben leuchten, Schwarz gar nicht; ohne Karte leuchtet die Textur selbst. Bei Stärke 1 ist sie so hell wie voll beleuchtet. Was heller ist als Weiß, bringt `knorke-post` zum Überstrahlen.
- **Verfahren:** Das Leuchten kommt nach dem Licht dazu, mit oder ohne Beleuchtung, und verschwindet im Nebel wie alles andere. Es wirkt auf Netze, Raster und Aufsteller, auch auf durchsichtige, nicht auf additive.
- **`Finish::Glow` bleibt daneben bestehen:** Dessen Streifen werden zusammen mit dem Licht auf Weiß begrenzt. Ein gemeinsamer Weg hätte sein Bild geändert.
- **Test** (`a_texture_shines_by_itself`, Vulkan und D3D12): die erwarteten linearen Werte über 1 im Dunkeln, bei Licht, im halben Nebel und unbeleuchtet, je Flächenart, weich und pixelig. Leuchtet eine andere Textur der Szene, ist das Bild bitgleich.
- **Grenzen:** Es beleuchtet nichts in der Umgebung, dafür braucht es eine Lampe. Umgebungsverdeckung (`ambient_occlusion`) und Spuren (`Stain`) liegen danach über dem deckenden Bild und dunkeln es in Ecken mit ab.

## Tiefe in einer flachen Textur

Stand 2026-12-28.

- **Angabe:** `Textures::set_depth(id, 0.05)`: wie tief das Relief der Textur ist, in Breiten seiner Karte. Deren Alpha sagt, wie hoch eine Stelle liegt: 255 = Oberfläche, 0 = ganz unten. 0 = flach.
- **Verfahren** (`Sunk` in `scene3d_relief.hlsli`, Parallax Occlusion Mapping nach Tatarchuk 2006): Der Blick geht in 4 bis 40 Schritten schräg in die Karte hinein, je nachdem, über wie viele Texel er läuft. Vier Halbierungen finden die Stelle genau, bei weichen Karten mischt ein letzter Schritt. Farbe, Normale und Leuchten kommen dann von dort. Pixel-Karten bekommen senkrechte Seiten wie kleine Klötze.
- **Ruhig:** Ist das Relief nur noch einen Pixel tief, ist es weg (ab vier Pixeln ganz da). Unter etwa 12 Grad Blickwinkel wird es flacher, sonst liefe der Blick endlos hindurch.
- **Schatten:** Wirft die Sonne Schatten, wirft auch das Relief welche auf sich selbst.
- **Test** (`a_deep_relief_hides_what_lies_low`, Vulkan und D3D12): Streifen, abwechselnd hoch und tief. Für jeden Pixel einer Bildzeile stimmt mit dem gerechneten Strahl überein, ob er hoch oder tief trifft und ob dort Sonne hinkommt, von vorn und schräg. Aus der Ferne und von hinten ist das Bild bitgleich zu flach.
- **Grenzen:** Der Umriss bleibt gerade, und die Tiefe des Bilds kennt das Relief nicht. Lampen werfen darin keine Schatten. Auf grob gewölbten Netzen kann es an Kanten der Dreiecke springen.

## Klarlack

Stand 2026-12-28.

- **Angabe:** `Surface { coat, .. }` von 0 bis 1: wie viel klarer Lack über der Fläche liegt, etwa auf lackiertem Holz, Autolack oder nassem Stein. 0 = keiner.
- **Verfahren:** Eine zweite, glatte Schicht (Rauheit 0,1, 4 % Spiegelung von vorn) bekommt eigene Glanzlichter von Sonne und Lampen und ein eigenes Spiegelbild aus Umgebung, Aufnahme oder Spiegelung im Bild. Sie folgt der Fläche selbst, nicht der Normal-Map darunter. Was sie spiegelt, fehlt der Schicht darunter, bei flachem Blick mehr.
- **Test** (`varnish_mirrors_by_itself`, Vulkan und D3D12): Auf rauen Flächen aller Arten sitzt ein Glanzpunkt an der berechneten Stelle, auch über einer Normal-Map, die von Texel zu Texel kippt. Daneben wird es bis zu 10 % dunkler. Trägt eine andere Textur der Szene Lack, ist das Bild bitgleich.
- **Grenzen:** Der Glanz ist wie jedes Licht der Flächen bei Weiß abgeschnitten. Ohne `Environment` oder Aufnahme spiegelt der Lack nur das gleichmäßige Umgebungslicht. Auf durchsichtigen Flächen verblasst er mit deren Deckkraft.

## Lichtbrechung

Stand 2026-12-28.

- **Angabe:** `MeshDraw { blend: BLEND_ALPHA, bend: 0.5, .. }`: Brechzahl minus 1, also 0,33 für Wasser und 0,5 für Glas. 0 = keine. Die Farbe der Textur tönt, was hindurchscheint, die Rauheit ihrer `Surface` macht es milchig, und `alpha` legt die eigene Farbe darüber (0 = klar). Eine Normal-Map riffelt das Glas.
- **Verfahren** (`scene3d_bend.frag.hlsl`): Vor dem ersten brechenden Netz kommt das Bild mit seiner Tiefe in voller Größe in eine Kopie. Je Pixel läuft der gebrochene Strahl in 24 Schritten durch diese Kopie, bis er auf etwas trifft, dann folgen sechs Halbierungen. Raues Glas mischt 32 Stellen um den Treffer, umso weiter gestreut, je ferner sie hinter dem Glas liegen.
- **Vor dem Glas:** Bildpunkte, die näher am Auge sind als das Glas, zählen nirgends mit.
- **Kosten:** Die Kopie gibt es nur, solange etwas in der Liste bricht. Dann läuft auch der Durchgang der Linse mit, weil das Bild lesbar sein muss.
- **Test** (`glass_bends_what_is_behind_it`, Vulkan und D3D12): Hinter einer Scheibe liegen Streifen. Jeder Bildpunkt zeigt den, den Snellius dort verlangt. Ein roter Pfosten vor der Scheibe schmiert nicht hinein. Der Pfosten selbst und alles neben der Scheibe bleiben bitgleich, ein deckendes Netz mit `bend` ebenso.
- **Grenzen:**
  - Gebrochen wird einmal, an der vorderen Fläche. Eine Kugel dreht das Bild deshalb nicht so um wie eine echte. Für dünne Gläser `bend` klein wählen.
  - Was nicht im Bild ist, kann das Glas nicht zeigen. Es nimmt dann die letzte Stelle auf dem Weg dorthin.
  - Von mehreren brechenden Netzen hintereinander zeigt nur das nächste, was dahinter ist, ohne die anderen.
  - Die Bilder der Aufnahme (`take_probe`) zeigen das Glas ohne Brechung.

## Ein Bild in einer Textur

Stand 2026-12-28.

- **Angabe:** `Renderer3d::draw_into_texture(cmd, id, quelle)`: Ab dem nächsten `record` zeigt alles, was die Textur trägt, dieses Bild. So entstehen Bildschirme, Spiegel und Durchblicke. Die Textur behält ihre Größe aus der Szene, die Quelle ist ein lineares Bild mit `SAMPLER`-Nutzung. Es braucht vorher ein `prepare`, das die Textur kennt.
- **Verfahren:** `scene3d_picture.comp` mittelt die Quelle auf die Größe der Textur und jeder ihrer kleineren Stufen und schreibt RGBA8 mit sRGB-Werten in einen eigenen Puffer. `record` kopiert ihn über die Texel im Pool (`CopyPass::copy_buffer`, neu in `knorke-gpu`). Der Pool selbst braucht dafür keine neue Nutzung.
- **Neues Hochladen:** Ändert sich eine Textur der Szene, geht der ganze Pool neu hoch. Danach kopiert `record` alle Bilder noch einmal.
- **Selbstleuchtend:** Ein Bildschirm bekommt dazu `Textures::set_glow` ohne Karte.
- **Test** (`a_texture_shows_a_picture`, Vulkan und D3D12): Jeder Texel ist der Mittelwert der Bildpunkte, die er abdeckt. Aus der Ferne stimmt die Helligkeit auch. Alles daneben ist bitgleich. Das Bild übersteht ein neues Hochladen und endet, wenn die Textur eine andere Größe bekommt.
- **Grenzen:**
  - Heller als Weiß geht nicht, die Texel haben 8 Bit.
  - Das Bild bleibt, auch wenn das Spiel die Texel der Textur in gleicher Größe ersetzt.
  - Schatten halbdurchsichtiger Netze und der CPU-Renderer kennen nur die Texel der Szene.
  - Mit allen Stufen passen etwa 4 Millionen Texel.

## Mehrere Spiegelbilder

Stand 2026-12-28.

- **Angabe:** `Renderer3d::take_room(cmd, frame, platz, Room { lo, hi, soft })` nimmt die Bilder eines Raums auf, bis zu acht neben der ersten Aufnahme. `take_probe` kommt wie bisher zuerst, gibt die Bildgröße vor und gilt für alles, was in keinem Raum liegt. `clear_rooms` nimmt alle Räume weg.
- **Verfahren:** Die Tabellen der Räume stehen im selben Puffer hinter der ersten. Im Kasten zählt ein Raum voll, außerhalb über die Breite `soft` immer weniger. An der Grenze zweier Räume zählen also beide halb. Gemessen wird ein Stück vor der Fläche, damit die Rückseite einer Wand nichts vom Raum dahinter bekommt.
- **Test** (`every_room_has_its_own_pictures`, Vulkan und D3D12, matt, glatt und rau): Der Boden eines Raums ist bitgleich mit dem Bild, das dessen Aufnahme als einzige ergäbe. In der Tür liegt er in der Mitte zwischen beiden, ohne Sprung. Außerhalb, vor dem ersten Raum und nach `clear_rooms` ist das Bild bitgleich mit der ersten Aufnahme allein.
- **Grenzen:**
  - Alle Räume haben die Bildgröße der ersten Aufnahme. Eine neue Größe löscht sie.
  - Mit dem ersten Raum entsteht gleich Platz für alle acht: bei 256 Punkten Kantenlänge 27 MB samt Arbeitsbild, bei 512 109 MB (gerechnet).
  - Wo `take_light` Licht an Orten aufgenommen hat, bleiben matte Flächen dabei.
  - Kästen sollten aneinanderstoßen. In einer Lücke scheint die erste Aufnahme durch.

## Rauheit, Metall und Falten aus einem Bild

Stand 2026-12-28. Gefunden am [Sun Temple](vergleich.md): Eine Statue ist dort zugleich Stein und Gold, `Surface` kannte nur eine Zahl je Textur.

- **Angabe:** `Textures::set_surface_map(id, Some(karte))`, gepackt wie in glTF: Grün mal `roughness`, Blau mal `metallic`. Rot sagt, wie viel vom Licht aus der Umgebung in die Falte kommt. Ohne `Surface` wirkt sie nicht.
- **Verfahren:** Die Nummer der Karte steht in einer zweiten Zeile der Zusatzangaben (`pool.rs`, `extras`). Nur die Programme mit `kRich` lesen sie. Der Path Tracer kennt Grün und Blau; Rot braucht er nicht, weil er die Falten selbst sieht.
- **Aus Dateien:** `knorke-assets` liest die Bilder aus GLB-Dateien (`MeshPart::maps`, [ADR 0028](../../adr/0028-meshes-als-assets-aus-relicforge.md)), dazu das Leuchten.
- **Test** (`a_map_says_how_a_surface_shines`, Vulkan und D3D12): Eine einfarbige Karte gibt dasselbe Bild wie die Zahlen, für die sie steht. Eine Karte mit zwei Farben zeigt an jeder Stelle eine von beiden. Rot 0 macht es im Umgebungslicht schwarz, im Lampenlicht nicht.

## Kosten, wenn nichts davon benutzt wird

Leuchten, Tiefe, Klarlack und Räume machen die Flächenprogramme langsamer, auch wo sie nichts tun. Darum stehen sie nur im zweiten Satz der Programme, den auch das [Licht](light.md) hat (`scene3d_*_rich.frag`, `RICH` in `renderer.rs`): Solange keine Textur der Szene so etwas hat, kein Raum aufgenommen ist und kein seltenes Licht scheint, zeichnen die schlichten. Beide geben dasselbe Bild. Die Tests vergleichen sie bitgleich, denn dort trägt eine andere Textur der Szene die Angabe.

Gemessen vor der Zusammenlegung mit dem Licht auf der RX 6700 XT unter Vulkan, 2026-12-28, Debug-Bau: ein Netz über das ganze Bild bei 3840 × 2160 mit einer Aufnahme, acht Bilder je Befehlspuffer, Zeit je Bild bis zum Ende auf der Grafikkarte, Mittel des schnellsten Zehntels, Spanne aus drei Läufen:

| Fläche | vor diesem Paket | schlicht | mit allem |
| --- | --- | --- | --- |
| eben, matt | 0,65 bis 0,67 ms | 0,72 bis 0,73 ms | 0,77 bis 0,80 ms |
| eben, Metall | 1,31 bis 1,36 ms | 1,35 bis 1,37 ms | 1,49 bis 1,50 ms |
| rund, matt | 0,93 bis 0,97 ms | 0,96 bis 0,99 ms | 1,12 ms |
| rund, Metall | 1,62 bis 1,69 ms | 1,65 bis 1,67 ms | 1,94 bis 1,96 ms |

Was den schlichten auf ebenen Flächen noch fehlt, kosten die Normal-Maps, die dort jetzt auch wirken. Nur Glas, das bricht, hat immer das volle Programm.

## Übersetzungszeit der Shader

Je mehr die Flächenprogramme können, desto länger übersetzt sie der Treiber beim allerersten Start. Danach liegen sie in seinem Zwischenspeicher. Übersetzt wird, was die Szene braucht. Kommt das erste Leuchten oder der erste Raum erst mitten im Spiel, stockt es dort einmal; `Renderer3d::warm` baut sie vorab. Gemessen vor der Zusammenlegung mit dem Licht auf der RX 6700 XT unter Vulkan, 2026-12-28, Debug-Bau, erstes `prepare` einer leeren Szene mit Licht, je zwei Läufe mit neuem Programmnamen:

| Programme | erstes `prepare` | zusätzlich mit Umrissen |
| --- | --- | --- |
| schlicht | 3,0 und 3,1 s | 2,2 und 2,3 s |
| mit allem | 4,3 und 4,4 s | 3,5 und 3,6 s |

Teuer ist jede weitere Stelle, die Spiegelbilder liest. Darum laufen Räume und erste Aufnahme sowie Fläche und Lack in je einer Schleife.

Dasselbe gilt für Schatten: DXC setzt jede Funktion an jeder Aufrufstelle neu ein. Mit den [weichen Schatten](shadows.md) wuchs `scene3d_surface_rich.frag` so auf 31 100 Zeilen SPIR-V mit 138 Schleifen. Seit 2026-12-30 steht die Sonne nur an einer Stelle, alle Lampen laufen in einer Schleife, und nach den stehenden Kästen sucht nur, wer sie braucht (`BoxTap`, `SunTap`): 18 650 Zeilen, 78 Schleifen, gleiche Bilder. Erstes Bild mit etwas Leuchtendem, Vulkan und D3D12 nacheinander, RX 6700 XT, 2026-12-30, Release, Rechner nebenher belegt, Rechenzeit des Programms:

| Stand | Rechenzeit | Speicher höchstens |
| --- | --- | --- |
| vorher (mit [Licht von Fläche zu Fläche](light.md#licht-das-von-fläche-zu-fläche-geht)) | 117 und 119 s | 4,0 GB (kaum anderer Stand, 115 s) |
| jetzt (ein Lauf) | 70 s | 2,0 GB |

Die Zeit je Bild ist im Rahmen der Messung gleich geblieben: `cost_of_large_pictures` in 3840 x 2160, kleinster Wert aus drei Läufen, −7 bis +3 %. Im Sun Temple schwankten die Läufe stärker als der Unterschied.

Braucht ein Bild eines der vollen Programme, baut `prepare` sofort alle, auch die für Glas und Haare. Das bleibt so (Manuel, 2026-12-30): lieber ein längerer Start als ein Stocken, wenn zum ersten Mal Glas oder Haare auftauchen.
