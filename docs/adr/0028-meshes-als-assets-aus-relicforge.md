# ADR 0028: Meshes als Assets – GLB-Teilmenge aus RelicForge

Status: angenommen, Schritte 1–2 umgesetzt (2026-11-29), `knorke-mesh/2` umgesetzt (2026-12-21) · Datum: 2026-11-29 · Bezug: ADR 0001, 0006, 0021, 0023, Plan 17.4 (Animation), Plan 17.14 (3D, Schritt 3D-1), Plan 17.16

## Kontext

Schritt 3D-1 (Plan 17.14) macht Meshes in der Szene gleichberechtigt. Woher die Meshes kommen, ist offen. `knorke-assets` (ADR 0023) lädt bisher nur PNG und WAV.

RelicForge (`D:\Entwicklung\Foundry-DSA\RelicForge`, eigenes Repo) ist ein Werkzeug, das 3D-Assets baut: aus Pixelvorlagen über eine lokale KI-Pipeline (Konzeptbild → TRELLIS.2/trellis.cpp → GLB), mit Bauteilen, Flächenfarben oder Textur und abgetrennten Teilen wie `Wasser`. RelicForge rendert seine Vorschau seit 2026-11-29 mit `knorke-render` (statt pixelraum) und hängt von außen an Knorke. Knorke kennt RelicForge nicht und soll es auch nicht kennen (ADR 0001).

Damit beide zusammenarbeiten, braucht es ein festes Austauschformat und einen Leser in Knorke. Animationsangaben (z. B. fließendes Wasser) sollen am Asset hängen, abgespielt werden sie erst mit Plan 17.4.

## Entscheidung

1. **Austauschformat = feste GLB-Teilmenge** („knorke-mesh/1“), dokumentiert in dieser ADR:
   - Jeder Knoten mit Mesh ist ein **Teil** (`name` = Knotenname). Knoten-Transformationen werden angewendet.
   - Pro Primitive: `POSITION` (f32), Indizes (u16/u32), optional `NORMAL`, und **entweder** `COLOR_0` **oder** `TEXCOORD_0` + genau eine Basistextur als **PNG** im BIN-Chunk (`baseColorTexture`, `baseColorFactor` wird multipliziert).
   - Animationsangabe je Knoten in `extras`: `{"knorke.anim": "uv_scroll", "speed": [u, v]}` oder `{"knorke.anim": "ripple", "amplitude": a, "frequency": f}`. Unbekannte Arten → Diagnose, Teil bleibt statisch.
   - Nicht Teil von knorke-mesh/1: Skinning, Morph Targets, glTF-Animationen, mehrere Texturen, Kameras, Lichter, externe Dateien, WebP (`EXT_texture_webp`).
2. **`knorke-assets` lernt `Folder::mesh(id)`** → `Mesh { parts: Vec<MeshPart> }` mit `name`, `positions`, `indices`, `colors` oder `uv` + `Image`, `anim: Option<Anim>`. Eigener GLB-Leser wie beim WAV (ADR 0023, Frage 1), keine `gltf`-Crate. Abhängigkeiten bleiben `knorke-types` und `png` (+ `serde_json` nur, falls nötig – sonst kleiner eigener JSON-Leser; Entscheidung in der Umsetzung, Regel in `xtask/src/deps.rs`).
3. **Diagnosen:** alles außerhalb der Teilmenge → `knorke.assets.decode` mit Grund (`webp`, `skinning`, `external_buffer`, …). Kein stilles Weglassen.
4. **Asset-ID wie ADR 0023:** `models/wandbrunnen` → `models/wandbrunnen.glb`.
5. **Grenzen:** keine festen Dreiecksgrenzen im Leser; Grenzen setzt der Verbraucher (Renderer/Profil) und meldet sie als Diagnose.
6. **RelicForge schreibt genau dieses Format** (Export `export_knorke`, liegt in RelicForge, nicht in Knorke).

## Konsequenzen

- Ein Austauschformat, gegen das beide Seiten testen können; Knorke bleibt ohne Abhängigkeit zu RelicForge.
- Animation ist am Asset beschrieben, aber erst mit Plan 17.4 sichtbar; bis dahin statisch.
- Andere Werkzeuge (Blender-Export) funktionieren, solange sie in der Teilmenge bleiben.
- Rigging/Skinning bleibt außen vor, bis Animation (17.4) es braucht – dann neue Version `knorke-mesh/2` (umgesetzt 2026-12-21, siehe unten).

## Umsetzungsplan

1. Formatbeschreibung + Testdateien (kleines GLB mit 2 Teilen, Farbe und Textur, eine `extras`-Animation, ein verbotenes Merkmal). Fertig, wenn: die Dateien im Testordner liegen und die Regeln oben als Tabelle in der Crate-Doku stehen.
2. `Folder::mesh` mit Tests (Teile, Farben, UV+Textur, Transform, `decode`-Gründe).
3. Verbindung zu 3D-1: Szenen-Komponente nennt Mesh-ID; Renderer zeichnet Teile.
4. Abschluss: Prüfliste aus `CLAUDE.md`, Plan 16/17, ADR auf „angenommen“.

## Umsetzung (2026-11-29)

- Schritte 1–2: `Folder::mesh(id) -> Result<Mesh, Diagnostic>` in `knorke-assets` (`src/mesh.rs`, eigener JSON-Leser `src/json.rs`), Typen `Mesh { parts, notes }`, `MeshPart { name, positions, normals, indices, surface, base_color, anim }`, `Surface::{Plain, Colors, Texture { uv, image }}`, `Anim::{UvScroll, Ripple}`. Die Regeltabelle steht in der Rustdoc von `Mesh`.
- Genauer als oben: Indizes auch u8; ohne Indizes gelten die Ecken der Reihe nach. `COLOR_0`/`TEXCOORD_0` auch als normalisierte u8/u16. Hierarchie: Eltern-Transformationen werden angewendet, Normalen über die Kofaktormatrix, Spiegelungen drehen die Dreiecksreihenfolge zurück. Mehrere Primitives eines Meshs werden zu einem Teil, wenn sie dasselbe Material haben, sonst `multiple_materials`. `baseColorFactor` steht in `base_color` und wird vom Zeichner multipliziert.
- Bewusst ignoriert (nicht farbrelevant): Metallic/Roughness-, Normal-, Occlusion- und Emissive-Texturen, Kameras, `extras` außerhalb der Knoten, `TEXCOORD_0` ohne Basistextur. RelicForge-Dateien haben eine `metallicRoughnessTexture`; ein Abbruch deswegen würde jede Datei ablehnen.
- Unbekannte Animationsart → Warnung `knorke.assets.anim` in `Mesh::notes`, Teil statisch. Kaputte Angaben zu bekannter Art → `decode` (`anim`).
- Gründe für `knorke.assets.decode` (in Backticks in der Meldung): `not_glb`, `json`, `webp`, `skinning`, `morph_targets`, `gltf_animation`, `external_uri`, `sparse`, `extension`, `mode`, `accessor`, `color_and_texture`, `texture`, `multiple_materials`, `nodes`, `anim`.
- Testdateien entstehen im Test (`Glb`-Bauhelfer), keine Binärdateien im Repo.
- Praxistest (nicht im Repo): RelicForge `brunnen_ki_mehrbild.glb` als `models/wandbrunnen` → 2 Teile, `Koerper` 94 668 Ecken / 138 389 Dreiecke, `Wasser` 2 477 Ecken / 4 584 Dreiecke, beide UV + PNG 2048×2048, ohne Normalen; ~53 ms im Release-Build.
- Offen: Schritt 3 (Szene/Renderer) mit 3D-1; Animation mit Plan 17.4.

## knorke-mesh/2: Skelett und Animationen (2026-12-21)

Plan 17.4 braucht Figuren aus Dateien (Entscheidung Manuel, 2026-12-21). `knorke-mesh/2` erweitert die Teilmenge; jede Datei in `knorke-mesh/1` bleibt gültig und ergibt dasselbe.

- **Skin:** höchstens einer. `Mesh::rig` enthält die Gelenke (Eltern vor Kindern, Name, Verschiebung und Drehung zum Elterngelenk in Modelleinheiten) und die Animationen als Clips.
- **Starre Gelenke:** Ein Gelenk dreht und verschiebt, es skaliert nicht. Eine Skalierung über dem Skelett (Armatur in Zentimetern) muss auf allen Achsen gleich sein; der Leser rechnet sie in die Verschiebungen und in die Ruhelage der Ecken ein. Ungleiche oder gespiegelte Skalierung → `skinning`.
- **Ecken:** `JOINTS_0` (u8/u16) und `WEIGHTS_0` (f32 oder normalisiert) an einem Knoten mit `skin` → `MeshPart::skin`, Gewichte auf Summe 1 gebracht, schwerstes zuerst. Positionen und Normalen stehen in der Ruhelage im Modellraum; die eigene Transformation des Knotens zählt nicht (wie in glTF). `JOINTS_1` → `skinning`.
- **Mesh unter einem Gelenk ohne `skin`** (Waffe am Handknochen): hängt starr an diesem Gelenk.
- **Animationen:** nur mit Skin, nur `translation` und `rotation` von Gelenken, nur `LINEAR`. Getrennte Kanäle werden je Gelenk auf gemeinsame Zeitpunkte gelegt. `scale`-Kanäle sind erlaubt, solange sie die Skalierung nicht ändern. Alles andere → `gltf_animation` (Knoten ohne Gelenk, `STEP`, `CUBICSPLINE`, sich ändernde Skalierung) oder `morph_targets`.
- **Abhängigkeiten bleiben:** `knorke-assets` liefert einfache Zahlenfelder und kennt `knorke-animation` nicht. Die Umrechnung in `Skeleton`, `Clip` und `Binding` macht das Spiel (`Xform::from_parts`).
- **Praxistest (nicht im Repo, 2026-12-21):** Khronos-Beispiele `Fox` (24 Gelenke, 3 Clips, PNG-Textur), `RiggedFigure` (19 Gelenke) und `RiggedSimple` laden und laufen als Wachen im Schießstand auf Vulkan und D3D12. `CesiumMan` wird wegen JPEG abgelehnt (`texture`), `BrainStem` wegen Animation auf Knoten ohne Gelenk (`gltf_animation`).
- **Offen:** JPEG-Texturen, mehrere Skins.

## knorke-mesh/3: Formen und reine Bewegungsdateien (2026-12-22)

Gesichter brauchen Formen (geschlossenes Lid, offener Mund). Jede Datei in `knorke-mesh/2` bleibt gültig.

- **Morph Targets:** `POSITION` je Primitive, ganz oder dünn besetzt (`sparse` ohne eigenen `bufferView`) → `MeshPart::shapes`, nur die bewegten Ecken. Namen aus `extras.targetNames` des Meshs, sonst `shape<i>`. `NORMAL` und `TANGENT` darin werden übergangen; die Normalen rechnet `knorke_animation::Morph` aus.
- **Weiter abgelehnt** (`morph_targets`): `weights` in Animationen, an Knoten oder Mesh nur, wenn eines nicht 0 ist (geändert 2026-12-22: Exporter schreiben die Nullen mit); Primitives eines Meshs mit verschieden vielen Formen. `sparse` außerhalb der Formen bleibt `sparse`.
- **`Folder::rig`** liest nur Skelett und Animationen einer Datei, für Sammlungen von Bewegungen.

## knorke-mesh/4: Bilder für Glanz und Leuchten (2026-12-28)

Jede Datei in `knorke-mesh/3` bleibt gültig.

- **`metallicRoughnessTexture` und `emissiveTexture`** kommen mit ihren Faktoren nach `MeshPart::maps`, unter denselben Bedingungen wie `normalTexture`. `KHR_materials_emissive_strength` wird gelesen.
- **`occlusionTexture`** zählt nur, wenn sie dasselbe Bild ist wie `metallicRoughnessTexture` (so packen es die üblichen Exporter). Ein eigenes Bild wird übergangen.

## Entschiedene Fragen (Manuel, 2026-11-29)

1. **Kein `serde_json`.** Eigener kleiner JSON-Leser (Objekte, Arrays, Zahlen, Strings mit Escapes, `true`/`false`/`null`), wie beim WAV-Leser. `knorke-assets` bleibt bei `knorke-types` und `png`.
2. **Laden (Schritte 1–2) jetzt**, Szene und Renderer (Schritt 3) erst mit 3D-1.
