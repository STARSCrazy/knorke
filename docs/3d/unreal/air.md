# Himmel, Wolken und Nebel

Stand 2026-12-28. Alles gilt nur für den GPU-Renderer und nur mit `lighting`. Aus (`None` oder leer) heißt: kein Durchgang, gleiches Bild, keine Kosten.

## Luft

- **Angabe:** `Sky::air = Some(Air { to_sun, strength, haze, ground })`. Mittags ist der Himmel blau, abends rot, nachts dunkel, und am Horizont wird er heller. `haze` gibt den Dunst an (1 klar, 10 diesig). `strength` hebt den Himmel gegenüber der Sonne an: Mit 1 wie in der Natur wirkt er ohne Belichtung zu dunkel, Vorgabe ist 4.
- **Sonne:** Ohne `to_sun` gilt die Richtung der Sonne in der Szene. Steht dort nachts der Mond oder hält der Host das Licht über dem Horizont, gibt er die echte Richtung an.
- **Verfahren:** Hillaire, „A Scalable and Production Ready Sky and Atmosphere Rendering Technique“ (EGSR 2020): Moleküle, Staub und Ozon um eine runde Erde, einfach gestreutes Licht entlang des Strahls, mehrfach gestreutes aus einer kleinen Tabelle.
  - `knorke_scene3d::air::AirTables` rechnet auf der CPU zwei Tabellen (96×24 und 32×12), neu nur bei anderem Dunst oder anderer Bodenfarbe.
  - `scene3d_air_table.frag` zeichnet daraus den ganzen Himmel in 192×128 Punkte, neu nur bei anderer Sonne, anderer Luft oder 10 m Höhenunterschied.
  - `scene3d_air.frag` legt ihn mit Sonnenscheibe und flachen Wolken hinter alles. Das Meer spiegelt dieselbe Tabelle.
  - `scene3d_haze.frag` legt die Luft vor ferne Dinge und das Meer. Die ersten Meter (48 bei klarer Luft, 17 bei `haze` 10) lässt er weg: Dort sieht man sie kaum, und die Nähe kostet nichts.
- **Licht passend zum Himmel:** `AirTables::light(Höhe, Sonne)` nennt die Farbe der Sonne am Boden sowie Zenit, Horizont und Boden. `air::bright` macht daraus Farbe und Stärke für `Sun` und das Umgebungslicht, `Environment::under` die Umgebung.
- **Nacht:** Hintergrund, Verlauf und Kulissen (Sterne) scheinen durch, sobald der Himmel dunkel wird. Am Tag gehen sie unter.
- **Umgebungsbild:** `take_probe` und `take_light` nehmen den Himmel mit auf, ohne Sonnenscheibe und Wolken.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Der Shader trifft die Rust-Funktion bei vier Sonnenständen in je fünf Richtungen auf 3 % genau. Ein schwarzes Brett in 30 m bleibt schwarz, in 20 km wird es blau. Schwarzer Boden gegen eine tiefe Sonne zeigt keine Kante, wo die Luft anfängt. Der Hintergrund zeigt sich nur nachts. Danach ausgeschaltet ist das Bild bitgleich. In `air.rs`: Mittag blau, Abend rot, Nacht dunkel, Dunst bleicht den Horizont, Tabelle gegen Summe.
- **Grenzen:** y = 0 ist der Meeresspiegel, eine Einheit ein Meter. Durchsichtige Flächen bekommen keinen Dunst der Ferne. Berge werfen keinen Schatten in die Luft. Ein Mond fehlt, den stellt eine Kulisse. Die Brechung am Horizont fehlt.

## Sonnenstand an einem Ort

- **Angabe:** `knorke_integration::daylight::sun_at(Breite, Länge, (Jahr, Monat, Tag), Minuten in Weltzeit)` nennt die Richtung zur Sonne (x Ost, y oben, z Süd). `DayCycle::under(Richtung)` macht daraus das Licht des Augenblicks mit den Farben des Tageslaufs, `Air::to_sun` den passenden Himmel.
- **Verfahren:** Meeus, „Astronomical Algorithms“ (1998), Kapitel 7, 12, 13 und 25, die Fassung mit geringer Genauigkeit.
- **Test** (`daylight.rs`): das Beispiel des Solar Position Algorithm von NREL (17.10.2003, Golden, Colorado: 39,872° hoch, 194,340° im Azimut) auf 0,02°, Beispiel 25.a von Meeus und das Äquinoktium vom 20.3.2000 auf 0,01°, dazu Sydney im Juni: Mittagssonne im Norden.
- **Grenzen:** Die Brechung der Luft fehlt; am Horizont steht die Sonne deshalb ein halbes Grad zu tief. Der Mond ist kein echter: Er steht nachts der Sonne gegenüber, als wäre immer Vollmond.

## Bild als Himmel

- **Angabe:** `Sky::picture = Some(SkyPicture { texture, turn, brightness })`: ein Rundumbild (doppelt so breit wie hoch) anstelle von Hintergrund, Verlauf und gerechnetem Himmel. `turn` dreht es, `brightness` hellt es auf. Sonnenscheibe und flache Wolken von `Sky` liegen darüber.
- **Helligkeit über Weiß:** `read_hdr` liest Radiance-Bilder (`.hdr`). Der Texturspeicher kennt nur vier Bytes je Bildpunkt, und genau so viel braucht das Format (Rot, Grün, Blau, gemeinsamer Exponent, `Texture::radiance`). Beim Lesen geht also nichts verloren. Ins Bild kommt höchstens das 30000-Fache von Weiß, weil ein Gleitkommawert mit 16 Bit nicht viel weiter reicht.
- **Licht der Szene:** `take_probe` nimmt das Bild mit auf. Die Tabelle der Probe endet aber bei Weiß: Was heller ist, zählt dort als Weiß. Eine sehr helle Sonne im Bild gehört deshalb zusätzlich als `Sun` in die Szene.
- **Neben den Kulissen:** Ein Band von `Backdrops` kann auch rundum gehen, liest aber den nächsten Bildpunkt, kennt keine Helligkeit über Weiß und liegt in Schichten. Es bleibt der Weg für Pixelgrafik und Teile des Himmels.
- **Verfahren:** `scene3d_sky_picture.frag` ist `scene3d_sky.frag` mit dem Bild als Grund, gemischt aus vier Bildpunkten der passenden Verkleinerungsstufe.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Der Norden zeigt die Bildmitte, nach einer Vierteldrehung das Viertel daneben bei halber Helligkeit. Ein Brett davor verdeckt es. Ein `.hdr` mit vierfachem Weiß kommt vierfach an, eines mit einer viel zu hellen Sonne bleibt endlich. Danach ausgeschaltet ist das Bild gleich. Ein Brett nach Süden bekommt über die Probe das Blau des Südens. Der Leser hat eigene Tests in `hdr.rs`.
- **Grenzen:** Das Meer spiegelt Hintergrund und Verlauf, nicht das Bild. `.hdr` nur mit Zeilen von oben nach unten und ohne die Lauflängen von vor 1991.

## Wolken mit Körper

- **Angabe:** `Sky::thick = Some(Clouds { from, to, cover, size, density })`: Haufen in einer Schicht zwischen zwei Höhen. `cover` ist ungefähr der bedeckte Anteil des Himmels, `size` die Breite eines Haufens, `Sky::drift` der Wind. Das Auge darf darunter, darin und darüber sein.
- **Verfahren:** Schneider, „The Real-Time Volumetric Cloudscapes of Horizon Zero Dawn“ (SIGGRAPH 2015).
  - `scene3d_cloud_noise.frag` zeichnet einmal einen Würfel aus 64³ Punkten, der sich nahtlos wiederholt, als 64 Scheiben in einer Textur.
  - `scene3d_clouds.frag` geht für jeden Punkt des auf ein Viertel verkleinerten Bildes in höchstens 48 Schritten durch die Schicht, mit versetztem Start. Fünf Schritte zur Sonne sagen, wie viel Licht ankommt. Licht geht vor allem nach vorn weiter, deshalb leuchten dünne Ränder vor der Sonne.
  - `scene3d_cloud_lay.frag` verteilt das auf das Bild und achtet dabei auf die Kanten in der Tiefe. Der Zusatz gegenüber dem Durchgang des Nebels: Das Mittel wandert mit dem Bildpunkt mit, sonst hätten Wolkenränder Stufen von 4 Punkten. Und wo kein Punkt der Karte so weit weg ist wie der des Bildes (flaches Land vor dem Horizont), zählt der nächste, sonst lägen die Wolken des Himmels auf dem Land. Nahe Punkte der Karte zählen am meisten, so bleiben die Ränder scharf; Nebelbänke behalten das breite Mittel (`scene3d_smooth_lay.frag`), weil bei ihnen sonst das Muster der Starts durchkommt.
  - Trifft ein Strahl auf eine Wolke, wird ihr Rand zwischen den letzten beiden Schritten gesucht. Sonst zeigte er den Abstand der Schritte.
- **Licht:** Mit `Sky::air` kommt die Sonne so gefärbt an, wie sie in der Höhe der Wolken ist, und ferne Wolken verschwinden in der Luft. Ohne Luft gelten die Sonne der Szene, der Verlauf und der Hintergrund.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Bei halber Bedeckung ändert sich ein Teil des Himmels, bei voller alles, bei 0 nichts (bitgleich). Die Wolken ziehen. Ein Brett davor bleibt bitgleich, und das Land bis an den Horizont bleibt frei. Eine Welle an der Linse nimmt sie nicht vom Himmel. Eine geschlossene Decke ist von oben heller als von unten.
- **Grenzen:** Die Wolken werfen keinen Schatten auf das Land. Meer, Spiegelungen und die Umgebungsbilder zeigen sie nicht. Durchsichtige Flächen liegen immer davor. Weiter als 30 km wird die Schicht nicht durchlaufen, weiter als 150 km nicht gezeichnet. Steht das Auge in einer Wolke, sind ihre Ränder gekörnt, und in den fernsten sieht man schwach das Muster der versetzten Starts. Ist die Linse halb unter Wasser, fehlt vor dem Meer die Luft; ganz darunter entfallen Luft und Wolken.

## Nebelbänke

- **Angabe:** `Scene3d::fogs` ist eine Liste von `FogBank { at, half, round, soft, density, color, glow }`, höchstens 32 zählen: Ellipsoide oder Kästen mit weichem Rand, eigener Farbe (weiß Nebel, dunkelgrau Rauch) und eigenem Leuchten. Sie brauchen keinen allgemeinen Nebel, vertragen sich aber mit ihm.
- **Verfahren:** `scene3d_fogs.frag` ist der Durchgang des Nebels (`scene3d_mist.frag`) mit den Bänken darin. Je Strahl zählen nur die Bänke, die er trifft. Ohne allgemeinen Nebel gehen die 32 Schritte nur durch die Strecke von der ersten bis zur letzten Bank, und Strahlen ohne Bank kosten fast nichts. Sonne und Lampen leuchten hinein und werden wie im Nebel von Schatten aufgehalten.
- **Regler:** Wie viel Licht nach vorn geht, wie stark Lampen zeichnen und wie fleckig der Nebel ist, kommt aus `Options3d::mist`, ohne ihn aus dessen Vorgabe.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Ein Kasten von 4 Einheiten Dicke und Dichte 0,5 verdeckt und leuchtet auf 0,01 genau nach dem Beerschen Gesetz, das Ellipsoid in der Mitte ebenso. Daneben bleibt das Bild gleich. Ein Brett davor verdeckt sie, der Schatten eines Bretts fällt hinein. Mit allgemeinem Nebel bleibt der Rest des Bildes, wie er war, und der Nebel endet an seiner Reichweite, auch wenn eine Bank dahinter liegt. Eine leere Liste ist bitgleich.
- **Grenzen:** Durchsichtige Flächen liegen immer davor und bleiben klar. In den Bildern der Sonde fehlen die Bänke. Das eigene Leuchten beleuchtet nichts anderes. Liegen Bänke weit hintereinander, werden die Schritte grob. Die Umgebungsbilder (`take_probe`) sehen die Bänke mit, die Ansichten von `Inspect` nicht. Nur mit `lighting`.

## Kosten

Einmal gemessen: RX 6700 XT, 2026-12-28, 1920×1080, Debug-Build, ein Bild vom Aufzeichnen bis zum Warten auf die GPU, unteres Viertel aus 150 Bildern, während andere Programme die Karte mitbenutzten. Szene: Boden und zwölf Türme.

| | Vulkan | D3D12 |
|---|---|---|
| ohne Himmel | 0,19 ms | 0,20 ms |
| mit Luft | 0,39 ms | 0,44 ms |
| dazu Wolken (Vorgabe), neu gemessen im Release-Build | 0,84 ms (4K: 2,65 ms) | 0,97 ms (4K: 3,16 ms) |
| dazu geschlossene Decke | 0,89 ms | 1,00 ms |
| Luft und 8 Nebelbänke | 0,67 ms | 0,72 ms |
| Luft und 32 Nebelbänke | 0,78 ms | 0,92 ms |
