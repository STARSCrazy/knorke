# Mehr und besseres Licht (Paket `light`)

Stand 2026-12-28. Plan 17.20. Alles hier kann nur der GPU-Renderer; das CPU-Licht ist eingefroren (ADR 0014). Die Tests stehen in
`gpu_scene3d_light.rs` (Vulkan und D3D12). Mit `KNORKE_LOOK=1` schreiben sie Bilder nach `target/look`.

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
  hat, auf 0,01 genau. Im Dunst wechseln sich helle und dunkle Balken ab. Eine unbekannte Textur oder Größe 0 lässt das Bild bitgleich.
- **Grenzen:** Flächen, Dunst und Meer zeigen die Masken (das Meer die der Sonne nur in Grau), Partikel nicht. Das Dia liegt quadratisch auf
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
  gespiegelten Stelle, so breit und mit 0,89 statt 0,90 so hell, wie sie ist.
- **Grenzen:** Der Schatten hat harte Kanten wie bei einem Punkt. Was die Scheibe selbst darstellt, muss hinter dem Licht liegen, sonst wirft
  es Schatten. Partikel und Dunst rechnen mit dem Raumwinkel statt der genauen Form. Ein Dia passt nicht davor.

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
  alles.
