# Schritt 3D-1: Szenenmodell aus `knorke-render` herauslösen

Stand: 2026-12-15 · Bezug: ADR 0021 (Abschnitt „Schnitt 3D-1“), Plan 17.14

## Ist-Stand

`knorke-render` arbeitet im Immediate Mode: `begin(&Camera)` (`renderer/mod.rs:431`) → `draw_grid`, `draw_sprite`, `draw_triangles_ex`, `draw_particles` und `draw_emitters` → `prepare_light_samples` und `light_samples` → Lichtpass in `knorke-integration/src/pixel.rs` → `end_lit`.

Gerastert wird schon im Draw-Aufruf. Die Reihenfolge der Aufrufe bestimmt deshalb das Bild mit: Gleichstand im Tiefentest, `blend_order` und Pick-IDs. Für Bitgleichheit muss die Szene genau diese Reihenfolge erhalten.

| Daten | Besitzer heute | künftig |
|---|---|---|
| Texturen, Opak-Flags, `tex_gen`, Animation/Scroll (`TexEffects`) | `Renderer` | Szene |
| Legacy-Himmel, Backdrops, Emitter | `Renderer` | Szene |
| `time` | `Renderer` und `LightScene` doppelt | Frame-Eingabe |
| GridMap, Sprites, Dreieckslisten, Partikel, Kamera | Host, pro Frame | Szene |
| Sonne, Ambient, Punktlichter, Sky-Tint | `LightScene` | Szene, erst mit 3D-3 |
| G-Buffer, `View`, Ausgabepuffer, Frame-Aufzeichnungen, Scratch, `Options`, Palette | `Renderer` | bleibt Renderer-Zustand |

Doppelte Arbeit heute:
- `draw_grid` baut jeden Frame für jede sichtbare Säule die Quads neu (`draw.rs:118-162`).
- Mesh-Normalen werden pro Dreieck und Frame neu berechnet (`draw.rs:309`).

## Form

**Neue Crate `knorke-scene3d`**. Sie ist Render-Eingabe, kein Authoring (das ist `knorke-scene`, ADR 0018) und kein Simulationszustand. Sie hängt nur von `knorke-types` und `knorke-math` ab und nutzt die gelockerte `clippy.toml` der Darstellungs-Crates.

**Unverändert verschoben:**
- `Camera` (ohne `View`)
- `GridMap`, `Cell`, `Wall`, `Span`, `GridHit`, `Quad`, mit `cell_quads`, `shadow_quads`, `raycast` und `surface_at`
- `Vertex` (`repr(C)`, `Pod`)
- `Sprite`
- `Particle`, `Emitter`, `emit_one`
- die Backdrop-Daten
- `Texture`

**Neu:**
- **`Textures`:** Texturen, Opak-Flags, `TexEffects`, dazu `Revision` statt `tex_gen`. `resolve(id, time)` ist eine gemeinsame Funktion für beide Wege.
- **`GridMesh`:**
  - Ein Cache pro Säule, in derselben Reihenfolge wie die Draw-Schleife (z → x → Stockwerk).
  - `GridMap` bekommt `revision` und `dirty: BitSet`; `cells` wird privat.
  - `GridMesh::refresh(&GridMap)` baut die 3×3-Nachbarschaft jeder schmutzigen Säule neu.
  - Animation und Scroll bleiben zur Draw-Zeit, damit der Cache nicht von der Zeit abhängt.
- **`Mesh`:** Dreiecke mit beim Einfügen berechneten Normalen, über `Handle<Mesh>` angesprochen. Dazu `MeshDraw { mesh, texture, light, cull, cast, tag, alpha, blend }`.
- **`Scene3d`:** Texturen, Gitter, Meshes, Emitter und Backdrops (nach ID geordnet) und der Himmel. `prepare()` ist der Sync-Punkt (ADR 0008). Danach lesen beide Renderer nur noch `&Scene3d`.
- **`DrawList`:** pro Frame, wiederverwendet. Die Reihenfolge der Einträge ist verbindlich.
- **Material:** In 3D-1 gibt es keine eigene Tabelle; der Schlüssel ist (Textur, Blend, Alpha, Wrap, Cull).

**Kein Snapshot:** Die Szene ist Render-Eingabe. Nach einem Replay-Seek baut der Host sie neu auf.
- Optional gibt es eine Invariante „Cache = frischer Bau“, die abschaltbar ist (ADR 0011).
- Im eingeschwungenen Frame wird nichts alloziert. `no_alloc_pixel.rs` bekommt einen Szenen-Frame mit animierter Tür.

**Abhängigkeitsregeln:** siehe ADR 0021, Abschnitt „Schnitt 3D-1“.

## Nutzung

**CPU (bitgleich per Konstruktion):**
- `draw_item(&Scene3d, &DrawItem)` ruft dieselben Kernel wie bisher. Der Schleifenrumpf von `draw_grid` wird zu `draw_grid_column`.
- `LitRenderer` besitzt `Scene3d`, `Renderer` und `LightScene`. Er behält die pixelraum-API: Jeder Aufruf erzeugt ein `DrawItem` und führt es sofort aus. Sofort ausführen ist Pflicht, weil Tests die Optionen zwischen zwei Draws ändern.
- Damit laufen alle Goldens über den Szenenweg.

**GPU (3D-2, hier nur als Passprobe):**
- Gitter: `GridMesh` wird pro Chunk in einen Vertex-Puffer geladen, neu hochgeladen bei gesetztem `dirty`-Bit, mit derselben Diagonale.
- Meshes: ein Puffer je Revision.
- Sprites und Partikel: als Instanzen.
- Materialien: eine Tabelle pro Frame aus `Textures::resolve`.
- Backdrop: als Vollbild-Pass.
- Kamera: Off-Center-Frustum aus `shift_x/y`.
- Transparenz und Sortierung weichen ab, deshalb wird mit Toleranz verglichen.

## Migration

| # | Inhalt | Prüfung |
|---|---|---|
| C1 | Crate anlegen, Datentypen, Gitter, Kamera, Vertex, Sprite, Partikel, Emitter und Backdrop-Daten verschieben; `knorke-render` exportiert auf alten Pfaden weiter; Workspace-, deps- und standalone-Regeln | alle Tests und Goldens unverändert |
| C2 | `Textures`-Store nach scene3d | Goldens, `caches.rs` |
| C3 | `GridMesh`, `revision`/`dirty`, `cells` privat, `draw_grid_column` geteilt | Property-Test „Cache = frischer Bau“, Goldens |
| C4 | `Mesh` mit Handles, Normalen-Cache | Mesh-Goldens |
| C5a | Renderer besitzt keine Texturen mehr (`&Textures` als Parameter) | Goldens |
| C5b | `Scene3d`, `DrawList`, `draw_item`, `LitRenderer` auf dem Szenenweg | alle Goldens Debug + Release, `no_alloc_pixel` mit Tür |

**Risiken:**
- Reihenfolge von Draws, Blend- und Pick-IDs
- die öffentliche Umgehung über `cells`
- `shadow_quads` hängt über den Animations-Frame von der Zeit ab und wird deshalb nicht gecacht
- einige `pub(crate)`-Konstanten werden öffentlich

**Nicht in 3D-1:**
- Instanz-Transformationen, Szenengraph, glTF
- Materialtabelle
- Sichtbarkeit
- Caches für Schatten und Werfer
- GPU-Code, Snapshot
- Änderungen an `knorke-lighting`
- Entfernen der Immediate-API
- Licht-Daten in der Szene (kommen mit 3D-3)

## Entscheidungen (Vorgabe, 2026-11-27)

1. **`GridMap` ist nur Render-Eingabe.** Das Spiel überträgt seine Karte hinein; die Simulation hat ein eigenes Modell (Türen rechnen mit `std`-Trigonometrie, kein `det`).
2. **Licht-Daten kommen erst mit 3D-3 in die Szene.** Vorher gibt es keinen zweiten Nutzer.
3. **Die Immediate-API bleibt in 3D-1** als dünne Hülle. Ob sie dauerhaft bleibt, wird mit `knorke-abi` in 3D-4 entschieden.

## Umsetzung (C1–C3, 2026-12-08)

- **C1:** Crate `knorke-scene3d` (nur `knorke-types`, `knorke-math`; `clippy.toml` der Darstellungs-Crates). Verschoben: `Camera`/`NearFade` (ohne `View`), `grid` komplett (mit `cell_quads`, `shadow_quads`, `raycast`, `surface_at`), `Sprite`/`SPRITE_*`/`Vertex`, `particles` komplett, `Backdrop` mit Konstanten, `BLEND_*`, `Texture`, `anim_frame`/`quantize_time`. `knorke-render` exportiert alles auf den alten Pfaden weiter. `Backdrop::public` ist jetzt öffentlich; `BACKDROP_IGNORE_ALPHA` bleibt im Renderer. `xtask deps`: geschlossene Liste für `knorke-scene3d`; `knorke-lighting` darf sie nicht kennen; sie steht in denselben Regeln wie `knorke-render` (headless, serde, Eingabe, Executor, Adapter). `Vertex` ist `repr(C)`, aber nicht `Pod`: das bräuchte einen `unsafe impl` außerhalb von `knorke-math/src/pod.rs`.
- **C2:** `knorke_scene3d::Textures` hält Texturen, Opak-Flags, Animationen und Scroll. `Revision` ersetzt `tex_gen` mit denselben Werten (`texture_generation()` liest sie). `resolve(id, time)`, `resolve_quad` und `is_opaque` sind die gemeinsame Auflösung zur Draw-Zeit. Konturmasken ändern die Revision weiterhin nicht (wie vorher).
- **C3:** `GridMap::cells` ist privat (`cells()`; `cells_mut()` markiert alle Säulen). Jeder schreibende Zugriff erhöht `revision()` und setzt die Säule in `dirty()`. `GridMesh::refresh(&mut GridMap)` baut die 3×3-Nachbarschaft jeder geänderten Säule neu und leert `dirty`. Abweichung vom Entwurf (`&GridMap`): So gibt es genau einen Verbraucher der Dirty-Bits. Jede Säule trägt die Mesh-`Revision` ihres letzten Neubaus (`column_revision`) für spätere GPU-Verbraucher. `Renderer::draw_grid` und neu `draw_grid_mesh(&GridMap, &GridMesh)` teilen Schleife und `draw_grid_column`; ein veraltetes Mesh wird ignoriert und frisch gebaut. `shadow_quads` bleibt ungecacht.
- **Prüfung:** Property-Test „Cache = frischer Bau“ (5 Seeds × 60 Schritte zufälliger Änderungen, auch über `cells_mut` und geänderte Zellgröße), Bild- und Pick-Gleichheit `draw_grid` gegen `draw_grid_mesh`, `no_alloc_pixel` mit einer Tür, deren Nachbarschaft jeden Frame neu gebaut wird. Alle Goldens unverändert.
- **Messung** (`cargo bench -p knorke-contract-tests --bench render`, Abschnitt `grid`; Karte 64×64×2, 320×180, `draw_distance` 24; Rechner mit AMD RX 6700 XT, CPU-Pfad, Release, 2026-12-08, Bestwert aus 40 Frames): ohne Licht frisch 2,375 ms, Cache 2,183 ms (−8 %), Cache mit bewegter Tür samt `refresh` 2,244 ms; mit Schattenwerfern frisch 2,851 ms, Cache 2,644 ms (−7 %), mit Tür 2,612 ms. Der Rest der Frame-Zeit ist Rastern und Schattieren.
- **Offen:** Eine sich *bewegende* Tür alloziert im eingeschwungenen Frame (eine Allokation pro Frame, auch ohne `GridMesh`, also schon vor 3D-1; Ort nicht eingegrenzt, vermutlich Schatten-Cache des Lichtpasses). Deshalb prüft `no_alloc_pixel` vorerst eine stehende Tür mit Neubau. `LitRenderer` nutzt `GridMesh` noch nicht selbst (kommt mit C5b/`Scene3d`). C4, C5a, C5b stehen aus.

## Umsetzung (C4, 2026-12-15)

- **`knorke_scene3d::Mesh`:** Dreiecksliste mit einer Flächennormale je Dreieck, berechnet beim Einfügen (`Mesh::new(&[Vertex])`, `set_vertices` verwendet die Puffer wieder). Unvollständige Dreiecke am Ende fallen weg, wie im Sofortweg. `face_normal` ist die eine Formel für beide Wege.
- **`MeshDraw`:** dieselben Parameter wie `draw_triangles_ex` (Textur, Licht, Cull, Schatten, Tag, Alpha, Blend). `MeshDraw::new` entspricht `draw_triangles`.
- **Renderer:** `draw_mesh(&Mesh, &MeshDraw)` und `draw_triangles_ex` teilen den Rumpf `draw_tris`; nur die Normale kommt aus dem Cache oder wird frisch gerechnet. `knorke-render` exportiert `Mesh` und `MeshDraw`.
- **Abweichung vom Entwurf:** `MeshDraw` trägt kein `Handle<Mesh>`. Der Host hält Meshes in `Slots<Mesh>` (`knorke-types`) und spricht sie über `Handle<Mesh>` an; das Paar (Handle, `MeshDraw`) bildet erst der `DrawItem` in C5b. So braucht der Renderer bis dahin keinen Store.
- **Prüfung:** Unit-Test „Cache = Sofortweg“ (Bild, Pick-Tags und Schattenwerfer bitgleich; opak, ohne Cull mit Tag, `BLEND_ALPHA`, `BLEND_ADD` ohne Schatten; beide Windungsrichtungen; überzähliger Vertex). `no_alloc_pixel` zeichnet zusätzlich ein Mesh. Goldens (`images`, `pick`, `light_gaps`, `parity`) unverändert in Debug und Release.
- **Messung** (`cargo bench -p knorke-contract-tests --bench render`, Abschnitt Dreiecke; Rechner mit AMD RX 6700 XT, CPU-Pfad, Release, 2026-12-15, Bestwert aus 40 Frames): feines Mesh (640×360, ~29 000 Dreiecke) 9,37 → 9,17 ms texturiert, 9,73 → 8,99 ms flach (−2 bis −8 %); wenige große Dreiecke ohne messbaren Unterschied (±4 %, Rauschen). Die Frame-Zeit ist Rastern; der Cache lohnt vor allem als Grundlage für `Scene3d` und den GPU-Weg.
- **Offen:** C5b (C5a siehe unten).

## Umsetzung (C5a, 2026-12-15)

- **`RendererCore`:** der Renderer ohne Texturen. Jeder Aufruf, der eine Textur liest oder prüft, bekommt den Store als Parameter (`&Textures`): `draw_grid`, `draw_grid_mesh`, `draw_sprite`, `draw_triangles(_ex)`, `draw_mesh`, `draw_particles`, `draw_emitters`, `end`, `end_lit`, `set_sky`, `create_backdrop`, `set_backdrop`. Alles andere (Optionen, Palette, Zeit, Puffer, Pick, Emitter, Backdrops) bleibt Renderer-Zustand.
- **`Renderer`:** dünne Hülle aus `RendererCore` und eigenem `Textures`-Store, mit der bisherigen API (`add_texture` usw., `textures()`, `texture_generation()`). Der Rest kommt über `Deref`. Damit bleiben C-Schnittstelle, `LitRenderer`, Tests und Spiele unverändert.
- **`prepare_textures(&mut Textures)`:** `begin` hat bisher `contour_falloff` in die Texturen geschrieben (Seiteneffekt auf den Store). Das ist jetzt ein eigener Schritt vor `begin`; `Renderer::begin` ruft ihn auf. Mit `Scene3d` gehört er in `prepare()`.
- **Prüfung:** Goldens unverändert (die Änderung ist rein mechanisch: `self.textures` → Parameter).

## Umsetzung (C5b, 2026-12-16)

- **`knorke_scene3d::Scene3d`:** `textures`, `grids: Slots<SceneGrid>` (Karte + Quad-Cache) und `meshes: Slots<Mesh>`, angesprochen über `Handle`. `prepare()` ist der Sync-Punkt: Er baut die geänderten Gitter-Säulen neu.
- **`DrawList`** mit `DrawItem::{Grid, Mesh, Sprite, Emitters}`, pro Frame wiederverwendet. Die Reihenfolge ist verbindlich (Tiefen-Gleichstand, Blend-Reihenfolge, Pick-IDs) wie bei Sofort-Aufrufen.
- **Renderer:** `RendererCore::prepare(&mut Scene3d)` (Gitter-Caches + Textur-Optionen), `draw_item` und `draw_list(&Scene3d, &DrawList)` rufen dieselben Kernel wie die Sofort-API. `Renderer` besitzt jetzt eine `Scene3d` statt nur `Textures`; `begin` führt den Sync-Punkt aus. `scene()`, `scene_mut()` und `draw_list` erreicht auch `LitRenderer` über `Deref`; der Lichtpass liest die Texturen wie bisher.
- **Abweichungen vom Entwurf:**
  - `LitRenderer` besitzt die Szene über seinen `Renderer` statt direkt. Sonst gäbe es die Textur-API zweimal.
  - Die Sofort-API erzeugt keine `DrawItem`s. Sie ruft dieselben Kernel direkt; ein Umweg über die Liste brächte nichts außer Kopien (Dreiecke und Partikel haben keinen Platz in der Szene). Die Goldens laufen daher weiter über die Sofort-API; die Gleichheit beider Wege belegt ein eigener Test.
  - Emitter, Backdrops und Legacy-Himmel bleiben vorerst Renderer-Zustand (`DrawItem::Emitters` zeichnet die Emitter des Renderers). Sie ziehen in die Szene, wenn der GPU-Weg (3D-2) sie braucht.
- **Prüfung:** Unit-Test „Liste = Sofortweg“ über 6 Frames mit Licht und Pick: Gitter mit bewegter Tür (Neubau am Sync-Punkt), Mesh mit Tag, opakes und halbtransparentes Sprite, Funken-Emitter; Bild, Pick und Schattenwerfer bitgleich. Gegenprobe: ein geändertes Licht im `draw_item`-Mesh lässt den Test fehlschlagen. `no_alloc_pixel` zeichnet Gitter und Mesh jetzt über Szene und Liste (inkl. Lichtpass), 0 Allokationen. Goldens unverändert.
- **3D-1 ist damit abgeschlossen.** Weiter mit 3D-2 (GPU-Raster, `docs/3d/3d-2-gpu-raster.md`).
