# Ein Bild aus vielen

Paket `temporal` der Arbeitsliste aus [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Aufbau wie [lens.md](lens.md). Unreal: Temporal Super Resolution. Nur auf der GPU; ohne Angabe kein Durchgang, keine Karte, dasselbe Bild.

Stand 2026-12-28.

- **Angabe:** `Options3d::temporal = Some(anteil)`: Anteil an Breite und Höhe des Ziels, in dem die Szene gezeichnet wird, 1 bis 0,5. Bei 1 ist es reine Kantenglättung über die Zeit. Der Anteil darf sich von Bild zu Bild ändern. Es ersetzt `smooth_edges`. Mit Palette (`quantize`) oder Konturen ist es aus, denn dort sollen die Pixel hart bleiben.
- **Verfahren** (`renderer/temporal.rs`):
  1. Jedes Bild ist um einen Teil eines Pixels verschoben (Halton 2, 3, auf Sechzehntel gerundet wie die Ecken der Netze). Eine Runde hat `8 / anteil²` Bilder. Das Raster der Schwellen wechselt mit, und Texturen werden um `log2(anteil)` feiner gewählt. Alles aus der Szene, auch Durchsichtiges, läuft in dieser kleinen Ansicht.
  2. `scene3d_temporal.frag` sucht jeden Pixel des vollen Bildes im letzten Ergebnis. Den Weg nennt die nächste von neun Proben, damit Umrisse mit ihrem Ding wandern; es gilt dieselbe Regel wie bei der [Bewegungsunschärfe](lens.md#bewegungsunschärfe). Gelesen wird nach Catmull und Rom.
  3. Altes fällt weg, wenn dort etwas Näheres stand. Sonst wird es in den Bereich gezogen, den die neun Proben zeigen (Mittel und Streuung, Helligkeit und Farbe getrennt).
  4. Je Pixel steht dabei, wie weit die Helligkeit in den letzten Bildern gestreut hat. Was immer wieder auftaucht, etwa ein Draht zwischen zwei Proben, hält den Bereich offen. Eine Kante, die nur vorbeizieht, tut das wenig.
  5. Neue Proben zählen nach ihrem Abstand zur Pixelmitte, sehr helle weniger. Jeder Pixel zählt seine Proben (höchstens 16), darum lernt ein frischer schnell.
  6. `scene3d_sharpen.frag` nimmt etwas von der Weichheit zurück.
- **Reihenfolge:** vor Bewegungsunschärfe, Linse, Belichtung und Host-Effekten. Diese lesen das volle Bild, eine Tiefe in voller Größe und die unverschobene Ansicht.
- **Schnitt:** wie bei der Bewegungsunschärfe, aber ohne Zeitgrenze. Danach beginnt alles von vorn. Sonde und `Inspect` dazwischen stören das Gesammelte nicht.
- **Test** (`gpu_scene3d_temporal.rs`, Vulkan und D3D12 mit gleichen Werten, 320×200):
  - `a_standing_picture_comes_near_the_mean_of_many_samples`: Schachbrettboden bis zum Horizont, feiner Druck, schräge Kanten und Drähte von einem Drittel Pixel, verglichen mit dem Mittel aus 64 verschobenen Bildern (Wurzel des mittleren Fehlerquadrats, Stufen von 255). Ein einzelnes volles Bild liegt 32,4 daneben.

    | Anteil | nach 1 Bild | 4 | 8 | 16 | 32 | 64 | größter Unterschied zweier Bilder danach |
    |---|---|---|---|---|---|---|---|
    | 1 | 29,6 | 12,7 | 7,4 | 6,9 | 6,7 | 6,7 | 2,3 |
    | 0,67 | 33,5 | 18,8 | 12,6 | 9,0 | 8,5 | 8,4 | 1,1 |
    | 0,5 | 34,6 | 25,3 | 18,0 | 12,6 | 9,6 | 9,6 | 4,1 |

    Verlangt sind unter 0,4-mal der Fehler ohne und unter 0,15-mal als Unterschied zweier Bilder.
  - `a_thin_thing_that_moves_leaves_no_trail`: Ein Stab, 1,7 Pixel breit, wandert von selbst oder vor bewegter Kamera 2,6 Pixel je Bild vor einer Wand. Ab dem vierten Pixel neben ihm weicht die Wand um höchstens 3 Stufen ab.
  - `a_cut_shows_nothing_of_the_old_picture_and_off_is_off`: Nach einem Schnitt sind drei Bilder bitgleich mit denen eines neuen Renderers. Sonde und `Inspect` dazwischen ändern nichts. Ausgeschaltet ist das Bild bitgleich, und die Karten sind weg.
  - `no_alloc_render3d.rs` (Vertragstest): Der Dauerbetrieb belegt keinen Speicher.
- **Grenzen:**
  - Mengen, Schwärme, Haare, Sprites, Partikel und Durchsichtiges haben keine eigene Bewegung. Durchsichtiges und Partikel wandern mit dem, was hinter ihnen liegt. Bewegen sie sich selbst, sind sie so grob wie der Anteil und können einige Bilder lang schwach nachziehen, ebenso wandernde Schatten und Lichter.
  - Ein bewegtes Ding, das schmaler als zwei Pixel ist, verliert bei Anteil 0,5 deutlich an Kontrast (der Stab im Test: 96 statt 250).
  - Ein frisch aufgedeckter Pixel zeigt zuerst eine weiche Schätzung.
  - Die Tiefe für Linse und Bewegungsunschärfe stammt aus dem verschobenen kleinen Bild. Umrisse können dort um einen kleinen Pixel wackeln.
