# Figurenformat: Körper, Kleidung und Haare als getrennte Dateien

Status: `knorke-figur/1`, mit dem Projekt Figure abgestimmt (2026-12-22). Gelesen von `knorke_figure::wardrobe`; im Beispiel `stroll` wechselt K das Outfit. Noch nicht gelesen: `colliders`, `fabric`, lose Teile außer Rock und Umhang, `chains` außer bei Haaren.

## Dateien

```
figur.glb            Teile Koerper, Augen, Mund; Gesichtsformen; Grundkleidung als Farbe auf der Haut
figur.json           Stoßkörper, Kennung
kleidung/<name>.glb  ein Kleidungsstück, dazu <name>.json
haare/<name>.glb     eine Frisur, dazu <name>.json und, wenn sie einzelne Haare hat, <name>.haar
bewegungen.glb       gemeinsam für alle Figuren (Knorke liest sie nicht, siehe Bewegungen)
```

- Jede GLB ist eine Datei nach `knorke-mesh/3` ([ADR 0028](../adr/0028-meshes-als-assets-aus-relicforge.md)): Meter, höchstens ein Skin, PNG-Texturen.
- **Ein Grundskelett.** Jedes Stück bringt die Gelenke mit, an denen es hängt, samt Eltern bis zur Wurzel, mit denselben Namen und derselben Ruhehaltung wie in `figur.glb`. Zusammengeführt wird nach Namen. Unbekannte Namen sind neue Gelenke (Haarsträhnen); ihr Elterngelenk muss bekannt sein.
- **Gesicht:** 52 ARKit-Formen und 15 Viseme als Morph Targets am Teil `Koerper`, die am `Mund` mit denselben Namen; Gelenke `eye_l` und `eye_r` unter `head`.
- Ein Stück gilt für die Körperform, mit der es exportiert wurde.

## Woran Knorke Augen, Haut und Haare erkennt

Seit 2026-12-24. Knorke liest das aus Namen und Texturen, eigene Felder gibt es dafür nicht. Zahlen und Formeln: [Stand](3d-5-shooter.md#gesicht-augen-haare-2026-12-24).

- **Augen** (Teil `Augen`): Jeder Augapfel nutzt die ganze Textur, die Iris liegt in der Mitte (u = v = 0,5) mit Radius 0,24 der Breite. Hornhaut, Lichtpunkt und Schatten der Lider rechnet Knorke; nichts davon in die Textur malen.
- **Haut** (Teil `Koerper`): Glanz und Ölfilm kommen von Knorke. Lippen glänzen, wo die Textur deutlich röter als grün ist (linear etwa 2,6- bis 3,6-mal).
- **Haare** (Teil `Haare`): v läuft an der Strähne entlang, bei allen Karten. Daraus kommt die Richtung des Glanzes, außer die Datei gibt sie je Punkt als `_STRAND` an (Einheitsvektor längs der Strähne, Vorzeichen beliebig; seit 2026-12-25). Die Punkte brauchen Normalen und UV. Ein Teil ohne `_STRAND` neben einem mit `_STRAND` ist der Haaransatz: Er übernimmt die Richtung vom nächsten Punkt der Frisur und bekommt keine Einzelhaare.
- **Ränder:** Alpha von Haaren, Wimpern und Brauen mit weichem Verlauf liefern, nicht nur 0 und 255.
- **Brauen** (Teile, die mit `Brauen` beginnen): Knorke färbt sie beim Anziehen dunkel in der Haarfarbe: 60 % Haarfarbe mal 0,45 und 40 % eigene Farbe, linear gemischt.

## Kleidung und Körperform

Abgestimmt mit Figure (2026-12-22), Wunsch von Manuel: Kleidung passt dicken, schlanken und kräftigen Figuren, und der Körper formt den Stoff.

- **Anpassen macht der Editor, nicht das Spiel.** Jeder Stoffpunkt hängt an nahen Hautpunkten, mit Abstand in Metern. Ändert sich der Körper, folgt der Stoff. Exportiert wird das fertig angepasste Stück; `form` und `hides` entstehen danach neu.
- **Enge Teile** zeigen die Körperform von selbst. Damit sie nicht aufgemalt wirken, überspannt der Editor Mulden (`tension` 0 bis 1, reine Editor-Angabe; in Figure noch offen; Oberteile überspannt seit 2026-12-25 Knorke selbst beim Anziehen, siehe [Stand](3d-5-shooter.md#hängende-oberteile-stoff-haut-im-schatten-2026-12-25)) und stellt danach den Mindestabstand zur Haut her.
- **Lose Teile** formt die Stoffphysik in Knorke. Dafür müssen die Stoßkörper zur Körperform passen, auch Bauch, Brust und Po; Figure leitet sie bei jedem Export neu ab.
- **Prüfung:** schlank, mittel, kräftig mal Standardposen; Punkte unter der Haut zählen und die größte Tiefe messen.

## `figur.json`

```json
{
  "format": "knorke-figur/1",
  "figure": { "points": 47277, "triangles": 91838, "form": "9f2c…" },
  "colliders": [{ "joint": "head", "a": [0, 0.11, 0], "b": [0, 0.11, 0], "radius": 0.09 }]
}
```

- `points`, `triangles`: Zahl der Punkte und Dreiecke des Teils `Koerper`.
- `form`: beliebige Kennung der Körperform, etwa eine Prüfsumme der `POSITION`-Daten. Punkt- und Dreieckszahl allein reichen nicht: Sie bleiben gleich, wenn man am Regler die Figur breiter macht, das Kleid passt dann aber nicht mehr.
- `colliders`: Kapseln im Raum ihres Gelenks; `a` = `b` ist eine Kugel. Knorke misst sie vorerst selbst: Die gelieferten lagen genau auf dem Knochen und waren am Oberschenkel 7,6 statt 9 cm dick, die Beine stachen durch den Rock (2026-12-22).

## `<name>.json` eines Stücks

```json
{
  "format": "knorke-stueck/1",
  "figure": { "points": 47277, "triangles": 91838, "form": "9f2c…" },
  "slot": "unten",
  "layer": 1,
  "fits": "alle",
  "license": "CC0-1.0",
  "source": "eigen",
  "hides": [[1200, 340], [2010, 12]],
  "parts": {
    "Rock": {
      "kind": "lose",
      "pinned": [0, 1, 2],
      "fabric": { "soft": 0.7, "damping": 3.0, "air": 0.25, "friction": 0.3, "thickness": 0.012 }
    }
  },
  "chains": [["haar_01_01", "haar_01_02"]]
}
```

| Feld | Bedeutung |
|---|---|
| `figure` | muss zu `figur.json` passen. Andere Punkt- oder Dreieckszahl: `hides` gilt nicht, das Stück wird abgelehnt. Andere `form`: Warnung |
| `slot` | `kopf`, `oben`, `unten`, `ganz`, `jacke` (über `oben`), `fuesse`, `haende`, `umhang`, `haare`, `brille`, `waesche_oben`, `waesche_unten`. Je Platz ein Stück; `ganz` belegt `oben` und `unten` |
| `layer` | 0 innen; höhere Schichten liegen darüber, auch mit Komma (Umhang 5.7, Haare 6). Was unter dem Bund eines losen Rocks steckt, zeichnet Knorke nicht |
| `fits` | `alle`: der Editor passt das Stück jeder Körperform an; `fest`: starr, etwa Helm oder Brille. Knorke überliest es |
| `license`, `source` | SPDX-Kürzel und Herkunft (Adresse, Autor). Pflicht, auch bei eigenen Stücken |
| `hides` | verdeckte Dreiecke des Teils `Koerper` als `[erstes, Anzahl]`, in Index-Reihenfolge der `figur.glb`, aufsteigend. Am Rand des Stoffs etwa 1 cm Haut stehen lassen |
| `parts` | je Teil der GLB: `kind` = `eng` (folgt nur dem Skelett) oder `lose` (Stoffphysik). Fehlt ein Teil, ist er `eng` |
| `stretch` | nur `eng` in den Slots `oben` (fehlt = 0,7), `unten` (0,85), `ganz` (0,95, etwa ein Badeanzug) und `jacke` (0,1): wie sehr sich der Stoff an den Körper zieht. 1 liegt unter jeder breiten Stelle gleich wieder an, 0 fällt gerade herunter |
| `soft` (je Teil) | nur `eng`, darf fehlen (0,5): 0 Brett, biegt sich in weiten Bögen fast ohne Falten (Leder), 1 Seide mit tieferen Falten. Abgestimmt mit Figure (2026-12-25) |
| `pinned` | nur `lose`: angenähte Punkte, Nummern wie in der GLB |
| `fabric` | nur `lose`, jedes Feld darf fehlen; Vorgaben wie im Beispiel. `soft` 0 Brett … 1 Seide; `damping` wie schnell es zur Ruhe kommt; `air` Wind; `friction` Haftung am Körper; `thickness` Abstand in Metern |
| `heel`, `sole`, `heavy` | nur Slot `fuesse`, fehlt = 0, siehe [Schuhe und Gang](#schuhe-und-gang) |
| `seat` (je Teil) | Name der `.sitz`-Datei daneben, siehe [Der Schrank](#der-schrank-ein-stück-für-jeden-körper). Fehlt sie, gilt das Stück nur für die Körperform, mit der es exportiert wurde |
| `tube` (je Teil) | nur `eng`: hängt als eine Röhre um beide Beine, etwa ein Bademantel |
| `color`, `mean` | Farbe der Haare im Bild; mittlere Helligkeit des Stoffbilds. Beide fürs Umfärben |
| `support` | wie fest das Stück die Brust hält, 0 gar nicht bis 1 Sport-BH; fehlt = 0. Es gilt der größte Wert aller Stücke und des gewählten BHs. abgestimmt mit Figure (2026-12-23) |
| `hairs` | nur Slot `haare`, darf fehlen: `file` (die `.haar` daneben), `part` (Teil der GLB, auf dem sie liegen), `color` (sRGB, `#rrggbb`), siehe [Einzelhaare](#einzelhaare-haar) |
| `chains` | Gelenkreihen, die schwingen, von der Wurzel zur Spitze. Nachbarn stehen nebeneinander |

## Einzelhaare (`.haar`)

Abgestimmt mit Figure (2026-12-25), Version 1, little-endian, gelesen von `knorke_figure::haar`. H Haare zu P Punkten, von der Wurzel zur Spitze; die Haare stehen in zufälliger Reihenfolge, damit jeder Anfang der Liste eine dünnere ganze Frisur ist.

| Feld | Typ | Bedeutung |
|---|---|---|
| Kopf, 32 Byte | `u32` × 8 | `KHAR`, Version 1, H, P, Dreiecke des Teils, FNV-1a über dessen Indizes (je als `u32`), zweimal 0 |
| `tri` | `u32[H·P]` | Dreieck, in Index-Reihenfolge des Teils |
| `share` | `i16[H·P][2]` | Anteil der zweiten und dritten Ecke, in 1/8192; auch unter 0 und über 1 |
| `lift` | `i16[H·P]` | Mikrometer entlang der Normale |
| `shade` | `u16[H·P]` | Helligkeit gegenüber `color`, linear, in 1/8192 |
| `width` | `f32[H]` | halbe Dicke an der Wurzel in Metern |
| `luck` | `f32[H]` | Zufall 0 bis 1 für den Glanz; Knorke überliest ihn |

Passt Prüfsumme oder Länge nicht, wird das Stück abgelehnt. Ohne `.haar` legt Knorke selbst Haare entlang `_STRAND`.

## Der Schrank: ein Stück für jeden Körper

Abgestimmt mit Figure (2026-12-25). Die Personen und Stücke liegen unter `schrank/` (`personen/<name>/figur`, `kleidung/…`, `haare/…`) und teilen sich ein Körpernetz (21 967 Punkte, 41 150 Dreiecke). Jedes Stück gibt es nur einmal. Seine `.sitz`-Datei sagt, wie es am Körper hängt; Knorke passt es beim Anziehen an (`crates/knorke-figure/src/seat.rs`). Dieselbe Rechnung steht im Editor in `src/core/wear-fit.js` und `hang.js`.

**Ablauf**, von innen nach außen (`layer`):

1. Jeder Stoffpunkt hängt an vier Hautpunkten und geht mit ihnen mit. Fester Stoff übernimmt nur die grobe Form.
2. Er überspannt Mulden, die es auf dem Grundkörper nicht gab, und glättet Falten.
3. Er weicht der Haut aus und allem, was schon getragen wird (4,5 mm).
4. Oberteile, Hosen, Kleider und Jacken hängen dann von der breitesten Stelle herab (`hang.rs`).

**Datei `.sitz`**, Version 1, little-endian. V Netzpunkte, K Stoffpunkte (Nähte verschweißt), J eigene Gelenke:

| Feld | Typ | Bedeutung |
|---|---|---|
| Kopf, 64 Byte | `u32` × 11, `f32` × 2, 3 × 0 | `KSIT`, Version, V, K, J, Dreiecke, FNV-1a darüber, Hautpunkte, Hautdreiecke, FNV-1a darüber, Art (0 Stoff, 1 geht nur mit, 2 starr); Größe des Grundkörpers, `stretch` |
| `group` | `u32[V]` | Stoffpunkt je Netzpunkt |
| `hold`, `share`, `offset` | `u32[K][4]`, `f32[K][4]`, `f32[K][3]` | Hautpunkte, Anteile, Abstand zu deren Mittel |
| `gap`, `soft` | `f32[K]` × 2 | Mindestabstand zur Haut; wie lose der Stoff ist |
| `hold`, `share`, `offset` der Gelenke | wie oben, J statt K | Haarsträhnen; sie hängen an Stoffpunkten |

Passt eine Prüfsumme nicht, wird das Stück abgelehnt.

**Umfärben** (linear gerechnet): Haar = Bild · Wunsch / `color`. Stoff = Wunsch · (0,15 + 0,85 · min(2,2; h / `mean`)), h ist die Helligkeit des Bilds. In Knorke steht die Farbe hinter dem Namen: `kleidung/t_shirt#3f7f8c`.

**Geprüft** (2026-12-25): neun Stoffteile an Olga, Mia und Priya gegen die Rechnung des Editors, größte Abweichung 0,09 mm.

**Haare unter dem Hut** (`hat.rs`, wie `HatShell` im Editor): Unter einem Hut rücken die Haarschichten auf 1,5 cm zusammen, unter der Krempe fallen sie wieder frei.

**Haare über Stoff** (`over.rs`, wie `hairOver` im Editor): Langes Haar fällt über Kapuze, Schal und Kragen. Haare kommen zuletzt; wo Stoff höher über der Haut liegt, rücken sie im Ganzen darüber und behalten ihre Schichten. Der Haaransatz bleibt auf dem Kopf. Die Verschiebungen laufen im Raum weich aus (`spread`), sonst steht eine helle Stufe quer am Hinterkopf.

**Übernommen** (2026-12-25): 15 Personen, 157 Stücke, 33 Frisuren. Im Spiel wählt man sie mit K (`closet.rs`, Menü in `examples/shooting_range/closet.rs`). Alle 190 Stücke an Olga, Aiko und Ines ohne Fehler angezogen und an Mia im Bild von vorn angesehen.

**Grenzen:** Die Unterwäsche ist auf die Haut der Personen gemalt und schaut neben Bikinis und trägerlosen Kleidern heraus. Enge Teile folgen dem Skelett und fallen nicht wirklich: Weite Ärmel (Bademantel) bleiben in ihrem Schnitt stehen, und die Schultern der Norwegerjacke wirken gepolstert, wenn die Arme unten sind.

## Bewegungen

Abgestimmt mit Figure (2026-12-23): Beide Seiten nehmen [Mesh2Motion](https://github.com/Mesh2Motion/mesh2motion-app), Commit `342da149`, CC0. Die Dateinamen dort (`walk-female`, `strafe-left`) sind die gemeinsamen Kennungen; jede Seite rechnet selbst auf ihr Skelett um. In Knorke liegen sie in `knorke-figure`.

## Schuhe und Gang

Abgestimmt mit Figure (2026-12-23). Das Schuhnetz steht in der Datei am flachen Fuß: Knöchel und Zehen in Ruhelage, der Absatz ragt unter den Boden.

- `heel`: Grad, um die der Fuß im Knöchel nach vorn kippt; die Zehen biegen um denselben Winkel zurück und bleiben flach.
- `sole`: Meter zwischen der Haut unter dem Ballen und dem Boden.
- `heavy`: 0 leichter Schuh bis 1 schwerer Stiefel; er macht auch den Knöchel steifer.

Der Gang ist eine Schicht über jeder Gehbewegung, k = `heel`/30 (höchstens 1,3), h = `heavy`:

| Was | Änderung |
|---|---|
| Beinschwung um seinen Mittelwert | × (1 − 0,25k) |
| Beine zur Mitte / nach außen | 2,5° × k / 2,5° × h |
| Knie im Stand | + (4k + 3h)°, ausgeblendet, während das Knie von 20° auf 50° beugt |
| Schwungbein | + 8h° Hüfte |
| Zehen hoch beim Aufsetzen, tief beim Abstoßen | × (1 − 0,6k), × (1 − 0,35k), danach erst `heel` |
| Beckendrehung um ihren Mittelwert | × (1 + 0,6k + 0,15h) |
| Oberkörper vorgebeugt | −1,5k + 2h Grad |

Die Stärken sind nach Augenmaß, nur die Richtungen stützen sich auf Übersichten (PMC7984927, PMC10120101, PMC11310193; von Figure gelesen, hier nicht nachgeprüft). In Knorke bestimmt das Spiel das Tempo; der Clip läuft passend zur Schrittlänge schneller. Gemessen an der Puppe mit `walk-relaxed` und 30° Absatz: Der Oberschenkel schwingt ein Viertel weniger, der Schritt wird rund 6 % kürzer.

## Texturen und Größen

- **Basisfarbe:** PNG, ja. **Alpha:** nur Loch oder kein Loch, Grenze ist `alphaCutoff` aus der Datei (ohne Angabe 0,5). Halb durchsichtig gibt es bei Figuren nicht.
- **Normalentextur** (vereinbart 2026-12-23): `normalTexture` nach glTF 2.0, Tangentenraum, +Y (OpenGL), PNG, dieselben Koordinaten wie die Farbe (`TEXCOORD_0`), `scale` gilt, Tangenten sind nicht nötig. Ohne Basisfarbtextur wird sie überlesen.
- **Feine Haut**: in `figur.json` `"skinDetail": { "file": "haut_fein.png", "repeat": 26, "strength": 0.35 }`, eine nahtlose Normalenkachel, `repeat`-mal über die Koordinaten der Haut; `strength` wirkt wie `scale`.
- **Innenseite:** Knorke zeichnet jedes Dreieck einer Figur von beiden Seiten. Stoff also einfach liefern, nicht doppelt.
- **Gelenke:** im Format bis 65 535, vier je Punkt. Es gibt keine feste Grenze je Stück; vernünftig sind bis etwa 150 Gelenke für eine ganze Figur.
- **Dreiecke** (Schätzung, nicht gemessen): eng bis 10 000, Frisur bis 30 000, lose bis 3 000. Lose zählt am meisten, denn der Stoff wird auf dem Prozessor gerechnet. Belegt ist der Rock mit 1300 Punkten.

## Fertige Kleidung von MakeHuman

Probe vom 2026-12-22: `toigo_basic_tucked_t-shirt` und `toigo_wool_pants` (beide CC0) an der Figur aus Figure, in Knorke gezeichnet im Stehen, Gehen und Hocken.

- **Es geht.** Eine `.mhclo`-Datei hängt jeden Stoffpunkt an drei Punkte des Grundkörpers. 13 358 der 13 380 Grundpunkte finden sich über `TEXCOORD_0` im Netz von Figure wieder, die Hautgewichte kommen von denselben drei Punkten. In der Ruhehaltung lagen 2,4 % der Shirtpunkte unter der Haut (höchstens 3,5 mm) und 0,1 % der Hosenpunkte.
- **In Bewegung** stechen einzelne Hautstellen durch, etwa am Unterschenkel. Verdeckte Haut war dabei noch nicht ausgeblendet, denn diese zwei Stücke nennen keine (`delete_verts` fehlt bei 7 von 14 geprüften). Sie muss dann ausgerechnet werden.
- **Lizenz je Datei prüfen, nicht je Webseite:** `skalldyrssuppe_tube_top_funky_colors` steht auf der [Paketseite](https://static.makehumancommunity.org/assets/assetpacks/shirts01.html) als CC0, in der Datei als AGPL3. Die übrigen 13 Stücke der Pakete shirts01 und pants01 nennen auch in der Datei CC0.
