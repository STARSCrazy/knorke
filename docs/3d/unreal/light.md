# Mehr und besseres Licht (Paket `light`)

Stand 2026-12-28. Plan 17.20. Alles hier kann nur der GPU-Renderer; das CPU-Licht ist eingefroren (ADR 0014). Die Tests stehen in
`gpu_scene3d_light.rs` (Vulkan und D3D12). Mit `KNORKE_LOOK=1` schreiben sie Bilder nach `target/look`.

Flächenlicht, Masken und die Lampen jenseits der ersten 16 stehen in eigenen Shadern (`scene3d_*_rich.frag`, `RICH` in `renderer.rs`).
Der Renderer nimmt sie nur in Bildern, in denen es eines davon gibt oder etwas Seltenes aus dem Paket [Oberflächen](surface.md#kosten-wenn-nichts-davon-benutzt-wird). In denselben Shadern kosteten sie auch ungenutzt Zeit, vor allem das
Flächenlicht. Gemessen auf RX 6700 XT, 2026-12-28, 3840 x 2160, 16 gewöhnliche Lampen, runde Netze, kleinster Wert aus 300 bis 450 Bildern: vor dem Paket
2,5 ms (Vulkan und D3D12), alles in einem Shader 3,1 und 2,8 ms, getrennt 2,8 und 2,6 ms. Das erste Bild mit einem davon baut die zusätzlichen Pipelines
und dauert deshalb länger. Lichtkanäle und Schattenkästen sind in allen Shadern.

## Sonnenschatten in mehreren Kästen

Unreal: Cascaded Shadow Maps.

- **Problem:** Es gab eine weite Schattenkarte und eine feine vor dem Auge. Dazwischen war nichts, und am Rand der feinen sprang die
  Schärfe sichtbar.
- **Angabe:** `Options3d::shadow_cascades`, 1 bis 3, nur mit `shadow_near`. 1 = wie bisher ein feiner Kasten. Die Kästen wachsen von
  `shadow_near` bis `shadow_half` immer um denselben Faktor.
- **Verfahren:** Die Karten liegen nebeneinander in einer Textur, links die weite, dann vom feinsten zum gröbsten Kasten. Jeder Punkt
  nimmt den feinsten Kasten, in dem er liegt. Im äußeren Zehntel geht dessen Schatten in den des nächsten über, nur dort liest der
  Shader zwei Karten. Flache und runde Netze machen es gleich. Jeder Kasten rückt nur um ganze Texel, damit Kanten beim Gehen stehen
  bleiben.
- **Test:** ein Lattenzaun, zu fein für die weite Karte. Drei Kästen liegen nah und in der Mitte richtig, einer nur nah. Der Übergang
  liegt genau im Randstreifen, sonst gibt es keine Zwischentöne. Beim Verschieben um 23 einzelne Pixel wandert keine Kante. Ohne
  `shadow_near` ist das Bild bitgleich, egal was `shadow_cascades` sagt.
- **Grenzen:** Jeder Kasten zeichnet alle Schattenwerfer noch einmal. Einzelhaare werfen nur in den feinsten Schatten. Dunst und Meer
  nehmen die Kästen ohne weichen Übergang.

## Masken vor dem Licht

Unreal: Light Functions, IES Profiles, Cloud Shadows.

- **Problem:** Jede Lampe strahlte gleichmäßig, die Sonne überall gleich. Fensterkreuz, Leuchtenkegel und Wolkenschatten gab es nur als
  aufgemalte Textur.
- **Angabe:**
  - `PointLight::mask = Some(LightMask::Slide(textur))`: ein Dia im Kegel der Lampe. Der Kegel berührt die vier Seiten des Bildes. Ohne
    `cone` wirkungslos.
  - `LightMask::Profile(textur)`: das gemessene Licht einer echten Leuchte. `IesProfile::parse(text)?.texture()` macht die Textur aus einer
    `.ies`-Datei. Das Profil dreht sich mit dem Kegel, ohne Kegel hängt die Lampe nach unten.
  - `Sun::mask = Some(SunMask { texture, size, drift })`: ein gekacheltes Bild auf Höhe 0, `size` Welteinheiten breit, das mit `drift`
    Einheiten je Sekunde zieht. An Wänden und bei schräger Sonne wird es entlang der Strahlen verschoben.
- **Verfahren:** Die Farben des Bildes (ohne Alpha) sind der Anteil, der durchkommt, zwischen den Texeln weich gemischt. Die Bilder liegen
  im selben Texelvorrat wie alle anderen Texturen. IES: LM-63 von 1986, 1991, 1995 und 2002, `TILT=NONE`, Photometrie Typ C, alle Symmetrien. Fehler
  tragen `knorke.scene3d.ies.format` oder `knorke.scene3d.ies.unsupported`.
- **Test:** Boden und Wand vor und nach der Maske. Jeder Pixel hat danach das frühere Licht mal den Wert, den die Maske an seinem Ort
  hat, auf 0,01 genau, das Profil auch vor einer Lampe mit schrägem Kegel. Im Dunst wechseln sich helle und dunkle Balken ab. Eine unbekannte Textur oder Größe 0 lässt das Bild bitgleich.
- **Grenzen:** Flächen, Dunst und Meer zeigen die Masken (das Meer die der Sonne nur in Grau, dafür gibt es keinen Test), Partikel
  nicht. Das Dia liegt quadratisch auf
  dem Kegel. Es gibt keine kleineren Bildstufen, ein sehr feines Bild flimmert also in der Ferne.

## Flächenlicht

Unreal: Rect Light.

- **Problem:** Fenster, Leuchtstoffröhren und Softboxen leuchteten als Punkt: harte Verläufe und ein runder Glanzpunkt statt einer
  gespiegelten Scheibe.
- **Angabe:** `PointLight::panel = Some(Panel { facing, half_width, half_height })`. Farbe mal Stärke ist die Helligkeit der Scheibe
  selbst. Sie leuchtet nur nach einer Seite. Der `radius` beendet das Licht nur, abgefallen ist es schon vorher von selbst.
- **Verfahren:** Matt: exakter Formfaktor des Rechtecks (Lambert, mit der Näherung von Heitz und Hill für den Winkel), am Horizont der
  Fläche beschnitten. Glanz: der Punkt der Scheibe, der dem gespiegelten Blick am nächsten liegt (Karis 2013), so abgeschwächt, dass
  ein Spiegel die Scheibe so hell zeigt, wie sie ist. Der Schatten fällt aus der Mitte über die vorhandenen Würfel- und Kegelkarten.
- **Test:** Boden vor einer geneigten Scheibe gegen die Summe über 576 Teilflächen, für flache und runde Netze: höchstens 0,003 plus
  2 % daneben. Hinter der Scheibe ist es schwarz. Ein polierter Metallboden zeigt sie an der
  gespiegelten Stelle, so breit und mit 0,89 statt 0,90 so hell, wie sie ist. Ein Brett unter ihr wirft den Schatten ihrer Mitte.
- **Grenzen:** Der Schatten hat harte Kanten wie bei einem Punkt. Was die Scheibe selbst darstellt, muss hinter dem Licht liegen, sonst wirft
  es Schatten. Partikel und Billboards sehen eine runde Scheibe gleicher Größe, der Dunst
  nur ihren Raumwinkel. Ein Dia passt nicht davor.

## Lampen, deren Licht wie echtes abnimmt

Stand 2026-12-28. Bei Unreal heißt das „Inverse Squared Falloff“ und ist der Normalfall.

- **Angabe:** `PointLight { bulb: Some(0.25), .. }`: Größe dessen, was glüht. `strength` ist dann das Licht in einem Meter Abstand. Es nimmt mit dem Quadrat des Abstands ab, innerhalb der Größe wächst es nicht weiter. `radius` beendet es nur. `None` = der sanfte Verlauf wie bisher.
- **Verfahren:** `PointLight::reach`, im Shader `LampFalloff`. Gilt für Flächen, Dunst, Schwärme, Partikel und den Path Tracer. Das eingefrorene CPU-Licht kennt es nicht.
- **Test** (`a_bulb_thins_out_with_the_square`, Vulkan und D3D12): Der Boden darunter weicht höchstens 0,6 % von der Formel ab.
- **Grenzen:** Die Größe macht weder Schatten weicher noch Glanzpunkte größer.

## Licht über Weiß

Stand 2026-12-28.

- **Angabe:** `Options3d::open_light`. Ohne sie endet Licht auf Flächen bei Weiß: Eine Wand in der Sonne ist dann so hell wie eine im Lampenschein. Mit ihr bleibt jede Helligkeit erhalten, auch in den Bildern der Aufnahmen (`take_probe`, `take_light`). Ein Raum wird also auch so hell, wie es draußen ist. Das Bild muss danach mit einer Tonkurve in den Bereich des Bildschirms (`knorke-post`).
- **Verfahren:** `Cut` in `scene3d_light.hlsli` ersetzt das Abschneiden. Die Tabelle der Aufnahmen speichert je Farbe weiter 10 Bit der Wurzel. Die zwei freien Bits sagen, wie oft durch 16 geteilt wurde, das reicht bis 4096.
- **Test** (`a_bulb_thins_out_with_the_square`, `a_probe_holds_what_is_brighter_than_white`, Vulkan und D3D12): In einem Raum, dessen Wände sechsmal so hell sind wie Weiß, kommt genau dieses Licht zurück, ohne die Angabe nur einmal Weiß.
- **Grenzen:** Partikel enden weiter bei Weiß.

## Licht, das von Fläche zu Fläche geht

Stand 2026-12-30. Verbessert `Places` und `take_light` ([C20](../3d-3-gpu-licht.md#c20-licht-je-ort)), ohne neue Angabe. Gefunden am [Sun Temple](vergleich.md): Tageslicht im geschlossenen Gang, eine zu dunkle Halle.

- **Wände halten Licht auf.** Jeder Ort merkt sich je Seite in 9×9 Richtungen, wie weit es dort bis zum nächsten Ding ist und wie stark das schwankt. Eine Fläche nimmt wenig Licht von Orten, die etwas verdeckt (`PlaceSeen` in `scene3d_light.hlsli`, Schranke von Tschebyschow wie in DDGI, Majercik u. a. 2019), und von solchen hinter ihr nur, wenn sie vor sich keinen sieht. Geprüft wird das ein Stück näher am Auge, denn am Fuß einer Wand ist ein Ort davor kaum von einem dahinter zu unterscheiden. Die Bilder der Orte zeigen Wände von beiden Seiten: Sonst schaut ein Ort in der Wand oder unter dem Boden durch sie hinaus. Sieht eine Fläche gar keinen Ort, zählen alle.
- **Licht geht weiter.** Die Orte werden viermal aufgenommen (`ROUNDS` in `renderer/probe.rs`), ab dem zweiten Mal mit dem Licht vom Mal davor. Nach der ersten Runde wirkt das Licht schon, jede weitere macht es sofort etwas heller. `take_light` meldet erst nach der letzten `true`, braucht also viermal so viele Aufrufe.
- **Test** (Vulkan und D3D12):
  - `a_wall_hides_the_light_of_the_next_room`: zwei geschlossene Räume, Lampe nur im linken. Im rechten kommen 0,5 % an, auch am Fuß der Wand. Ohne die Prüfung war es dort mehr als die Hälfte.
  - `walls_seen_from_behind_keep_the_light_out`: ein geschlossener Raum aus Wänden, die nur von innen zu sehen sind, mit Orten im Raum, daneben und unter dem Boden, die Lampe draußen. Drinnen kommen im Mittel höchstens 0,4 % des Lichts von draußen an, in einer Ecke auf 2 % des Bildes mehr als ein Zwanzigstel, dort höchstens gut die Hälfte. Zeigen die Bilder der Orte nur die Vorderseiten, ist es überall gut die Hälfte.
  - `light_goes_from_wall_to_wall_as_often_as_when_traced`: Raum mit bunten Wänden gegen den Path Tracer. Abweichung 2,3 %, nach nur einer Runde 19 %.
- **Kosten:** etwa 1 bis 2 ms je Bild im Sun Temple (1200×643, 40 Bilder je Ort, RX 6700 XT, 2026-12-30, Rechner nebenher belegt; vorher 9 bis 10 ms). Je Ort 492 statt 6 Einträge zu 4 Byte.
- **Grenzen:** In einer Ecke kann ein schwacher heller Fleck bleiben, wenn es dahinter viel heller ist. Orte in einer Wand oder einem Ding taugen weiter nichts. Weil ein Stück zum Auge hin geprüft wird, kann sich das Licht nahe an einer Öffnung beim Gehen leicht ändern. Bewegt sich eine Tür oder Lampe, müssen die Orte neu aufgenommen werden.

## Schattenkarten je Lampe

Stand 2026-12-28. Unreal: Shadow Resolution Scale.

- **Angabe:** `PointLight::shadow_res`: Kantenlänge einer Karte in Texeln. `None` nimmt wie bisher `Options3d::point_shadow_res`.
- **Verfahren** (`place_cubes` in `renderer.rs`): Alle Karten liegen in einer gemeinsamen Textur. Jede Lampe bekommt darin ein Rechteck
  ihrer Größe (sechs Seiten nebeneinander, beim Kegel eine) und behält es, solange sie Schatten wirft. Findet eine neue keinen Platz,
  werden alle neu gepackt, die großen zuerst. Die Shader lesen Ort und Größe aus der Lichttabelle.
- **Test** (`a_lamp_has_shadow_maps_of_its_own_size`, Vulkan und D3D12): Das Bild ist bitgleich, ob eine Lampe ihre Größe selbst nennt
  oder alle sie haben. Eine kleine Karte füllt die Lücke neben einer großen, ohne dass diese neu gezeichnet wird.
- **Grenzen:** Die Textur wird höchstens 16384 Texel breit, also höchstens 2730 je Seite einer Lampe ohne Kegel.

## Lichtkanäle

Unreal: Lighting Channels.

- **Problem:** Ein Fülllicht für die Figur hellte auch den Boden auf.
- **Angabe:** `channels: u8` an `PointLight`, `Sun` und `MeshDraw`, vorgegeben sind alle Bits. Ein Licht wirkt nur auf Netze, mit denen es
  ein Bit gemeinsam hat.
- **Verfahren:** Die fehlenden Kanäle stehen in freien Bits über der Textur-Id, beim Licht über der Id seiner Maske. Voreingestellt sind sie
  0, die Zeichendaten ändern sich also nicht.
- **Test:** drei Bodenstreifen auf verschiedenen Kanälen unter Sonne und zwei Lampen, flach, rund und durchscheinend. Jeder Streifen
  ist bitgleich zu dem Bild, in dem nur seine Lichter an sind. Ein Brett auf einem fremden Kanal wirft weiter Schatten.
- **Grenzen:** Raster und Sprites haben immer alle Kanäle. Partikel, Dunst und Meer beachten sie nicht. Umgebungslicht und Sonde wirken auf
  alles. Schatten bei Berührung, Kapselschatten und weitergegebenes Licht ([Paket `shade`](shade.md)) kennen die Kanäle nicht: Sie ziehen
  einem Netz auch den Schatten eines Lichts ab, das es gar nicht bekommt. Es wird dann zu dunkel.

## Viele Lampen

Unreal: Clustered Forward Shading.

- **Problem:** Nur die 16 Lampen, die dem Auge am nächsten sind, leuchteten. In einer Straße mit Laternen gingen sie beim Gehen an und aus.
- **Angabe:** `Options3d::many_lights`, voreingestellt aus. Die ersten 16 bleiben, wie sie sind, bis zu 1008 weitere leuchten ohne Schatten.
- **Verfahren:** Die CPU teilt den Blick in 16 x 9 x 24 Zellen (nach hinten immer tiefer) und trägt je Zelle ein, welche Kugeln sie
  berühren (Olsson 2012). Lampen, Zellen und Nummern liegen in einem Speicherpuffer, ein Pixel fragt nur die Lampen seiner Zelle.
  Kegel, Masken, Flächenlicht und Kanäle gelten auch für sie. Der Speicher wird wiederverwendet (`no_alloc_render3d`).
- **Test:** 200 Lampen aller Arten über Boden und Wand gegen die Summe aus 13 Bildern mit je 16: höchstens 0,0002 daneben, für flache,
  runde und durchscheinende Netze. Mit 16 Lampen ist das Bild bitgleich, und es wird nichts gebaut. Ein CPU-Test prüft an 4000 Punkten,
  dass keine Zelle eine Lampe vergisst.
- **Messung:** RX 6700 XT, 2026-12-28, 1920 x 1080, ein Boden, Vulkan, Zeit vom Abschicken bis fertig. Kleinster Wert aus 600 Bildern, weil nebenher
  andere Programme rechneten: ohne Lampen 0,9 ms, 16 Lampen 1,4 ms (Option an oder aus gleich), 200 Lampen 2,3 ms, 1000 Lampen 3,1 ms. D3D12: 1,1,
  1,5, 2,3 und 3,0 ms. Das Raster baut die CPU (Release) in 0,6 ms für 184 und 1,2 ms für 984 Lampen mit Radius 2.
- **Grenzen:** Die weiteren Lampen werfen keinen Schatten und fehlen auf Partikeln und im Dunst. Rückt eine Lampe mit Schatten unter die
  ersten 16, erscheint ihr Schatten plötzlich. Sind mehr als 1008 weitere zu sehen, zählen die zuerst angelegten.
