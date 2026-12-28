# Was mit dem fertigen Bild geschieht

Paket `lens` der Arbeitsliste aus [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Aufbau wie [3D-3 C16 bis C22](../3d-3-gpu-licht.md). Alles gibt es nur auf der GPU, und ohne Angabe kostet es nichts: kein Durchgang, keine Karte, dasselbe Bild.

**Die Kette** (`renderer/after.rs`): Nach den durchsichtigen Flächen läuft das Bild durch eine Reihe von Durchgängen. Jeder liest, was der vor ihm geschrieben hat; dafür genügen zwei Bilder in voller Größe, bei nur einem Durchgang eines. Der letzte schreibt in das Ziel des Hosts oder in das Bild des Look-Passes, der danach Palette und Konturen zeichnet.

## Glatte Kanten

Stand 2026-12-28.

- **Angabe:** `Options3d::smooth_edges = true`.
- **Verfahren** (`scene3d_edges.frag`, nach der Idee von FXAA 3.11): Ein Pixel mit Helligkeitssprung sucht entlang der Kante bis zu 32 Pixel weit in beide Richtungen nach der nächsten Stufe. Daraus folgt, wie viel von der anderen Seite in ihn gehört. Einzelne helle Pixel und dünne Linien werden zusätzlich etwas gemildert.
- **Hart bleiben** Palette (`quantize` mit Palette schaltet es ab) und Konturen, denn die zeichnet erst der Look-Pass.
- **Test** (`a_slanted_edge_loses_its_steps_and_nothing_else_changes`, Vulkan und D3D12): Die aus den Mischpixeln berechnete Lage einer schrägen Kante liegt im Mittel weniger als 0,4-mal so weit daneben wie ohne. Ab zwei Pixeln neben der Kante ist das Bild bitgleich.
- **Grenzen:** Es kennt nur das fertige Bild. Was kleiner als ein Pixel ist, flimmert in Bewegung weiter, und feine Texturen verlieren eine Spur Schärfe. An Ecken, und wo der Hintergrund einer geraden Kante wechselt, wird sie auf wenigen Pixeln etwas weicher.

## Unschärfe davor

Stand 2026-12-28. Ergänzt [C17](../3d-3-gpu-licht.md#c17-linse-belichtung-und-unschärfe), dessen ferne Seite unverändert bleibt.

- **Angabe:** `Focus::near`: ab dieser Tiefe ist alles scharf, Näheres verschwimmt. Bei der halben Tiefe ist `blur` erreicht, mehr wird es nicht. 0 = Nahes bleibt scharf wie bisher.
- **Verfahren:**
  1. `scene3d_near.frag` sammelt in halber Auflösung mit 96 Proben ein, was Nahes auf den Punkt streut. Jede Probe zählt nach der Fläche, über die sie sich verteilt. Heraus kommen Farbe und Deckung.
  2. `scene3d_lens.frag` legt das über das scharfe Bild. Am Rand des nahen Dings fehlt, was dahinter liegt; dort stehen die nächsten Bildpunkte daneben, die weniger verschwimmen als es selbst.
- **Test** (`what_is_close_before_the_eye_blurs_over_the_sharp_things_behind_its_edge`, Vulkan und D3D12): Ein nahes Brett läuft weich über scharfe Streifen, ohne Sprung an seiner alten Kante, auch wenn die Streifen selbst schon leicht verschwimmen. Weiter weg sind die Streifen bitgleich. Liegt nichts nah genug, ist das ganze Bild bitgleich.
- **Grenzen:** Was hinter dem nahen Ding verdeckt ist, wird aus der Nachbarschaft geraten. Kleine helle Punkte in stark verschwommenen nahen Dingen zerfallen in einzelne Proben. Zusammen mit `motion_blur` laufen schnell bewegte Farben vor dem Himmel weiter aus als ohne, denn die Linse liest das schon verwischte Bild.

## Farbsäume

Stand 2026-12-28.

- **Angabe:** `Film::fringe`: wie weit Rot und Blau in den Ecken von Grün abstehen, als Anteil der Bildhöhe. 0,002 ist eine Spur.
- **Verfahren:** `scene3d_lens.frag` liest Rot weiter außen und Blau weiter innen. Der Abstand wächst mit dem Quadrat der Entfernung zur Bildmitte. Unscharfe Teile bekommen ihn mit.
- **Test** (`a_cheap_lens_parts_the_colours_towards_the_corners`, Vulkan und D3D12): In der Bildmitte liegen die drei Farben einer Kante aufeinander, weiter außen so weit auseinander, wie die Formel sagt (Abweichung unter 1,1 Pixel).
- **Grenzen:** drei Farben statt eines Regenbogens; bei großen Werten sieht man drei einzelne Kanten.

## Lichtflecken in der Linse

Stand 2026-12-28.

- **Angabe:** `Options3d::flare = Some(Flare { threshold, glow, ghosts, halo, dirt })`. Der Vorschlag `Flare::default()` ist um Lampen im Dunkeln deutlich zu sehen.
- **Verfahren** (`renderer/flare.rs`), vier Durchgänge in einem Viertel der Breite und Höhe, zwei Karten:
  1. `scene3d_flare_bright.frag` nimmt das Licht über der Schwelle, jedes Pixel für sich geprüft, und mittelt es weich über 8×8 Pixel. Sehr helle Pixel zählen weniger.
  2. `scene3d_flare_spread.frag` verteilt es, erst je Zeile, dann je Spalte. Die Zahl der Proben wächst mit der Bildhöhe, damit der Schein auch in 4K keine Streifen hat.
  3. `scene3d_flare_glass.frag` macht daraus den Schein, fünf Abbilder auf der Linie durch die Bildmitte, einen Ring mit Farbsaum und Schmutz auf dem Glas. Der Schmutz ist gerechnet und nur so hell wie der Schein auf ihm.

  Die Linse legt das Ergebnis vor der Belichtung über das Bild.
- **Test** (`bright_light_flares_in_the_lens_and_dull_light_does_not`, Vulkan und D3D12): Unter der Schwelle und mit allen Stärken auf 0 ist das Bild bitgleich. Schein, Abbild und Ring stehen, wo sie hingehören. Schmutz zeigt sich nur im Schein. Eine Lampe von 2×2 Pixeln gibt an acht Stellen gleich viel Licht (Abweichung unter 10 %), sie flackert also nicht. In einem 2160 Pixel hohen Bild fällt der Schein ohne Streifen ab.
- **Grenzen:** Es zählt nur, was im Bild steht. Am Bildrand blenden Abbilder und Ring aus, bevor die Lampe das Bild verlässt. Helle Wände über der Schwelle scheinen auch. Der Ring reißt nahe der Bildmitte auf, wenn die Lampe genau um seinen Radius daneben steht.

## Bewegungsunschärfe

Stand 2026-12-28. Unreal: Motion Blur mit einem Bild der Geschwindigkeiten.

- **Angabe:** `Options3d::motion_blur`: Anteil der Zeit zwischen zwei Bildern, in der die Blende offen steht. 0 = aus, 0,5 = wie im Film. Es verwischt, was sich im Bild bewegt, durch die Kamera und von selbst. Eine Figur, der die Kamera folgt, bleibt scharf, und die Welt hinter ihr zieht Schlieren.
- **Verfahren** (`renderer/motion.rs`, `scene3d_motion.frag`): Aus der Tiefe eines Pixels und der Ansicht des letzten Bildes folgt, wo er damals stand. Entlang dieses Weges mitteln bis zu 24 Proben, höchstens 9 % der Bildhöhe weit. Etwas Näheres, das selbst kaum wandert, zieht keine Schlieren über den Hintergrund. Der Pass läuft vor der Linse. Wie weit ein Pixel wandert, sagt für Kamera und Dinge dieselbe Regel (`Way` in `scene3d_motion.hlsli`).
- **Was sich selbst bewegt:** Bekommt ein Netz neue Punkte (`Mesh::set_vertices`, `set_round`) oder eine neue Haltung (`Mesh::set_pose`), bleiben die des letzten Bildes in einem zweiten Puffer liegen; die beiden tauschen, kopiert wird nichts. Nur ein Bild, in dem ein solches Netz zu sehen ist, braucht vier Durchgänge statt einem, nach McGuire u. a. 2012 („A Reconstruction Filter for Plausible Motion Blur“):
  1. `scene3d_ways` zeichnet die bewegten Netze in eine Karte ihrer Wege, nur dort, wo das Bild genau diese Fläche zeigt.
  2. `scene3d_way_tiles.frag` sucht in zwei Schritten den längsten Weg je Kachel. Eine Kachel ist so groß wie der längste erlaubte Weg.
  3. `scene3d_motion_own.frag` verwischt jeden Pixel entlang seines eigenen Weges und legt darüber, was aus den vier nächsten Kacheln über ihn hinwegzieht, nach dem Anteil der Zeit. So läuft ein Ding auch außerhalb seines Umrisses weich aus.
- **Keine eigene Bewegung** hat ein Netz, das im letzten Bild nicht dabei war oder jetzt eine andere Zahl von Punkten hat. Bilder der Sonde und `Inspect` verwischen nichts und stören das Aufgehobene nicht. Ohne `motion_blur` wird nichts aufgehoben.
- **Sprung:** Ändert sich der Ort der Kamera um mehr als 3 Einheiten, die Richtung um mehr als 45°, die Brennweite um mehr als etwa ein Drittel oder die Bildgröße, oder liegt das letzte Bild mehr als 0,25 s zurück, bleibt das ganze Bild scharf.
- **Test** (alle auf Vulkan und D3D12):
  - `a_moving_camera_blurs_and_a_standing_or_jumping_one_does_not`, dazu `the_camera_moves_or_jumps`: Eine Drehung verwischt Streifen. Beim Schritt zur Seite verwischt das nahe Brett, die fernen Streifen behalten ihren Kontrast. Stehende Kamera, erstes Bild und Schnitt sind bitgleich.
  - `a_thing_that_moves_by_itself_blurs_and_what_keeps_up_with_the_camera_does_not`: Ein Brett, das bei halb offener Blende 13 Pixel weit wandert, hat auf beiden Seiten einen 11 bis 15 Pixel breiten, gleichmäßigen Verlauf, zur Hälfte außerhalb seines Umrisses. Die Wand daneben ist bitgleich. Geht das Brett mit der Kamera mit, bleibt es scharf, und die Streifen dahinter verwischen. Steht alles, im ersten Bild, bei einem Schnitt und wenn das Brett im letzten Bild fehlte oder die Zahl seiner Punkte wechselt, ist das Bild bitgleich. Sondenbilder und eine Prüfansicht dazwischen ändern nichts.
  - `a_posed_mesh_blurs_as_a_written_one`: Ein Netz an einem Gelenk verwischt wie eines mit neuen Punkten.
- **Kosten** (3840×2160, RX 6700 XT, 2026-12-28, Testprofil mit `opt-level = 1`; Zeit von `record` bis das Bild fertig ist, kürzestes von 49 Bildern in zwei Läufen, andere Programme liefen mit), Wand und ein Brett aus 60 000 Punkten vor der Kamera, Vulkan / D3D12: ohne Unschärfe 0,6 / 0,6 ms; an, aber alles steht 0,7 / 0,7 ms; nur die Kamera wandert 1,7 / 1,5 ms; nur das Brett wandert 2,5 / 2,6 ms (samt Hochladen seiner Punkte); beide 3,3 / 3,5 ms.
- **Grenzen:**
  - Mengen, Schwärme, einzelne Haare, Sprites, Gitter und Durchsichtiges haben keine eigene Bewegung. Sie verwischen, als stünden sie in der Welt; Durchsichtiges wie das, was dahinter liegt. Einzelne Haare auf einer Figur bleiben also scharf, wenn sie vor ruhiger Kamera läuft, und verwischen, wenn die Kamera ihr folgt.
  - Je Gegend zählt der längste Weg. Ziehen zwei Dinge dicht nebeneinander in verschiedene Richtungen, bleibt die äußere Kante des langsameren hart, die innere weich.
  - Der Weg eines Punktes ist gerade: Ein schnelles Rad verwischt entlang der Sehne, nicht des Bogens.
  - Was in einem Bild weit versetzt wird, zieht dort einen Streifen, denn der Renderer hält den Sprung für einen Weg. Bekommt ein Netz nur in jedem zweiten Bild neue Punkte, verwischt es nur in diesen.
  - Hinter der verwischten Kante wird der Hintergrund aus der Nachbarschaft geraten.
  - Sehr schnelle Bewegungen (Weg über etwa 50 Pixel) zeigen an kleinen Lampen feine Streifen, weil es bei 24 Proben bleibt.
  - Bewegte Netze belegen auf der GPU den doppelten Platz, bis `motion_blur` wieder 0 ist.

## Farbtabelle

Stand 2026-12-28.

- **Angabe:** `Lut::from_cube(text)` liest den Text einer `.cube`-Datei (3D, 2 bis 64 Stufen, `DOMAIN_MIN`/`DOMAIN_MAX`), `Renderer3d::set_lut(Some(&lut))` legt sie über jedes Bild, `None` nimmt sie weg. Die Farbstimmung lässt sich so in jedem Bildprogramm an einem Bildschirmfoto machen. Fehler tragen den Code `knorke.render3d.lut.invalid` und nennen die Zeile. Statt `DOMAIN_MIN`/`DOMAIN_MAX` geht auch `LUT_3D_INPUT_RANGE`, wie es DaVinci Resolve schreibt. Andere Schlüsselwörter sind Fehler.
- **Verfahren** (`scene3d_lut.hlsli`): am Ende der Linse, in sRGB-Werten, zwischen den Stufen aus vier Ecken gemischt (Tetraeder). Grau wird so nur aus Grau gemischt. Licht über dem Bereich der Tabelle behält seinen Überschuss.
- **Test** (`a_colour_table_changes_what_it_says_and_nothing_else`, Vulkan und D3D12): Tabellen mit 2, 17 und 33 Stufen, die nichts ändern, lassen eine Wand aus 40 960 Farben mit fast allen Rotwerten bitgleich. Vertauscht eine Tabelle Rot und Blau, stimmt jedes Pixel genau. Die Tiefenansicht bleibt unberührt. Das Lesen prüft `a_cube_file_is_read_and_a_broken_one_names_its_line`.
- **Grenzen:** Das Setzen schreibt die ganze Tabelle neu (64 Stufen: 4 MB), ein weicher Übergang zwischen zwei Tabellen ist also Sache des Hosts. Bilder der Sonde nehmen die Tabelle nicht an.

## Eigene Bildeffekte eines Spiels

Stand 2026-12-28. Unreal: Post Process Materials.

- **Angabe:** `Renderer3d::add_effect("nachtsicht.frag")` nimmt den Namen eines Fragment-Programms aus einem Shader-Paket, das der Host dem Renderer mitgegeben hat. `Renderer3d::set_effect(id, Some(bytes))` schaltet es mit einem Uniform von 1 bis 256 Bytes ein, `None` wieder aus.
- **Was das Programm liest** (`space2`/`space3`): Bild `t0`/`s0` (lineares Licht), Tiefe `t1`/`s1` (Nahebene / Sichttiefe, 0 = nichts gezeichnet), sein Uniform `b0`. Es schreibt lineares Licht mit Alpha 1. Verlangt es etwas anderes, meldet `add_effect` den Fehler `knorke.render3d.effect.invalid`.
- **Reihenfolge:** nach der Linse, untereinander wie hinzugefügt, vor glatten Kanten, Palette und Konturen. Sonde und `Inspect` zeichnen ohne.
- **Test** (`a_game_draws_its_own_effect_over_the_picture`, Vulkan und D3D12): `scene3d_mirror.frag` steht für das Programm des Spiels. Bild, Tiefe und Uniform kommen an, ausgeschaltet ist das Bild bitgleich, falsche Programme und Größen werden abgelehnt.
- **Grenzen:** nur Bild und Tiefe des laufenden Bildes, keine Normalen, kein voriges Bild. Ein Effekt lässt sich abschalten, aber nicht entfernen.

## Hochrechnen und mitlaufende Auflösung

Stand 2026-12-28.

- **Angabe:** Der Host zeichnet die Szene in ein kleineres Bild und bringt es mit `Upscaler` auf die Größe des Ziels (`prepare(ziel)`, `record(cmd, bild, ziel, schärfe)`). Schrift und Menüs zeichnet er danach in voller Größe. `Upscaler` hängt nicht am `Renderer3d` und nimmt jedes lineare Bild.
- **Verfahren** (`renderer/upscale.rs`), nach AMD FSR 1 (MIT, Hinweis in `scene3d_upscale.hlsli`), auf der Wurzel des Lichts:
  1. `scene3d_upscale.frag` rechnet jedes Pixel aus den zwölf Texeln darum. Der Filter streckt sich entlang der Kante, die dort läuft, und bleibt im Bereich der vier nächsten.
  2. `scene3d_sharpen.frag` schärft. Anders als bei AMD bleibt jedes Pixel im Bereich seiner Nachbarn, Kanten bekommen also keine hellen oder dunklen Säume.
- **`DynamicResolution`** wählt den Anteil von Breite und Höhe. Man nennt Zielzeit, kleinsten Anteil und Zahl der Stufen und sagt ihm nach jedem Bild, wie lange die Arbeit gedauert hat; eine eigene Uhr hat es nicht. Es geht nach wenigen zu langsamen Bildern herunter und erst nach 60 Bildern mit Luft eine Stufe hinauf. War eine Stufe hinauf zu groß, verdoppelt sich die Wartezeit (höchstens 960 Bilder).
- **Test:** `a_smaller_picture_is_enlarged_with_sharp_edges_and_without_seams` (Vulkan und D3D12): Aus 160×100 auf 320×200 gerechnet, liegt das Bild näher an dem in voller Größe gezeichneten als mit bilinearem Mischen (mittlerer quadratischer Fehler 0,0102, geschärft 0,0087, bilinear 0,0164). Kein Pixel verlässt den Bereich der 4×4 Texel um ihn. `it_finds_a_size_that_fits_and_stays_there` und `a_short_load_that_takes_several_steps_down_is_soon_forgotten` prüfen den Regler mit schwankenden Zeiten.
- **Grenzen:** Einzelheiten, die das kleine Bild nicht hat, kommen nicht zurück. Treppen, Rauschen und Filmkorn werden mit vergrößert, deshalb vorher `smooth_edges` einschalten. Jede andere Größe legt die Karten des Renderers neu an, daher wenige Stufen. Mit Bildschirmtakt muss der Host die Zeit der Arbeit messen, nicht die des Bildes. Kein Host im Repo benutzt beides bisher.
