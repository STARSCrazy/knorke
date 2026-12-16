# Schritt 3D-2: `knorke-render3d` – GPU-Raster ohne Licht

Stand: 2026-12-16 (C0–C7 erledigt, 3D-2 abgeschlossen) · Bezug: ADR 0021, `docs/3d/3d-1-szenenmodell.md`, Plan 17.14

## Befunde

- **`knorke-gpu` reicht noch nicht für 3D:**
  - Renderpässe kennen keine Tiefe (`record.rs:278-330`).
  - Pipelines haben fest `CULLMODE_NONE` und keinen Tiefenzustand (`pipeline_cache.rs:250-256`).
  - Texturen haben nur eine Ebene und keine Mips, Sampler nur Clamp.
  - Uploads schreiben ab Offset 0.
  - Gezeichnet wird mit Vertex-Pulling über StructuredBuffer.
- **Den CPU-Unlit-Modus gibt es schon:** `Options::lighting = false` mit `end()`, Farbe = `lin(texel) * clamp(light)`. Rund 20 Goldens sind direkt vergleichbar.
- **`knorke-post` erwartet** ein `RGBA16F`-HDR-Ziel. Für den Vergleich braucht es `scene_color_space = Linear`, `Filter::Nearest`, `Tonemap::None` und Bloom aus.

## Pipeline

Ein Renderpass pro Frame, davor ein Copy-Pass für die Uploads.

**Ziele:**
- Farbe: geliehenes `RGBA16F`.
- Tiefe: eigenes `D32_FLOAT`. Das Format wird vorher geprüft, sonst `Diagnostic`.

**Reihenfolge im Pass:**
1. Backdrop (Vollbild, kein Tiefentest)
2. Opak (Reverse-Z, `GREATER`, Tiefe schreiben)
3. Transparent (`GREATER`, Tiefe nicht schreiben)

**API wie `PostRenderer`:**
- `Renderer3d::new`
- `prepare(&Frame3d)`: alles, was fehlschlagen oder allozieren kann.
- `record(&mut CommandBuffer, …)`: submittet nie (ADR 0002).
- `Options3d` ist eigen (Hintergrund, Sichtweite, später LOD).

**Kamera:**
- `View` wird auf der CPU gerechnet, mit denselben Floats wie der CPU-Weg.
- Tiefe = near/z mit unendlichem Reverse-Z. Strenges `GREATER` entspricht der CPU-Regel „erster gewinnt bei Gleichstand“.
- Der Vertex-Shader rundet die Bildschirmposition auf 1/16 Pixel wie die CPU (`raster.rs:9`). Mit Top-Left-Regel und Pixelzentren ist die Abdeckung dann gleich.

**Geometrie:**
- **Vertex-Layout:** nur `float4`-Felder, weil `float3` in SPIR-V auf 16 Byte ausgelegt wird. Der erste Index kommt als Uniform, weil `SV_VertexID` je Backend anders zählt.
- **Gitter:**
  - Chunks aus 8×8 Säulen, jeder mit eigenem Puffer, bei Änderung neu geschrieben.
  - Gleiche Diagonale wie die CPU.
  - Animation und Scroll laufen pro Frame über eine Materialtabelle (`Textures::resolve`), ohne Neu-Upload.
  - Die Sichtweite wird pro Säule im Vertex-Shader geprüft.
- **Sprites:** als Instanzen; der Vertex-Shader baut die Ecken wie `draw_sprite_body`.
- **Partikel:** `emit_one` läuft auf der CPU, der Shader erzeugt ein pixelgenaues Rechteck wie die CPU.
- **Backdrop:** ein Vollbild-Shader über die Layer-Liste. Die Layer-Ableitung wird eine gemeinsame Funktion in scene3d.

**Opak und Transparenz:**
- Opak: `alpha < 128 → discard`, genau wie die CPU.
- Transparent: Die CPU sortiert die Einträge von fern nach nah (bei Gleichstand nach `blend_order`). Die CPU-Referenz sortiert dagegen pro Pixel.
- Abweichungen gibt es bei sich schneidenden transparenten Flächen, großen transparenten Meshes und bei Mischungen aus Alpha und Additiv.
- Kein OIT, weil SDL-GPU-Fragmentshader keine RW-Storage-Buffer haben.

**Texturen: ein Texel-Pool statt Atlas oder Arrays.**
- Ein Storage-Buffer mit RGBA8 enthält alle Texturen und ihre CPU-gebauten Stufen, dazu eine Tabelle `TexInfo`.
- Der Fragment-Shader liest wie `Texture::sample` (Wrap mit `rem_euclid` oder Clamp). Das ist bitgleich und braucht weder Sampler noch Packer.
- sRGB wird über eine 256er-Tabelle dekodiert.
- Die Fern-Stufen mit dunklen Fugen (ADR 0013) werden mit derselben Stufenwahl und demselben Bayer-Schwellwert getroffen. Die Footprint-Rechnung ist exakt nachgebaut (`noperspective` u/z, v/z, 1/z und deren Ableitungen).
- Der Pool wird nur neu geladen, wenn sich die `Textures`-Revision ändert.

**Ressourcen:**
- Alles liegt in `UploadBuffer`s, die nur wachsen. Im eingeschwungenen Zustand wird nichts alloziert.
- `GridMesh` bekommt eine Revision pro Säule. So merkt sich jeder Verbraucher selbst, was er zuletzt gesehen hat, und die CPU verbraucht kein Dirty-Bit, das die GPU noch braucht. Das wurde in 3D-1 mitgegeben.

## Shader

Ablage: `crates/knorke-render3d/shaders/{src,compiled}`, aufgenommen ins gemeinsame Host-Paket (`DEFAULT_SRC`), dazu ein kleines Testpaket unter `tests/data`.

Programme:
- `scene3d.hlsli`
- die Vertex-Shader `scene3d_grid`, `scene3d_mesh`, `scene3d_sprite` und `scene3d_particle`
- die Fragment-Shader `scene3d_surface`, `scene3d_blend`, `scene3d_particle` und `scene3d_backdrop`

Kein MSL, macOS bleibt in 3D-2 außen vor.

## Vergleich mit der CPU

**Testaufbau:**
- Der Test liegt in `knorke-integration/tests/gpu_scene3d_parity.rs`. `knorke-render3d` darf `knorke-render` nicht kennen.
- `LitRenderer::last_frame()` liefert Szene, `DrawList`, Kamera und Zeit der Golden-Szenen. Die GPU zeichnet damit genau dieselben Szenen.

**Vergleichbar (unlit):**
- plain_front, look_up_turn, anim_frame1, inside_room, scroll_t0/t1, ramp
- backdrop_layers*, backdrop_behind_geometry
- door_*, two_sided_wall, storey_hole_up
- später auch glass/additive (C6) und contour_floor_* (C7)

**Nicht vergleichbar:** alles mit Licht, Nebel, Palette oder Konturen.

**Zwei Stufen:**
1. Das HDR-Bild zurücklesen und auf der CPU kodieren. Das misst das reine Raster.
2. Einmal die volle Kette über `PostRenderer`.

**Metrik:** `ParityBudget` mit neuem Budget `RASTER3D`.
- Startwert: Toleranz 2, höchstens 0,3 % Ausreißer.
- Danach wird das Budget aus einer Messung festgelegt, mit Hardware und Datum.

**Erwartete Unterschiede:**
- ±1 im sRGB-Encode und durch fp16
- Dreiecke, die an der Nahebene geclippt werden
- UV-Rundung an Texelgrenzen
- Sortierung pro Eintrag statt pro Pixel
- Bandkanten im Backdrop
- Gleichstand bei koplanaren Flächen
- LOD-Dither nahe am Schwellwert

## Commits

| # | Inhalt |
|---|---|
| C0 | CPU, bitgleich: `View` und Backdrop-Layer als gemeinsame Funktionen, `LitRenderer::last_frame`, Säulen-Revision (falls nicht schon in 3D-1) |
| C1 | `knorke-gpu`: `DepthTarget`, `render_pass_with_depth`, Tiefe und Cull in `ProgramDesc`; GPU-Test mit Überdeckung und Cull |
| C2 | Crate-Gerüst `knorke-render3d` (Feature `gpu`, Abhängigkeitsregeln), Projektion, Texel-Pool, GPU-Typen; Property-Test „gleiche 1/16-Pixel wie CPU“ |
| C3 | Opak: Gitter und Meshes, Materialtabelle, `prepare`/`record`; Tür-Frame lädt nur einen Chunk neu |
| C4 | Sprites, Partikel, Backdrop |
| C5 | Parity-Harness, `RASTER3D` gemessen, Post-Kette, Doku |
| C6 | Transparenz |
| C7 | Textur-LOD (Konturstufen, `face_lod`, Dither) |

**Nicht in 3D-2:**
- Licht, Schatten, Nebel, Palette, Dither, Konturen (alles 3D-3)
- GPU-Picking
- BVH oder Portale
- MSAA
- Hardware-Mips und Arrays (kommen mit dem Shooter)
- OIT, Compute, MSL

**Risiken:**
- FFI-Erweiterung in `knorke-gpu` (`unsafe`, Unterstützung der Tiefenformate)
- die 3D-1-API ist noch im Fluss
- Fast-Math und FMA in Shadern verschieben Texelgrenzen
- Unterschiede zwischen Vulkan und D3D12

## Entscheidungen (Vorgabe, 2026-11-27)

1. **Texel-Pool in 3D-2.** Er ist exakt und erlaubt eigene Stufen. Hardware-Texturen mit Sampling kommen mit dem Shooter-Profil.
2. **Kein Nebel in 3D-2.** Er kommt mit Licht in 3D-3.
3. **Gemeinsames Shader-Paket** für Post und Render3d, dazu ein kleines Testpaket.

## Umsetzung (C0, 2026-12-16)

- **`View`** liegt jetzt in `knorke-scene3d` (`view.rs`), unverändert verschoben; `knorke-render::camera::View` exportiert weiter. Beide Renderer rechnen damit dieselbe Projektion.
- **Backdrops in der Szene:** `knorke_scene3d::Backdrops` hält Legacy-Himmel und Backdrops nach ID (vorher Renderer-Zustand) und ist Teil von `Scene3d`. `Backdrops::layers(&Textures, time, &View, …)` ist die eine Layer-Ableitung für CPU und GPU; `Layer`, `Layer::new` und `BACKDROP_IGNORE_ALPHA` zogen mit. `RendererCore::end`/`end_lit` lesen dafür `&Scene3d` statt `&Textures`. Die Renderer-API (`set_sky`, `create_backdrop` usw.) leitet an die Szene weiter.
- **Säulen-Revision:** schon in 3D-1 C3 (`GridMesh::column_revision`).
- **`LitRenderer::last_frame` entfällt.** Der Vergleichstest (C5) baut seine Szenen direkt als `Scene3d` + `DrawList` und zeichnet sie mit beiden Renderern. Ein Mitschnitt der Sofort-API wäre zusätzlicher Code ohne zweiten Nutzer.
- **Prüfung:** Goldens (darunter `backdrop_layers*`, `backdrop_behind_geometry`) unverändert.

## Umsetzung (C1, 2026-12-16)

- **`ProgramDesc`** hat `cull: Cull` (`None`, `Back`, `Front`; Vorderseite = gegen den Uhrzeigersinn auf dem Bildschirm) und `depth: Option<DepthState>` (Format, Vergleich, Schreiben). `ProgramDesc::new` setzt `Cull::None` und keine Tiefe, also das bisherige Verhalten. Die Pipeline übernimmt Cull-Modus, Tiefentest und Tiefenformat.
- **`Texture::depth_target(gpu, w, h, format)`** prüft mit `SDL_GPUTextureSupportsFormat`, ob das Gerät das Format als Tiefenziel kann; sonst `knorke.gpu.texture.unsupported_format` (`TEXTURE_UNSUPPORTED`).
- **`CommandBuffer::render_pass_with_depth(targets, DepthTarget { texture, clear, store })`**: `clear: Some(d)` leert auf `d` (Reverse-Z: 0 = fern), `None` lädt. Ein Pass merkt sich sein Tiefenformat; `bind_pipeline` lehnt Pipelines mit anderem Tiefenformat ab (`RECORD_TARGET_MISMATCH`), auch Tiefen-Pipelines in Pässen ohne Tiefe und umgekehrt.
- **Prüfung** (GPU-Test `depth_test_and_cull_decide_what_is_drawn`, RX 6700 XT, Vulkan/SPIR-V, 2026-12-16): Vollbild-Dreieck auf Tiefe 0 gegen geleerte Tiefe 0,5: `LESS` zeichnet, `GREATER` nicht; falsche Pass-Art wird abgelehnt; das Dreieck ist im Uhrzeigersinn, also Rückseite: `Cull::Back` blendet es aus, `None` und `Front` zeichnen es; ein Farbformat als Tiefenziel liefert `TEXTURE_UNSUPPORTED`. Alle GPU-Tests von `knorke-gpu`, `knorke-light2d` und `knorke-post` grün.

## Umsetzung (C2, 2026-12-16)

- **Crate `knorke-render3d`** (nur `knorke-types`, `knorke-math`, `knorke-scene3d`; `clippy.toml` der Darstellungs-Crates). `xtask deps`: kennt weder `knorke-render`, `knorke-lighting`, `knorke-light2d` noch Laufzeit, Szene-Authoring, Integration oder Agenten-Ebene; GPU nur über `knorke-gpu`. In allen Verbotslisten, die `knorke-scene3d` nennen, steht jetzt auch `knorke-render3d`. Feature `gpu` und die Abhängigkeit zu `knorke-gpu` kommen mit dem ersten GPU-Code (C3).
- **Gemeinsame Projektion:** `knorke_scene3d::view::project_sub` (und `SUB_PIXEL = 16`) ist die eine Rundung auf 1/16 Pixel; `knorke-render` rastert damit (Goldens unverändert).
- **`ViewUniform`** (sechs `float4`: Auge, Rechts, Oben, Vorne, (cx, cy, focal, near)) und `screen_sub` als Referenz dessen, was der Vertex-Shader rechnet. Uniforms sind Arrays aus `[f32; 4]`, damit kein `unsafe impl Pod` außerhalb von `knorke-math` nötig ist.
- **`TexelPool`:** Basisstufen aller Texturen in einem RGBA8-Puffer plus Tabelle `TexInfo = [offset, w, h, 0]`, neu gebaut nur bei geänderter `Textures`-Revision, Puffer wiederverwendet. `sample(id, u, v, wrap)` ist die Shader-Referenz (Wrap mit `rem_euclid`, sonst Clamp). Fern-Stufen kommen mit C7.
- **Prüfung:** Property-Test „gleiche 1/16 Pixel wie CPU“ (200 Kameras mit Lens-Shift und Snap × 50 Punkte, über 2000 vor der Nahebene geprüft, dahinter `None`); Pool-Test gegen `Texture::sample`/`sample_clamp` (5 Größen bis 16×32 und 5×64, je 500 Zufallskoordinaten in [−5, 5] plus Kanten), Revisionswechsel. Goldens unverändert in Debug und Release.
- **Nächster Schritt:** C3 – Opak: Gitter und Meshes auf der GPU (erste Shader, `prepare`/`record`).

## Umsetzung (C3, 2026-12-16)

- **`Renderer3d`** (Feature `gpu`, Paket `knorke-render3d.<format>.kpak`): `new(gpu, packs)`, `prepare(&Frame3d, target)` (Tiefenziel `D32_FLOAT`, Pipelines, Pool, Materialtabelle, geänderte Chunks und Meshes in Upload-Puffer), `record(cmd, target)` (ein Copy-Pass, ein Renderpass in Listenreihenfolge, nie submit). `Frame3d` = Szene, `DrawList`, `View` (vom Host mit `View::new` gerechnet), Zeit, `Options3d` (Hintergrund, Sichtweite). `Stats3d` zählt Chunk- und Mesh-Uploads. Fehlercodes `knorke.render3d.frame.invalid_target`, `….frame.not_prepared`, `….grid.stale` (Gitter nach `Scene3d::prepare` geändert).
- **Gitter in Chunks** (`GridChunks`, GPU-frei getestet): 8×8 Säulen je Puffer, neu geschrieben nur, wenn eine Säule eine neue `column_revision` hat. Eine Tür in einem Chunk lädt genau diesen Chunk neu (an einer Chunk-Ecke bis zu vier). Ein Quad = sechs `float4` (Ecken mit u, die vier v, Licht/Textur-ID/Säulenmitte), der Vertex-Shader zieht sechs Ecken pro Quad wie `draw_quad` ([0,1,2], [0,2,3]). Transparente Quads (C6) und Quads ohne Textur bleiben draußen.
- **Materialtabelle** (`materials`): pro Textur-ID das Bild der Animation und der Scroll-Versatz zur Frame-Zeit (`Textures::resolve`). Animation und Scrollen laden keinen Chunk neu.
- **Meshes** haben jetzt `Mesh::revision` (in `knorke-scene3d`); die GPU-Kopie wird nur bei neuer Revision geschrieben. Textur und Scroll löst die CPU pro Draw auf.
- **Shader** `scene3d_grid.vert`, `scene3d_mesh.vert`, `scene3d_surface.frag` mit `scene3d.hlsli`: Weltpunkt → View wie `View::to_view`, Rundung auf 1/16 Pixel wie `project_sub` (Halbe weg von null, nicht HLSL-`round`), Tiefe near/z mit Reverse-Z; hinter der Nahebene die lineare Projektion, die die Hardware an der Nahebene clippt. Texel wie `TexelPool::sample`, Alpha < 128 = Loch, Farbe = dekodiertes sRGB (256er-Tabelle) × geklemmtes Licht, linear ins HDR-Ziel. Cull der CPU-Rückseiten ist auf der GPU `Cull::Front` (CPU-Vorderseite = im Uhrzeigersinn).
- **Abweichungen vom Plan:** u und v werden perspektivisch von der Hardware interpoliert. Das Mitführen von u/z, v/z, 1/z mit Division pro Pixel wie auf der CPU wurde gemessen und ändert nichts (Unterschiede kommen aus den Baryzentren der Hardware). Kein eigenes kleines Testpaket unter `tests/data`: die Tests nehmen die gebauten Pakete aus `target/shaders` wie die Integrationstests.
- **Prüfung** (RX 6700 XT, Vulkan und D3D12, 2026-12-16): `knorke-integration/tests/gpu_scene3d_parity.rs` zeichnet die Bildtest-Szene (ohne Himmel und Sprites, mit Animation und Scroll, Pyramide mit Cull, Fächer beidseitig) aus vier Kameras mit beiden Renderern. Pixel über ±2: plain_front 0,11 %, inside_room 0,08 %, look_up_turn 0,33 %, near_clip 0,25 %; Vulkan und D3D12 bitgleich. Die Ausreißer sind Einzelpixel an Texelgrenzen. Der Startwert 0,3 % wird darum vorläufig auf 0,5 % gesetzt, C5 legt `RASTER3D` aus den Goldens fest. Gegenprobe: mit falschem Cull weichen 55–96 % der Pixel ab, der Test schlägt an. Ab dem zweiten Frame keine Uploads (Animation und Scroll laufen über die Tabelle). Vertragstest `no_alloc_render3d`: `prepare` + `record` allozieren im eingeschwungenen Zustand nichts, auch bei laufender Zeit.
- **Hohe Auflösung** (`high_res_shots`, nur mit `--ignored`, schreibt PNGs; RX 6700 XT, Vulkan, Release, 2026-12-16): dieselbe Szene in 1920×1080 kostet auf der GPU 0,4–1,1 ms pro Bild (prepare + record + submit und warten), in 3840×2160 1,2–1,8 ms; die CPU braucht 122–167 ms bzw. 457–877 ms. Die Texturen bleiben nächstgelegene Texel (Parität), wirken in hoher Auflösung also blockig; gefilterte Texturen kommen mit dem Shooter-Profil.
- **Nächster Schritt:** C4 – Sprites, Partikel, Backdrop.

## Umsetzung (C4, 2026-12-16)

- **Sprites:** `Sprite::quad(&View)` (in `knorke-scene3d`) baut die Fläche für beide Renderer; die CPU nimmt sie in `draw_sprite_body`, Bilder unverändert. Die GPU schreibt die Flächen der opaken Sprites pro Frame in einen Puffer und zeichnet sie mit `scene3d_grid.vert` ohne Cull (Programm `QUADS`), ein Draw je Folge von Sprites in der Liste, damit die Reihenfolge bleibt; der erste Quad kommt als Uniform (`First`). Transparente Sprites folgen mit C6. Im Vergleichstest vier Sprites (zwei Billboards, eines gespiegelt, eines nach `yaw` gedreht mit Animation, eines mit Scroll): Ausreißer unverändert höchstens 0,34 %.
- **Backdrop:** `back_layers` packt die Layer aus `Backdrops::layers` (dieselbe Ableitung wie auf der CPU) in einen Puffer; `scene3d_backdrop.frag` rechnet `composite` pro Pixel über der Hintergrundfarbe (Strahl wie `View::ray`, Winkel mit `asin`/`atan2` der GPU, Bänder mit Wiederholung und Klemmen, Spots als ganzzahliges Pixelrechteck, Alpha in Achtelstufen, additiv). Der Vollbild-Pass läuft zuerst ohne Tiefentest; die opake Geometrie deckt ihn danach ab, wie die CPU ihn nur dort zeigt, wo nichts gezeichnet wurde. Himmelsfärbung und Nebel gehören zum Licht (3D-3). Texel lesen Oberfläche und Backdrop über `scene3d_texel.hlsli`. Zwei neue Kameras außerhalb des Gitters (Himmel, Band mit Löchern, scrollendes Alpha-Band, opaker und additiver Spot): 1 bzw. 255 Pixel weichen um 1 ab, kein Ausreißer.
- **Partikel:** Die Emitter liegen jetzt in der Szene (`Scene3d::emitters`, `Emitters` mit `create`/`set`/`destroy`; die Renderer-API leitet weiter, wie bei den Backdrops in C0), und `Emitters::particles` ist die eine Erzeugung für beide Renderer (Höchstzahl je Emitter, Wetter nicht unter Dächern). `particle_rect` legt das Pixelrechteck fest, ebenfalls für beide. Die GPU zeichnet jedes Rechteck als zwei Dreiecke auf Pixelkanten mit der Tiefe near/z der Mitte (`scene3d_particle.vert/.frag`), Textur geklemmt, Alpha < 128 = Loch, Farbe = Texel × Tönung; das Bildbudget `PARTICLE_BUDGET` zählt wie auf der CPU jedes übergebene Teilchen. Opak ist nur Schnee; Funken, Rauch und Regen sind transparent und kommen mit C6. Im Vergleichstest zwei Schnee-Emitter (einfarbig und mit Textur mit Löchern): Ausreißer unverändert (höchstens 0,33 %).
- **Abweichungen vom Plan:** kein eigener Partikel-Vertex-Shader mit Instanzen; ein Teilchen = sechs Ecken aus einem Puffer wie die Quads. Die Himmelsfärbung (`Options::lighting`) und `Look::sky` fehlen, weil sie zum Licht gehören.
- **Nächster Schritt:** C5 – Vergleich über die Golden-Szenen, `RASTER3D` festlegen, Post-Kette.

## Umsetzung (C5, 2026-12-16)

- **Golden-Vergleich** (`images.rs`, Modul `gpu_goldens`, Test `goldens_on_the_gpu`): 20 Goldens ohne Licht, Palette und Konturen werden als Szene des Renderers plus `DrawList` nachgebaut, aus denselben Bausteinen wie die CPU-Tests (`common::figures`, `common::pyramid`, Kameras und Tür-Wände als Funktionen). Die CPU zeichnet die Liste zuerst und muss das Golden **exakt** treffen; damit ist belegt, dass beide Renderer dasselbe Bild bekommen. Danach zeichnet die GPU, ihr HDR-Bild wird zurückgelesen und auf der CPU kodiert. Im Vergleich: plain_front, look_up_turn, anim_frame1, inside_room, ramp, scroll_t0/t1, backdrop_layers (3 Blickrichtungen), die sieben Tür-Streifen, door_swing_100, two_sided_wall, storey_hole_up.
- **Nicht im Vergleich:** `backdrop_behind_geometry`, weil das Golden Konturen zeichnet (3D-3).
- **Post-Kette:** `plain_front` einmal über `PostRenderer` (neutrale Einstellungen, nächster Nachbar, gleiche Größe, RGBA8-Ziel, das der Pass nach sRGB kodiert). Das Ergebnis ist pixelgleich zum Weg „zurücklesen und auf der CPU kodieren“.
- **`ParityBudget::RASTER3D`** (in `knorke-contract-tests`): Toleranz 2, 4000 ppm (0,4 %), keine harte Grenze unter 255. Gemessen (RX 6700 XT, Vulkan und D3D12 gleich, 2026-12-16): Ausreißer höchstens 0,18 % in den Goldens (look_up_turn 29, ramp 27, door_swing_100 23 von 16 000 Pixeln) und 0,33 % im Vergleichstest (look_up_turn). Backdrop-Layer und fünf Tür-Streifen sind bitgleich. Die Ausreißer sind Einzelpixel an Texelkanten, darum bis zum vollen Texelkontrast.
- **Befund: ein Renderer pro Szene.** Der erste Lauf zeigte alle Türen auf der GPU geschlossen (7–9 % Ausreißer): ein `Renderer3d` zeichnete nacheinander drei frisch gebaute Szenen, deren Gitter dieselben Handles und Säulen-Revisionen haben, und behielt die alten Chunks. Das steht jetzt im Rustdoc von `Renderer3d`; der Test nimmt pro Szene einen Renderer. Der Lauf zeigt zugleich, dass der Vergleich echte Fehler findet.
- **Gemeinsame Testhilfe:** `tests/common/render3d.rs` (HDR-Ziel, zeichnen, zurücklesen, kodieren) für `images.rs` und `gpu_scene3d_parity.rs`.
- **Nächster Schritt:** C6 – Transparenz.

## Umsetzung (C6, 2026-12-16)

- **Dritter Teil des Passes:** Nach allen opaken Einträgen (in Listenreihenfolge, Tiefe geschrieben) folgen die transparenten: Tiefentest `GREATER`, Tiefe nicht geschrieben. Glas im Gitter (Wände mit `alpha < 1`), Sprites, Meshes und Partikel mit `BLEND_ALPHA` oder `BLEND_ADD`; ein unbekannter Modus zeichnet opak wie auf der CPU (`Blend::new`).
- **Sortierung pro Eintrag:** Jeder Eintrag (ein Gitter-Quad, ein Sprite, ein Mesh, ein Partikel) bekommt die View-Tiefe seiner Mitte (Quad: Mittel der vier Ecken, Mesh: Mittel der Vertices, beim Schreiben des Meshes gemerkt; Partikel: seine Tiefe). Sortiert wird von fern nach nah, bei Gleichstand nach Listenreihenfolge (`sort_unstable_by` mit Folgenummer, also fest). Die CPU sortiert pro Pixel.
- **Gitter-Glas** bleibt auf der CPU: `GridChunks::build` legt die transparenten Quads eines Chunks mit ihrem Alpha getrennt ab (neu gebaut nur mit dem Chunk); pro Frame werden sie nach Sichtweite gefiltert (dieselbe Rechnung wie im Shader) und einsortiert. Glas-Quads und transparente Sprites landen hinter den opaken Sprites im Sprite-Puffer, transparente Partikel hinter den opaken im Partikel-Puffer. Ein Draw pro Quad oder Mesh (Alpha als Fragment-Uniform), Partikel gleicher Art in einem Draw (Alpha und Modus im Partikel).
- **Mischung wie `blend_pixel`:** Alpha = `step_alpha(Draw-Alpha × Texel-Alpha / 255)` in Achteln (`StepAlpha` in `scene3d.hlsli`, 0 zeichnet nichts). Alpha-Modus: Texel × geklemmtes Licht, Pipeline `AlphaRgb` (src·a + dst·(1−a)). Additiv: Texel × a ohne Licht, Pipeline `AdditiveRgb` (ONE + ONE). Partikel: Farbe wie opak (Texel × Tönung), ohne Licht. Neue Programme `scene3d_blend.frag` und `scene3d_particle_blend.frag`, zehn neue Pipelines (Quads und Meshes je mit/ohne Cull, alle je Alpha/Additiv).
- **Goldens dazu:** `glass_wall_shows_room_behind` (12 Ausreißer von 16 000, 0,08 %) und `additive_glow_brightens` (16, 0,1 %). Vulkan und D3D12 gleich (RX 6700 XT, 2026-12-16). Die Partikel-Goldens (`campfire_sparks_smoke`, `rain_town`) sind beleuchtet und bleiben draußen.
- **Vergleichstest** (`gpu_scene3d_parity.rs`) dazu: Glaswand mit Scroll-Textur, je ein Sprite und eine Scheibe (Mesh, beidseitig) mit Alpha und additiv, Funken (additiv) und Rauch (Alpha). Ausreißer höchstens 0,31 % (look_up_turn 50), Budget `RASTER3D` unverändert.
- **Befund: Sortierung pro Eintrag.** Im ersten Aufbau stand das Feuer direkt an einer Scheibe und ein Alpha-Sprite 0,2 vor der additiven Scheibe. Dort kreuzen sich die Flächen in der Tiefe; die GPU mischte ganze Partikel- und Sprite-Rechtecke in anderer Reihenfolge (bis 3 % Ausreißer). Das ist die erwartete Grenze (siehe „Opak und Transparenz“), kein Fehler; der Test stellt die Teile auseinander. Ein Spiel, das sich schneidende transparente Flächen braucht, muss sie teilen.
- **Ohne Allokation:** `no_alloc_render3d` zeichnet jetzt auch Glaswände, ein Alpha-Sprite, ein additives Mesh und Funken; der eingeschwungene Frame alloziert weiter nichts.
- **Nächster Schritt:** C7 – Textur-LOD.

## Umsetzung (C7, 2026-12-16)

- **Fern-Stufen im Texel-Pool:** Der Pool hält jetzt jede Textur mit ihren Stufen (gebaut oder vom Aufrufer, mit Konturmaske und `contour_falloff`). Die Tabelle beginnt mit einem Eintrag je Textur-ID, die Stufen folgen; `TexInfo[3]` zeigt auf die nächste Stufe (breiteste zuerst, 0 = keine). `TexelPool::level` ist die Referenz für den Shader und wählt wie `Texture::level`; der Pool-Test prüft das für gebaute und eigene Stufen.
- **Neu bauen nur bei Änderung:** Masken und `contour_falloff` ändern die Fern-Stufen, aber absichtlich nicht `Textures::revision` (die Schattenkarten des Lichts lesen nur die Basisstufe). Neu ist `Textures::levels_revision`: ändert sich mit `revision` und mit jeder Änderung der Stufen. Der Pool hängt daran. `contour_falloff` setzt der Host auf den Texturen der Szene (`Textures::set_contour_falloff`), wie `prepare_textures` der CPU; `Options3d` hat dafür kein Feld.
- **Stufenwahl wie die CPU** (`raster.rs`), in `SurfaceLevel` (`scene3d_texel.hlsli`), für Gitter, Sprites, Meshes und Glas (opak und transparent; Partikel haben keine Stufen):
  - Pro Fläche (`face_lod`, nur geklemmte Flächen): Texel pro Pixel in der Flächenmitte entlang u, `breite·|du|/kantenlänge·z/fokus`; der Vertex-Shader gibt |du|, Kantenlänge, Mittentiefe und Brennweite weiter, Meshes nicht (wie `draw_tris`).
  - Pro Pixel: Footprint aus u/z, v/z, 1/z hier und ein Pixel rechts und unten. 1/z kommt aus der Tiefe (`near/z`), die Nachbarn aus `ddx_fine`/`ddy_fine`; auf dem Bildschirm sind diese Größen affin, die Schritte also dieselben wie bei den Kantenfunktionen der CPU.
  - Zwischen zwei Stufen entscheidet die Bayer-Schwelle des Pixels (`BAYER4`) oder 0,5 ohne Dither; `lod_bias` wird addiert.
  - Neue Felder `Options3d::{texture_lod, lod_bias, lod_dither, face_lod}` mit den Vorgaben der CPU. Fragment-Uniform für alle Flächen-Programme, keine neuen Programme.
- **Goldens dazu:** `contour_floor_plain` (12 Ausreißer), `contour_floor_mask` (13), `contour_floor_auto` (13), Vulkan und D3D12 gleich (RX 6700 XT, 2026-12-16). Gegenprobe: dieselben Bilder ohne LOD auf der GPU hätten rund 3 700 Ausreißer.
- **Ausgenommen:** die unterste Bildzeile der drei Bodenbilder. Dort liegt v auf der ganzen Zeile innerhalb der Float-Rundung an einer Texelkante (die Kamera schaut genau entlang des Gitters, v ist in der Zeile konstant). Die GPU liest die Fugenzeile, die CPU die Fliese darüber, mit und ohne LOD (140 Pixel). Das ist die bekannte UV-Rundung an Texelkanten, hier über eine ganze Zeile; die Zeile ist im Vergleich ausgenommen (`ignore` in `goldens_on_the_gpu`).
- **Vergleichstest** `texture_lod_matches_the_cpu`: die Vergleichsszene in drei Kameras und ein langer Boden mit einfarbigen Stufen (rot, grün, blau, weiß; jede falsche Wahl fällt auf), je mit Dither, ohne Dither, pro Fläche (mit und ohne Dither), mit Bias 1,5 (pro Pixel und pro Fläche). Ausreißer höchstens 50 (0,31 %, look_up_turn wie ohne LOD); der Stufenboden 0 bis 3 Pixel, pro Fläche exakt. `RASTER3D` bleibt.
- **Verworfen beim Bau:** u/z als `noperspective`-Varying und Schritte aus den Dreiecksecken im Vertex-Shader. Beides änderte an der untersten Zeile nichts (die Ursache war die Rundung, nicht der Footprint), war aber mehr Code; die Ableitungen über `ddx_fine` messen am Stufenboden sogar genauer.
- **Ohne Allokation:** `no_alloc_render3d` zeichnet mit `texture_lod` und `face_lod`; der eingeschwungene Frame alloziert weiter nichts.
- **3D-2 ist damit abgeschlossen.** Nächster Schritt laut Plan: 3D-3 – GPU-Licht mit Schattenkarten, Materialien, Nebel, Pixel-Look auf der GPU.
