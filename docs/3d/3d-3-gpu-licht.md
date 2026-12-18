# Schritt 3D-3: GPU-Licht in `knorke-render3d`

Stand: 2026-12-18 (E1–E5 entschieden nach den Empfehlungen, Manuel 2026-12-18; ADR 0021 Schnitt 3D-3; C0 und C1 erledigt) · Bezug: ADR 0021, ADR 0013, ADR 0014, ADR 0002, `docs/3d/3d-2-gpu-raster.md`, Plan 17.14

## Befunde

- **Das CPU-Licht ist die Referenz.** `knorke-lighting` (eingefroren, ADR 0014) rechnet pro Bildpunkt und pro transparentem Fragment einen linearen Lichtfaktor: Umgebung + Sonne + bis zu 16 Punktlichter (`MAX_LIGHTS`, die der Kamera nächsten). `knorke-integration::pixel` reicht ihn an `Renderer::end_lit` weiter. Danach kommen Nebel, Mischung, Grading, sRGB, Palette und Dither (`renderer/shade.rs`).
- **Die Lichtformel ist einfach:** Lambert (n·l), quadratischer Abfall bis `radius` (`falloff`), Flackern aus `noise(time, seed)`, Lichtstufen (`light_levels`, Toon). Partikel bekommen einen Lichtwert pro Teilchen, Additives bleibt unbeleuchtet. Echte Materialien (Glanz, Rauheit, Metall) gibt es auf der CPU nicht.
- **Schatten auf der CPU:**
  - Eine Sonnenkarte (`shadow_res` 512) in einer Box um das Auge (`shadow_half`). Der Ursprung ist auf Texel gerastet (`pattern_origin`), damit der Schatten nicht wandert.
  - Punktlichter haben je sechs Würfelseiten (`point_shadow_res` 128).
  - Die Tiefe ist der Abstand entlang der Blickachse des Lichts. Ein Abgriff ohne Filter, also harte Pixelkanten. Der Bias wächst mit 1 − n·l.
  - `shadow_soft` heißt neun Abgriffe in festem Muster, gestuft auf 0, ⅓, ⅔ und 1, dazwischen Bayer-Dither.
  - Durchsichtige Werfer werfen einen gepunkteten Schatten (Stipple, ihr Alpha). Billboards drehen sich zu jedem Licht.
  - Dächer und Deckel mit `SIDE_SUN_ONLY` gelten nur für die Sonne. Sie kommen aus dem `GridMesh` und liegen damit schon in den GPU-Chunks.
- **Pixel-Look auf der CPU:** Nebel (`fog_start`/`fog_end`/`fog_min`/`fog_color`), Himmelsverlauf und Grading (`look.rs`), Palette mit Bayer-Dither (`quantize`, `dither`, `dither_strength`), Konturen aus Tiefensprüngen und Normalen-Knicken (`outlines`, `outline_*`).
- **`knorke-post`** hat Tonemap, Bloom, Grading, CRT und einen 8×8-Dither von ±0,5 LSB vor der 8-Bit-Ausgabe. Palette und Konturen hat es nicht.
- **Vorhandener GPU-Lichtcode:** Die Lichtzeilen in `knorke-light2d` (ADR 0019) sind 2D und bauen auf Höhenintervallen. ADR 0021 Nr. 2 schließt sie für 3D aus. Wiederverwendbar ist nur das Muster: Karte nur bei Änderung neu bauen, Schlüssel aus Licht und Werfern.
- **Abhängigkeiten:** `knorke-render3d` darf `knorke-lighting` nicht kennen, und `knorke-lighting` nicht `knorke-scene3d` (ADR 0021). `Sun`, `PointLight`, `falloff`, `noise` und die Lichtauswahl liegen heute nur in `knorke-lighting`. `Scene3d` hat keine Lichter.
- **Grenzen von SDL-GPU aus 3D-2:** keine RW-Storage-Buffer im Fragment-Shader (also kein OIT, kein Schreiben in Puffer), Layouts nur mit `float4`, kein MSL.
- **Goldens:** 55 CPU-Goldens, davon laufen 25 schon auf der GPU (unbeleuchtet). Die übrigen 30 brauchen Licht, Schatten, Nebel, Palette oder Konturen, zum Beispiel `sun_wall_shadow`, `torch_corridor`, `soft_sun_shadow`, `stipple_glass_wall`, `palette_dither`, `outlines`, `campfire_sparks_smoke`, `rain_town`, `backdrop_behind_geometry` und `gap_*`.

## Entscheidungen

### E1: Wo liegen die Lichtdaten?

Die GPU braucht dieselben Lichter, dieselbe Auswahl der 16 nächsten und dasselbe Flackern wie die CPU. Kopieren verbietet die Regel „Eine Quelle“.

- **A: Lichtmodell nach `knorke-scene3d`.** `Sun`, `PointLight`, `falloff`, `noise`, `flickered_strength` und die Auswahl ziehen um, `Scene3d` bekommt `lights` (wie die Emitter in C4). `knorke-lighting` darf dann `knorke-scene3d` nutzen und exportiert die Typen weiter.
  - Pro: keine neue Crate. ADR 0021 nennt Lichter schon als Teil des Szenenmodells.
  - Contra: Die ADR-Regel „lighting kennt scene3d nicht“ ändert sich. Die eingefrorene Crate bekommt eine neue Abhängigkeit, ihre Bilder bleiben aber bitgleich.
- **B: kleine eigene Crate für das Lichtmodell** (nur `knorke-math`). Sie wird von `knorke-lighting`, `knorke-scene3d` und später auch `knorke-light2d` genutzt.
  - Pro: Die alte Regel bleibt. Der in ADR 0021 Nr. 3 vorgesehene gemeinsame Ort für 2D und 3D.
  - Contra: Eine Crate mehr. 2D nutzt sie vorerst nicht, sie hätte also zunächst nur einen echten zweiten Nutzer.

**Entschieden:** A (Empfehlung). Lichter sind Render-Eingabe wie Emitter. Die ADR-Änderung ist ein Satz.

### E2: Schatten genau wie die CPU oder Standard-GPU-Schatten?

ADR 0021 legt Schattenkarten fest. Offen ist, wie genau.

- **A: wie die CPU.** Lineare Tiefe in `R32F`, ein Abgriff mit `Load` und ohne Sampler, dieselbe Rasterung des Ursprungs, derselbe Bias, dasselbe 3×3-Muster für weiche Kanten, Stipple per Bayer. Eine Sonnenbox, Würfelseiten als Atlas.
  - Pro: Die beleuchteten Goldens werden vergleichbar. Schatten im Pixel-Look bleiben harte Stufen, wie gewollt.
  - Contra: Keine Kaskaden. Bei Shooter-Sichtweiten wird die Sonnenbox grob.
- **B: Standard.** Tiefentextur, Vergleichs-Sampler mit Hardware-PCF, Kaskaden für die Sonne.
  - Pro: übliche Qualität für große Welten.
  - Contra: Kein Golden passt mehr. Weiche Kanten widersprechen dem Pixel-Look, und Nachweise gibt es dann nur über eigene Tests.

**Entschieden:** A in 3D-3 (Empfehlung). Kaskaden und PCF kommen als Option, wenn der Shooter (3D-5) sie braucht. Das wird in ADR 0021 als Reihenfolge vermerkt.

### E3: Forward oder Deferred?

- **A: Forward.** Der Flächen-Shader rechnet das Licht selbst: Sonne, bis zu 16 Lichter, Schattenabgriffe, Nebel. Im Opak-Pass schreibt ein zweites Ziel (MRT) Normale und Tiefe für die Konturen.
  - Pro: Transparentes läuft durch denselben Code, wie auf der CPU pro Fragment. Wenig neue Ziele.
  - Contra: Überzeichnete Pixel rechnen das Licht mehrfach. Bei 640×400 egal, bei hoher Auflösung braucht es später einen Tiefen-Vorpass.
- **B: Deferred.** G-Buffer (Albedo, Normale, Art, Tiefe), dann ein Vollbild-Lichtpass. Transparentes läuft trotzdem forward.
  - Pro: Licht nur einmal pro Pixel, gut bei vielen Lichtern.
  - Contra: Zwei Lichtwege, also doppelter Code. Mehr Speicher. Mit maximal 16 Lichtern bringt es wenig.

**Entschieden:** A (Empfehlung). Es gibt nur einen Lichtweg, und die CPU-Grenze von 16 Lichtern hält die Kosten klein.

### E4: Wo läuft der Pixel-Look (Palette, Dither, Konturen)?

- **A: eigener Look-Pass in `knorke-render3d`.** Ein Vollbild-Pass nach der Szene, in derselben Reihenfolge wie die CPU (Grading → sRGB → Palette/Dither, Konturen aus Tiefe und Normale). Danach läuft `knorke-post` neutral.
  - Pro: genau die CPU-Reihenfolge, die 3D-Eingaben (Tiefe, Normale) sind vor Ort. Post bleibt unverändert.
  - Contra: 2D bekommt keine Palette auf der GPU, bis ein Nutzer sie verlangt.
- **B: neue Stufen in `knorke-post`.** Palette, Dither und Konturen als Post-Effekte für 2D und 3D.
  - Pro: ein Ort für alle Bild-Effekte.
  - Contra: Post müsste Tiefe und Normale kennen. Bloom und Tonemap laufen dann vor der Palette, also anders als die CPU, und die Goldens passen nicht mehr.

**Entschieden:** A (Empfehlung). Nach der Regel „mindestens zwei Nutzer“ zieht es nach Post um, wenn 2D eine Palette will.

### E5: Materialien jetzt oder später?

ADR 0021 nennt „physikalisch plausible Materialien“. Die CPU hat keine.

- **A: zuerst nur Lambert wie die CPU.** Materialien (Rauheit, Metall, Glanz) kommen als letzter Commit, standardmäßig aus.
  - Pro: Alles davor ist gegen Goldens prüfbar.
  - Contra: Glanz kommt später.
- **B: Materialien von Anfang an.**
  - Pro: ein Shader-Umbau weniger.
  - Contra: Ohne CPU-Referenz sind Fehler im Licht schwer von Absicht zu trennen.

**Entschieden:** A (Empfehlung). Geprüft wird das mit einem eigenen Test: weiße Fläche unter weißem Licht = Lambert, wenn Glanz aus ist.

## Pipeline (mit den Empfehlungen)

**Pro Frame:**
1. **Copy-Pass:** Lichttabelle hochladen (Farbe × Stärke × Flackern auf der CPU gerechnet, die Auswahl wie auf der CPU).
2. **Schattenpässe**, nur wenn sich der Schlüssel ändert (Licht, Werfer, Säulen-Revisionen):
   - Die Sonnenkarte.
   - Je Punktlicht sechs Würfelseiten in einem Atlas.
   - Werfer sind dieselben Chunk- und Mesh-Puffer wie im Bild. Billboards baut der Vertex-Shader pro Licht gedreht. Stipple per Bayer im Fragment-Shader.
3. **Szenen-Pass:** wie 3D-2, aber `scene3d_surface` und `scene3d_blend` rechnen Licht, Schatten, Lichtstufen und Nebel. Der Opak-Pass schreibt Normale und Tiefe als zweites Ziel.
4. **Look-Pass:** Himmel und Grading, Konturen, sRGB, Palette und Dither. Ziel ist wieder das HDR-Ziel (linear zurückgerechnet), damit `knorke-post` unverändert bleibt.

**Ressourcen:** Schattenkarten und Atlas wachsen nur. Im eingeschwungenen Zustand wird nichts alloziert, belegt durch `no_alloc_render3d`. Die Fehlercodes bleiben unter `knorke.render3d.*`.

## Shader

- Neu: `scene3d_shadow.vert/.frag` (Tiefe, Stipple, Billboard pro Licht), `scene3d_look.frag`.
- Geändert: `scene3d_surface.frag` und `scene3d_blend.frag` bekommen Licht und Nebel. Partikel bekommen ihren Lichtwert pro Teilchen.
- Gemeinsam: `scene3d_light.hlsli` mit `falloff`, Schattenabgriff, weichem Muster und `BAYER4`.

## Vergleich mit der CPU

**Vergleichbar:** alle 30 übrigen Goldens, also Licht, Schatten (hart, weich, Stipple), Nebel, Palette, Dither und Konturen. Damit läuft der ganze Golden-Satz auf der GPU.

**Erwartete Unterschiede:**
- Ein Schattentexel mehr oder weniger verschiebt eine Kante um einen Pixel.
- ±1 vor der Palette kann einen ganzen Farbindex kippen. Das ist selten, aber dann ist der Pixel deutlich anders.
- Dither nahe am Schwellwert.
- Konturen an Tiefensprüngen genau auf der Schwelle.

**Budget:** neues `LIT3D`. Startwert Toleranz 2, höchstens 1 % Ausreißer, danach gemessen festgelegt wie `RASTER3D`. Ehrliche Erwartung: Schatten- und Palettenbilder liegen über den 0,3 % aus 3D-2. Bitgleich ist nicht das Ziel. Damit ist die offene Frage aus ADR 0021 („bitgleich oder Toleranz“) mit „Toleranz“ beantwortet.

## Commits

| # | Inhalt |
|---|---|
| C0 | Lichtmodell an den gemeinsamen Ort (E1), CPU-Bilder bitgleich, ADR-Nachtrag. `Scene3d::lights` erst in C1 mit seinem ersten Leser |
| C1 | `Scene3d::lights`; Licht ohne Schatten: Umgebung, Sonne, Punktlichter, Flackern, Lichtstufen, Partikel-Licht; Goldens ohne Schatten |
| C2 | Sonnenschatten: Karte, gerasteter Ursprung, Bias, `SIDE_SUN_ONLY`; Karte nur bei Änderung neu |
| C3 | Punktlicht-Schatten im Würfel-Atlas, Billboard-Werfer pro Licht |
| C4 | Weiche Schatten (3×3 gestuft) und Stipple-Schatten |
| C5 | Nebel, Himmel, Grading, Backdrop-Tönung |
| C6 | Look-Pass: Konturen, Palette, Dither; `LIT3D` gemessen, ganzer Golden-Satz auf der GPU, Doku |
| C7 | Materialien (Rauheit, Metall), standardmäßig aus; eigener Test |

## Nicht in 3D-3

- Kaskaden und Hardware-PCF (mit dem Shooter, 3D-5)
- Lichtzeilen in 3D (ADR 0021 Nr. 2)
- Transparente Medien aus `knorke-lighting::optics` (Brechung, Kaustiken)
- Globale Beleuchtung, Spiegelungen, SSAO
- OIT, Compute, MSL
- Palette und Konturen in `knorke-post` für 2D

## Umsetzung (C1, 2026-12-18)

- **`Scene3d::lights`** (`knorke_scene3d::Lights`): Sonne, Umgebungslicht und Punktlichter nach ID. Die IDs zählen ab 0 und werden nie wiederverwendet, wie bei `LightScene::create_light`. Damit gelten dieselbe Auswahl und derselbe Gleichstand nach ID.
- **Eine Quelle für beide Renderer:** `LitRenderer` legt seine Lichter jetzt in der Szene seines Renderers ab. `set_sun`, `set_ambient`, `create_light`, `set_light`, `destroy_light` und `light` leiten dorthin weiter, wie in 3D-2 die Backdrops und Emitter. Vor jedem Licht-Pass übernimmt `LightScene::sync` die Lichter mit ihren IDs. Die Schattenkarten bleibender Lichter bleiben erhalten, neu alloziert wird nur für neue Lichter. Die GPU liest dieselbe Szene. Die Himmelstönung (`set_sky_tint`) bleibt bis C5 in `LightScene`.
- **Gemeinsame Formeln in `knorke-scene3d`:** `frame_color` (Farbe × geflackerte Stärke), `Lights::frame_lights` (Auswahl und Flackern), `point_base` und `light_point` (Licht eines Partikels), `step_light` (Lichtstufen, aus `knorke-render` verschoben). `LightScene::pick_lights` und `light_points` rechnen damit, die Rechenschritte sind dieselben. Alle CPU-Goldens bleiben bitgleich, in Debug und Release.
- **Lichttabelle** (`knorke_render3d::FrameLight`): Die CPU baut sie pro Frame. Sie enthält Kamera, Umgebung, normierte Sonnenrichtung, Sonnenfarbe × Stärke, Anzahl und Lichtstufen, dazu je Punktlicht Position, Radius und Farbe × geflackerte Stärke. Sie geht als Fragment-Uniform an die Flächenprogramme, 640 Byte, ohne Puffer und ohne Copy-Pass.
- **Shader** `scene3d_light.hlsli` (`SurfaceLight`) für `scene3d_surface` und `scene3d_blend`:
  - Der Weltpunkt wird wie bei `world_pos` der CPU gerechnet: Strahl durch die Pixelmitte bis zur Tiefe near/depth.
  - Die Normale wird zum Auge gedreht.
  - Sonne und Punktlichter nach Lambert, Punktlichter mit `falloff`. Billboards haben n·l = 1 für Punktlichter.
  - Danach mal Zeichenlicht, Lichtstufen, Klemmen.
  - Ohne Licht bleibt der unbeleuchtete Faktor, jetzt mit Lichtstufen wie auf der CPU.
  - Additives bleibt unbeleuchtet.
- **Normalen auf der GPU:** `GridQuad` hat ein siebtes `float4` (Vorderseiten-Normale, 1 = Billboard). Mesh-Vertices tragen die gecachte Flächennormale ihres Dreiecks im freien Teil des zweiten `float4`.
- **Partikel:** Die CPU rechnet ein Licht pro Teilchen (`FrameLight::particle`, wie `light_points` und `light_particles`) und multipliziert es in die Tönung. Leuchtende Partikel (`PARTICLE_EMISSIVE`) behalten ihre Farbe.
- **Abweichung von der CPU:** Die CPU wählt unter den Lichtern, die ihre gezeichneten Samples erreichen. Die GPU kennt diese Samples vor dem Zeichnen nicht und nimmt alle Lichter, die 16 dem Auge nächsten. Das Bild ist dasselbe, solange höchstens 16 Lichter in Reichweite sind. Ein Licht, das die CPU auslässt, erreicht kein gezeichnetes Sample.
- **Abweichung vom Plan:** Die Lichttabelle ist ein Uniform statt eines hochgeladenen Puffers (Pipeline Schritt 1). Bei 16 Lichtern ist das kleiner und einfacher.
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, 2026-12-18):
  - **Vergleichstest** `light_matches_the_cpu`: die Vergleichsszene aus 3D-2 mit Umgebung, schräger Sonne und fünf Punktlichtern, darunter zwei flackernde zur festen Zeit, eines, das übersteuert, und eine ID-Lücke. Mit Glas, Alpha- und additiven Sprites und Meshes, Billboards, Schnee, Funken und Rauch. Sechs Kameras, je glatt und mit vier Lichtstufen. Ausreißer über ±2 höchstens 51 von 16 000 Pixeln (0,32 %, look_up_turn), unbeleuchtet sind es dort 50. Das Licht selbst bringt also keine Ausreißer dazu.
  - **Gegenprobe:** Dieselben Bilder ohne Licht auf der GPU liegen bei 6 bis 99 % Ausreißern.
  - **Goldens:** `party_light_no_shadow` (8 Ausreißer, 0,05 %, größte Abweichung 18) und `campfire_sparks_smoke` (7, 0,04 %, 56) laufen jetzt auf der GPU. Die übrigen beleuchteten Goldens brauchen Schatten, Nebel, Palette oder Konturen.
  - **`ParityBudget::LIT3D`** aus der Messung: Toleranz 2, 4000 ppm (0,4 %), wie `RASTER3D`. C2 bis C6 messen neu.
  - **Ohne Allokation:** `no_alloc_render3d` zeichnet jetzt mit Sonne, drei flackernden Lichtern und sechs Lichtstufen. Der eingeschwungene Frame alloziert weiter nichts.
- **Offen für C2:** Sonnenschatten. Die Sonne hat schon `shadows`, die GPU ignoriert es bis dahin. `sun_degenerate_*`, `sun_wall_shadow` und `ramp_lit` haben schattenwerfende Sonnen und bleiben bis dahin draußen. Die Schattenpässe brauchen dieselbe Sonnenbox um das Auge wie die CPU (`shadow_half`, das der Host aus `Renderer::shadow_half` setzt). `Options3d` hat dafür noch kein Feld.
- **Nächster Schritt:** C2 – Sonnenschatten.
