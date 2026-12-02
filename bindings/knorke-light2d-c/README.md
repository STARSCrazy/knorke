# knorke-light2d-c

C-Schnittstelle des 2D-GPU-Lichts (`knorke-integration::light2d`) in der Form von Chiaro 0.5.3: gleiche Header, gleiche Funktionstabelle `CHI_Api`, aber `knorke_light2d.dll` statt `Chiaro.dll`. Verbraucher ist Syndicate (ADR 0036).

## Bauen

```sh
cargo build -p knorke-light2d-c --release --features sdl-build-shared   # braucht CMake
```

Ergebnis: `target/release/knorke_light2d.dll`. SDL3 3.4.20 wird dabei nur für die Importbibliothek gebaut. Die DLL lädt zur Laufzeit die `SDL3.dll` des Hosts.

Prüfen, dass keine SDL mitkommt (dumpbin liegt in den VS-Build-Tools, nicht im `PATH`):

```sh
dumpbin /dependents target/release/knorke_light2d.dll   # SDL3.dll + Systembibliotheken
dumpbin /exports    target/release/knorke_light2d.dll   # CHI_GetApi, CHI_GetVersion, CHI_SetSaturation
```

Tests (Vulkan, SDL statisch, CMake): `KNORKE_REQUIRE_GPU=1 cargo test -p knorke-light2d-c --features sdl-build-static`. Ohne Feature ist die Bibliothek leer, damit `cargo build --workspace` ohne SDL auskommt.

## Einbinden

- Include-Pfad `bindings/knorke-light2d-c/include`, dann wie bisher `#include <Chiaro/Chiaro.h>` und `Chiaro/Chiaro_dynload.h`.
- `CHI_LoadLibrary(NULL, …)` lädt `knorke_light2d.dll`. Die DLL liegt neben der `SDL3.dll` des Spiels.
- Ein Kontext gehört einem Thread; die Bibliothek sperrt nicht.

## Umfang

Umgesetzt (45 von 161 Tabelleneinträgen):

- **Version, Farben:** `GetVersion`, `RGB`, `Kelvin`.
- **Texturen:** `FromRenderer`, `FromGPU`, `CreateStreamingTexture`, `UploadStreamingTexture`, `FromStream`, `DestroyStreamingTexture`.
- **Kontext:** `CreateContext`, `DestroyContext`, `Render`, `GetFrameStats`.
- **Einstellungen:** `GetDefaultSettings`, `GetSettings`, `SetSettings`, `SetSaturation`.
- **Lichter:** `InitLightDesc`, `PointLight`, `SpotLight`, `LineLight`, `RectLight`, `SunLight`, `MoonLight`, `CreateLight`, `SetLight`, `DestroyLight`, `SetFrameLights`.
- **Hindernisse:** `InitShapeDesc`, `BoxShape`, `CircleShape`, `CreateShape`, `SetShape`, `InitTileGridDesc`, `CreateTileGrid`, `SetTileGrid`, `DestroyObstacle`.
- **Profile, Animationen:** `InitProfileShape`, `CreateProfile`, `InitAnimationDesc`, `CreateAnimation`.
- **Sonstiges:** `OrthoProjection`, `IsoProjection`, `EncodeNormal`, `DecodeNormal`.

Alles andere ist ein Stub: Er setzt den SDL-Fehler („not implemented by knorke_light2d“) und gibt 0, `false`, NULL, die ID 0 oder eine genullte Struktur zurück.

Abweichungen von Chiaro:

- `CHI_Frame.layers` muss NULL und `skip_layers` 0 sein. Masken müssen 0 sein.
- `CHI_FrameStats` füllt nur einen Teil der Felder; der Rest ist 0.
- Das Bild kommt von Knorkes Licht. Es ist bitgleich zu `knorke-integration`, aber nicht zu Chiaro.

Einzelheiten stehen in `docs/adr/0036-c-schnittstelle-licht-syndicate.md`.

## Herkunft und Lizenz

- Die Header sind Kopien aus Chiaro `e8a149a` (`include/Chiaro/`, zlib, Hinweis in jeder Datei).
- Angepasst ist nur `CHI_LIBRARY_NAME`.
- Der Code steht unter `MIT OR Apache-2.0`. Teile nach Chiaro tragen ihre Herkunft im Kommentar.
