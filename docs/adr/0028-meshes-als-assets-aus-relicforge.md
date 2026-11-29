# ADR 0028: Meshes als Assets – GLB-Teilmenge aus RelicForge

Status: vorgeschlagen · Datum: 2026-11-29 · Bezug: ADR 0001, 0006, 0021, 0023, Plan 17.4 (Animation), Plan 17.14 (3D, Schritt 3D-1), Plan 17.16

## Kontext

Schritt 3D-1 (Plan 17.14) macht Meshes in der Szene gleichberechtigt. Woher die Meshes kommen, ist offen. `knorke-assets` (ADR 0023) lädt bisher nur PNG und WAV.

RelicForge (`D:\Entwicklung\RelicForge`, eigenes Repo) ist ein Werkzeug, das 3D-Assets baut: aus Pixelvorlagen über eine lokale KI-Pipeline (Konzeptbild → TRELLIS.2/trellis.cpp → GLB), mit Bauteilen, Flächenfarben oder Textur und abgetrennten Teilen wie `Wasser`. RelicForge rendert seine Vorschau seit 2026-11-29 mit `knorke-render` (statt pixelraum) und hängt von außen an Knorke. Knorke kennt RelicForge nicht und soll es auch nicht kennen (ADR 0001).

Damit beide zusammenarbeiten, braucht es ein festes Austauschformat und einen Leser in Knorke. Animationsangaben (z. B. fließendes Wasser) sollen am Asset hängen, abgespielt werden sie erst mit Plan 17.4.

## Entscheidung (Vorschlag)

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
- Rigging/Skinning bleibt außen vor, bis Animation (17.4) es braucht – dann neue Version `knorke-mesh/2`.

## Umsetzungsplan

1. Formatbeschreibung + Testdateien (kleines GLB mit 2 Teilen, Farbe und Textur, eine `extras`-Animation, ein verbotenes Merkmal). Fertig, wenn: die Dateien im Testordner liegen und die Regeln oben als Tabelle in der Crate-Doku stehen.
2. `Folder::mesh` mit Tests (Teile, Farben, UV+Textur, Transform, `decode`-Gründe).
3. Verbindung zu 3D-1: Szenen-Komponente nennt Mesh-ID; Renderer zeichnet Teile.
4. Abschluss: Prüfliste aus `CLAUDE.md`, Plan 16/17, ADR auf „angenommen“.

## Offene Fragen an Manuel

1. JSON im GLB: `serde_json` als Abhängigkeit von `knorke-assets` zulassen oder kleinen eigenen Leser schreiben?
2. Erst nach 3D-1 umsetzen oder Schritt 1–2 (nur Laden) schon vorher?
