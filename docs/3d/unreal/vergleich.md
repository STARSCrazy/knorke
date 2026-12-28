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
| Licht von Ort zu Ort sickert durch Wände, wirft nur einmal zurück | Tageslicht im geschlossenen Gang, dunkle Halle | offen: [Strahlen durch die Szene](#offen) |
| Sonnenschatten fern grob, überall gleich weich | gezackte Ränder | erledigt: [shadows](shadows.md) |
| Glättung über die Zeit, Hochskalieren | Flimmern in Bewegung | erledigt: [temporal](temporal.md) |
| Scharfe Texturen im flachen Blick, Kompression, Nachladen | Boden verwaschen, viel Grafikspeicher | erledigt: [textures](textures.md) |

## Offen

- **Licht und Spiegelbilder aus Strahlen.** Versucht am 2026-12-28 mit Strahlen, die ein Shader durch einen Baum aus Dreiecken verfolgt, dazu Sonden im Raum und Strahlen je Pixel für Spiegel. Auf Wunsch von Manuel nicht übernommen, weil es zu weit von fertig war. Der letzte Stand war Commit `901b28e0`.
  - *Was ging:* Fehler gegen den Path Tracer im geschlossenen Raum 2,6 % statt 53 %, im Hof 1,1 % statt 5,6 %. Im Tempel war das Tageslicht im geschlossenen Gang weg.
  - *Was nicht ging:* ein Gang mit Knick lag 29 % daneben (Ziel 15 %), die Halle blieb zu dunkel, die Statue in Bild 1 wurde zu hell. Es kostete im Tempel grob 31 bis 109 ms je Bild statt 24 bis 40 (RX 6700 XT, 1200×643, Rechner nebenher belegt).
  - *Beim nächsten Versuch zuerst:* die Kosten der Spiegelstrahlen je Pixel messen. Sie sind vermutlich der größte Posten.
- **Was die Bilder vom 2026-12-28 noch zeigen** (alles eingeschaltet, 27 bis 30 ms je Bild bei 1200×643, RX 6700 XT, ohne den ersten Ort, der die Programme baut):
  - Bild 1: Die Statue ist hell silbern statt fast schwarz. Ursache unbekannt.
  - Bild 2: Die Halle ist viel zu dunkel, es fehlt mehrfach zurückgeworfenes Licht.
  - Bild 3: Tageslicht sickert durch die Wand, und in der Mitte steht ein dunkler Streifen zwischen zwei Lichtorten.
  - Bild 4: Himmel und Unterseiten sind zu dunkel, die Bäume zu wenig grün.
- **Schattenkarten der Lampen behalten,** solange sich nichts bewegt, wie es `shadow_levels` für die Sonne tut. Ein Entwurf (Commit `72f156ff`) war geschrieben, aber nie getestet, und ist nicht übernommen.
- **Schärfe in Bewegung** bei `temporal`: Das Bild ist im Gehen weicher als im Stehen. Stärker nachzuschärfen (`SHARPEN_BY` in `temporal.rs`) ist nicht versucht.
- **`as_photo` auf mehreren Threads** im Beispiel `sun_temple`: Der Aufbau der Szene dauert mit einem Kern über eine Minute.
