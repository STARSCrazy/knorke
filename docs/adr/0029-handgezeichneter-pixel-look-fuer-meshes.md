# ADR 0029: Handgezeichneter Pixel-Look für detaillierte Meshes

Status: angenommen (Manuel, 2026-11-29), umgesetzt · Datum: 2026-11-29 · Bezug: ADR 0001, 0006, 0021, 0028, Plan 17.14, Plan 17.16

## Kontext

RelicForge erzeugt Meshes mit vielen Details (Wandbrunnen: 143 000 Dreiecke, große Textur). Wizardry 7 zeigt denselben Brunnen als handgezeichnetes Sprite: 61 × 49 Pixel, 69 Farben, mit klaren Formen.

Rendert `knorke-render` so ein Mesh direkt in Sprite-Größe, trifft jedes Pixel zufällig ein kleines Detail. Das Ergebnis ist Rauschen, auch mit Palette, Lichtstufen und Konturen. Bei so kleinen Bildern werden Knick-Konturen zu dunklem Matsch.

Verglichen wurden (Bilder in `D:\AIPC\wandbrunnen-pixel\bilder`, Versuchsskript `lab.py` daneben):

| Versuch | Ergebnis |
|---|---|
| Direkt klein rendern, Palette, Dithering, Konturen | verrauscht, Gesicht weg, Farben braun statt gold |
| Groß rendern, 4 × 4 mitteln, Palette der Vorlage | ruhig und sauber, aber flau |
| + lokaler Kontrast, Ton (Helligkeit, Gamma), dunkle Merkmale bevorzugen | Formen lesbar, Augen/Falten bleiben |
| + Farbkraft (Chroma) auf die der Vorlage, dunkler Rand unten/seitlich | **am nächsten an der Vorlage** |
| Helligkeits-Histogramm an die Vorlage angleichen | matschig-braun, verworfen |
| Einzelpixel aufräumen (Waisen-Pixel) | fleckig, verworfen |
| Heller Rand oben/links | Fehlfarben nach der Palette, verworfen |

## Entscheidung

1. **Neuer Baustein `knorke_render::pixelate`**: `Pixelate::run` nimmt ein Bild, das `factor`-mal zu groß gerendert ist (`Renderer::rgba` und `depth`), und schreibt das kleine Sprite mit einer gegebenen Palette in einen Puffer des Aufrufers. Schritte: lokaler Kontrast → Ton → Blockverkleinerung mit Vorrang für dunkle Minderheiten → Farbkraft auf Zielwert → Palette in Oklab mit leichtem geordnetem Dithering → dunkler Rand. Leere Pixel bleiben durchsichtig.
2. **Ein Zusatzschritt nach dem Rendern, kein Teil des Rasters.** Der Renderer selbst bleibt unverändert; wer den Look nicht will, ruft den Schritt nicht auf (ADR 0011: aus = kostenlos).
3. **Palette und Farbkraft kommen vom Aufrufer** (z. B. aus der Vorlage des Spiels; `median_chroma` misst sie). Die Engine kennt keine Spiel-Palette.
4. **Neue Option `Options::outline_mix`**: Konturen dürfen die eigene Farbe abdunkeln statt einfarbig zu sein. Standard 1 = bisheriges Bild. Die C-Schnittstelle bleibt bei 1 (ABI unverändert).

## Konsequenzen

- Der Look braucht ein 16× größeres Bild (bei Faktor 4). Gemessen 2026-11-29 auf Manuels Rechner (MANNI-PC), Release, ein Thread: Brunnen 292 × 292 rendern ≈ 28 ms, `Pixelate::run` ≈ 10 ms; direkt klein rendern ≈ 19 ms. Für einzelne Sprites und Vorschauen reicht das; für ganze Szenen nur nach Messung.
- Nach dem ersten Bild einer Größe alloziert der Schritt nicht mehr (eigene, wiederverwendete Puffer; Unit-Test prüft die Kapazitäten).
- Beim Drehen kann das kleine Bild flimmern (kein Einrasten am Pixelraster für Meshes). Offen: Kamera-Einrasten wie `Options::snap` für diesen Weg.
- Von Hand übertriebene Merkmale (das Gesicht der Vorlage) holt der Schritt nur teilweise zurück. Weiter ginge es über die Textur des Assets (in RelicForge), nicht über die Engine.
