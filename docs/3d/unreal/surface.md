# Reichere Oberflächen

Paket `surface` der Arbeitsliste aus [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Aufbau wie [3D-3 C16 bis C22](../3d-3-gpu-licht.md). Alles gibt es nur auf der GPU, und ohne Angabe ändert sich kein Bildpunkt.

## Normal-Maps überall

Stand 2026-12-28.

- **Angabe:** `Textures::set_relief` wie bisher. Es wirkt jetzt auf jedes Netz und jedes Raster, auch auf durchsichtige, und auf Pixel-Texturen. Vorher ging es nur mit weichen Texturen auf Netzen mit Normalen je Punkt.
- **Verfahren** (`scene3d_relief.hlsli`): Wie u und v in der Welt laufen, folgt aus der Änderung zum Nachbarpixel, also ohne Tangenten in den Daten. Die Karte wird gelesen wie ihre Textur: gemischt oder Texel für Texel, mit derselben Wahl der Verkleinerung.
- **Schatten** fallen auf die ebene Fläche, nicht auf das Relief, sonst beschattet sie sich selbst. Was der Fläche im Rücken liegt, beleuchtet auch ihr Relief nicht.
- **Test** (`a_normal_map_leans_every_surface`, Vulkan und D3D12): deckendes, rundes und durchsichtiges Netz und Raster, je weich und pixelig. Nach rechts oder oben geneigt wird die Wand heller, andersherum dunkler. Zwischen zwei Texeln ist die Kante hart. Hat eine andere Textur der Szene die Karte, ist das Bild bitgleich.
- **Grenzen:** Aufsteller, die sich zum Auge drehen, haben kein Relief. Pixel-Texturen flimmern in der Ferne, wenn Textur und Karte keine kleineren Stufen haben.
