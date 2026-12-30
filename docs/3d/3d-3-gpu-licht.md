# Schritt 3D-3: GPU-Licht in `knorke-render3d`

Stand: 2026-12-18 (E1–E5 entschieden nach den Empfehlungen, Manuel 2026-12-18; ADR 0021 Schnitt 3D-3; C0 bis C6 erledigt, volle Abnahme 2026-12-18; C7 Materialien nachgezogen 2026-12-20, C8 Umgebungslicht und C9 Sonde 2026-12-21, C10 Dunkle Ecken und C11 Diagnose-Ansichten 2026-12-22; was am 2026-12-28 dazukam, steht je Paket in [`unreal/`](unreal/)) · Bezug: ADR 0021, ADR 0013, ADR 0014, ADR 0002, `docs/3d/3d-2-gpu-raster.md`, Plan 17.14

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
| C7 | Materialien (Rauheit, Metall), standardmäßig aus; eigener Test – erledigt 2026-12-20 auf Wunsch von Manuel, [Stand unten](#c7-materialien) |

## Nicht in 3D-3

- Kaskaden und Hardware-PCF (mit dem Shooter, 3D-5)
- Lichtzeilen in 3D (ADR 0021 Nr. 2)
- Transparente Medien aus `knorke-lighting::optics` (Brechung, Kaustiken)
- Globale Beleuchtung, Spiegelungen, SSAO (Umgebungslicht, Sonde und dunkle Ecken kamen danach als C8 bis C10)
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

## Umsetzung (C2, 2026-12-18)

- **Eine Box für beide Lichtwege:** `knorke_scene3d::light::sun_box` baut die Sonnenbox (Basis `light_basis`, auf Texel gerasteter Ursprung, Tiefenbereich über die Höhen der Werfer plus Rand), `slope_bias` liegt daneben. `LightScene::sun_view` der CPU rechnet damit, mit denselben Schritten. Die CPU-Goldens bleiben bitgleich.
- **Karte:** `R32F` mit linearer Tiefe entlang der Sonne, dazu ein eigenes `D32`-Tiefenziel. Der Tiefentest `LESS` behält den nächsten Werfer. Geleert wird auf `f32::MAX` (die CPU nimmt unendlich, das Ergebnis ist gleich). Beide Texturen wachsen nur mit `Options3d::shadow_res`. Die Karte gibt es immer, weil die Flächenprogramme sie binden; ohne Schatten hat sie 1×1 Texel.
- **Schattenpass** vor dem Bild, eigene Programme `scene3d_shadow_grid.vert`, `scene3d_shadow_mesh.vert` und `scene3d_shadow.frag`:
  - Orthografisch über die Box wie `to_light`/`to_map` der CPU, ohne Culling, Alpha-Test auf der Basisstufe (Alpha < 128 = Loch), Textur und Scroll über die Materialtabelle wie beim Werfer der CPU.
  - **Werfer wie auf der CPU:** die Chunk-Puffer des Bildes (Rückseiten mit Bit 30 ausgenommen, die CPU nimmt nur die Vorderseite), Säulen bis zur Sichtweite oder bis `shadow_half` + Zelle; die Schattenquader aus `GridMap::shadow_quads` (Blöcke, Dächer und Deckel mit `SIDE_SUN_ONLY`) bis `shadow_half` + Zelle; opake Meshes mit `cast`; opake Sprites ohne `SPRITE_NO_SHADOW`, Billboards zur Sonne gedreht (`billboard_caster` wie `prepare_billboard`), andere mit ihrer Fläche.
  - **Abweichung vom Befund oben:** Die Schattenquader liegen nicht im `GridMesh`. Sie hängen an der Deckkraft der Texturen zur Frame-Zeit und lesen Säulen zwei Zellen weit. Die GPU baut sie darum je Chunk in eigene Puffer, neu bei jeder Änderung am Gitter und bei jedem Wechsel der Deckkraft einer Textur.
- **Nur bei neuem Schlüssel neu:** Der Schlüssel (FxHash) enthält Box, Auflösung, Auge x/z (es wählt die werfenden Säulen), Sichtweite, Textur-Revision, die aufgelösten Bilder der Materialtabelle (Scroll nur bei Texturen mit Löchern, wie der Schlüssel der CPU), die Deckkraft, je Gitter die Revision des `GridMesh`, je Mesh Revision und Parameter und alle Sprite-Werfer. Ein Frame mit gleichem Schlüssel zeichnet keinen Schattenpass (`Stats3d::shadow_maps_rebuilt`).
- **Abgriff** in `scene3d_light.hlsli` (`SunShadow`): Box und Bias in vier neuen Zeilen der Lichttabelle (jetzt 13 Kopfzeilen), ein `Load` am Texel des Weltpunkts, Schatten bei `lz − slope_bias > Tiefe`, außerhalb der Box oder des Tiefenbereichs hell. Die Karte ist die Storage-Textur `t0` der Flächenprogramme; der Texel-Pool rückt dort auf `t1` bis `t3` (`SCENE3D_SUN_SHADOW`).
- **Neue Felder** `Options3d::{shadow_res, shadow_half, shadow_bias}` mit den Vorgaben der CPU. Der Host setzt `shadow_half` wie `Renderer::shadow_half`, die Testhilfe `lit_options3d` übernimmt alle drei aus dem `LitRenderer`.
- **Abweichungen von der CPU:**
  - Die Höhen der Box (also nur `near`/`far`) nimmt die GPU über ganze Chunks und alle Werfer, die CPU nur über die aufgezeichneten Säulen. Das ändert nur, welche Punkte weit außerhalb aller Werfer als hell gelten.
  - Abdeckung der Kartentexel nach der Top-Left-Regel der Hardware, die CPU nimmt Texel genau auf einer Kante doppelt. Das verschiebt höchstens eine Schattenkante um einen Texel.
  - Ein Werfer mit scrollender oder animierter Textur mit Löchern baut die Karte in jedem Frame neu, ein bewegtes Auge auch (die CPU nur bei neuem Texelraster oder neuen Säulen). Das kostet Zeit, nicht Bildtreue.
- **Nicht in C2:** Weiche Schatten (`shadow_soft > 0`) zeichnet die GPU hart, durchsichtige Werfer (Stipple) fehlen auf der GPU, Punktlicht-Schatten fehlen. `soft_sun_shadow`, `stipple_*` und Bilder mit Punktlicht-Schatten bleiben darum draußen (C3, C4). `dungeon_black` braucht die Palette (C6).
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, Release, 2026-12-18):
  - **Goldens mit harter Sonne** unter `LIT3D`: `sun_wall_shadow` 8 Ausreißer (größte Abweichung 36), `sun_moved` 8 (37), `sprite_silhouette` 8 (43), `sun_degenerate_down` 8 (50), `sun_degenerate_side` 8 (22), `ramp_lit` 8 (41), `anim_shadow_f0`/`f1` je 8 (40), `storey_bridge_street` 17 (0,11 %, 83), `storey_bridge_deck` 3 (49), `storey_gable_house` 8 (103). Damit laufen 13 beleuchtete Goldens auf der GPU.
  - **Vergleichsszene** `light_matches_the_cpu` jetzt auch mit schattenwerfender Sonne (ohne Stipple): höchstens 56 Ausreißer (0,35 %, look_up_turn mit vier Lichtstufen), ohne Schatten sind es dort 51. Ein zweiter Frame mit gleichem Schlüssel zeichnet keine Karte und dasselbe Bild.
  - **Gegenprobe:** Dieselben zwölf Bilder ohne den GPU-Schatten haben zusammen 19 358 Ausreißer (der Test verlangt mehr als 0,4 % je Bild). Beim Bau fehlte die Karte zuerst ganz (falsch zusammengeführte Höhen, die Box wurde unendlich): Die Goldens lagen dann bei 141 bis 4 039 Ausreißern und schlugen an.
  - **`ParityBudget::LIT3D`** bleibt bei Toleranz 2 und 4000 ppm.
  - **Ohne Allokation:** `no_alloc_render3d` zeichnet mit schattenwerfender Sonne und bewegtem Auge, die Karte wird in jedem Frame neu gezeichnet. Der eingeschwungene Frame alloziert nichts.
- **Offen für C3:** Die Schattenquader tragen ihr `SIDE_SUN_ONLY` noch nicht auf die GPU (für die Sonne gleich). Punktlichter dürfen nur die Quader mit Seite −1 zeichnen; dafür braucht `build_shadow` eine Markierung (zum Beispiel ein Bit oder eine getrennte Folge je Chunk). Würfelseiten im Atlas, Normalen-Versatz wie `light_at_impl`, Billboards je Licht gedreht, Billboard-Abgriff an der Achse (`billboard_point_shadow`).
- **Nächster Schritt:** C3 – Punktlicht-Schatten.

## Umsetzung (C3, 2026-12-18)

- **Würfel-Atlas:** eine `R32F`-Textur mit linearer Tiefe, `6 × point_shadow_res` breit. Jedes schattenwerfende Punktlicht hat eine Zeile mit seinen sechs Seiten in der Reihenfolge der CPU (+x −x +y −y +z −z, `face_rows` = `cube_views`). Dazu kommt ein `D32`-Tiefenziel derselben Größe. Der Atlas wächst nur, auf so viele Zeilen wie höchstens gleichzeitig schattenwerfende Lichter da waren (bis 16). Wächst er, werden alle Zeilen neu gezeichnet. Ohne Punktlicht-Schatten hat er 1×1 Texel, weil die Flächenprogramme ihn binden (`t1`, der Texel-Pool rückt auf `t2` bis `t4`).
- **Speicher:** Bei der Vorgabe 128 braucht eine Zeile 384 KiB Farbe und 384 KiB Tiefe. Bei 16 Lichtern sind das 12 MiB, bei 4 Lichtern 3 MiB. Eine Textur je Licht ging nicht: SDL-GPU bindet höchstens 8 Storage-Texturen pro Stufe.
- **Zeichnen:** Die Würfelseiten nutzen dieselben Schattenprogramme wie die Sonne. Halbe Größe 0 in der Uniform heißt Würfelseite: Projektion `(x, y, z − 0,01, z)`. Der Tiefentest `LESS` auf `1 − 0,01/z` schneidet an der Nahebene der CPU (`PERSP_NEAR`). Die lineare Tiefe wird perspektivisch korrekt interpoliert, also wie auf der CPU. Ein Pass für alle neuen Zeilen: Farbe wird geladen, Tiefe einmal geleert, denn die Zeilen liegen getrennt. Jede neue Zeile wird mit dem kleinen Programm `scene3d_shadow_clear.frag` (auf `scene3d_backdrop.vert`) auf `f32::MAX` gesetzt, danach kommt jede Seite mit eigenem Viewport.
- **Werfer wie auf der CPU:** dieselben Draws wie für die Sonne (`casting` sammelt jetzt auch ohne Sonnenschatten). Schattenquader mit `SIDE_SUN_ONLY` tragen `SUN_ONLY` (2) im w der Normalenzeile, das Gitter-Schattenprogramm lässt sie für Würfelseiten weg. Billboards dreht die CPU je Licht (`billboard_caster(s, licht − fuß)` wie `draw_billboard`) und hängt sie an den Werferpuffer, die Sonnen-Billboards sind ein eigener Draw. Pro Licht bleiben Chunks weg, deren Kasten (Zellen plus eine Zelle Rand für schwingende Türen, Höhen der Quader) weiter weg liegt als der Abstand, ab dem die CPU Werfer überspringt (`1,7321 · reach`).
- **Abgriff** in `scene3d_light.hlsli` (`PointShadow`, `CubeShadow`): Normalen-Versatz `p = pos + n · 1,5 · 2d/res`, Seite und Lichtraum mit denselben Achsentauschen wie `cube_light`, ein `Load` in der Zeile des Lichts, Schatten bei `l.z − slope_bias > Tiefe`. Billboards (Normale w = 1) schauen auf ihrer Achse in Pixelhöhe nach, gut einen Texel zum Licht hin (`billboard_point_shadow`). Die Achse steht in den Feldern der Säulenmitte des Sprite-Quads (Sprites haben keine Sichtweite) und kommt als neue Varying `axis` in den Fragment-Shader. Die Lichttabelle trägt die Zeile + 1 im w der Lichtfarbe und die Seitengröße in `Shadow.w`.
- **Nur bei neuem Schlüssel neu:** Jede Zeile hat ihren Schlüssel. Er enthält Position, Seitengröße, den Texturstand (wie bei der Sonne), die Draws in Reichweite des Lichts, seine gedrehten Billboards und die Sprite-Flächen. Das Auge kommt nur hinein, wenn die Sichtweite einen Chunk in Reichweite anschneidet. Flackern ändert den Schlüssel nicht, ein bewegtes Auge meist auch nicht. `Stats3d::shadow_maps_rebuilt` zählt jetzt wie die CPU: Sonnenkarte plus je neu gezeichnetem Würfel eins.
- **Neues Feld** `Options3d::point_shadow_res` (Vorgabe 128 wie die CPU), die Testhilfe `lit_options3d` übernimmt es.
- **Abweichungen von der CPU:**
  - Meshes und Sprite-Flächen gehen in jeden Würfel und seinen Schlüssel ein, ohne Abstandstest. Ein bewegtes Mesh zeichnet darum alle Würfel neu. Das kostet Zeit, nicht Bildtreue.
  - `face_may_see` braucht die GPU nicht: Die Hardware schneidet am Sichtkegel jeder Seite.
  - Abdeckung der Texel nach der Top-Left-Regel, wie bei der Sonne in C2.
  - Weiche Punktschatten (`point_shadow_soft > 0`) zeichnet die GPU hart, Stipple fehlt weiter (C4).
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, Release, 2026-12-18):
  - **Vergleichsszene** `light_matches_the_cpu`: Mit Schatten werfen jetzt Sonne und drei der fünf Punktlichter (Feuer, blaues und weißes Licht). Das Feuer steht direkt neben einem Billboard. Höchstens 57 Ausreißer (0,36 %, look_up_turn mit vier Lichtstufen), größte Abweichung 131. Ohne Schatten sind es dort 51, die Schatten bringen also höchstens 6 dazu. Ein zweiter Frame mit gleichem Schlüssel zeichnet weder Sonnenkarte noch Würfel neu (`shadow_maps_rebuilt` = 0) und gibt dasselbe Bild.
  - **Gegenprobe:** Dieselben zwölf Bilder ohne die GPU-Punktschatten (Sonne bleibt) haben zusammen 15 367 Ausreißer, ganz ohne GPU-Schatten 28 895. Der Test verlangt für beide mehr als 0,4 % je Bild.
  - **Goldens mit harten Punktschatten** unter `LIT3D`: `torch_corridor` 8 Ausreißer (größte Abweichung 22), `torch_in_sun_shadow` 8 (36), `torch_on_wall_no_acne` 8 (14, Flammen-Billboard ohne Schatten an der Fackel). Damit laufen 16 beleuchtete Goldens auf der GPU.
  - **`ParityBudget::LIT3D`** bleibt bei Toleranz 2 und 4000 ppm.
  - **Ohne Allokation:** `no_alloc_render3d` hat jetzt ein schattenwerfendes Punktlicht, das sich in jedem Frame ein wenig bewegt. Sonnenkarte und Würfel werden in jedem Frame neu gezeichnet (`shadow_maps_rebuilt` = 2), der eingeschwungene Frame alloziert nichts.
- **Offen für C4:** weiche Schatten (3×3 gestuft, Sonne und Punktlichter, `soft_sun`/`soft_point` mit `lookup_tap`/`lookup_cube_tap`) und Stipple durchsichtiger Werfer (Bayer im Schatten-Fragment, `pattern_origin` für die Sonne, 0 für Würfelseiten). Dafür braucht der Werferpuffer das Alpha je Quad. `soft_sun_shadow`, `soft_torch_shadow` und `stipple_*` laufen dann auf der GPU. `gap_torch_billboard` und `gap_torch_smoke` zeichnen im Sofortmodus und sind noch nicht im Golden-Satz der GPU.
- **Nächster Schritt:** C4 – weiche Schatten und Stipple.

## Umsetzung (C4, 2026-12-18)

- **Weiche Schatten wie die CPU** (`SoftShadow` in `scene3d_light.hlsli`): dasselbe 3×3-Muster wie `soft_shadow`, also Mitte und Ecken zuerst, bei Gleichstand fertig, sonst die vier Kanten. Jeder Abgriff wird entlang der Lichtrichtung auf die Empfängerebene geschoben, gestuft auf Drittel, dazwischen entscheidet der Bayer-Wert des Bildpunkts (`dither_at`). Die Abgriffe rechnen wie `lookup_tap` und `lookup_cube_tap` mit dem Kegel `TAP_CONE` und der näheren Tiefe von Abgriff und Mitte. Der harte Abgriff ist derselbe Code mit Seitenversatz 0.
  - **Sonne:** Achsen der Sonnenbox, dazu die noch einmal normierte Sonnenrichtung (neue Kopfzeile 13 der Lichttabelle, w = Breite).
  - **Punktlichter:** Basis je Bildpunkt aus Licht → Punkt wie `light_basis`, Normalen-Versatz `n · 3d/res` auf jedem Abgriff wie `soft_point`, Breite in `Counts.z`. Billboards bleiben hart, wie auf der CPU.
- **Eine Quelle:** `soft_width` und `MAX_SOFT` sowie der Ursprung des Stipple-Musters (`stipple_origin`) liegen jetzt in `knorke_scene3d::light`. `knorke-lighting` ruft sie auf, die CPU-Goldens bleiben bitgleich.
- **Stipple durchsichtiger Werfer** im Schatten-Fragment-Shader: Werfer mit Alpha < 1 behalten einen Texel nach `stipple_keeps`, also Zeichen-Alpha × Texel-Alpha in Achteln gegen `BAYER4`. Der Platz im Muster kommt aus einem neuen Fragment-Uniform (`sun_anchor`, `face_anchor`): Bei der Sonne ist er am Weltraster verankert (`pattern_origin`), bei Würfelseiten an Texel (0, 0) der Seite. Der Atlas-Versatz wird herausgerechnet.
- **Werfer mit Alpha** wie `stipple_alpha` der CPU (Licht an, `shadow_stipple`, `BLEND_ALPHA`, Alpha > 0, höchstens 1):
  - Glas des Gitters, auch Rückseiten, in den Spalten bis zur Schattenreichweite.
  - Alpha-Sprites: Billboards je Licht gedreht, sonst ihre Fläche.
  - Alpha-Meshes mit `cast`.

  Quads im Werferpuffer tragen ihr Alpha statt des Lichts in `m.x` (ein Bit im Draw-Uniform sagt das dem Shader). Mesh-Draws tragen es statt des Lichts im Uniform. Alpha geht in den Schlüssel ein.
- **Neue Felder** `Options3d::{shadow_soft, point_shadow_soft, shadow_stipple}` mit den Vorgaben der CPU (0, 0, an). Die Testhilfe `lit_options3d` übernimmt alle drei.
- **Abweichungen:** keine neuen. Glas geht wie die Sprite-Flächen ohne Abstandstest in jeden Würfel ein (kostet Zeit, nicht Bildtreue, wie in C3).
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, Release, 2026-12-18):
  - **Neue Goldens auf der GPU** unter `LIT3D`: `soft_sun_shadow` 8 Ausreißer (größte Abweichung 36), `soft_torch_shadow` 8 (14), `stipple_glass_wall` 15 (48), `stipple_ghost_sprite` 10 (48), dazu `gap_torch_billboard` 8 (139, harte Punktschatten aus C3, jetzt als Szene mit Zeichenliste nachgebaut). Damit laufen 21 beleuchtete Goldens auf der GPU. Die übrigen Goldens bleiben gleich.
  - **Vergleichsszene** `light_matches_the_cpu` jetzt mit `shadow_stipple` an (Glas, Alpha-Sprites und -Meshes werfen), die Bilder mit vier Lichtstufen zusätzlich mit weichen Kanten (0,2) für Sonne und Punktlichter. Höchstens 67 Ausreißer (0,42 %, look_up_turn weich mit Lichtstufen), harte Bilder höchstens 56. Die neuen Ausreißer liegen einzeln verstreut: Jeder der neun Abgriffe kann wie der harte auf der anderen Seite einer Texelkante landen.
  - **Gegenprobe:** Dieselben Bilder auf der GPU ohne Stipple haben zusammen 21 706 Ausreißer (zwölf Bilder), mit harten statt weichen Kanten 11 816 (sechs Bilder). Ohne Punktschatten sind es 36 155, ganz ohne Schatten 45 360. Der Test verlangt für jede Gegenprobe mehr Ausreißer, als das Budget in allen Bildern zusammen erlaubt. Auf der CPU unterscheiden sich `soft_sun_shadow` und `sun_wall_shadow` in 578 Pixeln. Die harte GPU-Sonne läge dort also weit über dem Budget.
  - **`ParityBudget::LIT3D`** aus der Messung: Toleranz 2, jetzt 5000 ppm (0,5 %) statt 4000. Gemessen sind höchstens 0,42 %.
  - **Ohne Allokation:** `no_alloc_render3d` zeichnet mit weichen Kanten für Sonne und Punktlicht und mit Stipple (Glas, Alpha-Billboard, neues Alpha-Mesh). Der eingeschwungene Frame alloziert nichts.
  - **Kosten, grob:** Ein weicher Schatten kostet bis zu neun Lookups pro Licht und Bildpunkt statt einem. Wo Mitte und Ecken übereinstimmen, sind es fünf. Gemessen wurde die Wandzeit eines ganzen Frames (prepare, record, submit und warten, Karten behalten) der Vergleichsszene bei 1280×800, im Mittel über 40 Frames, mit einem Wegwerftest. Hart liegen die Kameras bei 3,5–5,5 ms, weich bei 4,6–7,4 ms. Am deutlichsten ist es bei near_clip: 4,0–4,4 ms hart gegen 6,0–6,5 ms weich, Vulkan und D3D12 ähnlich. Die Werte streuen um etwa 1 ms. Eine GPU-Zeitmessung (Timestamps) gibt es nicht.
- **Offen für C5:** Nebel, Himmel, Grading und Backdrop-Tönung. `gap_torch_smoke` zeichnet Partikel im Sofortmodus (`draw_particles`) und hat keinen Zeichenlisten-Weg, es bleibt draußen, bis die Liste solche Partikel kennt.
- **Nächster Schritt:** C5 – Nebel, Himmel, Grading.

## Umsetzung (C5, 2026-12-18)

- **Eine Quelle:**
  - Die Himmelstönung liegt jetzt in `Scene3d::lights` (`Lights::sky_tint`, Vorgabe Weiß × 1). `LitRenderer::set_sky_tint` schreibt dorthin, die CPU liest sie beim Abschluss des Frames. `LightScene` hat keine eigene Tönung mehr.
  - Himmelsverlauf und Grading (`Look`, bisher privat in `knorke-render`) liegen in `knorke_scene3d::look`, mit denselben Formeln und Setzern. `RendererCore::look()` gibt sie für die GPU heraus.
  - Die CPU-Goldens bleiben bitgleich.
- **Neue Felder** `Options3d::fog` (`Fog`: Anfang, Ende, Rest, Farbe wie `fog_*` der CPU) und `Options3d::look`. Die Testhilfen übernehmen beides vom CPU-Renderer.
- **Ein Uniform für alle Farbprogramme** (`LookUniform`, `scene3d_look.hlsli`, sieben `float4`): Nebelfarbe, Nebelbereich mit Nahebene, Grading, Zenit und Verlaufshöhe, Himmelstönung, `LUMA_709` aus `knorke-math` und die Schalter. Es hängt an Flächen-, Blend-, Partikel- und Backdrop-Programmen.
- **Nebel wie `surface_h`** (`SurfaceColor`):
  - Beleuchtet: Farbe × Licht × f + Nebelfarbe × (1 − f).
  - Unbeleuchtet: Licht × f gemeinsam gestuft, die Nebelfarbe füllt den Rest wie auf der CPU.
  - Partikel: als fertige Farbe gemischt.
  - Additives: mal Alpha × Nebelfaktor.
  - Die Tiefe ist die Sichttiefe near/depth, wie beim Licht.
- **Hintergrund wie `shade_rows`:** Der Backdrop-Shader rechnet Verlauf, Tönung (nur mit Licht), Tönung der Ebenen mit `BACKDROP_TINT` und die Nebelmischung bei `fog_min` für Ebenen mit `BACKDROP_FOG`. Mit Verlauf läuft er auch ohne Ebenen. Ohne beides ist die Löschfarbe der getönte und gegradete Hintergrund (`Look::grade` in Rust).
- **Grading pro Fragment statt im Look-Pass:** Jedes Farbprogramm gradet seine Ausgabe. Das Grading ist linear in der Farbe, und Mischen und Addieren sind es auch. Darum ist das Grading jeder Schicht vor der Mischung des Ziels dasselbe wie das Grading des fertigen Pixels auf der CPU, bis auf Rundung (RGBA16F). So braucht C5 keinen eigenen Pass. C6 kann es in den Look-Pass ziehen, wenn der ohnehin die fertige Farbe liest.
- **Nicht in C5:** Das alte Richtungslicht ohne Lichtpass (`sun_dir`/`sun_strength`) fehlt auf der GPU. Es braucht nur `palette_dither`, das ohnehin auf die Palette wartet (C6).
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, Release, 2026-12-18):
  - **Golden** `doom_light` (Nebel und acht Lichtstufen, unbeleuchtet) läuft jetzt auf der GPU: 12 Ausreißer (0,08 %), größte Abweichung 100. Kein anderer Golden nutzt Nebel, Verlauf, Grading oder Tönung. Die übrigen fehlenden Goldens brauchen Palette oder Konturen (C6) oder Partikel im Sofortmodus (`gap_torch_smoke`).
  - **Vergleichsszene** `light_matches_the_cpu`: Die zwölf Bilder mit Lichtstufen haben jetzt Nebel, einen Hintergrund in Nebelfarbe mit Verlauf (ohne den alten Himmel, damit er sichtbar ist), Himmelstönung, Grading und Nebel auf zwei Backdrop-Ebenen. Höchstens 66 Ausreißer (0,41 %, look_up_turn weich mit Schatten), die Backdrop-Kameras 0. Ohne Look waren es dort 67.
  - **Gegenprobe:** Dieselben zwölf Bilder auf der GPU ohne Nebel haben zusammen 66 731 Ausreißer, ohne Grading 190 529, ohne Verlauf 28 952, ohne Tönung 57 148. Der Test verlangt für jede mehr, als das Budget in allen zwölf Bildern zusammen erlaubt. Beim Bau wurde der Hintergrund zuerst doppelt getönt und gegradet; die Backdrop-Kameras lagen dann bei 8 852 bis 8 947 Ausreißern und schlugen an.
  - **`ParityBudget::LIT3D`** bleibt bei Toleranz 2 und 5000 ppm.
  - **Ohne Allokation:** `no_alloc_render3d` zeichnet mit Nebel, Verlauf, Tönung und Grading. Der eingeschwungene Frame alloziert nichts.
- **Offen für C6:** Look-Pass mit Konturen, Palette und Dither, dazu das alte Richtungslicht für `palette_dither`. Ob das Grading dorthin zieht, entscheidet C6; das Bild ändert sich dadurch nicht.
- **Nächster Schritt:** C6 – Look-Pass.

## Umsetzung (C6, 2026-12-18)

- **Was nach dem Schattieren kommt, wie auf der CPU** (`shade_rows`, `apply_outlines`):
  - **Palette:** sRGB-Wert plus Bayer-Dither (`BAYER4`, `dither_strength`), gerundet, dann der nächste Paletteneintrag. Mit Licht bleibt reines Schwarz ohne Dither.
  - **Konturen:** Ein Pixel ist Rand, wenn ein Nachbar leer oder viel weiter weg ist (`outline_depth`), oder wenn rechts oder unten die Normalen bei etwa gleicher Tiefe knicken (`outline_normal`). Er bekommt die Konturfarbe, mit `outline_mix` in sRGB mit seiner eigenen Ausgabe gemischt, danach wieder den Paletteneintrag.
  - **Altes Richtungslicht** (`sun_dir`/`sun_strength`, nur unbeleuchtet): eine neue Zeile im Look-Uniform, gerechnet im unbeleuchteten Zweig von `SurfaceColor` mit der Flächennormale.
- **Eine Quelle:** Die Palette (`Palette`, bisher privat in `knorke-render`) liegt jetzt in `knorke_scene3d::palette`, mit derselben Suche: exakte Palettenfarben auf ihren ersten Index, alle anderen auf den Eintrag ihrer 6-Bit-Zelle. `RendererCore::palette()` gibt sie für die GPU heraus. `palette_table` schreibt ihre Tabellen für die GPU, 300 KiB: gepackte Farben, Index je Zelle, ein Bit je Zelle mit Palettenfarbe. Neu hochgeladen wird nur, wenn sich die Farben ändern. Die CPU-Goldens bleiben bitgleich.
- **Neue Felder:** `Options3d::{sun_dir, sun_strength, quantize, dither, dither_strength, outlines}` mit den Vorgaben der CPU. `outlines` ist ein `Option<Outlines>` (Tiefe, Knick, Farbe, Mischung). Dazu kommt `Frame3d::palette`. Die Testhilfe `options3d` übernimmt alles vom CPU-Renderer.
- **Look-Pass** (`scene3d_look.frag` auf `scene3d_backdrop.vert`), nur wenn eine Palette quantisiert oder Konturen an sind. Sonst zeichnet die Szene wie bisher direkt ins Ziel. Mit Look-Pass:
  - Die Szene zeichnet in ein eigenes Bild (`RGBA16F`).
  - Mit Konturen schreiben die opaken Programme als zweites Ziel (`RGBA32F`) Flächennormale und Sichttiefe, wie sie im G-Buffer der CPU stehen. Dafür gibt es die sechs opaken Programme ein zweites Mal mit diesem Ziel, der Backdrop schreibt dort 0, also „nichts gezeichnet“. Die transparenten Draws folgen in einem zweiten Pass ohne dieses Ziel, die Tiefe wird dafür gespeichert.
  - Der Look-Pass liest Bild und Flächen als Storage-Texturen und die Tabellen als Storage-Buffer. Er schreibt jeden Pixel des Ziels einmal.
  - Bild und Flächenziel wachsen nicht, sie folgen der Zielgröße. Ohne Konturen hat das Flächenziel 1×1 Texel, weil der Look-Pass es bindet.
- **Ausgabe:** Geänderte Pixel schreibt der Look-Pass als linearen Wert ihres sRGB-Codes, alle anderen unverändert. Ein Test zeigt, dass `RGBA16F` jeden der 256 Codes über die sRGB-Kodierung beim Auslesen genau zurückgibt.
- **Partikel** tragen für die Konturen ihre Normale (−Blickrichtung wie auf der CPU) als neue Varying.
- **`DrawItem::Particle`:** Ein einzelner Partikel des Hosts in der Zeichenliste, gezeichnet wie `draw_particles`. Damit kommen Partikel im Sofortmodus auf die GPU. Die GPU legt opake Partikel in Folge in einen Draw.
- **Abweichungen:**
  - Grading bleibt pro Fragment (C5). Es ist linear, das Bild ist dasselbe, und der Look-Pass bleibt kleiner.
  - Die sRGB-Kodierung vor der Palette rechnet die GPU mit der Kurve (`pow`), die CPU mit ihrer Tabelle (4097 Stützstellen, interpoliert). Der Unterschied liegt weit unter einem Farbschritt.
  - Palettenindizes (`Renderer::indexed`) gibt die GPU nicht aus, nur Farben. Eine Palette ohne `quantize` ändert auf der CPU nur die Indizes, die GPU zeichnet dann ohne Look-Pass.
- **Die fehlenden Goldens:**
  - `backdrop_behind_geometry`, `outlines`, `palette_dither` und `dungeon_black` brauchten den Look-Pass.
  - `rain_town`, `gap_tall_block_shadow` und `gap_wall_ceiling_joint` brauchten nichts Neues. Es fehlten nur Szenen mit Zeichenliste (Regen mit `DrawItem::Emitters(Some(grid))`). Ihre Bauteile liegen jetzt in `tests/common` und dienen CPU- und GPU-Test (`room`, `block_yard`, `smoke_puffs`).
  - `gap_torch_smoke` brauchte `DrawItem::Particle`.

  Damit laufen alle 55 Goldens auf der GPU.
- **Prüfung** (RX 6700 XT, Windows 11, Vulkan und D3D12 gleich, Release, 2026-12-18):
  - **Neue Goldens auf der GPU** unter `LIT3D`: `palette_dither` 12 Ausreißer (größte Abweichung 160), `outlines` 12 (133), `backdrop_behind_geometry` 7 (160), `dungeon_black` 0, `rain_town` 10 (74), `gap_torch_smoke` 7 (139), `gap_wall_ceiling_joint` 6 (59), `gap_tall_block_shadow` 8 (41).
  - **Ganzer Satz:** Unter `LIT3D` liegen 30 Goldens, höchstens 17 Ausreißer (0,11 %, `storey_bridge_street`). Unter `RASTER3D` liegen 25, höchstens 29 (0,18 %, `look_up_turn`). Die Post-Kette bleibt bei `plain_front` gleich.
  - **Vergleichsszene** `light_matches_the_cpu`: Die zwölf Bilder mit Lichtstufen haben jetzt zusätzlich Konturen und eine 16-Farben-Palette mit Dither, über Glas, Alpha-Sprites und Partikeln (also mit zweitem Pass). Höchstens 47 Ausreißer (0,29 %, look_up_turn), über alle 24 Bilder höchstens 56 (0,35 %).
  - **Gegenproben:** `palette_dither` auf der GPU ohne Palette 16 000 Ausreißer, ohne Dither 4 719, ohne altes Richtungslicht 7 193. `outlines` ohne Konturen 890, `backdrop_behind_geometry` ohne Konturen 518. In der Vergleichsszene fehlen ohne Konturen / Palette / Dither zusammen 12 955 / 178 134 / 36 454 Ausreißer. Jede Gegenprobe liegt über dem Budget, die der Vergleichsszene über dem Budget aller zwölf Bilder zusammen.
  - **`ParityBudget::LIT3D`** bleibt bei Toleranz 2 und 5000 ppm. Gemessen sind höchstens 0,35 %. Weil die Palette ganze Farbindizes kippen kann, bleibt das Budget, statt auf 4000 ppm zurückzugehen.
  - **Ohne Allokation:** `no_alloc_render3d` zeichnet jetzt mit Palette, Dither, Konturen und einem `DrawItem::Particle`, also mit eigenem Bild, Flächenziel, zwei Szenen-Pässen und Look-Pass. Der eingeschwungene Frame alloziert nichts.
  - **Kosten** wurden nicht gemessen.
- **C7** war am 2026-12-18 vertagt und ist am 2026-12-20 gebaut, siehe [C7 Materialien](#c7-materialien).
- **Nächster Schritt:** 3D-3 ist abgeschlossen. Weiter mit 3D-5 oder einem Spiel, das das GPU-Licht nutzt (Plan 17.14, 17.19).

## Zusammenfassung C0–C6

| # | Ergebnis |
|---|---|
| C0 | Lichtmodell in `knorke-scene3d` (E1 A), `knorke-lighting` nutzt es; CPU-Bilder bitgleich |
| C1 | `Scene3d::lights` als eine Quelle; Licht ohne Schatten auf der GPU (Umgebung, Sonne, 16 Punktlichter, Flackern, Lichtstufen, Partikel-Licht) als Uniform |
| C2 | Sonnenschatten in `R32F` mit linearer Tiefe, Box, Rasterung und Bias wie die CPU, Schattenquader, Karte nur bei neuem Schlüssel |
| C3 | Punktlicht-Schatten im Würfel-Atlas, eine Zeile je Licht, Billboards je Licht gedreht |
| C4 | Weiche Schatten (3×3 gestuft) und Stipple durchsichtiger Werfer |
| C5 | Nebel, Himmelsverlauf, Himmelstönung, Grading (pro Fragment), `Look` in `knorke-scene3d` |
| C6 | Look-Pass mit Palette, Dither und Konturen, altes Richtungslicht, `Palette` in `knorke-scene3d`, `DrawItem::Particle`; alle 55 Goldens auf der GPU |

Gemessen auf RX 6700 XT, Vulkan und D3D12 gleich: alle Goldens höchstens 0,18 % Ausreißer über ±2, die Vergleichsszene mit Licht, Schatten und Look höchstens 0,35 %. `LIT3D` = Toleranz 2, 5000 ppm. Der eingeschwungene Frame alloziert nichts.

### C7 Materialien

Stand 2026-12-20. Manuel hat Materialien wie in Unreal und glTF gewählt (Rauheit und Metall), vor der Shooter-Demo (3D-5).

- **Angabe je Textur:** `Textures::set_surface(id, Some(Surface { roughness, metallic }))`. Ohne Angabe bleibt die Textur matt. Der Renderer schlägt unter der Textur nach, die er abtastet. Eine Animation nimmt also die Angabe ihres aktuellen Bilds. Billboards bleiben matt.
- **Weg zur GPU:** Die Angaben hängen als weitere Einträge an der Texturtabelle des Texel-Pools. Die Licht-Uniform nennt den ersten Eintrag (`Counts.w`, 0 = keine Angabe in der Szene). Keine neue Bindung, kein neues Varying, die Vertex-Shader sind unverändert. Eine geänderte Angabe baut den Pool neu, die Schattenkarten bleiben.
- **Formel** in `scene3d_light.hlsli`: GGX mit höhenkorreliertem Smith-Term und Schlick-Fresnel je Lampe. Das Umgebungslicht spiegelt über die Näherung von Karis (2014), damit Metall ohne Lampe nicht schwarz wird. Diffus bleibt `Farbe · (1 − Metall)`. Der Glanz läuft durch dieselben Lichtstufen wie das übrige Licht. Die Rauheit ist nach unten auf 0,045 begrenzt.
- **Aus:** Ohne Angabe überspringt der Shader das Nachschlagen. Die 55 Goldens und der CPU-Vergleich bleiben im Budget `LIT3D`.
- **Test** `gpu_scene3d_material.rs` (RX 6700 XT, Vulkan und D3D12): Boden unter einer Lampe. Glatter Boden zeigt einen Glanzfleck, rauer einen schwächeren, Metall hat unter der Lampe kein Streulicht, Lichtstufen behalten den Fleck, ohne Angabe entsteht bitgleich das matte Bild, beide Treiber liegen in `LIT3D`. Bilder mit `KNORKE_SAVE=1`.
- **Grenzen:** Nur auf der GPU, das CPU-Bild bleibt matt. Ein Wert je Textur, keine Karten je Pixel. Keine Spiegelung der Umgebung. Die C-Schnittstelle (`knorke-pixel-c`) reicht die Angabe noch nicht durch. Kosten wurden nicht gemessen.

### C8 Umgebungslicht

Stand 2026-12-21. Manuel hat nach der Skelett-Animation besseres Licht gewählt (indirektes Licht und Spiegelungen, Vorbild Unity). Gebaut ist der erste Schritt ohne neue GPU-Fähigkeiten.

- **Angabe:** `Options3d::environment = Some(Environment { zenith, horizon, ground, strength })`. Drei Farben: Himmel oben, Horizont, Boden. Die Bodenfarbe steht für das Licht, das vom Boden zurückkommt.
- **Streulicht:** Statt des festen Umgebungswerts bekommt eine Fläche eine Mischung nach ihrer Richtung. Oberseiten sehen den Himmel, Unterseiten den Boden, Wände die Hälfte von beidem (`EnvAround`).
- **Spiegelung:** Eine Textur mit `Surface` spiegelt die drei Farben in Blickrichtung (`EnvAlong`). Je rauer, desto verwaschener. Die Stärke folgt weiter der Näherung von Karis: flach angesehen spiegelt eine Fläche stärker.
- **Weg zur GPU:** Drei Zeilen mehr in der Licht-Uniform vor den Punktlichtern. Keine neue Textur, kein neuer Pass.
- **Aus:** Ohne Angabe rechnet der Shader wie bisher. `gpu_scene3d_material.rs` prüft, dass das Bild dann Bit für Bit gleich bleibt.
- **Test** `the_environment_lights_and_mirrors` (RX 6700 XT, Vulkan und D3D12): Der Boden wird vom Himmel hell und von der Bodenfarbe nicht. Ein glatter Boden spiegelt den Himmel, in der Ferne mehr als doppelt so stark wie nah am Auge. Beide Backends im Budget `LIT3D`.
- **Grenzen:** Die Farben hängen nicht vom Ort ab. Ein Raum spiegelt denselben Himmel wie ein Hof, deshalb ist es nur für offene Szenen gedacht. Gespiegelt werden nur die drei Farben, keine Wände und Figuren. Verdeckung in Ecken kam mit C10. Partikel nehmen weiter den festen Umgebungswert. Nur GPU.
- **Nächster Schritt** dafür war die Sonde: ein Rundum-Bild der Szene an einem Punkt, das Streulicht und Spiegelung liefert. Gebaut als C9, ohne Würfel-Texturen und Detailstufen in `knorke-gpu`.

### C9 Sonde

Stand 2026-12-21. Manuel hat nach dem Umgebungslicht echte Spiegelungen und Licht aus der Szene gewählt (Sonden, Vorbild Unity).

- **Aufnahme:** `Renderer3d::take_probe(cmd, &frame, size)` zeichnet Szene und Liste des Frames sechsmal rund um sein Auge, je 90° breit und `size` Texel groß (Zweierpotenz bis 512). Gezeichnet wird wie jedes Bild, nur ohne Grading, Palette und Konturen. Die Aufnahme liegt im geliehenen Command Buffer und liest nichts zurück (ADR 0002). Eine neue Aufnahme ersetzt die alte.
- **Angabe:** `Options3d::probe = Some(Probe { room, strength })`. Vor der ersten Aufnahme ändert die Angabe nichts.
- **Streulicht:** Eine matte Fläche bekommt statt Grundwert oder Umgebungslicht das Licht der sechs Bilder: 55,4 % von der Seite, auf die sie schaut, und je 11,15 % von den vier Seiten daneben (`ProbeAround`). Das sind die Anteile, die eine Fläche in der Mitte eines Würfels von seinen Seiten erhält.
- **Spiegelung:** Eine Textur mit `Surface` spiegelt die Bilder (`ProbeAlong`). Glatt spiegelt scharf, rau verwaschen: Die Tabelle hält jedes Bild in allen halbierten Größen bis 1×1, die Rauheit wählt die Größe (Kurve wie in Unity). Zwischen den vier nächsten Texeln und zwischen zwei Größen wird gemischt, auch über die Kanten der sechs Bilder hinweg, damit keine Naht entsteht.
- **Raum:** `room` nennt den Quader, auf dem die Bilder liegen, meist Wände, Boden und Decke. Der Shader verfolgt den gespiegelten Strahl bis zu diesem Quader und schlägt in der Richtung vom Aufnahmeort zum Treffpunkt nach (`ProbeDir`). So steht das Spiegelbild einer Wand dort, wo die Wand ist, egal wo der Spiegel liegt. Ohne `room` gilt die Szene als weit weg. Das stimmt dann nur nahe am Aufnahmeort.
- **Weg zur GPU:** `knorke-gpu` kann weder Würfel-Texturen noch Detailstufen, und die Flächenshader tasten keine Textur ab, sie lesen Storage-Buffer. Die Sonde ist deshalb ein weiterer Buffer. Die sechs Bilder werden in einen Streifen kopiert. Ein Compute-Pass (`scene3d_probe.comp`) packt ihn in die Tabelle: je Texel 10 Bit je Kanal (Wurzel der linearen Farbe), am Ende sechs Einträge mit dem Streulicht je Seite. Dazu kommen drei Zeilen in der Licht-Uniform. Neu in `knorke-gpu` ist nur `Storage::computed` (Compute schreibt, Grafik liest).
- **Aus:** Ohne Angabe rechnet der Shader wie bisher. Der Test prüft, dass das Bild dann Bit für Bit gleich bleibt. Die Goldens und der CPU-Vergleich bleiben im Budget `LIT3D`.
- **Test** `gpu_scene3d_probe.rs` (RX 6700 XT, Vulkan und D3D12): Würfelraum mit vierfarbigen Wänden. Der matte Boden hat die Farbe aus der Formel (±3 von 255). Ein Spiegelboden zeigt das Bild einer Kamera unter dem Boden (mittlere Abweichung höchstens 12 von 255; die seitenverkehrte Gegenprobe ist mehr als sechsmal schlechter). Ein rauer Boden zeigt weniger als ein Drittel der Farbunterschiede des Spiegelbodens und keine Kanten. Eine zweite Aufnahme ersetzt die erste. Aufnahme und Bild in einem Command Buffer ergeben dasselbe wie in zwei. Eine falsche Größe meldet `knorke.render3d.probe.size`. Beide Backends liegen in `LIT3D`. Bilder mit `KNORKE_SAVE=1`. Der Vertragstest `no_alloc_render3d` zeichnet seine Bilder jetzt mit Sonde und alloziert weiter nichts. `gpu_range` prüft, dass der Boden des Schießstands vor der Mauer die Mauer und nah am Spieler den Himmel spiegelt.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-21, Release): Schießstand mit Sonde 256, Blick vom Start leicht nach unten, 2000 Bilder abwechselnd mit und ohne Sonde, je Bild `submit_and_wait`. Die Zahl ist der Median der Zeit von der Abgabe bis die GPU fertig ist, aus zwei Läufen. Das Aufzeichnen auf der CPU bleibt gleich (0,4 bis 0,6 ms in 1920×1080).

  | | ohne Sonde | mit Sonde | Aufschlag |
  |---|---|---|---|
  | Vulkan 1920×1080 | 1,20 / 1,59 ms | 1,34 / 1,77 ms | 11 % |
  | Vulkan 3840×2160 | 2,68 / 2,72 ms | 3,15 / 3,21 ms | 18 % |
  | D3D12 1920×1080 | 1,10 / 1,11 ms | 1,22 / 1,24 ms | 11 bis 12 % |
  | D3D12 3840×2160 | 2,51 / 2,61 ms | 2,99 / 3,10 ms | 19 % |

  Die erste Fassung kostete in derselben Messung 15 bis 39 % (bei anderer Last auf dem Rechner, deshalb nur das Verhältnis). Zwei Änderungen ohne sichtbaren Unterschied haben das gesenkt: Liegen alle vier Texel in einem Bild, entfällt der Weg über die Nachbarbilder. Und das Streulicht je Seite steht fertig in der Tabelle, statt je Pixel aus sechs Texeln gerechnet zu werden. Die Aufnahme selbst kostet einmalig 13 bis 21 ms über einem normalen Bild. Bei dieser einen Messung lief nebenher ein Spiel auf dem Rechner, der Wert ist deshalb eher zu hoch.
- **Grenzen:**
  - Es gibt eine Sonde je Renderer, sie gilt für die ganze Szene. Mehrere Räume brauchen mehrere Sonden.
  - Was im Raum steht und nicht auf dem Quader liegt (Säulen, Tafeln), spiegelt sich versetzt.
  - Was sich bewegt, gehört nicht in die Aufnahme. Es hat dann kein Spiegelbild.
  - Die Bilder werden auf 1 geklemmt (kein HDR). Eine sehr helle Lampe spiegelt nicht heller als Weiß.
  - Die Schärfe hängt an der Bildgröße: Dieselbe Rauheit spiegelt mit 256 Texeln schärfer als mit 128.
  - Billboards und Backdrop-Layer werden je Ansicht gezeichnet und können an den Kanten der sechs Bilder brechen. Der Himmelsverlauf nicht.
  - Raue Flächen nehmen am Wandfuß etwas Bodenfarbe mit, weil die groben Größen weit mitteln.
  - Virtualisierte Geometrie erscheint mit den Seiten, die bei der Aufnahme geladen sind. Der Schießstand nimmt im ersten Bild auf, also mit den groben. Ein Vergleich mit einer Aufnahme nach 240 Bildern mit Rundumblick zeigte im Spiegelbild keinen Unterschied, der auffällt (eigener Augenschein an vergrößerten Ausschnitten, kein Test).
  - Jede Aufnahme zeichnet die Schattenkarte der Sonne neu. Partikel nehmen weiter den festen Umgebungswert. Nur GPU. Die C-Schnittstelle reicht die Angabe nicht durch.
- **Abnahme** (RX 6700 XT, Windows 11, 2026-12-21): `fmt`, `xtask deps`, `xtask standalone`, `build --workspace` und `test --workspace --lib` (1051 Tests) sind grün. `clippy --workspace --all-targets --all-features` meldete eine Warnung im neuen Test, sie ist behoben; die geänderten Crates liefen danach ohne Warnung. Grün sind alle Tests von `knorke-gpu`, `knorke-render3d`, `knorke-pixel-c` und `knorke-range`, aus `knorke-integration` `images` (92 Tests mit den Goldens), `gpu_scene3d_material`, `gpu_scene3d_parity`, `gpu_scene3d_probe` und `shader_sources`, aus den Vertragstests `no_alloc_render3d`, `virtual_geometry` und `layout`. Das sind alle Crates, die vom Renderer abhängen. Der volle Lauf fehlte an dem Abend wegen Speichermangels und ist am 2026-12-22 mit C10 nachgeholt (siehe dort).
- **Nächste Schritte** stehen in [Plan 17.11](../plan.md#1711-aktuell-diskutierte-und-erforschte-konzepte-recherche-2026-11-23): ein Spiegelbild für Bewegtes (Spiegelung aus dem fertigen Bild oder ebene Spiegel), mehrere Sonden mit Überblenden. Dunkle Ecken sind mit C10 gebaut.

### C10 Dunkle Ecken

Stand 2026-12-22. Plan 17.20, Liste A, Nr. 1.

- **Verbraucher und Problem:** der Schießstand. Säulen, Scheiben und Wachen wirkten aufgeklebt, Ecken und Fugen hatten keine Tiefe.
- **Angabe:** `Options3d::ambient_occlusion = Some(AmbientOcclusion { radius, strength })`, Standard 2,0 und 1,0. `None` = aus und ohne Kosten. Der Schießstand schaltet sie ein (`View::ambient_occlusion`).
- **Verfahren:** GTAO nach Jimenez, Wu, Pesce und Jarabo (SIGGRAPH 2016). Die Formel ist aus dem Gedächtnis umgesetzt und selbst nachgerechnet, die Quelle nicht neu gelesen (Plan 17.11). Zwei Vollbild-Pässe laufen nach den opaken und vor den durchsichtigen Flächen (`renderer/ambient.rs`):
  1. `scene3d_ambient_occlusion.frag` liest nur den Tiefenpuffer. Die Normale kommt aus der Tiefe der Nachbarn. Jedes Pixel sucht entlang einer von 16 Richtungen (4×4-Muster) nach beiden Seiten in je 4 Schritten, was über seine Fläche ragt. Eine RG8-Karte in Zielgröße nimmt den verdeckten Anteil und das Gewicht der Richtung auf.
  2. `scene3d_ambient_shade.frag` mittelt 4×4 Pixel derselben Fläche und legt den Schatten über das Bild. Unter Nebel bekommt der Schatten den Nebelanteil der Bildfarbe. Offene Pixel bleiben bitgleich.
- **Kosten senken:** Beide Pässe holen vier Texel je Zugriff (`Gather`). Das spart rund ein Fünftel des Aufschlags gegenüber einzelnen Zugriffen, das Bild ist gleich.
- **Sonde:** Ihre Aufnahme zeichnet ohne diesen Schatten.
- **Tests** (RX 6700 XT, Vulkan und D3D12): `gpu_scene3d_ambient_occlusion.rs` zeichnet Boden, Wand und Kiste unter gleichmäßigem Licht (Radius 0,8). In der Ecke behält der Boden 66 % und die Wand 71 % des Lichts, am Fuß der Kiste sind es 63 %. Der Schatten nimmt mit dem Abstand ab und ist ab 0,6 weg. Offene Flächen, Himmel, Glas und Konturen bleiben bitgleich. Voller Nebel verdeckt den Schatten. `corners_are_shaded` in `gpu_range.rs` prüft im Schießstand, dass kein Pixel um mehr als eine Stufe heller und mindestens ein Zehntel dunkler wird. `no_alloc_render3d` zeichnet jetzt mit Schatten und alloziert weiter nichts.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-22, Release, ein Lauf): Schießstand, Blick vom Start, Neigung −0,2, Radius 2,0. 140 Runden abwechselnd ohne und mit Schatten, die ersten 20 verworfen. Je Runde 16 Bilder direkt hintereinander abgegeben und einmal gewartet, Median der Zeit je Bild. Wer je Bild wartet, misst falsch: Die Karte taktet dann zwischen den Bildern herunter.

  | | ohne | mit | Aufschlag |
  |---|---|---|---|
  | Vulkan 1920×1080 | 1,135 ms | 1,551 ms | 0,416 ms (37 %) |
  | Vulkan 3840×2160 | 2,853 ms | 4,993 ms | 2,140 ms (75 %) |
  | D3D12 1920×1080 | 1,105 ms | 1,513 ms | 0,407 ms (37 %) |
  | D3D12 3840×2160 | 2,895 ms | 4,961 ms | 2,065 ms (71 %) |

- **Grenzen:**
  - Der Schatten liegt über dem fertigen Bild, also auch über dem Licht von Sonne und Lampen. Unreal legt ihn nur auf das indirekte Licht.
  - Was das Bild nicht zeigt, wirft keinen Schatten: Rückseiten und alles jenseits des Bildrands.
  - Kein Filter über die Zeit, nur die Mittelung über 4×4 Pixel.
  - An Außenkanten kann ein Pixel die Normale der Nachbarfläche bekommen (ein Pixel breit).
  - Spürbar ist der Schatten etwa bis zum halben Radius, bei drei Vierteln ist er weg.
  - Dünne Dinge wie die Beine der Wache werfen einen weichen Hof auf den Boden dahinter. Eine Schätzung der Dicke fehlt.
  - Nur GPU. Die C-Schnittstelle reicht die Angabe nicht durch.
- **Offen** (Plan 17.20): Karte in halber Auflösung, Schatten nur auf das Umgebungslicht, Dicken-Schätzung.
- **Abnahme** (RX 6700 XT, Windows 11, 2026-12-22): `xtask shaders`, `fmt`, Clippy mit allen Targets und Features (0 Warnungen), `xtask deps`, `xtask standalone`, `build --workspace` (eine Cargo-Warnung: `knorke-light2d` und `knorke-light2d-c` haben denselben Dateinamen) und `test --workspace --lib` (1052 Tests) sind grün. Grün sind auch alle Tests von `knorke-gpu`, `knorke-render3d`, `knorke-range` und `knorke-pixel-c` (95), aus `knorke-integration` `images`, `shader_sources`, `gpu_scene3d_ambient_occlusion`, `gpu_scene3d_parity`, `gpu_scene3d_probe` und `gpu_scene3d_material` (100) und aus den Vertragstests `no_alloc_render3d`, `virtual_geometry` und `layout` (8). **Voller Lauf** am selben Tag auf Commit `87f91a4`, mit C9 und C10: `KNORKE_REQUIRE_GPU=1 cargo test --workspace --all-features` in Debug 2195 Tests grün (34 min), in Release 2194 grün und einer rot (21 min), `--no-default-features` 1940 grün (15 min). Rot war `core_does_not_import_kit` in `knorke-ai`: Das Testprogramm war vom 2026-12-18 und suchte seine Quellen im Ordner vor dem Umzug des Projekts, Cargo hatte es nicht neu gebaut. Neu gebaut sind alle Tests von `knorke-ai` in Release grün.

### C11 Diagnose-Ansichten

Stand 2026-12-22. Plan 17.20, Liste A, Nr. 2.

- **Verbraucher und Problem:** Menschen und Agenten, die im Schießstand einen Bildfehler suchen. Das fertige Bild sagt nicht, ob Tiefe, Flächenrichtung, Licht, Textur oder Schattenkarte falsch ist.
- **Ansichten:** `Options3d::inspect = Some(Inspect::…)` zeigt statt des Bildes
  - `Depth`: die Tiefe z als lineares Grau 1 / (1 + z);
  - `Normals`: die Flächenrichtung, 0,5 n + 0,5 als sRGB-Wert. Vorne ist, was die Reihenfolge der Ecken sagt;
  - `Light`: das Licht mit Schatten und Spiegelungen auf weißen Texturen;
  - `TextureLevels`: die Textur-Stufe je Pixel, von Grau (volle Größe) über Grün, Gelb, Orange und Rot bis Magenta.

  Durchsichtiges, Hintergrund, Nebel, Grading, Palette, Konturen und dunkle Ecken fallen dabei weg. So steht im Pixel genau der Wert.
- **Zwischenbilder:** `Renderer3d::map(Map::SunShadow | PointShadows | Occlusion)` leiht dem Host die Karte des letzten Bildes. Zurücklesen muss er selbst (ADR 0002).
- **Zähler:** `Stats3d` zählt zusätzlich Zeichenaufrufe in Schattenkarten, durchsichtige Aufrufe, Eckpunkte (ohne virtualisierte Geometrie, deren Auswahl trifft die GPU) und Punktlichter.
- **Auswahl einfrieren:** `Renderer3d::freeze_selection(Some(view))` wählt die Detailstufen der virtualisierten Geometrie weiter von dort, bis `None` kommt.
- **Im Schießstand:** F1 schaltet durch die Ansichten, F2 friert die Auswahl ein. Ohne Fenster schreibt `cargo run -p knorke-range --features view,sdl-build-static --example yard_pictures -- <Ordner> [x z yaw pitch]` Bild, Ansichten, Schattenkarte und Karte der dunklen Ecken als PNG und gibt die Zähler aus.
- **Tests** (Vulkan und D3D12): `gpu_scene3d_inspect.rs` vergleicht Tiefe und Richtung mit der Szene, das Licht mit dem Bild derselben Szene in Weiß, prüft Zähler und Schattenkarte und dass das Bild danach bitgleich zum Bild davor ist. `gpu_range.rs` prüft das Einfrieren.
- **Kosten ausgeschaltet:** kein Unterschied über dem Messrauschen. RX 6700 XT, Windows 11, 2026-12-22, Release, Schießstand mit dunklen Ecken, Verfahren wie bei C10 (120 Runden zu 16 Bildern je Fassung, im Wechsel alte Shader, neue Shader, noch einmal alte Shader): Vulkan 1920×1080 1,600 / 1,618 / 1,613 ms, Vulkan 3840×2160 5,312 / 5,257 / 5,285 ms, D3D12 1920×1080 1,547 / 1,551 / 1,545 ms, D3D12 3840×2160 5,209 / 5,243 / 5,202 ms.
- **Grenzen:** Die Stufen der virtualisierten Geometrie haben keine eigene Farbe, man sieht sie nur an den Flächen in `Normals`. Partikel zeigen in `Light` und `TextureLevels` ihre eigene Farbe. Nur GPU; die C-Schnittstelle und die CLI (`knorke-agent`) reichen die Ansichten nicht durch. Eine Zeitmessung je Pass fehlt.
- **Abnahme** (RX 6700 XT, Windows 11, 2026-12-22): `xtask shaders`, `fmt`, Clippy mit allen Targets und Features (0 Warnungen), `xtask deps`, `xtask standalone`, `build --workspace` und `test --workspace --lib` (1052 Tests) sind grün. Grün sind auch alle Tests von `knorke-gpu`, `knorke-render3d`, `knorke-range`, `knorke-pixel-c` und `knorke-input` (102), aus `knorke-integration` `images`, `shader_sources`, `gpu_scene3d_inspect`, `gpu_scene3d_ambient_occlusion`, `gpu_scene3d_parity`, `gpu_scene3d_probe` und `gpu_scene3d_material` (101) und aus den Vertragstests `no_alloc_render3d`, `virtual_geometry` und `layout` (8). Der volle Lauf (`af0de5f`, C11 und C12 zusammen) ist nachgeholt: Debug und Release mit allen Features je 2200 Tests grün, 5 ignoriert; ohne Default-Features 1941 grün, 4 ignoriert.

### C12 Kegel-Licht

Stand 2026-12-22. Plan 17.20, Liste A, Nr. 3.

- **Verbraucher und Problem:** der Schießstand (Taschenlampe bei Nacht), später Lampen und Scheinwerfer. Ein Punktlicht leuchtet rundum und braucht für den Schatten sechs Karten.
- **Licht:** `PointLight::cone = Some(Cone { dir, inner, outer })` engt ein Punktlicht auf einen Kegel ein. Bis `inner` volles Licht, ab `outer` keins (Winkel von der Mitte zum Rand in Grad, `outer` höchstens `MAX_CONE` = 70). Dazwischen fällt es mit dem Quadrat eines linearen Verlaufs über den Kosinus. Ohne Richtung leuchtet nichts. Partikel nehmen den Kegel auch an.
- **Schatten:** eine Karte je Kegel statt sechs, etwas breiter als der Kegel. Sie liegt im selben Atlas wie die Würfel: Ein Würfel belegt eine Reihe aus sechs Feldern, Kegel teilen sich Reihen (`place_cubes`). Die Kartenachsen sind so skaliert, dass die Schatten-Shader der Würfelseiten unverändert zeichnen. Auch Bias, weiche Schatten und die Seitenauswahl der virtualisierten Geometrie laufen über denselben Weg.
- **Nur GPU:** Das CPU-Licht ist eingefroren (ADR 0014) und leuchtet mit so einem Licht rundum. Die C-Schnittstelle reicht den Kegel nicht durch.
- **Im Schießstand:** F schaltet die Taschenlampe, N die Nacht (`View::flashlight`, `View::night`). Beim Wechsel zwischen Tag und Nacht wird die Sonde neu aufgenommen. `yard_pictures -- <Ordner> [night] [flashlight] [x z yaw pitch]` schreibt die Bilder ohne Fenster, dazu die Schattenkarte der Lampe.
- **Tests** (Vulkan und D3D12): `gpu_scene3d_cone.rs` vergleicht mit dem Licht ohne Kegel mal dem Anteil am Ort jedes Bildpunkts. Von 64000 Bildpunkten weichen ohne Schatten höchstens 2 ab, mit Schatten höchstens 67 an den Kanten (die Karten haben ein anderes Raster); fehlte der Schatten, wären es über 400. Dazu Belegung des Atlas, Behalten der Karten und Wechsel zwischen Kegel und Würfel gegen einen neuen Renderer. `gpu_range.rs` prüft Nacht und Taschenlampe, `no_alloc_render3d` einen Kegel, der sich jedes Bild dreht.
- **Kosten** (RX 6700 XT, Windows 11, 2026-12-22, Release, Schießstand mit dunklen Ecken, Median aus 50 Runden zu 16 Bildern, Fassungen im Wechsel, nebenher liefen Alltagsprogramme):

  | | Tag, alte Shader | Tag, neue Shader | Nacht | Nacht mit Taschenlampe |
  |---|---|---|---|---|
  | Vulkan 1920×1080 | 2,665 ms | 2,679 ms | 2,682 ms | 3,475 ms |
  | Vulkan 3840×2160 | 5,086 ms | 5,116 ms | 5,063 ms | 5,572 ms |
  | D3D12 1920×1080 | 2,117 ms | 2,096 ms | 2,120 ms | 2,497 ms |
  | D3D12 3840×2160 | 5,085 ms | 5,085 ms | 5,025 ms | 5,556 ms |

  Ohne Kegel-Licht kein Unterschied über dem Messrauschen. Die Taschenlampe kostet 0,4 bis 0,8 ms; ihre Karte (1024×1024) wird dabei jedes Bild neu gezeichnet. Die Werte in 1920×1080 liegen über denen von C10 und C11, vergleichbar sind nur Werte derselben Messung.
- **Behoben nebenbei:** `Stats3d::shadow_draws` (C11) zählte bei Lampen jeden Aufruf einmal statt je Kartenseite, auch bei Karten, die gar nicht neu gezeichnet wurden.
- **Grenzen:** Je weiter der Kegel, desto gröber die Karte: bei 45° so fein wie eine Würfelseite, bei 70° ein Drittel davon; dann `point_shadow_res` erhöhen. Oder `shadow_res` der Lampe setzen (seit 2026-12-28). Gewählt werden die nächsten 16 Lichter nach der Kugel um die Lampe, auch wenn ihr Kegel wegzeigt. Die Sonde des Schießstands entsteht beim ersten Bild, bevor alle Details geladen sind; nach einem Wechsel zur Nacht und zurück sind deshalb 0,24 % der Bildpunkte sichtbar anders, danach bleibt das Bild bitgleich.
- **Abnahme** (RX 6700 XT, Windows 11, 2026-12-22): `xtask shaders`, `fmt`, Clippy mit allen Targets und Features (0 Warnungen), `xtask deps`, `xtask standalone`, `build --workspace` und `test --workspace --lib` (1053 Tests) sind grün. Grün sind auch alle Tests von `knorke-gpu`, `knorke-render3d`, `knorke-scene3d`, `knorke-lighting`, `knorke-range`, `knorke-pixel-c` und `knorke-input` (160), die Bild- und 3D-Tests aus `knorke-integration` (116) und die Vertragstests `no_alloc_render3d`, `no_alloc_pixel`, `virtual_geometry` und `layout` (9). Der volle Lauf (`af0de5f`, C11 und C12 zusammen) ist nachgeholt: Debug und Release mit allen Features je 2200 Tests grün, 5 ignoriert; ohne Default-Features 1941 grün, 4 ignoriert.

### C13 Figuren

Stand 2026-12-22. Auftrag Manuel: eine echte Figur soll gut aussehen und schnell laufen.

- **Verbraucher und Problem:** die Wachen im Schießstand mit einer Figur aus 98 198 Dreiecken und 57 Gelenken ([Praxistest](3d-5-shooter.md#praxistest-mit-einer-echten-figur-2026-12-22)). Die CPU bewegte jeden Punkt und lud ihn hoch; nah sah man die einzelnen Dreiecke.
- **Aufteilung:** `Mesh::with_skin` macht aus einem Mesh einen Körper in Ruhehaltung, `Mesh::posed(körper)` ist eine Figur, die nur ihre Gelenke hält (`set_pose`). Der Körper liegt einmal auf der GPU, je Bild gehen nur die Gelenke hinüber.
- **Rechenschritt** (`scene3d_skin.comp`, `renderer/skin.rs`): schreibt je Figur die bewegten Punkte in der Form, die alle Mesh-Shader schon lesen. Farbe, Schatten und Durchsichtiges bleiben unverändert. Eine Figur, deren Haltung sich nicht ändert, wird nicht neu gerechnet (`Stats3d::skinned`).
- **Duale Quaternionen** statt gemittelter Punkte: Knie und Hüfte behalten in der Hocke ihren Umfang. Geht, weil Gelenke starr sind (ADR 0028).
- **Glatte Schattierung:** `Mesh::with_vertex_normals` gibt jedem Punkt eine Normale; dafür eigene Programme (`scene3d_smooth`). Die bisherigen Shader sind bitgleich geblieben. Zeigt eine Normale am Umriss vom Auge weg, wird sie an den Rand des Sichtbaren gedreht.
- **Schattenbereich:** aus einem Kasten je Gelenk, etwas zu groß (`Skin::bounds`).
- **Kosten** (RX 6700 XT, Windows 11, Vulkan, 2026-12-22, Release, 1920×1080, ohne Fenster, vier Figuren im Bild, Median aus 240 Bildern, drei Durchgänge, nebenher liefen Alltagsprogramme):

  | | CPU je Bild | ganzes Bild |
  |---|---|---|
  | Figur vorher | 21,5 bis 22,1 ms | 32,4 bis 33,4 ms |
  | Figur jetzt | 0,6 bis 1,4 ms | 2,5 bis 4,3 ms |
  | eingebaute Wachen jetzt | 0,6 bis 0,8 ms | 2,2 bis 2,7 ms |

- **Tests** (Vulkan und D3D12): `gpu_scene3d_skin.rs` vergleicht gebeugte Bretter samt Schatten mit denselben Brettern, deren Ecken der Test bewegt (Budget `STRICT`), auch halb zwischen zwei Gelenken; dazu Behalten der Haltung, fehlende Gelenke (`knorke.render3d.mesh.pose`) und glatte gegen flache Schattierung.
- **Grenzen:** Der CPU-Renderer zeichnet glatte Meshes flach und Figuren mit Haltung gar nicht (ADR 0014). Durchsichtige Meshes bleiben flach schattiert. Jede Figur belegt 32 Byte je Ecke auf der GPU, die Testfigur gut 9 MB. Figuren haben keine Detailstufen und werden auch außerhalb des Bildes gerechnet. Die C-Schnittstelle kennt sie nicht.
- **Abnahme** (RX 6700 XT, Windows 11, 2026-12-22): `xtask shaders`, `fmt`, Clippy mit allen Targets und Features (0 Warnungen), `xtask deps`, `xtask standalone`, `build --workspace` und `test --workspace --lib` (1054 Tests) sind grün. Grün sind auch alle Tests von `knorke-gpu`, `knorke-render3d`, `knorke-scene3d`, `knorke-animation`, `knorke-render` und `knorke-range` (150), `knorke-pixel-c` und `knorke-lighting` (34), die Bild- und 3D-Tests aus `knorke-integration` (104) und die Vertragstests `no_alloc_render3d`, `no_alloc_pixel`, `virtual_geometry`, `layout` und `determinism` (11). **Offen:** der volle Lauf mit C13.

### C14 Scharf aus der Nähe

Stand 2026-12-22. Auftrag Manuel: Die Figur sah auf den Bildern pixelig aus. Verbraucher: die Wachen im Schießstand. Vier Ursachen, vier Schritte:

- **Weiche Texturen** (`Texture::smoothed`): Knorke nimmt sonst je Bildpunkt den nächsten Texel und verkleinert ohne Mischfarben, gewollt für Pixel-Art. Haut bekam davon Vierecke. Mit `smooth` mischt der Shader für deckende Flächen Nachbartexel und Stufen (`SmoothSample`). Gilt je Textur; der CPU-Renderer nimmt weiter den nächsten Texel.
- **Zweite Schattenkarte** (`Options3d::shadow_near`, 0 = aus): ein kleiner Kasten vor dem Auge mit eigener Karte von `shadow_res`, rechts neben der großen in derselben Textur. Im Schießstand 5 m halbe Breite: 5 mm je Texel statt 3 cm. Die Schattenwerfer werden dafür zweimal gezeichnet. Am Rand des Kastens wechselt die Schärfe ohne Übergang.
- **Glatte Kanten** (`View::smooth_edges`): Der Schießstand zeichnet doppelt so breit und hoch und verkleinert (`CommandBuffer::blit`). Über 2560×1440 aus, siehe Messung. FXAA oder MSAA wären für 4K der nächste Schritt.
- **Größere Prüfbilder:** `figure_pictures` schreibt 1600×1600 statt 900×900.
- **Kosten** (RX 6700 XT, Windows 11, Vulkan, Release, 2026-12-22; Zeit vom Abschicken bis zum fertigen Bild, Median, Figur nah; vorher = ohne Nahschatten und glatte Kanten, nachher = mit beiden; nebenher liefen Alltagsprogramme):

  | Bild | vorher | nachher |
  |---|---|---|
  | 1920×1080 | 5,7 ms | 8,6 ms |
  | 2560×1440 (zwei Läufe) | 6,9 und 8,2 ms | 14,5 und 14,2 ms |
  | 3840×2160 | 9,0 ms | 31,7 ms, darum dort ohne glatte Kanten |

- **Tests** (Vulkan und D3D12): `gpu_scene3d_fine.rs`, `a_blit_to_half_the_size_takes_the_mean_of_four`, `a_smooth_texture_shrinks_to_means`.
- **Offen:** Vertexfarben (Haare) sind je Dreieck einfarbig. Die Hauttextur hat 2048×2048 Texel für den ganzen Körper; ganz nah am Gesicht bleibt sie weich.

### C15 Haut und Haar

Stand 2026-12-22. Verbraucher: die Wachen im Schießstand; Haut und Haare sahen aus wie matter Kunststoff.

- **`Surface::finish`** sagt, was Rauheit und Metall nicht ausdrücken: `Skin` oder `Hair`. Nur Meshes mit einer Normalen je Punkt zeigen es; alle anderen Programme rechnen wie vorher.
- **Haut:** Der Übergang zum Schatten verläuft in Rot flacher als in Blau (`SkinLight`), dazu leichter Glanz (Rauheit 0,5). Das ist eine Näherung ohne echte Lichtstreuung: Ohren leuchten im Gegenlicht nicht.
- **Haar:** zwei Glanzbänder quer zur Strähne nach Kajiya und Kay (1989) und Marschner u. a. (2003), je Strähne leicht verschoben. Die Richtung kommt aus den Texturkoordinaten: v läuft entlang der Strähne. Haare ohne Koordinaten kämmt der Lader des Schießstands (`model.rs`, `comb`) und malt die Strähnen selbst.
- **Kosten** (RX 6700 XT, Windows 11, Vulkan, Release, 2026-12-22, 1600×1600 doppelt groß gezeichnet, CPU und GPU je Bild, Median): 17,4 und 16,1 ms ohne, 17,6 ms mit. Der Unterschied liegt in der Streuung der Messung.
- **Tests** (Vulkan und D3D12): `skin_and_hair_take_the_light_their_own_way`.
- **Offen:** Aufgemaltes auf der Haut (das grüne Oberteil) glänzt wie Haut mit; mit eigenen Kleidungsstücken entfällt das.

**Volle Abnahme** (RX 6700 XT, Windows 11, 2026-12-18): `xtask shaders`, `fmt`, `deps` und `standalone` grün. `clippy --all-features` lief durch, meldete aber 5 Warnungen in `knorke-stealth` (aus `c3f1306`, nicht aus 3D-3); behoben am selben Tag mit dem GPU-Bild für Wizardry. `test --all-features` mit `KNORKE_REQUIRE_GPU=1` in Debug und Release je 2157 Tests, `--no-default-features` 1919 Tests. Ein Test fiel in allen drei Läufen aus: `reflection_counts_match_the_shader_contracts` in `knorke-gpu` kannte die Licht-Eingänge der 3D-Shader noch nicht (Schattenkarten, Look-Pass, Licht- und Look-Uniforms). Er prüft nur mit frischen Shader-Paketen und fiel deshalb in den Schritt-Prüfungen nicht auf. Er ist nachgezogen und grün, alle übrigen Tests liefen grün. Dauer: Debug 25 min, Release 44 min, ohne Features 13 min.

### C16 Dunst mit Lichtstrahlen

Stand 2026-12-24. Plan 17.20, Liste A, Nr. 6 und 8.

- **Verbraucher und Problem:** `stroll` und der Schießstand. Die Luft war leer: Der Strahl der Taschenlampe war nur dort zu sehen, wo er auftraf, und die ferne Mauer stand so klar da wie die nahe Kiste.
- **Angabe:** `Options3d::mist = Some(Mist { density, floor, height, reach, ahead, around, lamps })`, nur mit `lighting`. `None` = aus und ohne Kosten. Der Schießstand schaltet ihn ein (`View::mist`, `View::MIST`), am Tag mit einem Zehntel der Dichte. In `stroll` schaltet I um.
- **Verfahren** (`renderer/mist.rs`): zwei Vollbild-Pässe nach den dunklen Ecken und vor den durchsichtigen Flächen.
  1. `scene3d_mist.frag` geht für eines von 4×4 Pixeln den Sehstrahl in 32 Schritten bis zur Fläche. An jedem Schritt beleuchten Sonne und Lampen den Dunst durch dieselben Schattenkarten wie die Flächen. Nach oben wird er dünner.
  2. `scene3d_mist_lay.frag` mittelt 4×4 Punkte der Karte. Punkte in anderer Tiefe zählen kaum, sonst liefe der Dunst über die Kante einer Figur.
- **Nicht wie in echt:** `lamps` macht die Strahlen der Lampen heller als echter Dunst (im Schießstand 14-fach), `around` nimmt das gleichmäßige Grau zurück. Beides ist nach Augenmaß eingestellt.
- **Taschenlampe:** In der Ansicht von hinten hält sie jetzt die Figur, vorher hing sie an der Kamera. Von dort sieht man ihren Strahl kaum, weil man in ihm steht.
- **Test** (`gpu_scene3d_mist.rs`, Vulkan und D3D12): schwarze Bretter in leerer Luft. Der Strahl einer Lampe ist zu sehen und endet am Brett, daneben bleibt es dunkel. Die Sonne macht die freie Luft hell und die unter einem Dach nicht. Dichte 0 ist bitgleich zu ohne.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-24, Release, ein Lauf): Schießstand am Tag mit Taschenlampe, Bild 3840×2160 (für 1920×1080 doppelt groß gezeichnet), Median aus 75 Runden zu je 16 Bildern, abwechselnd ohne und mit. Vulkan 5,48 → 6,47 ms und 5,30 → 6,38 ms, D3D12 5,12 → 6,20 ms und 5,06 → 6,13 ms. Aufschlag rund 1 ms. Die Zeiten enthalten die Arbeit der CPU.
- **Grenzen:** Durchsichtige Flächen (Funken, Glas) liegen klar über dem Dunst. Unter dem tiefsten Ding, das Schatten wirft, gilt alles als besonnt. Schwaden: seit [C22](#c22-schwaden-dunkle-ränder-filmkorn). Nur GPU.

### C17 Linse: Belichtung und Unschärfe

Stand 2026-12-24. Plan 17.20, Liste A, Nr. 9.

- **Verbraucher und Problem:** `stroll` und der Schießstand. Die Nacht blieb gleich dunkel, egal wie lange man darin stand, und hinter einem Gesicht lenkte die scharfe Mauer ab.
- **Angabe:** `Options3d::exposure = Some(Exposure { aim, factor, seconds })` und `Options3d::focus = Some(Focus { distance, blur })`. Beide `None` = aus und ohne Kosten. Im Schießstand `View::exposure` (Nacht bis doppelt so hell, Tag unverändert) und `View::focus` (ab zwei Metern vor einem Gesicht, wird mit der Nähe stärker).
- **Verfahren** (`renderer/lens.rs`): Die Szene zeichnet in ein eigenes Bild. Danach zwei Pässe, vor Palette und Konturen:
  1. `scene3d_meter.frag` mittelt den Logarithmus der Helligkeit an 32×32 Stellen, die Mitte zählt mehr. Das Ergebnis ist ein einziges Pixel, das den alten Wert nur anteilig ersetzt. So gewöhnt sich das Auge, ohne dass die CPU etwas zurückliest (ADR 0002).
  2. `scene3d_lens.frag` mischt je Pixel bis zu 48 Nachbarn, je weiter hinten, desto breiter. Scharfe Punkte laufen nicht in die Unschärfe hinein. Beim Aufhellen bleibt Weiß Weiß.
- **Test** (`gpu_scene3d_lens.rs`, Vulkan und D3D12): Vom hellen zum dunklen Bild öffnet sich das Auge Schritt für Schritt, ohne vergangene Zeit gar nicht. Weiß bleibt weiß. Ferne Streifen verschwimmen, das nahe Brett behält seine Kante. Faktor 1 und Unschärfe 0 sind bitgleich zu ohne.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-24, Release, ein Lauf, je 16 Bilder am Stück, Median, abwechselnd): Belichtung im Schießstand bei 1920×1080 (innen 3840×2160) +0,18 ms (Vulkan) und +0,25 ms (D3D12). Unschärfe einzeln gemessen, 3840×2160 ganz mit fernem Hintergrund gefüllt, also der schlechteste Fall: +3,5 ms und +3,8 ms. Vor einem Gesicht ist es weniger, weil nur der Hintergrund rechnet; das habe ich nicht einzeln gemessen.
- **Grenzen:** Nur was hinten liegt, wird unscharf, Nahes bleibt scharf. Durchsichtiges nimmt die Unschärfe von dem an, was dahinter liegt. Vergeht zwischen zwei Bildern keine `Frame3d::time`, ändert sich die Belichtung nicht. Nur GPU.

### C18 Reflexstoff und Leuchtstoff

Stand 2026-12-24.

- **Verbraucher und Problem:** `stroll`. Kleidung war immer matt und verschwand nachts.
- **Angabe:** `Finish::Reflector` wirft das Licht einer Lampe zu ihr zurück, wie die Streifen einer Warnweste. `Finish::Glow` leuchtet von selbst in der Farbe der Textur. Beides gilt nur für Flächen mit Normalen je Punkt. Das Alpha der Textur sagt, wie viel davon Streifen ist: 128 = Stoff, 255 = Streifen, darunter ist ein Loch.
- **Kleidung** (`knorke_figure::wardrobe`): Ein Stück bekommt mit `#` einen Stil, zum Beispiel `kleidung/t_shirt#warnweste`. Ein Stil färbt den Stoff, malt Streifen in festen Höhen des Körpers auf die Textur und setzt Glanz oder Leuchten. Neue Dateien braucht es dafür nicht. Stile: `warnweste`, `reflexstreifen`, `leuchtlinien`, `glanz`. Daraus sind zwei neue Outfits gebaut (Taste K in `stroll`).
- **Schein:** Leuchtende Kleidung setzt `Model::glow`. Der Schießstand stellt dafür ein schwaches Licht in die Brust der ersten Figur, das Boden und Dunst färbt.
- **Tests:** `bands_send_light_back_or_shine` (Vulkan und D3D12) prüft: Der Streifen ist hell mit der Lampe am Auge, dunkel mit der Lampe daneben, und ohne Licht leuchtet nur der Leuchtstoff. `a_style_paints_bands_at_their_height_and_dyes_the_rest` prüft das Bemalen.
- **Grenzen:** Der Schein ist ein einzelner Lichtpunkt. Auf dem glatten Boden spiegelt er sich deshalb als kleiner Fleck, nicht als Linie. Nur die erste Figur wirft ihn. Wer die Taschenlampe selbst hält, sieht die eigenen Streifen nicht aufblitzen, weil das Licht nach vorn geht.

### C19 Spiegelungen von Bewegtem

Stand 2026-12-24.

- **Verbraucher und Problem:** `stroll` und Schießstand. Der glatte Boden zeigte nur das Umgebungsbild (Probe) von einer Stelle, ohne Figuren und Kisten.
- **Angabe:** `Options3d::reflections`, nur mit `lighting`. Es wirkt auf Flächen mit einer Rauheit bis 0,4, ab 0,2 schwächer. Haut, Haar, Augen und Kleidung mit Sonderstoff sind ausgenommen.
- **Weg:** `scene3d_mirror.frag` hebt das deckende Bild und seine Tiefe in halber Breite und Höhe auf, vor Dunst und Durchsichtigem. Die Flächen des nächsten Bilds gehen darin ihren gespiegelten Strahl ab (`MirrorAlong` in `scene3d_light.hlsli`, höchstens 48 Schritte, 12 Meter). Je rauer und je weiter weg, desto breiter wird gemittelt. Was das alte Bild nicht zeigt, kommt wie bisher aus der Probe.
- **Schießstand:** Der Boden ist jetzt polierter Stein (`metallic` 0,25), sonst sähe man die Spiegelung nur bei flachem Blick.
- **Test** (`gpu_scene3d_mirror.rs`, Vulkan und D3D12): Vor einem roten Brett wird der Boden rot, daneben nicht. Das erste Bild spiegelt nichts, und nach dem Entfernen ist das Rot ein Bild später weg. Ein rauer Boden und der ausgeschaltete Zustand bleiben schwarz.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-24, Release, ein Lauf, je 16 Bilder am Stück, Median, Testszene mit Boden über einen großen Teil des Bilds und acht Brettern, 3840×2160, Belichtung in beiden Fällen an): 0,74 → 2,45 ms (Vulkan), 0,83 → 2,62 ms (D3D12). Im Schießstand selbst nicht gemessen.
- **Grenzen:** Gespiegelt wird nur, was im vorigen Bild zu sehen war: keine Unterseiten, keine Rückseiten und nichts außerhalb des Bildrands. Feuer, Dunst und anderes Durchsichtiges fehlen. Bewegtes hängt ein Bild nach.

### C20 Licht je Ort

Stand 2026-12-24.

- **Verbraucher und Problem:** Schießstand und `stroll`. Die Probe kennt nur das Licht von der Mitte des Hofs. Eine Figur in der schattigen Ecke bekam deshalb gleich viel Himmel wie eine im Freien und wirkte aufgeklebt.
- **Angabe:** `Places` ist ein Raster von Orten. `Renderer3d::take_light` nimmt je Aufruf ein paar davon auf, bis alle fertig sind (`true`). Danach mischen matte Flächen das Licht der acht Orte um sich herum, eine Sekunde lang weich eingeblendet. Spiegelbilder kommen weiter aus der einen Probe.
- **Weg:** Je Ort sechs Bilder mit 16×16 Pixeln. Sie liegen im selben Streifen unter den Bildern der Probe, und derselbe Rechenschritt hängt je Ort sechs Lichtwerte an ihre Tabelle. Platz ist für (Größe / 16)² Orte, bei 256 also 256.
- **Schießstand:** 11 × 2 × 11 Orte, ein Ort je Bild, einmal am Tag und einmal in der Nacht.
- **Test** (`light_is_taken_at_places`, Vulkan und D3D12): Zwischen einer roten und einer blauen Wand geht der Boden von Rot nach Blau über, vorher war er überall gleich. Vor dem letzten Ort und bei Zeit 0 bleibt das Bild bitgleich, neue Probenbilder beginnen von vorn, zu viele Orte werden abgelehnt.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-24, Release, ein Lauf, je 16 Bilder am Stück, Median, Testraum bildfüllend, 3840×2160): 0,65 → 0,91 ms (Vulkan), 0,64 → 0,96 ms (D3D12). Das Aufnehmen kostet zusätzlich Zeit, solange es läuft; einzeln nicht gemessen.
- **Grenzen:** Aufgenommen werden nur Wände, Säulen und Boden, nicht die Kisten und Stationen. Dass Licht durch Wände ging und nur einmal weitergegeben wurde, ist seit 2026-12-30 [behoben](unreal/light.md#licht-das-von-fläche-zu-fläche-geht).

### C21 Spuren auf Flächen

Stand 2026-12-24.

- **Verbraucher und Problem:** Schießstand und `stroll`. Einschusslöcher waren kleine schwebende Vierecke, die an Fugen und runden Säulen abstanden. Explosionen hinterließen nichts.
- **Angabe:** `Scene3d::stains`, eine Liste von `Stain`: Ort, Reichweite, Farbe, weicher und ausgefranster Rand. Alles Deckende in der Reichweite nimmt die Farbe an. Eine Spur läuft deshalb ohne Lücke über Kanten und runde Formen. Mit `normal` und `depth` bleibt sie flach auf ihrer Fläche.
- **Weg:** `scene3d_stain.vert` zeichnet je Spur ein Rechteck, `scene3d_stain.frag` holt den Ort des Pixels aus der Tiefe und multipliziert die Farbe auf das beleuchtete Bild (`Blend::MultiplyRgb`). Das geschieht vor Abdunkelung, Spiegelung und Dunst.
- **Schießstand:** Je Einschuss ein dunkles Loch und ein ausgefranster Rand. In `stroll` bleibt nach einer Explosion Ruß am Boden, höchstens 24 Flecken.
- **Test** (`gpu_scene3d_stain.rs`, Vulkan und D3D12): Eine Spur an einer Stufe färbt Oberseite und Stirnseite, flach nur die Oberseite. Außerhalb bleibt das Bild gleich, zwei Spuren wirken doppelt, eine um das Auge herum färbt alles, eine hinter dem Auge nichts.
- **Messung** (RX 6700 XT, Windows 11, 2026-12-24, Release, ein Lauf, je 16 Bilder am Stück, Median, 24 große Spuren vor einer Wand, 3840×2160): 0,43 → 1,13 ms (Vulkan), 0,41 → 1,08 ms (D3D12). Ohne Spuren entsteht kein Durchgang.
- **Grenzen:** Auch was sich in die Reichweite stellt, wird gefärbt. Spuren haften am Ort; auf einer bewegten Kiste bewegt das Spiel `at`, `normal` und `along` mit. In dichtem Nebel dunkeln sie den Nebel mit ab. Nur im GPU-Renderer.
- **Länglich und eingedrückt** (`Stain::along`, `dent`, 2026-12-24): Eine Spur kann gestreckt sein und wie ein Fußabdruck wirken. Die Wand zur Sonne liegt im Schatten, die andere leuchtet, außen steht ein flacher Rand. Nur gemalt, der Boden bleibt eben. Ohne Sonne sieht man nur die Farbe.

### C22 Schwaden, dunkle Ränder, Filmkorn

Stand 2026-12-24.

- **Verbraucher:** die Gruselstimmung im Hof ([3D-5](3d-5-shooter.md#gruselstimmung-2026-12-24)).
- **Schwaden** (`Mist::patches`, `patch`, `drift`): Zwei Lagen Rauschen machen den Dunst stellenweise dicker und dünner, im Mittel gleich dicht. Sie ziehen mit `drift`. Bei `patches = 0` rechnet der Shader nichts davon.
- **Film** (`Options3d::film = Some(Film { rim, grain })`): dunkle Ecken und Korn, 24 Körnungen je Sekunde, im Pass der Linse. `None` = aus und ohne Kosten.
- **Test:** `gpu_scene3d_mist.rs` (dicker, dünner, Vulkan gegen D3D12), `a_film_has_dark_corners_and_grain`.
- **Grenzen:** Schwaden und Korn gibt es nur auf der GPU. Der Dunst weicht Figuren nicht aus.

### C23 Meer und Himmel

Stand 2026-12-24.

- **Verbraucher:** der Badestrand ([3D-5](3d-5-shooter.md#badestrand-2026-12-24)).
- **Meer** (`Options3d::sea = Some(Sea { … })`): Wasser bis zum Horizont. 200 Wellen in fünf Kacheln, Richtung und Steilheit nach Windstärke. Wellen, die für einen Bildpunkt zu klein sind, werden zu Rauheit und damit zum Glitzern unter der Sonne.
- **Ufer** (`Sea::shore`): Zum Strand hin richten sich Wellen auf, brechen, rollen als Schaum aus und laufen den Sand hinauf und zurück. Der Boden wird nass und dunkler. Ohne Ufer ist es offenes Meer.
- **Wasser:** Im Flachen scheint der Boden durch, verzerrt und mit Lichtnetzen. Mit der Tiefe schluckt das Wasser erst Rot, dann Grün (`absorbs`).
- **Himmel** (`Options3d::sky = Some(Sky { clouds, drift, sun })`): ziehende Wolken und eine Sonnenscheibe über dem Hintergrund.
- **Aus** (`None`) heißt: kein Durchgang, gleiches Bild, keine Kosten.
- **Aufbau:** `src/sea.rs` (Werte), `src/renderer/sea.rs` (Durchgänge), `scene3d_sea*.hlsl`, `scene3d_sky.frag.hlsl`. Das Meer schreibt Tiefe und liegt vor Dunst und durchsichtigen Flächen.
- **Test** (`gpu_scene3d_sea.rs`, Vulkan und D3D12): blau bis zum Horizont, der Himmel darüber bleibt gleich, trockenes Land bleibt gleich, Boden nur im Flachen sichtbar, gleiche Zeit gleiches Bild, Wolken nur am Himmel.
- **Grenzen:** Das Ufer ist eine gerade Linie. Wolken sind flach und werfen keinen Schatten. Wellen kippen nicht über (kein Hohlraum), und es sprüht keine Gischt. Von unten sieht man nicht, was über dem Wasser steht, nur den Himmel. Nur GPU.
- **Unter Wasser** (2026-12-24): Steht das Auge unter der Oberfläche, legt `scene3d_sea_under.frag` Wasser vor das Bild: Rot verschwindet mit der Entfernung, am Grund laufen Lichtnetze, von oben fallen Strahlen. Die Oberfläche zeigt von unten den Himmel in einem runden Fenster und spiegelt daneben den Grund (Brechung nach Snellius, 1,33). Liegt das Auge in der Wasserlinie, entscheidet jeder Bildpunkt für sich, ob die Linse dort nass ist, mit einer dunklen Linie dazwischen.
- **Nachrechnen** (`knorke_scene3d::sea`): `Moment::at(Ort)` sagt für jede Stelle, wie hoch das Wasser steht, wie es fließt und ob dort eine Welle tost. Dieselben Formeln wie im Shader, aber auf jeder Plattform gleich, also auch für die Simulation. `Shore`, `Sea` und `Sky` liegen deshalb in `knorke-scene3d`.

### C24 Nässe und Spritzer

Stand 2026-12-24.

- **Verbraucher:** die Figur am [Badestrand](3d-5-shooter.md#badestrand-2026-12-24). Beides steht jedem Spiel offen.
- **Nässe** (`MeshDraw::wet = Wet { to, much }`): Alles unter der Höhe `to` ist nass. Stoff wird dunkel und glänzt, Haare auch, Haut glänzt nur. Die Grenze ist weich. Gilt für deckende Netze mit eigenen Normalen je Punkt.
- **Spritzer** (`knorke_scene3d::Burst`): Tropfen, die auf einmal hochfliegen und zurückfallen. Wo jeder ist, folgt allein aus der Zeit. `Burst::spray` gibt dazu den feinen Sprühnebel für ein Bild mit vielen kleinen Tropfen.
- **Test:** `wet_cloth_is_darker_as_far_up_as_it_is_wet` (Vulkan und D3D12), `a_burst_goes_up_and_comes_down_where_it_started`.
- **Grenzen:** Nässe ist eine Höhe in der Welt. Hebt die Figur ein nasses Bein darüber, sieht es oben trocken aus. Der CPU-Renderer zeigt keine Nässe.

### C25 Einzelhaare

Stand 2026-12-25. Auftrag Manuel: nah an der Kamera sollen einzelne Haare zu sehen sein statt flacher Haarflächen.

- **Idee:** Die Haarflächen bleiben. Darüber liegen einzelne Haare (`knorke_scene3d::Hairs`), deren Punkte an Dreiecken der Haarflächen hängen (`HairPoint`: Dreieck, zwei Anteile, Abstand nach außen, Helligkeit). Sie gehen mit, wohin die Flächen gehen, und brauchen keine eigene Physik.
- **Woher:** `Hairs::combed` legt sie beim Laden selbst über jede Frisur mit Strähnenrichtung (`Mesh::with_strands`): 20 000 Haare zu 12 Punkten, nur wo das Bild der Fläche nicht durchsichtig ist. `Hairs::new` nimmt fertige Haare, beim Figureneditor aus der [`.haar`-Datei](figurenformat.md#einzelhaare-haar). `Hairs::filled` legt dort Haare dazu, wo eine Datei die Flächen kahler lässt als die meisten anderen Stellen, so dunkel und so dick wie die übrigen; bei „Lang und glatt“ werden aus 30 000 so 48 000 Haare. Das kostet in `figure_pictures` aus 0,8 m rund 1 bis 2,5 ms je Bild (2026-12-25, drei Läufe im Wechsel, Median 27,3 bis 34,1 ms ohne und 29,8 bis 30,4 ms mit). Die Farbe kommt aus der Datei, sonst aus dem Bild der Haarflächen, von der Wurzel zur Spitze.
- **Zeichnen:** `MeshDraw::hairs`. `scene3d_hair.comp` setzt die Punkte auf die verformten Flächen, `scene3d_hair.vert` macht daraus Bänder zur Kamera. Kein Haar ist schmaler als ein Pixel; dafür zeichnet der Renderer nur so viele, dass die Deckung gleich bleibt. Die Reihenfolge ist zufällig, also ist jeder Anfang der Liste eine dünnere ganze Frisur.
- **Nach den Eckenschatten:** Sie halten sonst jedes Haar für eine Kante und machen die Frisur dunkel und fleckig.
- **Schießstand:** bis 2,5 m alle, bis 5 m auslaufend (`HAIR_REACH`); ab etwa 4 m ist kein Unterschied zu sehen. `View::hairs` = 0 schaltet sie ab.
- **Kosten** (RX 6700 XT, i7-12700F, Windows 11, Vulkan, 2026-12-25, Release, 1600×1600, `figure_pictures`, je vier Läufe im Wechsel, nebenher lief anderes; jeweils der schnellste Median): Kopf aus 0,8 m 28,1 ms ohne und 30,4 ms mit Haaren, aus 0,5 m 31,2 und 37,2 ms. Die Läufe streuten stark (bis 67 ms), die Zahlen sind also nur ein Anhalt. Das Verteilen beim Laden dauert 0,11 bis 0,13 s je Frisur.
- **Tests:** `hair.rs` (von der Wurzel zur Spitze, Ende am Rand des Bildes), `gpu_scene3d_skin.rs` auf Vulkan und D3D12 (Haare gehen mit den Flächen, werfen Schatten, falsches Dreieck: `knorke.render3d.mesh.hair`).
- **Schatten:** Mit `HairShow::cast` (Schießstand: `View::hair_shadows`, an) zeichnet `scene3d_shadow_hair.vert` die Haare als Bänder zur Sonne in die feine Schattenkarte (`Options3d::shadow_near`), nicht schmaler als ein Texel und auch dort nur so viele, wie decken. Sie beschatten Haut, Kleidung und einander; dafür liest ein Haar die Karte mit kleinerem Abstand. Kosten (gleiche Hardware, 1600×1600, vier Läufe im Wechsel, 2026-12-25): Median aus 0,8 m 28,9 bis 29,8 ms mit und 29,7 bis 30,6 ms ohne, aus 0,5 m 37,3 bis 38,3 und 37,0 bis 38,0 ms, also im Rauschen. Sichtbar ist es vor allem in Locken ganz nah.
- **Lampen:** Lampen mit Schatten sehen einzelne Haare, solange ein Texel ihrer Karte dort höchstens 4 mm breit ist (`LAMP_TEXEL`), bei 1024 Texeln also bis 2 m, Taschenlampen mit engem Kegel weiter; darüber wären es nur Sprenkel. Gezeichnet wird nur auf die Würfelseiten, auf denen der Kopf liegen kann. Mit der Taschenlampe (gleiche Hardware, 1600×1600, drei Läufe im Wechsel, 2026-12-25): Median 46,6 bis 58,1 ms mit und 46,4 bis 46,8 ms ohne, der eine Ausreißer trat nur einmal auf. Zu sehen ist wenig, denn die Haarflächen werfen den größten Teil des Schattens schon selbst.
- **Grenzen:** Die grobe Schattenkarte der Sonne und ferne Lampen sehen nur die Haarflächen. Haare haben keine Eckenschatten, tiefer liegende sind nur etwas dunkler. Spuren (`Stain`) färben sie nicht. Nur bei Figuren mit Haltung (`Mesh::posed`), nur im GPU-Renderer. Gesehen mit sechs Frisuren (2026-12-25), jede in Ruhe, vier auch im Gehen, Zielen und Fallen. Am Scheitel stehen bei „Lang und glatt“ kurze Enden etwas ab.
