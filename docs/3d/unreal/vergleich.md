# Vergleich mit dem Sun Temple

Auftrag Manuel, 2026-12-28: ein freies Projekt von Epic in Knorke zeigen und danach bauen, was fehlt.

**Szene:** Unreal Engine Sun Temple, Open Research Content Archive (ORCA), Epic Games 2017, [CC BY-NC-SA 4.0](https://developer.nvidia.com/ue4-sun-temple). Nicht kommerziell, deshalb liegt nichts davon im Repository, auch kein Bild. Sie steht lokal unter `target/sun-temple`.

**Vorlage:** die vier Bilder aus dem Paket. Vermutlich stammen sie aus Falcor von NVIDIA, nicht aus Unreal: Das Paket bringt eine Szenendatei dafür mit.

## Umwandeln

1. FBX in Blender laden, Bilder von DDS nach PNG (1024²) wandeln, als eine GLB ausgeben. Glanz und Metall liegen wie bei glTF in Grün und Blau.
2. Lampen, Kamerafahrt und Himmel stehen in der FBX und in den Dateien daneben.
3. Die Kameras der vier Bilder sind nicht angegeben. Sie sind aus Punkten berechnet, die man im Bild und im Modell wiederfindet (Abweichung meist wenige Pixel). Die Sonne folgt aus dem Schatten der Statue in Bild 1.
4. `cargo run --release -p knorke-integration --features gpu,pixel,sdl-build-static --example sun_temple -- target/sun-temple <Zielordner>`

**Geschätzt** sind die Stärken von Sonne, Himmel, Lampen und Glut. Das Paket nennt sie in Einheiten seines eigenen Renderers. Gleiche Helligkeit beweist also nichts; verglichen werden Formen, Schatten, Glanz und wohin das Licht kommt.

## Was fehlte

| Lücke | Wirkung im Bild | Stand |
|---|---|---|
| Rauheit, Metall und Falten nur als eine Zahl je Textur | Gold und Marmor sahen gleich aus | erledigt: [surface](surface.md#rauheit-metall-und-falten-aus-einem-bild) |
| Licht endete bei Weiß | Sonne erhellte den Raum kaum | erledigt: [light](light.md#licht-über-weiß) |
| Lampen nahmen zu sanft ab | ganze Räume gelb | erledigt: [light](light.md#lampen-deren-licht-wie-echtes-abnimmt) |
| Licht von Ort zu Ort sickert durch Wände, wirft nur einmal zurück | Tageslicht im geschlossenen Gang, dunkle Halle | in Arbeit: Strahlen durch die Szene |
| Sonnenschatten fern grob, überall gleich weich | gezackte Ränder | in Arbeit |
| Glättung über die Zeit, Hochskalieren | Flimmern in Bewegung | in Arbeit |
| Scharfe Texturen im flachen Blick, Kompression, Nachladen | Boden verwaschen, viel Grafikspeicher | in Arbeit |
