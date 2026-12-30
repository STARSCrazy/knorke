# Vergleich mit dem Sun Temple

Auftrag Manuel, 2026-12-28: ein freies Projekt von Epic in Knorke zeigen und danach bauen, was fehlt.

**Szene:** Unreal Engine Sun Temple, Open Research Content Archive (ORCA), Epic Games 2017, [CC BY-NC-SA 4.0](https://developer.nvidia.com/ue4-sun-temple). Nicht kommerziell, deshalb liegt nichts davon im Repository, auch kein Bild. Sie steht lokal unter `target/sun-temple`.

**Vorlage:** die vier Bilder aus dem Paket. Vermutlich stammen sie aus Falcor von NVIDIA, nicht aus Unreal: Das Paket bringt eine Szenendatei dafür mit.

## Umwandeln

1. FBX in Blender laden, Bilder von DDS nach PNG (1024²) wandeln, als eine GLB ausgeben. Glanz und Metall liegen wie bei glTF in Grün und Blau.
2. Lampen, Kamerafahrt und Himmel stehen in der FBX und in den Dateien daneben. Die drei Rundum-Bilder wandelt `scripts/around.py` im Szenenordner um: `sky.hdr` (gespiegelt), `dome.hdr` und `hall.hdr` (verkleinert).
3. `cargo run --release -p knorke-integration --features gpu,pixel,sdl-build-static --example sun_temple -- target/sun-temple <Zielordner>`

## Wie die Vorlage beleuchtet ist

Stand 2026-12-30. Herausgemessen, denn das Paket sagt es nicht. Jedes Licht wurde einzeln gezeichnet und dann gesucht, wie viel von jedem zusammen die Vorlage ergibt.

- **Kein weitergegebenes Licht.** Das Licht von allen Seiten kommt aus den zwei Aufnahmen des Pakets, eine für die Kuppel (Bild 1 und 4), eine für Halle und Gang (Bild 2 und 3). Knorke nimmt sie als Himmelsbild in `take_probe` auf. Deshalb brauchen diese Bilder keine Strahlen.
- **Die Lampen werfen keine Schatten.** Sie hängen 0,6 m über den Schalen, zu sehen an ihren Glanzpunkten auf Boden und Wand. Eine Lampe aus Bild 1 fehlt im Paket.
- **Das Himmelsbild liegt gespiegelt** und eine Vierteldrehung versetzt.
- **Kameras:** aus je rund 200 Punkten, die beide Bilder zeigen, im Median 0,3 bis 0,5 Pixel daneben. Alle vier haben 59,48 Grad.
- **Sonne:** aus den Schattenrändern, 99 % von 396 Prüfpunkten liegen richtig in Licht oder Schatten.
- **Von Hand angeglichen:** Glanz schärfer als die Rauheit im Paket (hoch 1,6), kleine Sonde (16 Texel) gegen zu scharfe Spiegelbilder, selbst leuchtende Blätter (laut Änderungsprotokoll des Pakets ein Fehler, der später behoben wurde), Stärken je Raum.

| Bild | Abstand zur Vorlage 2026-12-28 | 2026-12-30 |
|---|---|---|
| 1 | 27,4 | 13,7 |
| 2 | 33,0 | 15,5 |
| 3 | 46,5 | 9,6 |
| 4 | 41,4 | 16,0 |

Mittlerer Unterschied je Farbkanal von 255, beide Bilder leicht weichgezeichnet. Ein Teil der Verbesserung kommt von den genaueren Kameras.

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
- **Was die Bilder vom 2026-12-30 noch zeigen:** Schattenränder sind weicher als in der Vorlage (gewollt, so breit wie in der Natur), die Halle in Bild 2 ist etwas dunkler, die Statue in Bild 1 glänzt etwas breiter, die Blätter sind etwas gelber.
- **Licht, das Knorke selbst ausrechnet (`Places`, `bounce`), kann es weiterhin nicht so gut.** Die Bilder vom 2026-12-28 zeigten das (alles eingeschaltet, 27 bis 30 ms je Bild bei 1200×643, RX 6700 XT, ohne den ersten Ort, der die Programme baut):
  - Bild 1: Die Statue war hell silbern statt fast schwarz. Geklärt: Sonne zu stark, Glanz zu breit.
  - Bild 2: Die Halle ist viel zu dunkel, es fehlt mehrfach zurückgeworfenes Licht.
  - Bild 3: Tageslicht sickert durch die Wand, und in der Mitte steht ein dunkler Streifen zwischen zwei Lichtorten.
  - Bild 4: Himmel und Unterseiten zu dunkel, die Bäume zu wenig grün. Geklärt: Himmelsbild falsch herum, Blätter leuchten in der Vorlage selbst.
- **Schattenkarten der Lampen behalten,** solange sich nichts bewegt, wie es `shadow_levels` für die Sonne tut. Ein Entwurf (Commit `72f156ff`) war geschrieben, aber nie getestet, und ist nicht übernommen.
- **Schärfe in Bewegung** bei `temporal`: Das Bild ist im Gehen weicher als im Stehen. Stärker nachzuschärfen (`SHARPEN_BY` in `temporal.rs`) ist nicht versucht.
- **Sehr starkes Leuchten aus komprimierten Fotos:** Seit 2026-12-30 bleibt Schwarz in `as_photo` schwarz (vorher 1 von 255, bei `Glow` ab Stärke 50 sichtbar grau). Bei Stärke 150 wird dunkle Glut noch leicht rosa, weil deckende Farben in BC7 Modus 6 nur ungerade Werte haben. Solche Karten nur mit `smoothed` laden.
