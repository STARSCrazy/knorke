# Schatten und Licht aus der Tiefe des Bildes

Paket `shade` aus der Arbeitsliste in [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Alle Angaben gelten nur für den GPU-Renderer und sind im Standard aus. Test für alles: `gpu_scene3d_shade.rs` auf Vulkan und D3D12, mit `KNORKE_LOOK=1` schreibt er Bilder nach `target/look`.

**Gemeinsamer Weg (`renderer/relight.rs`):** Die Programme der Flächen kennen die Tiefe des fertigen Bildes nicht. Deshalb beleuchtet `scene3d_relight.frag` nach den opaken Flächen jedes Pixel noch einmal, einmal mit allem Licht und einmal mit dem, was übrig bleibt, und multipliziert das Bild mit dem Verhältnis. Es liest dieselbe Lichttabelle und dieselben Schattenkarten wie die Flächen. Die Normalen kommen aus dem zweiten Ziel der opaken Programme, das es für die Konturen schon gab. Auf matten Flächen ist das genau, sonst nah dran: Was eine Fläche spiegelt, wird im selben Verhältnis dunkler wie ihr Streulicht. Unter Nebel gibt ein zweiter Zeichenaufruf den Anteil des Nebels zurück. Vorher und nachher gehen durch dieselbe Farbänderung (`Look`) wie das Bild, damit in einem Bild ohne Farben auch der Schatten keine bekommt. Billboards beleuchtet jede Lampe von vorn, auch hier; ihre Lampen zählen dabei als frei, weil der Schatten an der Achse des Billboards hängt, die das Bild nicht kennt. Steht eins im Schatten einer Lampe, ändert sich sein Licht deshalb zu wenig.

**Speicher:** Das zweite Ziel hat 16 Byte je Pixel, bei 3840×2160 sind das 127 MiB.

**Kosten:** Mehrzeit gegenüber demselben Bild ohne die Angabe, Median aus 200 Bildern, RX 6700 XT, 2026-12-28, Release, Zeit von `prepare` bis zum fertigen Bild (`cost_of_large_pictures` in `gpu_scene3d_shade.rs`). Auf dem Rechner liefen dabei andere Builds. Vulkan / D3D12 in ms:

| Angabe | 1920×1080 | 3840×2160 |
|---|---|---|
| dunkle Ecken wie bisher | 0,85 / 0,75 | 3,38 / 3,00 |
| in halber Größe | 0,43 / 0,42 | 1,83 / 1,83 |
| mit Dicke | 1,27 / 1,15 | 4,97 / 4,55 |
| mit Dicke in halber Größe | 0,50 / 0,47 | 1,97 / 1,90 |
| nur auf dem Umgebungslicht | 0,97 / 0,91 | 3,82 / 3,60 |
| Kontaktschatten | 0,39 / 0,36 | 1,46 / 1,36 |
| zehn Kapseln | 0,78 / 1,02 | 3,06 / 4,06 |
| weitergegebenes Licht | 1,62 / 1,69 | 8,20 / 8,29 |

## Kontaktschatten

Stand 2026-12-28.

- **Angabe:** `Options3d::contact_shadows = Some(Reichweite)` in Welteinheiten, 0,3 ist etwa eine Handbreit. Nur mit `lighting`.
- **Verfahren:** `scene3d_contact.frag` geht von jedem Pixel zur Sonne und zur Lampe, die dort am stärksten ist, je 12 Schritte durch den Tiefenpuffer, die ersten kurz. In einem Block von 4×4 Pixeln beginnt jeder Weg woanders, gemittelt wird über den Block. Weggenommen wird nur das Licht dieser beiden und nur, wo die Schattenkarte es durchlässt.
- **Test:** Hinter einem Kiesel von 8 cm bleibt genau das Umgebungslicht. Die Sonnenseite, der ferne Boden und die Umgebung einer Platte, die weit vor dem Boden hängt, sind bitgleich zu ohne. Im Schatten der Karte kommt kein zweiter dazu. Von zwei Lampen geht nur das Licht der stärkeren. Im Nebel stimmt die Mischung.
- **Grenzen:** Was das Bild nicht zeigt, wirft keinen Schatten. Ein Ding gilt als halb so tief wie die Reichweite; steht es weiter vor dem Weg zum Licht, lässt es das Licht durch. Im letzten Drittel der Reichweite und am Bildrand läuft der Schatten aus. Einzelne Haare bekommen keinen.

## Dunkle Ecken nur auf dem Umgebungslicht

Stand 2026-12-28.

- **Angabe:** `AmbientOcclusion::ambient_only = true`. Standard `false` = wie bisher über allem Licht, bitgleich.
- **Verfahren:** Die Karte der dunklen Ecken ist dieselbe. Statt sie über das Bild zu legen, nimmt der gemeinsame Weg sie nur vom Umgebungslicht weg (Umgebung, Himmel oder Sonde).
- **Test:** In einer Ecke mit senkrechter Sonne behält der Boden die volle Sonne und verliert genau den alten Anteil am Umgebungslicht. Die Wand, die keine Sonne bekommt, ist gleich dunkel wie vorher. Ohne Sonne sind beide Wege gleich.
- **Grenzen:** Ohne `lighting` gibt es kein Umgebungslicht für sich, dann liegt der Schatten wie bisher über allem.

## Kapselschatten

Stand 2026-12-28.

- **Angabe:** `Scene3d::capsules`, je `Capsule { a, b, radius, soft }`: zwei Enden, Radius und wie schnell der Schatten der Sonne weich wird. `soft = 0` lässt die Sonne aus, wenn die Figur schon in die Schattenkarte wirft. Eine Figur braucht etwa zehn. Nur mit `lighting`.
- **Verfahren:** `scene3d_capsule.hlsli` rechnet je Pixel und Kapsel eine Formel, ohne Zufall und ohne Rauschen. Für das Umgebungslicht ist das eine Kugel oder ein dünner Stab über der Fläche, für die Sonne ein Streifen vor einer unscharfen Scheibe. Was weniger als 0,4 % nimmt, zählt nicht; weiter weg wird die Kapsel übersprungen.
- **Test:** Eine Kugel mit Radius r in Höhe h nimmt dem Boden r²·h/l³, ein langer Stab r/h, beides auf 0,003 genau. Der Sonnenschatten ist in der Mitte voll, am Umriss halb und jenseits des Saums null. Die eigene Haut bleibt auf 0,01 gleich, das Nachbarglied wird dunkler. Eine Kapsel unter dem Boden, weit weg oder ohne Radius ändert kein Bit.
- **Grenzen:** Jedes Pixel prüft jede Kapsel. Kapseln derselben Figur multiplizieren sich, wo sie sich überdecken, ist es etwas zu dunkel. Lampen werfen keinen Kapselschatten. Mit Schattenkarte und `soft > 0` zusammen verliert ein Pixel im Halbschatten doppelt. Die Bilder der Sonde entstehen ohne Kapseln.

## Dicke der Dinge in den dunklen Ecken

Stand 2026-12-28.

- **Angabe:** `AmbientOcclusion::thickness` in Welteinheiten, etwa so dick wie ein Arm oder ein Stuhlbein. Standard 0 = endlos wie bisher, bitgleich.
- **Verfahren:** Jeder Punkt, den ein Pixel in seiner Umgebung findet, sperrt nur den Winkel zwischen seiner Vorderseite und der gedachten Rückseite. Damit sich mehrere davon richtig überdecken, ist die Halbscheibe in 32 Teile mit gleich viel Licht geteilt, ein Bit je Teil.
- **Test:** Eine Stange von 4 cm steht 40 cm vor einer Wand. Direkt daneben verliert die Wand ohne Dicke 19 % ihres Lichts, mit 5 cm Dicke unter 1 % (nach Formel wären es etwa 5 %). Mit 40 cm bleibt die Ecke zwischen Boden und Wand so dunkel wie bisher.
- **Grenzen:** Auch Wände gelten als so dick. Mit 5 cm verliert die Ecke 30 % statt 38 %. Sehr dünne Dinge fallen zwischen die vier Schritte und schatten dann etwas zu wenig.

## Dunkle Ecken in halber Größe

Stand 2026-12-28.

- **Angabe:** `AmbientOcclusion::half_size = true`, Standard `false`, bitgleich.
- **Verfahren:** Der erste Durchgang läuft für jedes zweite Pixel in Breite und Höhe und merkt sich die Tiefe dazu. Beim Auftragen nimmt jedes volle Pixel die 4×4 Werte um sich, die auf seiner Fläche liegen. Liegt keiner darauf, zählt der in der Tiefe nächste.
- **Test:** Im Mittel weicht das Bild um weniger als 0,004 ab, 97,5 % der Pixel um höchstens 0,04 (linear, Bild 320×200).
- **Grenzen:** Der Schatten ist am Fuß von Wänden etwas weicher.

## Licht, das Flächen weitergeben

Stand 2026-12-28.

- **Angabe:** `Options3d::bounce = Some(Bounce { reach, strength })`, Standard 2 Einheiten und 1. Nur mit `lighting`.
- **Verfahren:** `scene3d_bounce.frag` läuft in einem Viertel der Breite und Höhe. Jeder Punkt schickt 8 Strahlen in den Halbraum über sich, je 24 Schritte durch den Tiefenpuffer, und nimmt die Farbe, die das opake Bild am Treffer hat, ohne den Nebel davor und ohne die Tönung des `Look`. Zeigt der Treffer dem Strahl seine Rückseite, gilt er als dunkel. Vier Fünftel kommen vom letzten Bild, über die letzte Ansicht wiedergefunden und bei anderer Tiefe verworfen. Der gemeinsame Weg verteilt die Werte über 4×4 Punkte derselben Fläche und rechnet sie zum Licht dazu, vor den Lichtstufen. Gesammelt wird aus dem Bild ohne dieses Licht, es kann sich also nicht aufschaukeln.
- **Leuchtende Flächen:** Bänder mit `Finish::Glow` und Texturen mit `Glow` geben Licht ab, bleiben selbst aber bitgleich, ebenso opake Partikel. Die Programme merken sie mit einer doppelt langen Normalen im zweiten Ziel vor.
- **Test:** Eine rote Wand in der Sonne färbt den Boden davor bis 0,6 Einheiten Abstand auf 10 % genau so stark, wie es die Formel für ein Rechteck verlangt, bei 0,9 auf 20 %. Nach 60 weiteren Bildern ist es nicht mehr geworden. Geht die Sonne aus, sind nach 10 Bildern höchstens 13 % übrig. Hinter einem Schirm kommt kein Rot an, von einer schwarzen Wand im weißen Nebel kein Weiß. Halb so heller `Look`, halb so helles Bild. `take_probe` dazwischen stört nicht. Nach einem Schritt der Kamera bleibt das Licht an seiner Stelle.
- **Grenzen:** Nur was das Bild zeigt, gibt Licht ab; dreht sich die Kamera weg, verschwindet es. Eine Fläche ganz ohne Licht bleibt schwarz, weil das Bild ihre Farbe dann nicht verrät. Das Licht geht einmal weiter, nicht mehrmals. Haare bekommen keines. Von Bild zu Bild schwankt es im quadratischen Mittel um 0,0035 (linear), einzelne Pixel um bis zu 0,03. Bei großer Reichweite treten die Strahlen über schmale Dinge hinweg: In 0,9 Einheiten Abstand von der Wand des Tests fehlen im Mittel über 40 Bilder 14 % mit Reichweite 2,5 und 30 % mit 5.
