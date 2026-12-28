# Schatten und Licht aus der Tiefe des Bildes

Paket `shade` aus der Arbeitsliste in [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Alle Angaben gelten nur für den GPU-Renderer und sind im Standard aus. Test für alles: `gpu_scene3d_shade.rs` auf Vulkan und D3D12, mit `KNORKE_LOOK=1` schreibt er Bilder nach `target/look`.

**Gemeinsamer Weg (`renderer/relight.rs`):** Die Programme der Flächen kennen die Tiefe des fertigen Bildes nicht. Deshalb beleuchtet `scene3d_relight.frag` nach den opaken Flächen jedes Pixel noch einmal, einmal mit allem Licht und einmal mit dem, was übrig bleibt, und multipliziert das Bild mit dem Verhältnis. Es liest dieselbe Lichttabelle und dieselben Schattenkarten wie die Flächen. Die Normalen kommen aus dem zweiten Ziel der opaken Programme, das es für die Konturen schon gab. Auf matten Flächen ist das genau, sonst nah dran: Was eine Fläche spiegelt, wird im selben Verhältnis dunkler wie ihr Streulicht. Unter Nebel gibt ein zweiter Zeichenaufruf den Anteil des Nebels zurück.

**Kosten des gemeinsamen Wegs:** Das zweite Ziel hat 16 Byte je Pixel, bei 3840×2160 sind das 127 MiB.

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
