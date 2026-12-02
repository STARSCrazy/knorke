# ADR 0036: C-Schnittstelle für das 2D-Licht (Ersatz für `Chiaro.dll` in Syndicate)

Status: angenommen 2026-12-01 (Auftrag an Claude) · Datum: 2026-12-01 · Bezug: ADR 0001, 0002, 0005, 0014, 0024, 0030, 0035, Plan 17.5, 17.17

## Kontext

Syndicate (C, Windows/MSVC, 64 bit) lädt Chiaro 0.5.3 zur Laufzeit (`CHI_LoadLibrary` aus `Chiaro_dynload.h`, darunter `SDL_LoadObject`). Es holt die Funktionstabelle `CHI_Api` über `CHI_GetApi(CHI_VERSION)` und sucht zusätzlich das Symbol `CHI_SetSaturation`. Chiaros Licht ist in Knorke neu gebaut (`knorke-light2d`, `knorke-post`, zusammen `knorke-integration::light2d`). Syndicate nutzt 33 der 161 Tabelleneinträge: Kontext, Render, Einstellungen, Statistik, Punkt-, Linien-, Rechteck-, Sonnen- und Mondlicht, Bildlichter, Formen und Kachelraster, Profile, Animationen, Streaming-Texturen und `FromRenderer`. Wie bei ADR 0035 ist das ein konkreter Verbraucher für eine kleine Teilmenge.

## Entscheidung

1. **Neues Randpaket `knorke-light2d-c`** unter `bindings/knorke-light2d-c/`. Bibliotheksname `knorke_light2d` → `knorke_light2d.dll`, `crate-type = ["cdylib", "rlib"]` (keine `staticlib`: Syndicate lädt zur Laufzeit, und ein statisches Archiv trüge die eingebetteten Shader in jedes Programm).
2. **Gleiche Form wie Chiaro 0.5.3.** Die Header sind unveränderte Kopien von `Chiaro.h`, `Chiaro_bytes.h` und `Chiaro_dynload.h` (zlib-Hinweis und Herkunft vorangestellt), unter `include/Chiaro/` mit den Originalnamen. Syndicate tauscht also nur den Include-Pfad. Einzige Änderung: `CHI_LIBRARY_NAME` ist `knorke_light2d.dll` (`.so`/`.dylib`), damit `CHI_LoadLibrary(NULL, …)` die neue DLL lädt.
   - `CHI_GetApi` meldet 0.5.3 und nimmt Header 0.5.1 bis 0.5.3 an (wie Chiaros `kOldestCompatibleMicro`).
   - Exportiert sind `CHI_GetApi`, `CHI_GetVersion` und `CHI_SetSaturation`.
3. **Nur die Teilmenge, die Tabelle vollständig.** Die Tabelle hat alle 161 Einträge in Chiaros Reihenfolge. 45 sind umgesetzt: die 33 von Syndicate, dazu Einträge, die nur Werte umrechnen oder ohnehin mitfallen (`RGB`, `Kelvin`, `SpotLight`, `InitLightDesc`, `Ortho/IsoProjection`, `DecodeNormal`, `FromGPU`, `GetDefaultSettings`, `DestroyObstacle`, `DestroyLight`, `SetSaturation`).
   - Die übrigen 116 sind Stubs: Sie setzen den SDL-Fehler und geben 0, `false`, NULL, die ID 0 oder eine genullte Struktur zurück.
   - Rückgabe-ABI: Stubs für Strukturen haben deren Größe und Art (`CHI_Texture`, `CHI_Material`, `SDL_FColor`, `CHI_MediumDesc`, `CHI_CrtSettings`). Auf x64 ist ein Stub ohne Parameter für jede Signatur zulässig, weil der Aufrufer die Argumente aufräumt.
4. **SDL dynamisch.** Die DLL importiert die `SDL3.dll` des Hosts (3.4.20 wie Syndicate) und bringt keine eigene SDL mit. Gebaut wird mit `--features sdl-build-shared`: SDL wird nur für die Importbibliothek aus dem Quelltext gebaut. Prüfung: `dumpbin /dependents`. Tests linken SDL statisch (`sdl-build-static`) wie in `knorke-gpu`.
5. **Shader eingebettet.** `build.rs` schreibt die Pakete von `knorke-gpu`, `knorke-light2d` und `knorke-post` für SPIR-V und DXIL aus den eingecheckten Blobs (`shaders/compiled`, `shaders/chiaro/compiled`) nach `OUT_DIR`. Die DLL bindet sie per `include_bytes!` ein. MSL fehlt (Syndicate läuft auf Windows); auf Metal schlägt `CHI_CreateContext` mit `knorke.light2d_c.shaders.no_pack` fehl.
6. **Grenze:**
   - Keine Panik über die Grenze (`catch_unwind` → Fehlerwert).
   - Alle Zeiger werden auf NULL geprüft.
   - Fehlertexte über `SDL_SetError` mit stabilem Code `knorke.light2d_c.*` oder dem Code des Kerns.
   - Ein Kontext gehört einem Thread, ohne eigene Sperre (wie Chiaro).
   - `unsafe` nur in diesem Paket: eigene Lint-Tabelle mit `deny`, lokales `allow` und `// SAFETY:` mit Verweis auf den Vertrag in der Crate-Doku.
7. **IDs**: `(Generation & 0xFFF) << 20 | (Slot + 1)`, 0 = keine. Veraltete IDs werden abgewiesen.
8. **Abhängigkeitsregeln** (`xtask deps`): Kein Workspace-Paket hängt von `knorke-light2d-c` ab. `knorke-light2d-c` hängt nur an `knorke-integration` (ohne `ai`/`pixel`), `knorke-gpu`, `knorke-light2d`, `knorke-post`, `knorke-math`, `knorke-types` und `sdl3-sys`. `xtask standalone` baut das Paket zusätzlich mit `sdl`.

## Abweichungen von Chiaro (bewusst)

- **`CHI_Frame.layers` und `skip_layers`** müssen NULL bzw. 0 sein. Masken (`CHI_LightDesc.mask`) müssen 0 sein. Ebenen, Sprites, Medien, Muster, Ambient-Zonen, CRT, Schockwellen und IES/EULUMDAT sind Stubs.
- **`CHI_FrameStats`**:
  - `lights_drawn`, `shadow_lights`, `draw_calls`, `target_allocations` (seit Kontextanlage), `live_gpu_objects`, `flat/unreachable/facing_away_lights`, `material_mode` und `warnings` sind belegt.
  - `cpu_record_ms`, `passes`, `occluder_uploads`, `shadow_field_texels`, `bloom_levels` und die übrigen Felder sind 0.
  - `CHI_WARN_*`: Knorke-Warnungen ohne Chiaro-Gegenstück ergeben kein Bit.
- **Bilder** stammen von Knorkes Licht, nicht von Chiaros. Bitgleichheit zu Chiaro ist nicht das Ziel; verglichen wird gegen `knorke-integration` (bitgleich).

## Konsequenzen

- Syndicate tauscht den Include-Pfad (`bindings/knorke-light2d-c/include`) und legt `knorke_light2d.dll` neben die eigene `SDL3.dll`. Am C-Code ändert sich nichts.
- Syndicate läuft unter Windows auf D3D12. Die DLL bringt beide Formate mit, und die Bilder müssen auf beiden Backends gleich sein: Speicherpuffer liest jeder eigene Shader über `knorke-gpu/shaders/shared/storage.hlsli`, weil SDL3 3.4 sie auf D3D12 als RAW-View bindet (Plan 17.17). Der Vergleich Vulkan gegen D3D12 (`knorke_gpu::test_support::on_each_backend`) gehört zu den Tests.
- Ruft Syndicate später einen Stub, bekommt es einen Fehlerwert und den Text „not implemented by knorke_light2d“. Erst dann wird nachgezogen.
- Die DLL ist 7,6 MB groß, fast alles eingebettete Shader (zwei Formate). Sie importiert `SDL3.dll`, `KERNEL32`, `ntdll`, `VCRUNTIME140` und `api-ms-win-crt-*`.
- Herkunft: Header aus Chiaro `e8a149a` (`include/Chiaro/`). Die Logik von `FromRenderer`, dem Leeren von Offscreen-Renderern und den Vorgaben der Desc-Initialisierer stammt aus `src/capi/CApi.cpp`, `src/render/Context.cpp`, `RendererTexture.cpp` und `shadows/ObstacleDesc.cpp` (zlib).
