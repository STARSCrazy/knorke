# Himmel, Wolken und Nebel

Stand 2026-12-28. Alles gilt nur für den GPU-Renderer und nur mit `lighting`. Aus (`None` oder leer) heißt: kein Durchgang, gleiches Bild, keine Kosten.

## Luft

- **Angabe:** `Sky::air = Some(Air { to_sun, strength, haze, ground })`. Mittags ist der Himmel blau, abends rot, nachts dunkel, und am Horizont wird er heller. `haze` gibt den Dunst an (1 klar, 10 diesig). `strength` hebt den Himmel gegenüber der Sonne an: Mit 1 wie in der Natur wirkt er ohne Belichtung zu dunkel, Vorgabe ist 4.
- **Sonne:** Ohne `to_sun` gilt die Richtung der Sonne in der Szene. Steht dort nachts der Mond oder hält der Host das Licht über dem Horizont, gibt er die echte Richtung an.
- **Verfahren:** Hillaire, „A Scalable and Production Ready Sky and Atmosphere Rendering Technique“ (EGSR 2020): Moleküle, Staub und Ozon um eine runde Erde, einfach gestreutes Licht entlang des Strahls, mehrfach gestreutes aus einer kleinen Tabelle.
  - `knorke_scene3d::air::AirTables` rechnet auf der CPU zwei Tabellen (96×24 und 32×12), neu nur bei anderem Dunst oder anderer Bodenfarbe.
  - `scene3d_air_table.frag` zeichnet daraus den ganzen Himmel in 192×128 Punkte, neu nur bei anderer Sonne, anderer Luft oder 10 m Höhenunterschied.
  - `scene3d_air.frag` legt ihn mit Sonnenscheibe und flachen Wolken hinter alles. Das Meer spiegelt dieselbe Tabelle.
  - `scene3d_haze.frag` legt die Luft vor ferne Dinge und das Meer.
- **Licht passend zum Himmel:** `AirTables::light(Höhe, Sonne)` nennt die Farbe der Sonne am Boden sowie Zenit, Horizont und Boden. `air::bright` macht daraus Farbe und Stärke für `Sun` und das Umgebungslicht, `Environment::under` die Umgebung.
- **Nacht:** Hintergrund, Verlauf und Kulissen (Sterne) scheinen durch, sobald der Himmel dunkel wird. Am Tag gehen sie unter.
- **Umgebungsbild:** `take_probe` und `take_light` nehmen den Himmel mit auf, ohne Sonnenscheibe und Wolken.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Der Shader trifft die Rust-Funktion bei vier Sonnenständen in je fünf Richtungen auf 3 % genau. Ein schwarzes Brett in 30 m bleibt schwarz, in 20 km wird es blau. Der Hintergrund zeigt sich nur nachts. Danach ausgeschaltet ist das Bild bitgleich. In `air.rs`: Mittag blau, Abend rot, Nacht dunkel, Dunst bleicht den Horizont, Tabelle gegen Summe.
- **Grenzen:** y = 0 ist der Meeresspiegel, eine Einheit ein Meter. Durchsichtige Flächen bekommen keinen Dunst der Ferne. Berge werfen keinen Schatten in die Luft. Ein Mond fehlt, den stellt eine Kulisse. Die Brechung am Horizont fehlt.

## Sonnenstand an einem Ort

- **Angabe:** `knorke_integration::daylight::sun_at(Breite, Länge, (Jahr, Monat, Tag), Minuten in Weltzeit)` nennt die Richtung zur Sonne (x Ost, y oben, z Süd). `DayCycle::under(Richtung)` macht daraus das Licht des Augenblicks mit den Farben des Tageslaufs, `Air::to_sun` den passenden Himmel.
- **Verfahren:** Meeus, „Astronomical Algorithms“ (1998), Kapitel 7, 12, 13 und 25, die Fassung mit geringer Genauigkeit.
- **Test** (`daylight.rs`): das Beispiel des Solar Position Algorithm von NREL (17.10.2003, Golden, Colorado: 39,872° hoch, 194,340° im Azimut) auf 0,02°, Beispiel 25.a von Meeus und das Äquinoktium vom 20.3.2000 auf 0,01°, dazu Sydney im Juni: Mittagssonne im Norden.
- **Grenzen:** Die Brechung der Luft fehlt; am Horizont steht die Sonne deshalb ein halbes Grad zu tief. Der Mond ist kein echter: Er steht nachts der Sonne gegenüber, als wäre immer Vollmond.

## Bild als Himmel

- **Angabe:** `Sky::picture = Some(SkyPicture { texture, turn, brightness })`: ein Rundumbild (doppelt so breit wie hoch) anstelle von Hintergrund, Verlauf und gerechnetem Himmel. `turn` dreht es, `brightness` hellt es auf. Sonnenscheibe und flache Wolken von `Sky` liegen darüber.
- **Helligkeit über Weiß:** `read_hdr` liest Radiance-Bilder (`.hdr`). Der Texturspeicher kennt nur vier Bytes je Bildpunkt, und genau so viel braucht das Format (Rot, Grün, Blau, gemeinsamer Exponent, `Texture::radiance`). Es geht also nichts verloren.
- **Licht der Szene:** `take_probe` nimmt das Bild mit auf. Die Tabelle der Probe endet aber bei Weiß: Was heller ist, zählt dort als Weiß. Eine sehr helle Sonne im Bild gehört deshalb zusätzlich als `Sun` in die Szene.
- **Neben den Kulissen:** Ein Band von `Backdrops` kann auch rundum gehen, liest aber den nächsten Bildpunkt, kennt keine Helligkeit über Weiß und liegt in Schichten. Es bleibt der Weg für Pixelgrafik und Teile des Himmels.
- **Verfahren:** `scene3d_sky_picture.frag` ist `scene3d_sky.frag` mit dem Bild als Grund, gemischt aus vier Bildpunkten der passenden Verkleinerungsstufe.
- **Test** (`gpu_scene3d_air.rs`, Vulkan und D3D12): Der Norden zeigt die Bildmitte, nach einer Vierteldrehung das Viertel daneben bei halber Helligkeit. Ein Brett davor verdeckt es. Ein `.hdr` mit vierfachem Weiß kommt vierfach an. Ein Brett nach Süden bekommt über die Probe das Blau des Südens. Der Leser hat eigene Tests in `hdr.rs`.
- **Grenzen:** Das Meer spiegelt Hintergrund und Verlauf, nicht das Bild. `.hdr` nur mit Zeilen von oben nach unten und ohne die Lauflängen von vor 1991.
