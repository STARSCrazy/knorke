# Übergabe: fehlende Grafikfunktionen nach Unreal

Stand 2026-12-28, 15:50. Auftrag Manuel: „baue noch die fehlenden Features ein“, gemessen am [Sun Temple](vergleich.md). Diese Datei löschen, wenn alles in `main` ist.

`main` (6b1da37) enthält die erste Unreal-Liste ([Plan 17.20](../../plan.md)). Alles Weitere liegt auf fünf Zweigen, jeder mit eigener Arbeitskopie unter `.worktrees/<zweig>`. **Keiner davon ist in `main`.**

| Zweig | Inhalt | Stand |
|---|---|---|
| `unreal-temple` | Glanz- und Leuchtbilder, Lampen mit echtem Abfall, Licht über Weiß, Beispiel `sun_temple`, Plan | fertig. Alle 92 `gpu_scene3d_*`-Tests und die Tests der betroffenen Bibliotheken grün. Vollprüfung nach CLAUDE.md fehlt |
| `unreal-time` | `Options3d::temporal`: Glättung über die Zeit und Hochskalieren (`temporal.md`) | fertig. Eigene Tests grün, 19 ältere Bildtests auf etwas älterem Stand grün, `gpu_scene3d_world` nie fertig gelaufen |
| `unreal-textures` | `Texture::as_photo`, `Options3d::photos`: scharf im flachen Blick, Kompression, Nachladen (`textures.md`) | fertig gebaut, 10 der älteren Bildtests grün. Es fehlen parity, path, probe, sea, shade, skin, stain, surface, tools, world und der letzte volle Lauf von `gpu_scene3d_textures` |
| `unreal-shadows` | `Options3d::penumbra` und `shadow_levels` (`shadows.md`) | beide fertig, 7 von 7 Tests grün. `keep_lamp_shadows` (72f156ff) ist nur geschrieben, nie getestet; `shadows.md` beschreibt es schon als fertig. Andere Bildtests, Messung und Tempelbilder fehlen |
| `unreal-rays` | `Options3d::traced_light`: Licht und Spiegelbilder aus Strahlen (`rays.md`) | **nicht fertig**, siehe unten |

`unreal-time` und `unreal-textures` zweigen vor `unreal-temple` ab (b93cf2e), `unreal-shadows` und `unreal-rays` enthalten es bis 38f6bd3.

## Strahlen: was noch falsch ist

- Fehler gegen den Path Tracer: geschlossener Raum 2,6 %, Hof 1,1 %, **Gang mit Knick 29 % (Ziel 15 %)**. Der Test erlaubt dort 32 %, ein grüner Test heißt also nicht, dass das Ziel erreicht ist.
- `a_mirror_shows_what_is_behind_the_eye` war zuletzt rot (17,4 % bei erlaubten 15 %). Die geänderte Fassung ist nie gelaufen.
- Im Tempel ist das Tageslicht im geschlossenen Gang weg. Die Halle ist sichtbar, aber noch zu dunkel. Die Statue in Bild 1 ist hell silbern statt dunkel, Ursache unbekannt.
- Teuer: grob 31 bis 109 ms je Bild statt 24 bis 40 ms (1200×643, RX 6700 XT, andere Programme liefen mit). Vermutet, nicht gemessen: die Spiegelstrahlen je Pixel.

## Nächste Schritte

1. `unreal-temple` voll prüfen (CLAUDE.md „Fertig heißt“), nach `main` übernehmen, hochladen.
2. `unreal-time`, dann `unreal-textures`, dann `unreal-shadows`, je einzeln: `main` hineinholen, fehlende Tests aus der Tabelle laufen lassen, übernehmen. Bei `unreal-shadows` zuerst `keep_lamp_shadows` testen oder 72f156ff zurücknehmen.
3. `unreal-rays` fertig bauen: Spiegeltest, Statue, Gang, Kosten. Danach übernehmen. Weiche Lampenschatten aus Strahlen sind nicht begonnen.
4. Im Beispiel `sun_temple` alles einschalten: `photos` (mit `as_photo` statt `smoothed`), `penumbra: Some(0.53)`, `shadow_levels`. `temporal` passt dort nicht, weil das Beispiel schon viele Bilder mittelt.
5. Die vier Vergleichsbilder neu zeichnen und Manuel zeigen. `vergleich.md`, Plan 16 und 17.20 („in Arbeit“) nachziehen, eine ADR für Strahlen und Texturen als Felder prüfen.
6. Eigene Arbeitskopien entfernen (`git worktree remove`).

## Beim Zusammenführen

- Konflikte sind sicher in `renderer.rs` (Programmtabelle, `COUNT`), `pool.rs`, `scene3d_light.hlsli`, `scene3d_surface.frag.hlsl`, `kpak_files.rs` und den übersetzten Shadern. Übersetzte Shader nicht von Hand mischen, sondern danach einmal `cargo xtask shaders --compile crates/knorke-render3d/shaders` (10 bis 40 Minuten).
- Auf `unreal-textures`, `unreal-shadows` und `unreal-rays` sind einige Shader einzeln übersetzt worden. `sources.sum` beweist dort nichts, erst der volle Lauf.
- `unreal-time` ändert `DitherAt`, das der weiche Schattenrand benutzt.
- Bei Strahlen liest nur `HitTexel` (`scene3d_rays.hlsli`) die Farbe eines Treffers. Dort müssen die Texturfelder aus `unreal-textures` dazu, sonst sind Fotos im Strahlenlicht höchstens 256 Texel fein.
- Neue Karten im Flächen-Shader brauchen auch den Weg `PhotoAt`. Das betrifft `set_surface_map` aus `unreal-temple`.

## Fallen

- Nie `target/shaders` neu packen, während Tests laufen: Sie lesen es zur Laufzeit.
- Höchstens zwei Bau- oder Testläufe zugleich. Mit fünf dauerte ein einzelner Bildtest bis zu 15 Minuten.
- `no_alloc_render3d` braucht `--features sdl-build-static`.
- SDL 3.4 schreibt auf D3D12 bei jedem Programmwechsel alle Sampler neu und kann über seinen Vorrat hinauslaufen. Deshalb sortiert `photos::by_program`.
- `kHurried` (Shader) und `HURRIED` (`traced.rs`) müssen gleich sein.

Die Arbeitsaufträge, Messprogramme und Hilfsskripte liegen lokal in `target/sun-temple/auftraege` (nicht versioniert, `cargo clean` löscht sie).
