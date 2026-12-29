# Knorke Engine – Architektur-, Migrations- und Implementierungsplan

**Strategie vom 13. Dezember 2026** · [Arbeitsauftrag für den nächsten Agenten](#1719-arbeitsreihenfolge) · [ADR 0040](adr/0040-spiele-zuerst.md)
**Version:** 0.9 – Fenster, Eingabe, Assets, Schrift, Kollision, Physik und C-Schnittstelle stehen; Stand-Berichte in `docs/stand.md`, abgeschlossene Abschnitte in `docs/archiv/`  
**Priorität** haben echte Spiele als Verbraucher, zuerst Syndicate. Knorke soll Agenten das Ändern, Prüfen und Fehlersuchen erleichtern. Danach Wiederverwendung und Browser-Eignung vergleichen. Der technische Bestand steht in Abschnitt 16.
**Projektname:** **Knorke Engine** ist der gewählte Produktname, **Knorke** das Präfix der Bibliotheksfamilie (`knorke-*`). Vor einer öffentlichen Veröffentlichung sind Marke, Domains und exakte Paketnamen zu überprüfen; diese Prüfung ist noch kein Nachweis der Verfügbarkeit.

> **Leitentscheidung:** Wir bauen eine **Rust-first, agent-native, kompositionelle Game Engine**. Bereits vorhandener Code aus **Sagax** (KI/Navigation) und **Chiaro** (Beleuchtung) ist wertvolle Ausgangsbasis, aber **kein architektonischer Zwang**. APIs, Crate-Grenzen, Datenmodelle, Namen, Repositories und sogar die Implementierungssprache von Chiaro dürfen geändert werden. Maßstab sind die langfristig beste Integration, eigenständige Nutzbarkeit, Performance, Qualität und agentische Steuerbarkeit – nicht die Erhaltung alter Strukturen.

## 1. Produktvision und unverhandelbare Anforderungen

Knorke ist ein **System aus separaten Spielentwicklungs-Bausteinen** mit einer gemeinsamen, optional zusammensetzbaren Laufzeit und einer **agentischen Development Plane**. KI-Agenten erstellen und ändern Spiele über versionierte, maschinenlesbare Operationen; sie können ausführen, untersuchen, testen, visuell prüfen, Fehler lokalisieren und Änderungen übernehmen oder verwerfen.

**Nicht das Ziel:** Ein klassischer grafischer Editor als Hauptentwicklungswerkzeug oder eine „LLM schreibt endlos C++/Rust und hofft, dass es funktioniert“-Engine.

**Verbindliche Prinzipien:**

1. **Standalone by design:** `render`, `lighting`, `ai`, `navigation` usw. sind unabhängig von `world`, `runtime`, `agent`, CLI und MCP nutzbar. Eine separat verwendete Bibliothek muss kein komplettes Knorke-Projekt initialisieren.
2. **Nahtlose Komposition:** Wenn Module zusammenarbeiten, verwenden sie gemeinsame, explizite Verträge, eine koordinierte Laufzeit und nach Möglichkeit gemeinsame Speicher-/GPU-Ressourcen. Keine dauernden Formatkonvertierungen oder State-Dumps.
3. **Integration vor Bestandsschutz:** Breaking Changes und Neuimplementierungen sind erlaubt. Die **vorherigen Fähigkeiten** und Qualitätsstandards sollen, wo fachlich sinnvoll, nachweisbar erhalten oder übertroffen werden – **nicht notwendigerweise alte APIs, Binary-Kompatibilität oder Repo-Strukturen**.
4. **Rust first, nicht Rust um jeden Preis:** Neue Kernsysteme werden in Rust gebaut. Chiaro ist Kandidat für einen vollständigen Rust-Neubau. Alte C++-Implementierungen können temporär als Referenz und Vergleichssystem dienen; native C/C++-Interop bleibt möglich.
5. **Agentisch statt GUI-zentriert:** Eine einzige typisierte Service-/Command-Schicht; CLI, MCP und SDK sind dünne Zugänge. Strukturierte Metadaten, Schema-Discovery und überprüfbare Operationen gehören zum Design.
6. **Observability und Verifikation von Anfang an:** Jeder wichtige Zustand, jeder Integration Flow und jede Fehlersituation muss gezielt inspizierbar sein. Tests, Traces, Replays und Bild-Captures sind keine nachträglichen Extras.
7. **Performance ohne Magie:** Keine verpflichtende Serialisierung, IPC, dynamische Reflexion, Event-Bus-Durchläufe oder FFI-Aufrufe pro Sprite/NPC im Hot Path.
8. **Explizite Grenzen:** Ownership, Lebensdauer, Koordinaten, Einheiten, Farbräume, Tick/Frame-Reihenfolge, Nebenwirkungen und Threading werden vertraglich festgelegt.
9. **Freiheit für Spiele:** Knorke darf nicht ein ECS, eine KI, einen Renderer, eine Physik-Engine oder eine einzelne Spielarchitektur als einzig richtigen Weg erzwingen.

## 2. Ausgangslage – gesichtet, noch zu verifizieren

### 2.1 Sagax – bestehende Rust-KI-Bibliothek

Repository: https://github.com/STARSCrazy/sagax

Bei der Bestandsaufnahme sichtbarer Stand: Cargo-Workspace Version `0.16.0`; unter anderem `sagax-core`, `sagax-nav`, `sagax-decide`, `sagax-perception`, `sagax-debug`, `sagax-ffi`, `sagax-wasm`, `sagax-abi` sowie Umbrella-Crate. Enthält A*/Dijkstra, Hex-/Grid-Navigation, D* Lite, Flow Fields, Utility AI, Missionen, Wahrnehmung, Gruppentaktiken, Tracing, deterministische Ansätze und C-/JS/WASM-Anbindung.

**Stand 2026-11-23:** umgebaut in `knorke-grid`, `knorke-navigation`, `knorke-perception`, `knorke-ai`, `knorke-integration` (ADR 0012, Abschnitt 16); Bindings (`sagax-abi/ffi/wasm`) nicht übernommen (17.5).

**Neuer Auftrag:** Nicht bloß eine `knorke-sagax`-Fassade darum schreiben. Prüfen und, wenn sinnvoll, **interne Crate-Grenzen, Begriffe, Zustands-/Query-Verträge, Ownership, allgemeine Datentypen, Navigations-/Entscheidungs-APIs und Paketstruktur grundlegend verändern**. Bisherige Algorithmen dürfen wiederverwendet werden; öffentliche Kompatibilität ist kein Selbstzweck.

### 2.2 Chiaro – bestehende C++-Beleuchtungsbibliothek

Repository: https://github.com/STARSCrazy/chiaro

Bei der Bestandsaufnahme sichtbarer Stand: C++20 + SDL3 GPU, C-ABI, 2D-/2.5D-Licht und Schatten, Normal-/Materialpuffer, Bloom, geometrische Hindernisse, Batch-Operationen, Shader-Builds, verschiedene Renderpfade, Demos und Tests. `CMakeLists.txt` meldet Version `0.5.1`; die README referenziert noch die API 0.4. Dokumentation beschreibt detaillierte Ownership-, Format- und Frame-Verträge.

**Neuer Auftrag:** **Rust-Neuentwicklung ausdrücklich als bevorzugt zu untersuchende Option**; nicht automatisch die C++-Bibliothek für immer einbinden. Besonders prüfen, welche GPU-/Shader-Komponenten für den gemeinsamen Renderer geeignet sind und welche rein zum Lichtsystem gehören. Gute Algorithmen, Testfälle, Shader und Szenenreferenzen übernehmen; die öffentliche Chiaro-API muss nicht erhalten bleiben.

### 2.3 Bereits begonnene Grafikbibliothek

**Identifiziert: pixelraum** (`D:\Entwicklung\pixelraum` @ `81927d8`, Rust, reiner CPU-Software-Renderer im Pixel-Look, keine GPU-API, C-Schnittstelle für Wizardry 7). Audit nach §7.1: `docs/inventory/pixelraum.md`. Migriert nach `knorke-render` + `knorke-lighting` + `knorke-integration::pixel` (ADR 0013); die C-Schnittstelle bleibt vorerst im Original (§17.1).

### 2.4 Aussagekraft der Bestandsaufnahme

Die bisherige Prüfung betrifft ausgewählte Repository-Dateien und Dokumentation, **keine vollständigen lokalen Builds, Codeaudits, GPU-Tests oder Benchmarks**. Erst Phase 0 erhebt belastbare Baselines.

## 3. Ein einheitliches Namens- und Paketkonzept

**Namensentscheidung:** Die Produktfamilie heißt **Knorke Engine** (Kurzname **Knorke**). Die öffentlichen Rust-Pakete, Namensräume und Schemas verwenden das Präfix **`knorke-`** bzw. **`knorke.`**. **Sagax** und **Chiaro** bleiben als Herkunft und technische Referenzen nachvollziehbar, können aber im Rahmen der Migration umbenannt und grundlegend verändert werden. Verfügbarkeit von Marken, Domains und exakten Crate-Namen ist vor dem öffentlichen Release noch zu prüfen.

### 3.1 Vorgeschlagene öffentliche Namen

| Fachfunktion | Öffentliches Zielpaket | Bisheriger Ursprung | Rolle |
|---|---|---|---|
| Gemeinsame Basisverträge | `knorke-types` | neu | Kleine Datentypen/IDs, keine Runtime |
| Mathematische Hilfen | `knorke-math` | neu / vorhandene Typen prüfen | Vektoren/Transformationen; sparsam einsetzen |
| 2D-/3D-Render-API | `knorke-render` | Grafikbibliothek | Unabhängiger Renderer |
| GPU-Abstraktion | `knorke-gpu` | Grafikbibliothek + Chiaro prüfen | Device, Resources, Command/Pass-Integration |
| 2D-/2.5D-Licht | `knorke-lighting` | Chiaro | Licht, Schatten, Materiallicht, Postprocessing-Anteile |
| Navigation | `knorke-navigation` | Sagax | Grid/Hex/Pathfinding/Flow Fields |
| Entscheidungen/Planung | `knorke-ai` | Sagax | Utility AI, Missions, Squad/Crew und Erweiterungen |
| Wahrnehmung | `knorke-perception` | Sagax | Sicht, Hören, Wahrnehmungs-/Knowledge-Modelle |
| Szenen/Authoring | `knorke-scene` | neu | Persistente Weltbeschreibung/Assets/Prefabs |
| Ausführung | `knorke-runtime` | neu | Simulation, Scheduler, Lifecycle |
| Modulverbindungen | `knorke-integration` | neu | Optionale Profile und konkrete Adapter |
| Agentenschnittstellen | `knorke-agent`, `knorke-cli`, `knorke-mcp` | neu | Development Plane, nicht im Release-Spiel nötig |
| Diagnostik/Tests | `knorke-observe`, `knorke-verify` | Sagax/Chiaro + neu | Gemeinsames Auswertungsmodell |
| Sprachintegration | `knorke-ffi` / `knorke-wasm` | Sagax/Chiaro + neu | Nur dort, wo tatsächlich benötigt |

Dies sind **angestrebte Paketgrenzen, keine Pflicht, sofort alle Crates anzulegen**. `knorke-gpu` wird nur dann ein eigenes Paket, wenn der Grafik-/Licht-Spike tatsächlich eine stabile gemeinsame Abstraktion ergibt. `knorke-types` darf **nicht** zum riesigen Core werden.

### 3.2 Benennungsregeln

- Rust-Pakete: `knorke-*`; Rust-Imports: `knorke_render`, `knorke_ai` usw.; Rust-Typnamen nach Rust-Konventionen.
- Komponenten-IDs: stabile Namespaces, z. B. `knorke.render.sprite/1`, `knorke.lighting.point/1`, `knorke.ai.utility/1`.
- Agenten-Operationen: sprechende stabile Namen, z. B. `scene.entity.create`, `lighting.light.set`, `simulation.step`.
- Intern durchgängig dieselben Begriffe: `EntityId`, `ResourceId`, `Transform`, `WorldSpace`, `FrameContext`, `TickContext`, `Diagnostic`, `Capability`.
- **Keine vorschnelle Vereinheitlichung per globalem Datentyp:** z. B. 2D-Pixel, 2.5D-Höhen, 3D-Meter und Hex-Koordinaten sind fachlich verschieden. Explizite Konvertierungen statt falscher Gleichsetzung.
- Öffentliche API und Agentenschemas werden unabhängig versioniert; historische Bezeichner werden bei Bedarf über **zeitlich begrenzte** Migrationswerkzeuge unterstützt.

### 3.3 Repository-Entscheidung

**Bevorzugt: ein Rust-Cargo-Monorepo mit mehreren tatsächlich eigenständig nutzbaren Crates.** Der Vorteil ist ein gemeinsamer Abhängigkeitsgraph, konsistente Versionierung, atomare Integrationsänderungen und CI über alle Module. **Repo-Grenzen sind keine Modulgrenzen:** Ein Crate muss auch aus dem Workspace heraus separat nutzbar und gegebenenfalls veröffentlichbar sein.

- Die bestehenden Repositories `sagax` und `chiaro` bleiben während der Migration als Referenzen erhalten; sie **müssen nicht** dauerhaft die offiziellen aktiven Produkt-Repositories bleiben.
- Git-Historie, Copyright- und Lizenzhinweise erhalten; Migration dokumentieren; alte Namen/Repos nach Abschluss mit deutlichen Weiterleitungen archivieren oder im Migrationsmodus belassen.
- Falls andere Nutzer dauerhaft eigenständige Releases brauchen, kann später aus demselben Monorepo einzeln veröffentlicht werden; eigenständige Repos bleiben eine Alternative, wenn die konkrete CI-/Release-Praxis dafür spricht.
- **Kein blindes Big-Bang-Umbenennen:** Der Produktname steht fest. Öffentliche Module erhalten das neue `knorke-*`-Schema im Zuge der technisch geprüften Migration; interne Umbenennungen richten sich nach den tatsächlich festgelegten Modulgrenzen.

## 4. Architektur – Trennung und Integration gleichzeitig

```text
                       ENTWICKLUNGSSEITE (optional)
  Agenten / Codex / Claude / CLI / MCP / SDK
                     | typisierte Commands
  knorke-agent + knorke-scene + knorke-observe + knorke-verify
                     |
           knorke-runtime + knorke-integration
                     | explizite Profile und Scheduler
        +------------+-------------+--------------+
        |            |             |              |
  knorke-render   knorke-lighting  knorke-ai    knorke-navigation
        |            |             |              |
        +--- knorke-gpu?            +-- knorke-perception
                      |                |
          SDL3-GPU-Backend         Daten-/Query-Verträge

  STANDALONE: Jeder fachliche Zweig ist auch ohne knorke-runtime,
              knorke-agent und MCP verwendbar.
```

**Abhängigkeitsregeln (automatisch in CI prüfen):**

1. `knorke-ai`, `knorke-navigation`, `knorke-perception` haben **keine** Grafik-, SDL3-, GPU-, Agenten- oder Runtime-Abhängigkeit.
2. `knorke-render` importiert **nicht** `knorke-lighting` und umgekehrt keine komplette Renderer-/World-Runtime. Beide dürfen eine **minimale** gemeinsame GPU-Schicht nutzen, sofern das die Integrationsmessung rechtfertigt.
3. `knorke-lighting` ist **auch ohne `knorke-render`** nutzbar: Der Host stellt erforderliche Texturen/Render-Targets und Device/Command-Kontext bereit.
4. `knorke-runtime` setzt Systeme zusammen, besitzt aber nicht die fachlichen Algorithmen von KI, Grafik oder Beleuchtung.
5. `knorke-agent`/CLI/MCP bleiben außerhalb der ausgelieferten Runtime-Abhängigkeiten.
6. Integrationsadapter dürfen auf mehrere Module zugreifen; **die fachlichen Module importieren ihre Adapter nicht zurück**.
7. Offene Schnittstellen werden nach realen Integrationsfällen definiert, nicht als abstraktes Framework ohne Verbraucher.

### 4.1 Gemeinsame Verträge

- **IDs:** stabile Authoring-IDs und generationgesicherte Runtime-Handles; keine Verwechslung von Persistenzidentität und Speicheradresse.
- **Raum und Maße:** Welt-/Bildschirm-/Tile-/Hex-/3D-Raum, Einheiten, Transformationen, Rotation, Höhe, Ursprung, Präzision.
- **Zeit:** Fixed Tick, Frame-Zeit, Delta, Seed; keine heimlich selbst laufenden Uhren in KI/Animation/Beleuchtung.
- **Ressourcen:** explizite Ownership, Leih-/Freigaberegeln, GPU-Device-Lebensdauer, Usage-/Format-Angaben, asynchrone Transfers.
- **Verhalten:** `Capabilities` mit Eingabe-/Ausgabeschemas, Voraussetzungen, Constraints, Nebenwirkungen, Fehlern und Tests.
- **Diagnose:** Module liefern maschinenlesbare Ereignisse/Statistiken mit stabilen Codes; Adapter übersetzen ins gemeinsame Format.
- **Threading:** deklarierte Thread-/GPU-Kontexte, Scheduler-Abhängigkeiten, Sichtbarkeit von Änderungen und Synchronisationspunkte.

### 4.2 Integration Profiles statt direkter Kopplung

Profile sind versionierte, testbare Definitionen, die Komponenten durch fachliche Verträge verbinden:

- `character.navigation.motion`: Navigationsabsicht → Bewegungssteuerung; Ist-Position → Pfad-/Replan-System.
- `character.motion.animation`: tatsächliche Bewegung → Animationsstatus.
- `world.obstacle.navigation`: relevante Änderungen an Hindernissen → inkrementelle Aktualisierung der Navigation.
- `scene.render.lighting`: Renderer-Buffers (Color/Normal/Height/Occlusion/Emissive) → Lighting-Passes → Output.
- `perception.world.light`: **Gameplay-relevante** Helligkeit/Wahrnehmung → KI, möglichst ohne GPU-Readback.

**Achtung:** Profile sind **keine Magie**. Sie nennen Quell-/Zieldatentypen, Koordinatentransforms, Reihenfolge, Fehlerbedingungen und Testfälle. Der Hot Path läuft nach Bindung über native Zugriffe, nicht pro Frame über ein JSON- oder Agentenprotokoll.

### 4.3 Render-Lifecycle: ein gemeinsames GPU-Gerät

- Eine Host-Anwendung/ein Knorke-Runtime-Backend besitzt `SDL_GPUDevice`, Swapchain und Frame-Scheduling.
- Renderer und Lighting dürfen eigene Ressourcen besitzen, aber arbeiten mit **demselben Device** und einem kompatiblen Pass-/Command-Modell.
- Wenn der Host einen Command Buffer liefert, darf kein Modul eigenmächtig die Swapchain präsentieren oder den Buffer submitten.
- Lichtsystem verarbeitet **vom Renderer unabhängige Eingaben** (`Color`, optional `Normal`, `Height`, `Material`, `Occlusion`, `Emissive`) – ein eigenständig erzeugtes Texture-Target ist zulässig.
- Erst die Integrationsschicht entscheidet über Pass-Reihenfolge und Ressourcennutzung. GPU-Transfer über die CPU wird nicht zum Standardpfad.
- Farbräume, Tonemapping, Alphamodus, Koordinaten und Auflösungen müssen einmal zentral und messbar geklärt werden.

## 5. Rust-Strategie und Chiaro-Neuimplementierung

**Richtung:** Rust ist die bevorzugte Implementierungssprache des neuen Systems. Für Chiaro werden **zwei tatsächlich funktionierende Varianten** verglichen, nicht nur subjektive Vorlieben:

| Weg | Idee | Vorteile | Nachteile |
|---|---|---|---|
| **A – vorhandenes Chiaro via C-ABI** | Bestehende C++-Engine an Rust binden | Schnelle Referenz, bestehende Features, geringer Erstaufwand | Zwei Build-Ökosysteme; GPU-/Ressourcenlogik möglicherweise doppelt; strukturelle Grenzen bleiben |
| **B – neues `knorke-lighting` in Rust** | Engine-native GPU-/Pass-Verträge; Algorithmen/Shader/Tests übernehmen | Einheitliches Rust-Ownership, gemeinsamer Render-/GPU-Layer, einfachere Agenten-/Diagnoseanbindung | Höherer Initialaufwand; Grafikregressionen, Portierungs- und Performance-Risiken |

**Vorläufige Präferenz: B (Rust), sofern der technische Spike das bestätigt.** Der Nutzer akzeptiert kompletten Umbau; Bestandsschutz ist **kein** Kriterium. Möglichkeit A wird **als Baseline und Übergang**, nicht als Default für die endgültige Architektur betrachtet.

### 5.1 Entscheidungsgate für den Rewrite

Vor dem vollständigen Port drei kleine, messbare Spikes:

1. **GPU-Interop-Prototyp (A):** Bestehende Chiaro-API aus Rust ansprechen; denselben GPU-Kontext wie die Grafikbibliothek verwenden; Render-Target ohne CPU-Readback verarbeiten.
2. **Rust-GPU-/Light-Spike (B):** `SDL_GPUDevice`-Wrapper, Shader-Pipeline, ein Punktlicht, mindestens ein Schattenfall und Offscreen-Capture nativ in Rust implementieren.
3. **Vergleich:** GPU-Passzeiten, Draw/Dispatch-Aufwand, Ressourcenübergaben, Fehlerdiagnose, Code-/Build-Komplexität, visuelle Differenzen und Erweiterbarkeit gegen dieselbe Referenzszene vergleichen.

**Entscheidung:** Wenn Rust-Integration architektonisch sauber gelingt und Performance/visuelle Korrektheit das Budget einhalten, wird **Rust die Zielimplementierung**. Wenn Blocker auftauchen, zuerst die Ursache beheben oder C++ als austauschbares Backend behalten. **Kein blindes Komplett-Portieren vor diesem Nachweis.**

### 5.2 Reihenfolge eines Rust-Neubaus

1. Kleiner sicherer Rust-Wrapper für SDL3-GPU-Handles und Command-Lifetimes; `unsafe` auf kontrollierte Grenzen beschränken.
2. Ressourcen- und Render-Pass-Verträge: Device, Texture, RenderTarget, Shader, Pipeline, CommandContext, Synchronisation.
3. Basisausgabe: Szene übernehmen → linearer Compositing-Pass → Zieltextur; Offscreen-Bilder.
4. Punkt-/Spot-/gerichtete Lichter, Schatten-Geometrie und Culling.
5. Normals/Height/Materialien, 2.5D/isometrische Projektion.
6. Weitere Lichtquellen, Schattenmasken/-Caches, Bloom, Glow, Tonemapping, Spezialeffekte.
7. Qualitätspresets, GPU-Profiler, Diagnose, Batching, integrierte Tests und visuelle Referenzen.
8. Erst wenn ausreichend gleichwertig: C++-Chiaro ablösen/archivieren und neue Knorke-Namen aktivieren.

Die HLSL-/shadercross-Pipeline und bestehende Shader können **zunächst** weiterverwendet werden, sofern das Rust-GPU-Backend kompatibel ist. Die Sprache des CPU-Codes zwingt nicht zu einer neuen Shadersprache.

### 5.3 Feature-Parität ohne API-Bestandsschutz

- Eine **Feature-Matrix** kennzeichnet `übernommen`, `vereinfacht`, `neu entworfen`, `bewusst gestrichen`, `noch offen`.
- Visuelle Golden Scenes, Benchmarks und Referenzfälle aus Chiaro werden zu **Contract-Tests**, nicht zu Verpflichtungen, denselben C-Funktionsnamen beizubehalten.
- Parität wird **pro Feature/Referenzszene** überprüft; keine Forderung, dass alle GPU-Treiber bitidentische Bilder erzeugen.
- Rust-Wrapper/Ports bekommen Unit-, GPU-, Render-Graph-, Fehler- und Lifecycle-Tests; Device-Loss und Ressourcenfreigabe gesondert testen.
- Das alte Repository ist während der Migration lesbare Referenz und Vergleichsbackend, keine festzementierte Produktgrenze.

## 6. Sagax-Neuordnung und Integrationsrefactoring

Sagax darf genauso grundsätzlich umgebaut werden. **Wiederverwendbare Algorithmen bewahren, Kopplungen und Namen frei überarbeiten.**

### 6.1 Fachlich sinnvolle Zielgrenzen

- `knorke-navigation`: Wegsuche, Grid/Hex, Flow Fields, Reparatur, Formationen und Navigationsanfragen.
- `knorke-perception`: Sicht/Hören/Knowledge-Eingaben und Wahrnehmungsmodelle, ohne Render- oder World-Pflicht.
- `knorke-ai`: Utility Decisions, State Machines, Missions, Verhalten, Taktik, Crew/Squad.
- Diagnose/Tracing: shared diagnostics-contract, aber keine runtimepflichtige zentrale Logger-Abhängigkeit.

**Nicht automatisch jede heutige Sagax-Crate 1:1 umbenennen.** Nach Dependency-Audit Module nach ihren tatsächlichen Verantwortungen neu schneiden. Falls `decide` und `perception` starke Kopplung besitzen, über kleine gemeinsame Verhaltensverträge oder explizite Adapter lösen.

### 6.2 Refactoring-Aufgaben

1. Feature-, Dependency- und API-Matrix aus vorhandenem Sagax-Code erfassen.
2. Ziel-Domänentypen und Eingabe-Queries bestimmen: Grid-/Hex-Koordinaten, Positions-/Bewegungskosten, Knowledge, Sichtbarkeit, Zeit, Seeds.
3. Abhängigkeit von externen World-/Entity-/ECS-Typen verhindern; **Pull-/Callback- oder Batch-Queries** statt voller Weltkopie.
4. Verschiedene KI-Teile in nachvollziehbare Entscheidungsphasen zerlegen: Wahrnehmen → Wissen aktualisieren → Ziel wählen → Planen → Intent ausgeben.
5. Diagnostik nach einheitlichem Ereignismodell normalisieren; Traces bei Bedarf abschaltbar und im Hot Path billig halten.
6. Standalone Rust-Tests für jedes Zielpaket; C-ABI und WASM als **optionale Randpakete** erneut gestalten, nicht blind 1:1 übernehmen.
7. Regressions-/Eigenschaftstests und Benchmarks gegen Sagax-Referenz; überprüfte deterministische Eigenschaften behalten.
8. Neue, benannte Integrationsprofile für World/Movement/Physics/Animation schaffen, aber in `knorke-integration`, nicht im KI-Kern.

**Exit:** `knorke-navigation`, `knorke-perception` und `knorke-ai` laufen jeweils ohne Grafik/Runtime, können aber gemeinsam einen NPC mit erklärbaren Entscheidungen steuern. Alte Sagax-APIs dürfen ersetzt werden; die Umstellung wird dokumentiert.

## 7. Grafikbibliothek und gemeinsamer GPU-Layer

Da der konkrete Grafikcode noch nicht vorliegt, **erst auditieren**, anschließend entscheiden. Ziel: **Renderer, Beleuchtung und Host müssen dieselben GPU-Ressourcen verwenden können**, während der Renderer und die Beleuchtung jeweils standalone funktionieren.

### 7.1 Auditfragen

- Nutzt sie SDL_Renderer, SDL_GPU oder eine andere API? Welche Sprache und Toolchain?
- Wer erzeugt Device, Swapchain, Fenster, Command Buffer und Render Targets?
- Wie sind Shader, Material, Sprite, Text, Tilemap, Kamera und Asset-Import organisiert?
- Welche Farbraum-/Alpha-/Koordinaten-/Auflösungsannahmen gelten?
- Gibt es unnötige CPU↔GPU-Kopien, doppelte Cache-/Resource-Verwaltung, globale Zustände?
- Welche Tests, Screenshots, Benchmarks, ABI-/Packaging-Verträge existieren?

### 7.2 Zielverantwortlichkeiten

| Paket | Verantwortlich für | Nicht verantwortlich für |
|---|---|---|
| `knorke-gpu` (falls gerechtfertigt) | Device-Ownership, Texture-/Buffer-Handles, Command-/Pass-Verträge, Synchronisationsregeln | Spielobjekte, KI, Beleuchtungsalgorithmen |
| `knorke-render` | Szenen-Zeichenbefehle, Sprites/Tilemaps, Kameras, Material-/Buffer-Ausgabe | KI-/Agentenlogik, Lichtspezialeffekte |
| `knorke-lighting` | Licht, Schatten, Belichtungs-/Postpasses, optionale Materiallicht-Verarbeitung | Spielregeln, Eingabe, Welthierarchie |
| `knorke-integration` | Pass-Reihenfolge, Target-Bindings, Szenen-/Gameplay-Verknüpfung | Niedrige Rendering-/Lichtalgorithmen |

**Render-Graph?** Nicht sofort einen universellen Graph bauen. Zuerst einen **kleinen expliziten Pass-Plan** mit Ressourcenabhängigkeiten, Debug-Inspektion und nachvollziehbarer Scheduling-Reihenfolge. Erst bei nachgewiesenem Bedarf auf einen größeren Render-Graph erweitern.

**Exit:** `render-only`, `lighting-only` und `render+lighting` funktionieren unabhängig/zusammen ohne GPU→CPU→GPU-Umweg und ohne versteckte Present-/Submit-Aufrufe.

## 8. Agentische Architektur: dieselbe Domäne, mehrere Zugänge

```
       CLI         MCP          Rust SDK
         \          |           /
          \         |          /
          Authoring & Execution Service
             |  typed operations
        Scene / Schema / Validation
             |  revisioned state
      Runtime / Modules / Diagnostics
```

### 8.1 Operationen v1

| Operation | Zweck |
|---|---|
| `discover` | Pakete, Fähigkeiten, Komponenten, Schemas, Einschränkungen entdecken |
| `inspect` | Szenen, Assets, Ressourcen, Integrationsprofile und Zustände untersuchen |
| `query` | Filter-, Aggregat- und Detailabfragen statt unkontrollierter State-Dumps |
| `mutate` | Typisierte Änderungen als versionierte Transaktion am **Authoring State** |
| `validate` | Schema-, Referenz-, Ressourcen-, Abhängigkeits- und Constraint-Prüfung |
| `execute` | Build, Simulation, Test, Render, Screenshot, Szenario |
| `observe` | Diagnosen, Traces, Snapshots, GPU-/CPU-Statistiken, Bildartefakte |
| `verify` | Explizite Akzeptanzkriterien und Qualitätsbudgets prüfen |
| `checkpoint` / `diff` / `restore` | Änderungen vergleichen, übernehmen oder rückgängig machen |

### 8.2 Authoring ≠ Runtime

- **Authoring State:** persistente Szenen-/Objekt-/Material-/Gameplay-Definitionen; revisioniert und transaktional änderbar.
- **Runtime State:** konkrete Simulationszustände, temporäre Handles, GPU-Resources, Entscheidungen, Animationen und Events.
- Authoring-Transaktionen werden **atomar an einer Version** veröffentlicht. Runtime-Änderungen werden kontrolliert an Tick-/Frame-Grenzen angewendet; GPU-Ausführung und externe Nebenwirkungen sind nicht global rückrollbar.
- Agenten sollen Änderungen zunächst im Branch/Checkpoint probieren, Tests ausführen und **erst danach** eine neue stabile Revision veröffentlichen.

### 8.3 Maschinenlesbares Capability-Manifest

Jedes öffentliche Modul liefert ein Manifest mit:

- Modulkennung, SemVer, Plattformen, Abhängigkeiten, verfügbare Features.
- Typisierten Komponenten/Schemas, Defaultwerten, Einheiten, zulässigen Bereichen.
- Operationsbeschreibungen, Vor-/Nachbedingungen, Fehlercodes, Nebenwirkungen.
- Integrationsprofilen und erforderlichen Capabilities; keine hardcodierten Sagax-/Chiaro-Namen.
- Test-/Beispielreferenzen sowie verfügbaren Debug-/Screenshot-/Profiling-Fähigkeiten.

**Beispiel eines konzeptionellen Agenten-ChangeSets** (noch keine implementierte API):

```json
{
  "operation": "mutate",
  "base_revision": "r42",
  "transaction_id": "guard-with-light-01",
  "changes": [
    {
      "kind": "entity.create",
      "id": "guard.01",
      "archetype": "knorke.character.guard/1"
    },
    {
      "kind": "component.set",
      "entity": "guard.01",
      "component": "knorke.ai.utility/1",
      "values": { "profile": "guard-patrol" }
    }
  ],
  "postconditions": [
    "scene.references.valid",
    "simulation.guard-patrol.passes"
  ]
}
```

Operationen werden mit kleinen, gezielten Rückgaben versehen: Fehlercode, betroffener Pfad, erwartete Werte, relevante Artefakt-IDs und mögliche Korrekturen. Keine Megabyte Dumps als Standard.

### 8.4 Prüfungs- und Korrekturloop

`Discover → Plan → Mutate → Validate → Simulate → Observe → Verify → Commit / Restore`

Drei Ebenen: **strukturell** (Schemas/Referenzen), **funktional** (Simulation/Invarianten/Replay), **visuell** (Screenshot, Bilddiff, gegebenenfalls Modellbewertung). Visuelle Heuristiken ersetzen keine exakten Funktionstests. Determinismus nur für entsprechend definierte CPU-/Simulationspfade versprechen, nicht bitidentisches GPU-Rendering über alle Treiber.

## 9. Workspace (Stand 2026-11-30)

Ist-Stand; welche Crate was enthält, steht in `README.md` und in `description` der jeweiligen `Cargo.toml`. Erlaubte Abhängigkeiten: `xtask/src/deps.rs`.

```text
knorke/
├── crates/
│   ├── knorke-types, knorke-math, knorke-observe, knorke-replay, knorke-exec   # Basis (geschlossene Abhängigkeiten)
│   ├── knorke-runtime, knorke-scene                                            # Tick-Schleife, Szene als Text
│   ├── knorke-grid, knorke-navigation, knorke-perception, knorke-ai            # KI (aus Sagax)
│   ├── knorke-collision                                                        # Abfragen
│   ├── knorke-physics                                                          # Starrkörper 2D/3D
│   ├── knorke-render, knorke-lighting                                          # CPU-Pixel-Renderer (aus pixelraum)
│   ├── knorke-gpu, knorke-light2d, knorke-post                                 # GPU-2D-Licht (aus Chiaro), je mit eigenem Shader-Paket
│   ├── knorke-audio, knorke-audio-sdl, knorke-input, knorke-assets, knorke-text
│   ├── knorke-integration                                                      # Klebecode zwischen Fachcrates
│   ├── knorke-game                                                             # Profil-Vertrag und Spielwelt (ADR 0031)
│   ├── knorke-stealth                                                          # erstes Spiel: Stealth-Hof (Profil `stealth`)
│   ├── knorke-host                                                             # Fenster, Uhr, Gerät (SDL3), oberste Schicht
│   └── knorke-agent                                                            # Kommandozeile `knorke`
├── bindings/knorke-pixel-c       # C-Schnittstelle des Pixel-Renderers (ADR 0024)
├── bindings/knorke-nav-c         # C-Schnittstelle für Wegsuche und Entscheidungen, `sx_*` wie Sagax (ADR 0035)
├── bindings/knorke-light2d-c     # C-Schnittstelle des 2D-Lichts, `CHI_*` wie Chiaro 0.5.3 (ADR 0036)
├── tests/contracts               # Vertragstests, Fingerprint, Benchmarks
├── xtask                         # deps, standalone, shaders
└── docs/                         # plan, stand, adr, inventory, archiv, 3d, chiaro-port
```

Noch nicht vorhanden und erst mit Verbraucher anzulegen (CLAUDE.md, keine Platzhalter): MCP-Adapter (Phase 5), Mod-/WASM-Schnittstelle (17.7).

## 10. Implementierungsphasen mit Entscheidungspunkten

Phasen 0 bis 3 sind umgesetzt (Abschnitt 16); ihre ursprüngliche Beschreibung steht in `docs/archiv/10-13-phasen-0-3.md`.

### Phase 4 – Spielbarer End-to-End-Vertical-Slice

- Kleine isometrische 2D-/2.5D-Szene: Spielfigur, Wachmann, Hindernisse, Licht und Schatten, Navigation und Entscheidungen.
- Die Welt wird **deklarativ über CLI** aufgebaut, nicht durch händisches Editieren des Engine-Codes.
- NPC beobachtet, plant, bewegt sich; Lichtsystem rendert die Szene; Diagnosen erklären die Entscheidungen.
- Screenshots, feste Testinputs, Replay, State-Snapshots und Profiling integrieren.

**Exit:** Eine agentisch erstellte, spielbare Szene reproduzierbar testen und gezielt korrigieren; erste End-to-End-Performance-Messung.

### Phase 5 – MCP, Selbstprüfung und sichere Agenteniteration

- MCP als dünne Schicht über den bereits getesteten fachlichen Service.
- Capability Discovery einschließlich Schemaversionen, Constraints und Integrationsprofilen.
- Agent-Loop mit Änderungsbudgets, kleinen Transaktionen, Simulation, strukturierten Fehlern, Bild-/Zustandsartefakten und gezieltem Rollback.
- Verifikation: `unit`, `integration`, `deterministic replay`, `visual diff`, `performance budgets`, `compatibility`.

**Exit:** Ein Agent kann eine definierte Feature-Anforderung ohne manuelle Engine-Codeänderung durch Plan → Änderung → Test → Diagnose → Korrektur lösen.

### Phase 6 – Component Development Kit und Ökosystem

- Agent kann ein **neues Modul oder eine neue Komponente** anlegen, Test-/Capability-Verträge erstellen, kompilieren und registrieren.
- Plugin-/Feature-Versionierung, Kompatibilitätsprüfung, Sandbox/Isolation für nicht vertrauenswürdige Erweiterungen evaluieren.
- Weitere Module (Audio, Physik, UI, 3D, Networking) nach realem Bedarf und nach denselben Standalone-/Integrationsregeln ergänzen.

**Exit:** Eine neu entwickelte Capability funktioniert standalone und im Verbund ohne Änderungen an bestehenden Fachmodulen.

## 11. Test- und Qualitätsmatrix

| Prüfung | KI/Navigation | Rendering | Lighting | Komplettes Knorke |
|---|---|---|---|---|
| Unit-/Property-Tests | Pflicht | Pflicht | Pflicht | Pflicht |
| Standalone-Ausführung | Pflicht | Pflicht | Pflicht | CLI + Runtime |
| ABI-/WASM-Bindings | optional, wo angeboten | optional | optional | optional |
| CPU-Replay/Determinismus | für deklarierte Pfade | nicht pauschal | Zeitsteuerung prüfen | Pflicht für definierte Simulation |
| GPU-/Golden-Scene-Vergleich | – | Pflicht | Pflicht | Pflicht |
| Performance-Regression | Navigations-/KI-Kosten | Frame-/Draw-Pass | Light-/Shadow-Pass | End-to-End |
| Fehler-/Lifecycle-/Leak-Tests | Pflicht | Pflicht | Pflicht | Pflicht |
| Agent-Schema-/Contract-Tests | Pflicht für exponierte APIs | Pflicht | Pflicht | Pflicht |

**Messgrößen:** p50/p95-Framezeit, CPU-Tickdauer, GPU-Passzeiten, Speicherkosten, Allokationen in Hot Paths, Ressourcenanzahl, Compile-/Buildzeiten, Datentransfer und FFI-Kosten, Anzahl Validierungsfehler pro Testfall, reproduzierbare Bildabweichungen. **Budgets erst nach Baselines pro Szene/Hardware festlegen**, nicht frei erfinden.

**Technische Regeln:**

- No-copy soweit möglich; kein Versprechen allgemeiner Zero-Copy bei GPU-/Format-/Backend-Unterschieden.
- Keine heap allocations pro Tick/Frame in zeitkritischen Pfaden, soweit sinnvoll und testbar.
- Keine zyklischen Crate-/Modulabhängigkeiten; CI prüft verbotene Abhängigkeitskanten.
- Rendering-Bildeinheitlichkeit nur innerhalb definierter Geräte-/Backend-/Toleranzprofile prüfen.
- `unsafe`-Code, FFI und GPU-Lifetimes gezielt prüfen, dokumentieren und testen.
- Ein **neuer Component-Typ** erhält Schema, Validierung, Beispiele, Diagnostik und Tests zusammen mit dem Code.

## 12. Risiken und Gegenmaßnahmen

| Risiko | Gegenmaßnahme |
|---|---|
| **Rust-Rewrite verliert Chiaro-Fähigkeiten** | Feature-Matrix, Golden Scenes, per Feature Portierung, alte Implementierung als Vergleich |
| **Gemeinsame GPU-Abstraktion wird zu groß** | Minimaler SDL3-GPU-Layer; erst aus gemessenen Integrationsanforderungen extrahieren |
| **Stand-alone-Module werden wieder heimlich an Engine gekoppelt** | Dependency-Regeln und isolierte Crate-Tests in CI |
| **Sagax-Umbau beschädigt deterministisches Verhalten** | Referenzcases, Seeds, Property-/Differentialtests, Benchmark-Baselines |
| **Einheitliche Namen erzeugen schlechte Fachgrenzen** | Nach Verantwortlichkeiten schneiden, nicht mechanisch Crates umbenennen |
| **Migrationsaufwand explodiert** | Vertical Slices und Decision Gates statt parallelem Komplettumbau |
| **GPU-Lifecycle/FFI verursacht Abstürze** | Host-Ownership, klare Command-/Device-Regeln, kleine `unsafe`-Grenzen |
| **Agentenschicht wird Runtime-Pflicht** | Feature- und Package-Grenzen, CLI/MCP außerhalb der Runtime |
| **Schemas verschleiern Performance-Kosten** | Compile-/Bind-Zeit vs. Tick/Frame getrennt; native Batch-/Query-APIs |
| **Agenten erzeugen unprüfbare Änderungen** | Transaction/Checkpoint, Verifikation vor Commit, maschinenlesbare Fehler |
| **Umbenennung bricht alte Verbraucher** | Zielmigration explizit kommunizieren, Adapter nur zeitlich begrenzt sofern nötig |

## 13. Erstes ausführbares Arbeitspaket

Erledigt und archiviert in `docs/archiv/10-13-phasen-0-3.md`. Weiter mit [17.19](#1719-arbeitsreihenfolge).

**Explizit noch nicht beginnen:** Großes generisches ECS, ~~3D-Renderer~~ (seit ADR 0021 Ausbau zur 3D-Engine beschlossen, Plan 17.14), kompletter GUI-Editor, Multiplayer, viele MCP-Tools, automatische Codegenerierung ohne Prüfsystem, Portierung aller Chiaro-Spezialeffekte auf einmal.

## 14. Definition of Done – Knorke 0.1

- **Konsistente neue Namensfamilie** für öffentliche Module und Schemas ist dokumentiert; historische Namen sind migriert oder eindeutig als Referenz gekennzeichnet.
- **Rust-first-Integration** ist implementiert; Entscheidung zu Chiaro-Rust ist mit Messungen belegt und der für v0.1 erforderliche Beleuchtungspfad funktioniert.
- **Standalone:** Render, Lighting, Navigation und KI können außerhalb der Knorke-Runtime verwendet werden.
- **Komposition:** Renderer + Lighting arbeiten auf einem gemeinsamen GPU-Gerät ohne Standard-CPU-Readback; KI + Navigation können den World State ohne Vollkopie abfragen.
- **Agentisch:** Ein Agent kann eine kleine 2D-Szene über typisierte CLI-Operationen anlegen, verändern, validieren und starten; MCP bietet denselben Service, sobald Phase 5 abgeschlossen ist.
- **Beobachtbar:** KI liefert Entscheidungs-/Navigationstraces, Grafik liefert Screenshots und Frame-Statistiken, Fehler sind strukturiert.
- **Prüfbar:** deterministischer CPU-Replay für definierte Pfade, GPU-Bildvergleich mit festgelegten Toleranzen, Integrations- und Performance-Regressionschecks.
- **Transaktional:** Ungültige Authoring-Changes publizieren keine Teiländerungen; Checkpoint/Restore und Versionskonflikte werden überprüft.
- **Sauber paketiert:** Release-Spiel benötigt weder MCP-Server noch Agentenruntime; keine verbotenen Abhängigkeitskanten.
- **Bewusst kein Bestandsschutz:** Keine Pflicht zur Aufrechterhaltung aller alten C++-/Sagax-APIs. Fachliche Qualität und dokumentierte Migration sind das Maß.

## 15. Quellen und nächste Architekturentscheidungen

**Gesichtete Bestandsquellen:**

- Sagax: https://github.com/STARSCrazy/sagax
- Sagax Workspace: https://github.com/STARSCrazy/sagax/blob/main/Cargo.toml
- Sagax Roadmap: https://github.com/STARSCrazy/sagax/blob/main/docs/ROADMAP.md
- Chiaro: https://github.com/STARSCrazy/chiaro
- Chiaro CMake: https://github.com/STARSCrazy/chiaro/blob/main/CMakeLists.txt
- Chiaro Integration: https://github.com/STARSCrazy/chiaro/blob/main/docs/INTEGRATION.md
- Chiaro Architektur: https://github.com/STARSCrazy/chiaro/blob/main/docs/ARCHITECTURE.md

**Offene, absichtlich nicht erfundene Fakten:** Exakte Grafikbibliothek und ihre Implementierung; tatsächliche GPU-/Rust-Profilingwerte; Resultat des Chiaro-Rust-Spikes; rechtliche und praktische Verfügbarkeit des gewählten Namens und der geplanten Paketnamen; Umfang der beizubehaltenden externen Verbraucher; Plattform-Support für v0.1.

**Kurzfassung der Strategie:** Ein **konsistentes Rust-Ökosystem** ist das Ziel, kein Netzwerk von dauerhaft zusammengeflickten Bestandsbibliotheken. **Portieren, refactoren, zusammenführen und umbenennen ist ausdrücklich erlaubt.** Dennoch bewerten wir jede große Änderung anhand eines funktionierenden Vertical Slice, Regressionstests und realer Messdaten statt eines unkontrollierten Big Bang.

## 16. Umgesetzter Stand (2026-11-30)

Details in den ADRs unter `docs/adr/`, Inventuren unter `docs/inventory/`. **Ausführliche Berichte** (Messwerte, Zweige, Commits, Testnamen) zu den Zeilen mit Datum: [`docs/stand.md`](stand.md), gleiche Reihenfolge. Neue Berichte dorthin, hier genügt eine Zeile.

| Baustein | Crate | ADR |
|---|---|---|
| Schießen oder herangehen (`memory::engage`, `Shot`, `Engage`) aus Syndicates Autopilot, 2026-12-16 | `knorke-ai` | 0012 |
| 2,5D-Flüssigkeit mit Volumentransport, Tropfen, Auftrieb, Nassreibung und optischer CPU-Referenz | `knorke-physics` | 0037 |
| Regen als flächiger Wassereintrag, Nebel als streuendes Medium in der CPU-Demo | `knorke-physics` | 0037 |
| 3D-Flüssigkeitsvolumen mit festen Voxeln, Regen, mehreren Wasserständen und räumlicher CPU-Optik | `knorke-physics` | 0037 |
| Tiefenabhängiger Pass für Flüssigkeit, Tropfen und Nebel im 3D-Software-Renderer | `knorke-integration` | 0037 |
| 3D-Standardprofil für neue Hosts mit 3D-Physik, Flüssigkeit und Software-Renderer | `knorke-integration`, `knorke-physics` | 0038 |
| Handles, `Slots`, `HandleMap`, `BitSet` | `knorke-types` | 0001, 0006, 0008 |
| Geliehene Massendaten: `Column`/`ColumnMut`, `project` | `knorke-types` | 0006 |
| `EventQueue`, `CommandBuffer`, `Revision` – Kommunikation ohne Broker | `knorke-types` | 0008 |
| `Parallel`-Vertrag + `Serial`; Executoren `Rayon`, `ScopedThreads` | `knorke-types`, `knorke-exec` | 0008 |
| `Tick`, `Seed`, `StableHasher` – Determinismus | `knorke-types` | 0003, 0008 |
| `Diagnostic` mit stabilen Codes | `knorke-types` | 0004 |
| Vektoren/Matrizen/Farben mit festem Layout, Koordinatenräume als Typen | `knorke-math` | 0006 |
| `Sink`/`Probe`/`Inspect`, `Recorder`, Export Perfetto/JSON | `knorke-observe` | 0007 |
| Vertragstests (keine Kopie, 0 Allokationen auf allen Threads, bitgleich über Executoren), Benchmarks | `knorke-contract-tests` | 0006, 0008 |
| Abhängigkeitsregeln und Standalone-Builds in CI | `xtask` | 0001 |
| Frame-Ablauf Stufe 1 (2026-11-25): Fester Tick aus Host-Zeit (`FixedStep`), `Runtime` mit Commands am Tick-Anfang, Systeme in fester Reihenfolge; erste Szene `guard_scene` mit Replay-Test. | `knorke-runtime`, `knorke-perception` | 0009 |
| Frame-Ablauf Stufe 2 (2026-11-25): Wachmann-Szene als Bild über die Laufzeit (Feature `gpu`), Pose zwischen zwei Ticks gemischt, Lampe als Spot mit Schatten. | `knorke-runtime` (Beispiel/Test), `knorke-integration` | 0009, 0002 |
| Szene als Text und Agenten-Kommandozeile, Stufe 1 (2026-11-25): Szene als Text (`knorke.scene/1`), Komponenten als Schema-Quelle, Änderungen als `ChangeSet` mit Undo; Kommandozeile `knorke` mit Antworten in JSON. | `knorke-scene`, `knorke-integration`, `knorke-agent` | 0018, 0004 |
| Agenten-Ebene Stufe 2 (2026-11-25): `knorke render` schreibt die Szene nach n Ticks als PNG; Test mit Lichtkegel und Farbänderung per `mutate`. | `knorke-agent`, `knorke-integration` | 0018, 0002 |
| Agenten-Ebene Replay (2026-12-15): `execute --record`, `verify <szene> <replay>` (erster abweichender Tick, Szenen-Kennung im Kopf), Invarianten des Profils (`Profile::check`) als `diagnostics` in `execute`. | `knorke-agent`, `knorke-game`, `knorke-stealth` | 0018, 0010 |
| Agenten-Ebene `seek` und `minimize` (2026-12-15): Zustand eines Laufs bei Tick N, Befehlsliste per `knorke_replay::ddmin` auf das Nötige verkleinern. | `knorke-agent`, `knorke-replay` | 0018, 0010 |
| `FlowField::step` (2026-12-15): unterscheidet am Ziel, kein Weg und gesperrten Startpunkt; Wanderer auf frisch gesperrtem Feld weicht zum Nachbarn aus. Gefunden im P3-Vergleich. | `knorke-navigation` | 0040 |
| Himmelsverlauf und Farbkorrektur (2026-12-15): `Renderer::set_sky_gradient` (Hintergrund am Horizont, Zenitfarbe darüber), `Renderer::set_grade` (Sättigung, Tönung, Stärke), `daylight::day_color` (Farbe nach Tageswert); C: `pr_set_sky_gradient`, `pr_set_grade`, `pr_day_color`. Aus = bitgleich. Verbraucher: Wizardry 7 (Dunst am Horizont, Nebelfarbe nach Tageszeit, Nachtfarben). | `knorke-render`, `knorke-integration`, `knorke-pixel-c` | 0013, 0024 |
| Browser-Probe (2026-12-15): Stealth-Hof als WASM in Chromium, Prüfsumme bitgleich zu nativ, Messwerte in `stand.md`. | `knorke-wasm-probe` | 0040 |
| Aufräum-Runde (2026-11-25): Verhaltensgleiche Aufräum-Runde über 59 Dateien (netto −981 Zeilen), Goldens unverändert. | mehrere | – |
| Software-Renderer beschleunigt (2026-11-25): Software-Renderer schneller bei bitgleichen Bildern (Kantenwerte, `visit` generisch, `Palette::nearest`, `Texture::sample`), neuer Benchmark. | `knorke-render`, `knorke-contract-tests` | – |
| Lichtzeilen Schritt L1 (2026-11-26): Erste Zeilen-Lichter (L1): Punkt- und Spotlichter nehmen ihren Schatten aus einer gemerkten Zeile pro Lampe statt aus einem Strahl-Marsch. | `knorke-light2d`, `knorke-integration` | 0019 |
| Lichtzeilen Schritte L2a–L4b (2026-11-26): Zeilen-Lichter mit Profil, hinter halb durchsichtigen Hindernissen, als Linien- und Flächenlicht und durch Muster-Hindernisse. | `knorke-light2d`, `knorke-integration` | 0019 |
| Lichtzeilen ohne Surface-Buffer (2026-11-26): Zeilen-Lichter in Bildern ohne Surface-Buffer (mit Material-Puffer bitgleich zu Chiaro, sonst flaches Licht). | `knorke-light2d`, `knorke-integration`, `knorke-runtime` | 0019 |
| Lichtzeilen mit Sprite-Maske (2026-11-26): Zeilen-Lichter in Bildern mit Sprite-Maske der Anwendung (E21), Zeitmessung gegen den alten Weg. | `knorke-light2d`, `knorke-integration` | 0019 |
| Lichtzeilen standardmäßig an (2026-11-26): `LightSettings::light_rows` ist jetzt Standard, nach neuer stabiler Zeitmessung (ruhende Lampen bis 2,5× schneller). | `knorke-light2d`, `knorke-integration` | 0019 |
| Lichtzeilen mit Masken (2026-11-26): Punkt- und Spotlichter mit Projektor- oder Fenster-Maske als Zeilen-Lichter; Demo komplett auf Zeilen. | `knorke-light2d`, `knorke-integration` | 0019 |
| Harte Sonne aus einer Sonnen-Höhenkarte (2026-11-26): Harte Sonne aus einer zur Sonne gedrehten Höhenkarte (L3), welt-fest und in Bändern erneuert. | `knorke-light2d`, `knorke-integration` | 0019 |
| Weiche Sonne aus der Sonnen-Höhenkarte (2026-11-26): Weiche Sonne (Richtungslicht mit Quellradius) aus derselben Karte mit zweitem Ziel für die Halbschatten. | `knorke-light2d`, `knorke-integration` | 0019 |
| Sonne hinter durchscheinenden und Muster-Hindernissen (2026-11-26): Sonnen-Karte hält bis zu 2 durchscheinende Läufe pro Texel, damit Sonne hinter durchscheinenden und Muster-Hindernissen stimmt. | `knorke-gpu`, `knorke-light2d`, `knorke-integration` | 0019 |
| Kachel-Raster mit Muster in Zeilen und Sonnen-Karte (2026-11-27): `PatternExit` kennt auch Kachel-Raster, Muster in Zeilen und Sonnen-Karte. | `knorke-light2d`, `knorke-integration` | 0019 |
| Zeilen-Licht und Sonnen-Karte durch das Medium (2026-11-27): Zeilen-Licht und Sonnen-Karte durch das Medium (Nebel, Wolken); `frame_suits` schließt solche Bilder nicht mehr aus. | `knorke-light2d`, `knorke-integration` | 0019 |
| Zeilen-Lampen scrollend nicht langsamer als heute (2026-11-27): Schwenk baut Zeilen nur noch bei echter Änderung neu; scrollende Lampen nicht langsamer als vorher. | `knorke-light2d`, `knorke-integration` | 0019 |
| Lücken der Zeilen geschlossen (2026-11-27): Lücken der Zeilen geschlossen: Schattenfilter, `inside_obstacle`, hohe Oberkanten und weitere Sonderfälle. | `knorke-light2d`, `knorke-integration` | 0019 |
| Zeilen ohne Chiaros Schatten-Weg (2026-11-27): Mit `light_rows` baut kein Bild mehr das Distanzfeld; weite Lampen mit mehr Winkeln, Messwerte. | `knorke-light2d`, `knorke-integration` | 0019 |
| Chiaros Schatten-Weg gelöscht (2026-11-27): Chiaros Schatten-Weg samt Distanzfeld und zugehörigen Programmen gelöscht, Zeilen sind das Licht. | `knorke-light2d`, `knorke-integration`, `knorke-gpu`, Vertragstests | 0019 |
| Muster-Schatten weich statt treppig (2026-11-27): Schatten von Muster-Hindernissen weich statt blockig und hart (Interpolation im Muster-Atlas). | `knorke-integration` (Shader), `knorke-light2d` | 0019 |
| Audio Stufe 1 (2026-11-27): `knorke-audio` als Mischpult ohne Gerät: Stimmen, Busse mit Ducking, Raumklang nach Wizardry-7-Modell, Messwerte. | `knorke-audio` | 0020 |
| Audio am Gerät (2026-11-27): `knorke-audio-sdl` öffnet das Standard-Ausgabegerät über SDL3, Rückruf wartet nie und alloziert nicht; am echten Gerät gelaufen. | `knorke-audio-sdl` | 0020 |
| Audio Stufe 2 (2026-11-27): Middleware-Lücken geschlossen: sample-genauer Start, Schall-Laufzeit, Höchstzahl je Klang, Filter pro Bus, Ducking; Messwerte. | `knorke-audio` | 0020 |
| Sample-Musik (2026-12-16, Worktree `sound-studio`): `knorke-music` mit eigenem SFZ-Sampler (Zonen, Loops, ADSR, kubisches Resampling), WAV/FLAC-Leser, Standard-MIDI Typ 0/1 und sample-genauem Sequenzer; rendert bitgleich und ohne Allokation, spielt vorgerendert im Mixer; Probe Orchester (VSCO 2 CE) und Rock (Karoryfer), Messwerte in `stand.md`. | `knorke-music`, `knorke-contract-tests`, `xtask` | 0041 |
| Asset-System, ADR 0023 Schritte 1–4 (2026-11-28): `knorke-assets` mit `AssetId`, `Folder` (genaue Schreibweise), PNG und eigenem WAV-Leser; Stealth-Hof lädt Bilder und Klänge per Id. | `knorke-assets`, `knorke-integration`, `knorke-host`, `xtask` | 0023 |
| Schrift und Oberfläche, ADR 0025 (2026-11-28): `knorke-text` mit Bitmap- und TrueType-Schrift (Feature `ttf`), `layout` ohne Allokation, kleines Menü; Stealth-Hof mit Hilfezeile und Menü. | `knorke-text`, `knorke-assets`, `knorke-integration`, `knorke-host`, `xtask`, `knorke-contract-tests` | 0025 |
| Meshes als Assets, ADR 0028 Schritte 1–2 (2026-11-29): `Folder::mesh` liest die GLB-Teilmenge `knorke-mesh/1` (eigener GLB- und JSON-Leser) → `Mesh`/`MeshPart`. | `knorke-assets`, `xtask` | 0028 |
| Kollision und Abfragen, ADR 0026 (2026-11-28): `knorke-collision` mit `raycast`, `shape_cast`, `overlap` und `GridWorld`; Eindringling und Wachen im Hof gehen über dieselbe Abfrage. | `knorke-collision`, `knorke-integration` | 0026 |
| WebGPU-Versuch im [Materiallabor](3d/granularity.md) (2026-12-29) mit trockenem Schüttgut, getrennten Zeitmessungen und bis zu neun sichtbaren Körnern je simuliertem Punkt. | `knorke-integration` | 0043 |
| [Materialdarstellung](3d/granularity.md#bewegung-und-oberflächen) (2026-12-29) mit eingespanntem Mauerwerk, Glasscherben entlang gerissener Verbindungen, dichteabhängigen Sanddetails und räumlichen Oberflächen für Gelee und Schlamm. | `knorke-integration` | 0043 |
| [Materiallabor](3d/granularity.md) (2026-12-29) mit Schüttgut, Haftung, Schlamm, belastbarem Tuch, Weichkörpern und Bruch. Neun Versuche mit WebAssembly und getrennt einstellbaren Zeichendetails. | `knorke-physics`, `knorke-integration`, `knorke-wasm-probe` | 0043 |
| Starrkörper-Physik, ADR 0033 (2026-12-01): `knorke-physics` mit einem Solver für 2D und 3D (2.5D = 3D), Werfen, Fallenlassen, Stapeln, Explosion, Rückprall, Rollwiderstand, Schlafen, Ereignisse; dazu `Rot2`, `Quat`, `Mat3` in `knorke-math`. | `knorke-physics`, `knorke-math` | 0033 |
| C-Schnittstelle für Wegsuche und Entscheidungen, ADR 0035 (2026-12-01): `bindings/knorke-nav-c` → `knorke_nav.dll` mit der `sx_*`-Teilmenge von `sagax.h`, die Syndicate nutzt (`sx_nav_find_path`, `sx_decider_*`); Ersatz für `sagax.dll`. | `knorke-nav-c` | 0035 |
| Gedächtnis-Bausteine in `knorke-nav-c`, ADR 0035 Nachtrag (2026-12-02): `sx_knowledge/outbox/timers/route/progress/interval/alertness/sine/points_around/sweep_heading`, API-Version 17, bitgleich zu `sagax.dll`; im Kern `Route::Closer`, `route_into`, `AlertConfig::decay_every`, `Streak`, `supersedes`; Beispielrezept `officer` auf Syndicate-Stand. | `knorke-nav-c`, `knorke-ai`, `knorke-contract-tests` | 0035 |
| C-Schnittstelle für das 2D-Licht, ADR 0036 (2026-12-01): `bindings/knorke-light2d-c` → `knorke_light2d.dll` mit Chiaros Headern und der vollen `CHI_Api`-Tabelle (161 Einträge, 45 umgesetzt, Rest Stubs); Ersatz für `Chiaro.dll` in Syndicate, Details in `docs/stand.md`. | `knorke-light2d-c` | 0036 |
| Physik-Abfragen und Gelenke, ADR 0034 (2026-12-01): Raycast, Shape-Cast, Überlappung (GJK), Sensoren, CCD gegen statische Körper, Figurensteuerung, Greif-/Seil-/Stab-/Feder-Gelenk, `Pose::lerp`, Rasterwände, verdeckte Explosion; `PhysicsQuery` hinter `knorke-collision::Query`. | `knorke-physics`, `knorke-integration`, `knorke-math` | 0034 |
| 3D-Physiklabor (2026-12-02): 15 animierte Versuche mit Starrkörpern und elastischen Querschnitten als lokale Galerie, Beispiel `physics_lab`. Die anatomische Kontaktskizze lässt sich im Beckenschnitt und in der Außenansicht betrachten. | `knorke-integration` | 0033, 0034 |
| Eindimensionale Haft- und Gleitreibung über `SlidingFriction`, mit trockenen und gleitfähigen Vergleichsläufen im Physiklabor (seit 2026-12-03 ein Modul des Beispiels `physics_lab`, nicht mehr Teil von `knorke-physics`). | `knorke-integration` | 0033 |
| Umwelteffekte in 2D und 3D: Windwiderstand, Temperaturzonen, Laserenergie am ersten Treffer sowie abgeschirmte Druckimpulse nach projizierter Fläche und Druckwellen mit endlicher Ausbreitungsgeschwindigkeit. | `knorke-physics` | 0033, 0034 |
| Aufräumen `knorke-physics` (2026-12-03): Namen ohne Kollision (`Liquid`/`LiquidHeightfield`, `Parcel`, keine Aliase `World2`/`World3`), gemeinsame Schnittstelle `LiquidDomain` mit einem `step_with_liquid`, Invarianten und `Inspect` für das Volumen, Unter-Codes `knorke.physics.liquid.*`, `world.rs` nach Stufen geteilt, Modul `cup`, Optik nach `knorke_lighting::optics`, `GridFrame3` mit Räumen `World3`/`Voxel`. | `knorke-physics`, `knorke-math`, `knorke-lighting`, `knorke-integration` | 0032, 0033, 0037, 0038 |
| Retro-Synthesizer Stufe 1 (2026-11-28): `knorke_audio::chip` rendert Noten im Stil von NES, Game Boy, C64, AdLib und Amiga; echter OPL2-Klang mit Feature `opl`; Alarm und Fangen im Stealth-Hof. | `knorke-audio`, `knorke-host` | 0020 |
| Shader-Paket ohne Chiaro-Ordner (2026-11-27): Shader-Paket `knorke-chiaro` baut nur noch aus dem Repo, 48 genutzte Chiaro-Programme übernommen. | `knorke-integration`, `knorke-light2d`, `knorke-gpu`, `xtask` | 0019 |
| Letzte Chiaro-Lücken, Port abgeschlossen (2026-11-27): Port abgeschlossen: Farbtemperatur `kelvin` bitgleich und weitere letzte Chiaro-Lücken. | `knorke-post`, `knorke-light2d` | 0014 |
| Shader aufgeräumt (2026-11-27): Sieben doppelte Shader-Hilfsdateien liegen einmal in `shaders/shared`, toter Code entfernt. | `knorke-integration` (Shader), `xtask` | 0019 |
| Rust-Code aufgeräumt (2026-11-27): Toter und doppelter Code in `knorke-light2d` entfernt, Verhalten und Fingerprint unverändert. | `knorke-light2d` | 0019 |
| Konsolidierung Teil 2 (2026-11-30): Shader-Pakete je Crate (`ShaderPacks`), `knorke_math::Projection` statt zweier Kopien, Spiel als eigene Crate `knorke-stealth` mit Wachen in `Slots`, Profil-Vertrag `knorke-game`, Agenten-Ebene generisch; Plan 9/10/13 bereinigt. | `knorke-gpu`, `-light2d`, `-post`, `-math`, `-integration`, `-game`, `-stealth`, `-agent`, `-host`, `-runtime`, `xtask` | 0014, 0030, 0031 |
| Konsolidierung Teil 3 (2026-11-30): Referenz-GPU für Bitgleichheit (`reference-gpus.txt`, `Device::adapter`, `expect_parity`), Probe-Referenz in Bändern gegen TDR, ADR 0032 (`GridFrame`), Invarianten und `Inspect` in navigation, perception, ai, `ProgressWatch` nach Rücksprung, Längenprüfung im Snapshot-Leser, `// SAFETY:` in pixel-c, `DayCycle::min_elevation`, gemeinsame Test-Helfer | `knorke-gpu`, `-math`, `-grid`, `-collision`, `-stealth`, `-navigation`, `-perception`, `-ai`, `-observe`, `-types`, `-integration`, `knorke-pixel-c`, Tests | 0010, 0030, 0032 |
| Plan-Abschnitt 16 gekürzt (2026-11-28): lange Berichte nach `docs/stand.md`, hier eine Zeile je Baustein (17.15). | `docs/plan.md`, `docs/stand.md` | – |
| Eingabe, ADR 0022 Schritte 1–2 (2026-11-28): `knorke-input` (`no_std`) mit `InputEvent`, `InputState` (Flanken pro Tick) und `Bindings<A>`; Abhängigkeitsregeln für Host und Eingabe. | `knorke-input`, `xtask`, `knorke-contract-tests` | 0022 |
| Fenster-Host, ADR 0022 Schritte 3–4 (2026-11-28): `knorke-host` (Feature `sdl`) mit Fenster, Uhr, Ereignissen, Gerät, sRGB-Swapchain und Shader-Paket; ohne eigene Schleife und Rückrufe. | `knorke-host` | 0022 |
| Stealth-Hof im Fenster, ADR 0022 Schritt 5 (2026-11-28): Pfeiltasten → `Bindings` → `Command::Step`, Zeichnen in geliehenen Command Buffer (`View::draw_into`). | `knorke-host`, `knorke-integration`, `knorke-runtime` | 0022 |
| Sitzung aufzeichnen, ADR 0022 Schritt 6 (2026-11-28): `--record`/`--replay` für den Stealth-Hof, Replay-Kopf mit Szenen-Kennung; 30 und 144 Bilder/s ergeben dasselbe Log. | `knorke-host`, `knorke-integration` | 0022 |
| Ton im Stealth-Hof, ADR 0022 Schritt 7 (2026-11-28): `Host::open_audio`; Wind, Schritte, Alarm und Fangen, räumlich zum Eindringling. | `knorke-host`, `knorke-audio-sdl` | 0022 |
| Zweiter Aufräum-Durchgang (2026-11-27): Zweiter Aufräum-Durchgang: Maske immer mit Höhen, vier eingefrorene Chiaro-Programme entfernt. | `knorke-light2d`, `knorke-gpu` | 0019 |
| Snapshot-Vertrag (`Snapshot`, `SnapshotBuf`, `SnapshotValue`), `Checksum` pro Modul-Abschnitt | `knorke-types` | 0010 |
| Replay: `Recorder`/Flight Recorder, `verify` (Tick + Modul), `seek`, `minimize` (Delta-Debugging) | `knorke-replay` | 0010 |
| Fehlererkennung: `Invariants`, `ProgressWatch`, Bildheuristiken (`frame_diff`, `flicker_score`, `non_finite`) | `knorke-observe` | 0010 |
| Geometrie `Aabb2`, `Circle`, `Segment2`, `Capsule2`, `Ray2`; Snapshot-Unterstützung aller Mathe-Typen | `knorke-math` | 0010 |
| Projektregeln für Agenten und Menschen | `CLAUDE.md` | – |
| Plattformunabhängige Mathematik `det` (libm), sRGB-Tabellen, Clippy-Verbot plattformabhängiger Funktionen/Uhren/Zufalls-HashMaps | `knorke-math`, `clippy.toml` | 0011 |
| Determinismus-Fingerprint (eingefroren; CI: Windows, Linux, macOS/ARM, WASM) | `knorke-contract-tests` | 0011 |
| Abschaltbare Zusatzfeatures ohne Kosten: `TickDriver`/`NoRecord`, nullgroße No-op-Typen, Messung „aus vs. nicht vorhanden“ | `knorke-replay`, `knorke-contract-tests` | 0011 |
| Review der Grundlagen (2026-11-23): Review der Grundlagen mit je einem Test: `EventQueue`, `Slots`, `HandleMap`, Snapshot-Prüfungen, `Parallel::for_each_range*`. | `knorke-types` | 0006, 0008, 0010 |
| Review: `det::min`/`det::max` (std-Varianten sind nicht deterministisch, gemessen Debug ≠ Release), `det::powi` für alle Exponenten, Schnitt-Tests unabhängig vom Maßstab der Welt, definierte Antworten für entartete Formen, `Pod`-Impls aus Feldlisten geprüft, Clippy-Regeln erweitert | `knorke-math`, `clippy.toml` | 0006, 0011 |
| Zeitabhängiger Zustand (2026-12-03): `det64` (deterministische `f64`-Funktionen), `dynamics::{approach, noisy_or, Dwell}` – Angleichen mit Zeitkonstante, begrenzte Vereinigung, Phase mit Haltezeit; erster Nutzer TouchLab-Port (17.18) | `knorke-math` | 0011 |
| Review: `ReplayLog::read` prüft Tick-Folge und Keyframes, Index-Überlauf als Panic statt Umbruch, `seek` sucht binär; Tests für Fensterränder des Flight Recorders und 1-Minimalität | `knorke-replay` | 0010 |
| Fingerprint auf `wasm32-wasip1` lokal belegt (Node/V8, `xtask/wasi-run.mjs`) | `knorke-contract-tests`, `xtask` | 0011 |
| Sagax-Umbau: Sagax-Umbau (`fab00c0`): Raumtypen, Wegsuche, Wahrnehmung und KI-Entscheidungen auf `knorke-grid`, `-navigation`, `-perception`, `-ai`, `-integration` verteilt. | `knorke-grid`, `-navigation`, `-perception`, `-ai`, `-integration`, `knorke-observe`, `xtask` | 0001, 0010, 0012 |
| pixelraum migriert: pixelraum migriert: Software-Renderer, Licht und Schatten auf G-Buffer-Spalten über `Parallel`, Golden Images, Verbindung in `knorke-integration::pixel`. | `knorke-render`, `knorke-lighting`, `knorke-integration`, `knorke-contract-tests` | 0006, 0008, 0013 |
| Handgezeichneter Pixel-Look für detaillierte Meshes (2026-11-29): `knorke_render::pixelate` (groß rendern, verkleinern mit lokalem Kontrast, dunklen Merkmalen, Farbkraft, Palette, dunklem Rand) und `Options::outline_mix` | `knorke-render` | 0029 |
| Allgemeine 3D-Helfer aus Wizardry 7 (2026-11-28): `Camera::glide`, `Camera::ground_offset`, Tageszeit-Licht `daylight::DayCycle`. | `knorke-render`, `knorke-integration` | 0021 |
| C-Schnittstelle für den Pixel-Renderer, ADR 0024 (2026-11-28): `bindings/knorke-pixel-c` mit der `pr_*`-API von pixelraum; Wizardry 7 läuft darauf, pixelraum archiviert; dazu `set_emitter`, `NearFade` und Tageszeit-Licht über C. | `knorke-pixel-c`, `knorke-render`, `knorke-integration` | 0024 |
| **Lineares Licht** im Software-Renderer (sRGB-Tabellen, Licht/Nebel/Blending linear, sRGB einmal am Ende; 51 Golden Images neu) und **Snapshots aller KI-Zustandstypen** (2026-11-23) | `knorke-render`, `knorke-lighting`, `knorke-navigation`, `knorke-ai` | 0012, 0013 |
| `knorke-integration` mit Features je Profil: `ai` (Sagax-Verbindungscode, ADR 0012) und `pixel` (Renderer + Licht, ADR 0013), beide Standard; ein Host zieht nur die Module, die er verbindet. Tests und Beispiele hängen am jeweiligen Feature | `knorke-integration` | 0001, 0012, 0013 |
| Entscheidungen 2026-11-23: `HashMap`/`HashSet` in Simulationscode verboten (Clippy-Typverbot); `Seed::derive` mit zwei Mischrunden, Fingerprint neu `0x8E13_81FE_2691_7217`; Lizenz `MIT OR Apache-2.0` mit Lizenzdateien; damals kein Browser-Ziel | `clippy.toml`, `knorke-types` | 0003, 0011 |
| Strategie beschlossen (2026-12-13) – Spiele zuerst, Rust-Kern nach Bedarf, Browser-Vergleich geplant | [Arbeitsplan 17.19](#1719-arbeitsreihenfolge) | 0040 |
| `knorke-light2d` nach Rolle gegliedert (2026-11-30, Breaking): 39 flache Module in `scene` (Beschreibungen, Stores, Einstellungen), `culling` (Listen je Frame), `stages` (Passes, Layouts, GPU-Stufen) und `support` (Projektion, Triangulierung, Licht-/Materialmathe, Codecs, Debug-Prüfungen); Wurzel-Re-Exporte bleiben, keine Aliase für alte Pfade | `knorke-light2d`, `knorke-integration`, `knorke-post`, `knorke-stealth` | 0014 |
| Tests von `knorke-light2d` entdoppelt (2026-11-30): gemeinsame Toleranzen und Konstruktoren in `tests/support`, Struct-Offset-Prüfung der Shader in `tests/common` (`check_struct_offsets`, `f!`), doppelte Tests und Zeilen entfernt; zwei leere Snapshot-Byte-Vergleiche (Obstacle, Mask) prüfen jetzt den wiederhergestellten Store. | `knorke-light2d` | – |
| `TileGridDesc` auf `GridFrame` (2026-11-30, Breaking, ADR 0032): Feld `frame` (Ursprung und Zellgröße im lokalen Raum des Hindernisses) statt `cell_size`; Zellecken über `GridFrame::corner`, GPU-Blöcke erhalten an der Upload-Grenze dieselben Werte (Platzierung = gedrehter Ursprung + Position); Snapshot `knorke.light2d.obstacles` Version 4 | `knorke-light2d`, Tests | 0032 |
| `knorke-scene3d` (3D-1 C1–C5b, 2026-12-16): 3D-Szenendaten aus `knorke-render` herausgelöst, `Textures`, `GridMesh` (Säulen-Cache), `Mesh` mit gespeicherten Normalen, `Scene3d` mit `DrawList` (`draw_list`); `RendererCore` liest Texturen aus der Szene, `Renderer` als Hülle mit alter API; `knorke-render` exportiert auf alten Pfaden weiter | [3D-1](3d/3d-1-szenenmodell.md), [17.14](#1714-3d-engine-aus-pixelraum-entwurf-2026-11-27) | 0021 |
| `knorke-render3d` (3D-2 C0–C7, 2026-12-16): GPU-Raster derselben `Scene3d` ohne Licht – Gitter in Chunks, Meshes, Sprites, Partikel, Backdrop, Transparenz (pro Eintrag sortiert), Textur-LOD wie die CPU; 25 Goldens auf der GPU mit `RASTER3D` (0,4 % über ±2), Post-Kette pixelgleich, Vulkan und D3D12 | [3D-2](3d/3d-2-gpu-raster.md), [17.14](#1714-3d-engine-aus-pixelraum-entwurf-2026-11-27) | 0021 |
| `knorke-render3d` (3D-3 C0–C6, 2026-12-18): GPU-Licht derselben `Scene3d` – Umgebung, Sonne, 16 Punktlichter, Sonnen- und Punktlicht-Schatten (weich, Stipple), Nebel, Himmel, Grading, Look-Pass mit Palette, Dither und Konturen; alle 55 Goldens auf der GPU, höchstens 0,18 % Ausreißer, `LIT3D` 5000 ppm; Materialien vertagt | [3D-3](3d/3d-3-gpu-licht.md), [17.14](#1714-3d-engine-aus-pixelraum-entwurf-2026-11-27) | 0021 |
| GPU-Bild für Wizardry 7 (2026-12-18): `pr_set_gpu`/`pr_gpu_active` in `knorke-pixel-c` (Feature `gpu`, eigenes Gerät, Shader eingebettet); jeder Zeichenbefehl wird in eine `DrawList` über die Szene gespiegelt, `knorke-render3d` zeichnet, das Bild ersetzt RGBA und Palettennummern, Tiefe und Picking bleiben von der CPU; Wizardry schaltet mit `W7_GPU=1` (Branch `knorke-gpu`) | `knorke-pixel-c`, [17.14](#1714-3d-engine-aus-pixelraum-entwurf-2026-11-27) | 0021, 0024 |
| `knorke-render3d` (knorke-1, 2026-12-18) – optionales `virtual-geometry` mit komprimierten Seiten, Nachladen im Hintergrund, GPU-Auswahl und indirekten Zeichenbefehlen für opake statische Meshes mit optionalen Detailübergängen | [Anwendung und Tests](3d/virtualisierte-geometrie.md), [Messungen](stand.md) | 0042 |
| `knorke-render3d` (knorke-1, C1, 2026-12-18) – Seitenpuffer nach Geometriegröße aufgeteilt, 936 statt 127 Plätze an der Reliefwand | [Speicher, Bild und Laufzeit](stand.md#c1-seitenpuffer) | 0042 |
| `knorke-render3d` (knorke-1, C4, 2026-12-19) – Detailwahl aus Sicht von Sonne und Punktlicht, Hysterese beim Kamerawechsel | [Schatten und Bewegung](stand.md#c4-schatten-und-bewegung) | 0042 |
| `knorke-render3d` (knorke-1, C3, 2026-12-19) – optionale Verdeckungsprüfung mit einfacher Flächenprüfung oder GPU-Tiefenpyramide | [Tür, Relief und Gitter](stand.md#c3-gpu-tiefenpyramide) | 0042 |
| `knorke-render3d` (knorke-1, C2, 2026-12-19) – statische Instanzen mit gemeinsamem Seitenbudget und Detailauswahl je Platzierung | [Innenhof mit 1.000 Instanzen](stand.md#c2-innenhof) | 0042 |
| Materialien im 3D-Renderer (3D-3 C7, 2026-12-20): Rauheit und Metall je Textur (`Textures::set_surface`), Glanz nach GGX mit Lichtstufen, nur GPU, ohne Angabe unverändert | [Stand und Test](3d/3d-3-gpu-licht.md#c7-materialien) | 0021 |
| Umgebungslicht im 3D-Renderer (3D-3 C8, 2026-12-21): `Options3d::environment` mit Himmel, Horizont und Boden; Streulicht nach Flächenrichtung, Spiegelung auf Texturen mit `Surface`; nur GPU, ohne Angabe bitgleich | [Stand und Test](3d/3d-3-gpu-licht.md#c8-umgebungslicht) | 0021 |
| Sonde im 3D-Renderer (3D-3 C9, 2026-12-21): `Renderer3d::take_probe` nimmt die Szene rundum in sechs Bildern auf, `Options3d::probe` beleuchtet matte Flächen damit und lässt Texturen mit `Surface` die Szene spiegeln (scharf bis verwaschen nach Rauheit, Box-Projektion); nur GPU, ohne Angabe bitgleich; im Schießstand spiegelt der Boden Mauern, Säulen und Himmel | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c9-sonde) | 0021 |
| Dunkle Ecken im 3D-Renderer (3D-3 C10, 2026-12-22): `Options3d::ambient_occlusion` dunkelt Ecken, Fugen und Standflächen aus dem Tiefenpuffer ab (GTAO, zwei Vollbild-Pässe); nur GPU, ohne Angabe bitgleich; im Schießstand eingeschaltet | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c10-dunkle-ecken) | 0021 |
| Diagnose-Ansichten im 3D-Renderer (3D-3 C11, 2026-12-22): `Options3d::inspect` zeigt Tiefe, Flächenrichtung, Licht oder Textur-Stufen statt des Bildes, `Renderer3d::map` leiht Schattenkarten zum Zurücklesen, mehr Zähler in `Stats3d`, `freeze_selection`; Beispiel `yard_pictures` schreibt alles als PNG | [Stand und Test](3d/3d-3-gpu-licht.md#c11-diagnose-ansichten) | 0021 |
| Dunst mit Lichtstrahlen im 3D-Renderer (3D-3 C16, 2026-12-24): `Options3d::mist` zeigt das Licht von Sonne und Lampen in der Luft, von Schatten geschnitten, nach oben dünner; nur GPU, rund 1 ms in 3840×2160 | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c16-dunst-mit-lichtstrahlen) | 0021 |
| Linse im 3D-Renderer (3D-3 C17, 2026-12-24): `Options3d::exposure` passt die Helligkeit an wie ein Auge, `Options3d::focus` macht den fernen Hintergrund unscharf; nur GPU | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c17-linse-belichtung-und-unschärfe) | 0021 |
| Linse und fertiges Bild (2026-12-28): glatte Kanten, Unschärfe vorn, Farbsäume, Linsenreflexe, Bewegungsunschärfe, Farbtabelle, eigene Effekte des Spiels, Hochrechnen nach FSR 1 mit mitlaufender Auflösung; nur GPU | [Stand, Test und Messung](3d/unreal/lens.md) | 0021 |
| Mehr Geometrie (2026-12-28): Sichtkegel-Test, Mengen im Wind, Gelände mit vier Böden, Netz entlang einer Kurve, Schwärme und Bänder, Bild ohne Fluchtpunkt, Schrift in der Welt; nur GPU | [Stand, Test und Messung](3d/unreal/geometry.md) | 0021 |
| Schatten und Licht aus der Tiefe (2026-12-28): Kontaktschatten, Kapselschatten, Licht, das Flächen weitergeben, dunkle Ecken in halber Größe, mit Dicke oder nur auf dem Umgebungslicht; nur GPU | [Stand, Test und Messung](3d/unreal/shade.md) | 0021 |
| Mehr Licht (2026-12-28): Sonnenschatten in bis zu drei feinen Kästen, Dias, IES-Profile, Wolkenschatten, Flächenlicht, Lichtkanäle, bis 1024 Lampen; nur GPU | [Stand, Test und Messung](3d/unreal/light.md) | 0021 |
| Reichere Oberflächen (2026-12-28): Normal-Maps überall, eigenes Leuchten, Tiefe in flachen Texturen, Klarlack, Lichtbrechung, Bilder in Texturen, bis zu acht Räume mit eigenem Spiegelbild; nur GPU | [Stand, Test und Messung](3d/unreal/surface.md) | 0021 |
| Vergleich mit Epics Sun Temple (2026-12-28): Rauheit, Metall und Falten aus einem Bild, Lampen mit echtem Abfall, Licht über Weiß; `knorke-mesh/4` liest Glanz- und Leuchtbilder | [Vergleich und Lücken](3d/unreal/vergleich.md) | 0021, 0028 |
| Ruhiges, scharfes Bild (2026-12-28): Glättung über die Zeit mit Hochskalieren, Fotos als Texturen der Grafikkarte (scharf bei flachem Blick, ein Viertel des Speichers, Nachladen nach Bedarf), Schattenkanten nach Abstand, Sonnenkarten, die stehen bleiben; nur GPU | [temporal](3d/unreal/temporal.md), [textures](3d/unreal/textures.md), [shadows](3d/unreal/shadows.md) | 0021 |
| Himmel (2026-12-28): Himmel aus Luft nach Sonnenstand, Sonne nach Ort und Zeit, HDR-Bild als Himmel, Wolken mit Körper, Nebelbänke; nur GPU; am Strand des Schießstands | [Stand, Test und Messung](3d/unreal/air.md) | 0021 |
| Werkzeuge (2026-12-28): Pipelines vorab, Liste des GPU-Speichers, vier weitere Ansichten, Standbilder aus vielen Teilbildern, Path Tracer als Referenz (`knorke_render::path`) | [Stand, Test und Messung](3d/unreal/tools.md) | 0021 |
| Spuren auf Flächen (3D-3 C21, 2026-12-24): `Scene3d::stains` färbt alles Deckende in Reichweite, auch über Kanten; Einschüsse und Ruß; nur GPU | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c21-spuren-auf-flächen) | 0021 |
| Licht je Ort (3D-3 C20, 2026-12-24): `Places` und `Renderer3d::take_light`, matte Flächen nehmen das Licht der Orte um sich an; nur GPU | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c20-licht-je-ort) | 0021 |
| Spiegelungen von Bewegtem (3D-3 C19, 2026-12-24): `Options3d::reflections`, glatte Flächen spiegeln das vorige Bild, sonst die Probe; nur GPU | [Stand, Test und Messung](3d/3d-3-gpu-licht.md#c19-spiegelungen-von-bewegtem) | 0021 |
| Reflexstoff und Leuchtstoff (3D-3 C18, 2026-12-24): `Finish::Reflector` und `Finish::Glow`, Stile für Kleidungsstücke in `knorke_figure::wardrobe`, zwei neue Outfits | [Stand und Test](3d/3d-3-gpu-licht.md#c18-reflexstoff-und-leuchtstoff) | 0021 |
| Kleiderschrank (2026-12-25): `knorke_figure::seat` passt ein Stück beim Anziehen jedem Körper an (`.sitz`, Version 1), dazu Umfärben; `closet` und das Menü (K) lassen alles einzeln wählen, `hat` legt Haare unter den Hut, `over` über Kapuze und Schal | [Figurenformat](3d/figurenformat.md#der-schrank-ein-stück-für-jeden-körper) | 0021 |
| Kegel-Licht im 3D-Renderer (3D-3 C12, 2026-12-22): `PointLight::cone` engt ein Punktlicht auf einen Kegel ein, eine Schattenkarte statt sechs; nur GPU; im Schießstand Taschenlampe (F) und Nacht (N) | [Stand und Test](3d/3d-3-gpu-licht.md#c12-kegel-licht) | 0021 |
| Figuren im 3D-Renderer (3D-3 C13, 2026-12-22): Skinning auf der GPU mit dualen Quaternionen (`Mesh::posed`), Normale je Punkt; vier Figuren mit je 98 000 Dreiecken 0,6 bis 1,4 statt 22 ms CPU | [Stand und Test](3d/3d-3-gpu-licht.md#c13-figuren) | 0021 |
| Kleidung und Haare an Figuren (2026-12-22): `knorke-animation` mit `Swing` (Gelenkketten für Haare) und `Garment`/`Cloth` (Stoff mit Falten, je Punkt einstellbar von hauteng bis frei fallend); nur für das Bild | [Stand und Test](3d/3d-5-shooter.md#kleidung-und-haare-2026-12-22) | – |
| Bewegungen fremder Skelette (2026-12-22): `knorke_animation::retarget` und `pace`, `Folder::rig` liest reine Bewegungsdateien; der Schießstand nutzt die CC0-Sammlung von Quaternius | [Stand](3d/3d-5-shooter.md#fertige-bewegungen-2026-12-22) | – |
| Gesicht und Blick (2026-12-22): `knorke_animation::{Morph, Face, Gaze}` – Mimik, Blinzeln, Lippen zu deutschem Text, Augen und Kopf folgen dem Interessanten; `knorke-mesh/3` mit Morph Targets; Wachen im Schießstand | [Stand](3d/3d-5-shooter.md#gesicht-und-blick-2026-12-22) | – |
| Scharf aus der Nähe (2026-12-22): weiche Texturen, zweite Sonnenschattenkarte nahe am Auge, glatte Kanten im Schießstand | [Stand](3d/3d-3-gpu-licht.md#c14-scharf-aus-der-nähe) | – |
| Haut und Haar (2026-12-22): `Surface::finish` mit weichem Schattenübergang für Haut und Glanzband für Haare | [Stand](3d/3d-3-gpu-licht.md#c15-haut-und-haar) | – |
| Figur zum Steuern (2026-12-22): Beispiel `stroll` mit Tastatur, Maus und Controller; gehen, rennen, ducken, springen, klettern, Explosion; Stoff und Haare liegen auf Kisten | [Stand](3d/3d-5-shooter.md#figur-zum-steuern-2026-12-22) | – |
| Berechneter Sturz und Stoff über Stoff (2026-12-22): `knorke_animation::Tumble` lässt die Figur fallen, sich auf Boden oder Kiste abstützen und wieder aufstehen, mit menschlichen Gelenkgrenzen und ohne durch Boden, Kisten, Wände oder Säulen zu reichen; `Cloth::step_over` hält den Umhang über Rock, Hemd und Haut; nur für das Bild | [Stand](3d/3d-5-shooter.md#figur-zum-steuern-2026-12-22) | – |
| Klettern, Aufstehen und Mimik beim Steuern (2026-12-22): `knorke_animation::{Stance, Poser}` setzt Hände und Füße an feste Orte, für jede Kistenhöhe bis 1,3 m; Stimmung und Lippen in `stroll` | [Stand](3d/3d-5-shooter.md#figur-zum-steuern-2026-12-22) | – |
| Physik zum Bespielen (2026-12-23): `knorke_range::play`, die steuerbare Figur im Hof mit den Versuchen des Physiklabors; greifen, werfen, mitfahren, Wasser, Feuer, Eis, Mond-Schwerkraft | [Stand](3d/3d-5-shooter.md#physik-zum-bespielen-2026-12-23) | – |
| Standardfigur (2026-12-23): `knorke-figure`, steuerbare Figur mit Körper, Kleidung und 236 freien Bewegungen, ohne eigene Dateien spielbar | [Stand](3d/3d-5-shooter.md#standardfigur-2026-12-23) | 0001 |
| Brust bewegt sich mit, gedämpft je nach BH (2026-12-23) | [Stand](3d/3d-5-shooter.md#brust-bewegt-sich-mit-2026-12-23) | 0001 |
| Ruhige Kleidung und Haare, Sturz an fliegenden Kisten, Umziehen ohne Warten (2026-12-24) | [Stand](3d/3d-5-shooter.md#ruhige-kleidung-und-haare-2026-12-24) | 0001 |
| Gruselstimmung (2026-12-24): ein Regler für Dunkelheit, ziehende Nebelschwaden, kaputte Lampen, dunkle Bildränder, Filmkorn und passende Geräusche | [Stand](3d/3d-5-shooter.md#gruselstimmung-2026-12-24), [3D-3 C22](3d/3d-3-gpu-licht.md#c22-schwaden-dunkle-ränder-filmkorn) | 0014 |
| Badestrand (2026-12-24): Meer bis zum Horizont mit brechenden Wellen, Wolkenhimmel, begehbarer Strand mit Brandung | [Stand](3d/3d-5-shooter.md#badestrand-2026-12-24), [3D-3 C23](3d/3d-3-gpu-licht.md#c23-meer-und-himmel) | 0014 |
| Treffermodell (2026-12-24): Faust, Ball und Auto gegen die Figur; zucken, Ausfallschritte, Knie, Sturz mit Reflexen, wegschleudern | [Stand](3d/3d-5-shooter.md#treffermodell-2026-12-24) | 0010 |
| Hellere Nacht, Taschenlampe findet nahe Gesichter, Abdunkelung ohne Dreiecke (2026-12-24) | [Stand](3d/3d-5-shooter.md#nacht-taschenlampe-glatte-abdunkelung-2026-12-24) | 0014 |
| Wasserstrahlen (2026-12-25): fünf Stärken von der Spielzeugpistole bis zum Wasserwerfer, mit Wucht und Pfützen | [Stand](3d/3d-5-shooter.md#wasserstrahlen-2026-12-25), `knorke-physics` | 0037 |
| Biegsamer Stab und enge Löcher (2026-12-25): zwei Gummilanzen durch engere Gummiringe schieben; beide geben nach, trocken knickt sie, Schleim schmiert, klebt an ihr und wandert mit | [Stand](3d/3d-5-shooter.md#lochwand-und-gummilanzen-2026-12-25), `knorke-physics`, `knorke-range` | – |
| Schleimwand und Schleimbecken (2026-12-25): Schleim läuft zwei Schrägen herunter in ein Becken; die Figur rutscht, watet zäh und wird bedeckt, Körper schwimmen oder sinken | [Stand](3d/3d-5-shooter.md#schleimwand-und-schleimbecken-2026-12-25), `knorke-physics`, `knorke-range` | 0037 |
| Schleim (2026-12-25): zäher Strahl, klebt und kriecht an Wänden, rutschige Pfützen für Figur und Körper, liegt auf Kleidung und Haaren, abwaschbar | [Stand](3d/3d-5-shooter.md#schleim-2026-12-25), `knorke-physics`, `knorke-figure`, `knorke-render3d` | 0037 |
| Nasse Kleidung (2026-12-25): dort nass, wo Wasser trifft; legt sich an, hängt schwerer, scheint leicht durch, trocknet | [Stand](3d/3d-5-shooter.md#nasse-kleidung-2026-12-25), `knorke-figure`, `knorke-render3d` | 0014 |
| Oberteile und Hosen hängen am Körper, Leggings und Badeanzug aus der Körperform, Stoff mit eigenem Licht, wärmere Haut im Schatten (2026-12-25) | [Stand](3d/3d-5-shooter.md#hängende-oberteile-stoff-haut-im-schatten-2026-12-25) | 0014 |
| Augen mit Hornhaut und Lichtpunkt, Haut mit Glanz, Haare mit Strähnenrichtung, feine Haarränder (2026-12-24) | [Stand](3d/3d-5-shooter.md#gesicht-augen-haare-2026-12-24) | 0014 |
| Weiche Sonnenschatten auf Figuren, Bremsen vor Hindernissen, aufrechter Stand (2026-12-24) | [Stand](3d/3d-5-shooter.md#schatten-bremsen-haltung-2026-12-24) | 0014 |
| Schuhe und feine Oberflächen (2026-12-23): Gang auf Absätzen und in Stiefeln, Normalkarten für Haut und Stoff | [Stand](3d/3d-5-shooter.md#schuhe-und-feine-oberflächen-2026-12-23) | 0002 |
| Auftrieb neben dem verdrängten Wasser (2026-12-23): Körper schwimmen auch mit `with_inertial_flow`, Widerstand wächst mit dem Quadrat der Geschwindigkeit | `knorke-physics` | 0037 |
| Skelett-Animation (2026-12-21): `knorke-animation` mit Skelett, Clips, Überblenden und CPU-Skinning; die Wachen im Schießstand stehen, laufen, zielen, schießen und fallen damit | [17.4](#174-animation), [Stand und Test](3d/3d-5-shooter.md) | – |
| Figuren aus GLB-Dateien (2026-12-21): `knorke-mesh/2` – `knorke-assets` liest Skin, Gelenke und Animationen (`Mesh::rig`, `MeshPart::skin`); der Schießstand nimmt `models/guard.glb` statt der eingebauten Figur (`View::with_figure`) | [17.4](#174-animation), [Stand und Test](3d/3d-5-shooter.md) | 0028 |
| [Reaktionen auf Berührung](3d/touch.md) (2026-12-27): Mimik mit Brauen und schattiertem Mund, Ausdruck der Überwältigung, Schutzbewegung, Atemhub, Armbewegungen zum Ausbalancieren, gedämpftes Zittern, Gleichgewicht, Finger, Schlucken, Nasenflügel, Haut, Pupillen, Ermüdung, individuelle Profile sowie Atempausen mit gehaltenem Brustkorb, zeitversetztem Kiefer und Lidschluss, zweispurige Atem- und Stimmwiedergabe mit individuellen Profilen und lokaler Sample-Aufbereitung im Spielplatz | `knorke-animation`, `knorke-figure`, `knorke-integration`, `knorke-range` | 0032 |
| 3D-Berührung (2026-12-27): [Kontaktlast, Dreiecke und Gelenke](3d/touch.md), im Spielplatz für die gesteuerte Figur | `knorke-integration` mit `touch`, `knorke-physics`, `knorke-figure`, `knorke-range` | 0001, 0033 |
| Gefühl bei Berührung (2026-12-27): das ganze TouchLab-Modell mit Erregungsverlauf als Baustein, darüber `Feeling`/`Reaction` für Spiele; im Spielplatz zeigt das Gesicht der Figur, was Schläge auslösen (`knorke_range::nerves`). [Lokale Klangbanken](3d/touch.md#eigene-stimmen) über F9, drei Reaktionsprofile über F10, [Kopf und Nacken mit gemeinsamer Blicksteuerung für zwei Kameras](3d/touch.md#kopf-und-blick-in-der-seitenansicht), [Lid- und Kieferbewegung, Gewichtsverlagerung und zunehmendes Atemtempo bei Annäherung](3d/touch.md#übergänge-bei-augen-und-mund), Atemantrieb, getrennte Handbewegungen, lokale Nasenbewegung und räumlicher Ton | `knorke-touch`, `knorke-range` ([17.18](#1718-allgemeine-simulationsbausteine-und-touchlab-port-2026-12-03)) | 0010, 0011 |
| Mausrad (2026-12-24): `InputEvent::MouseWheel` vom Host, Summe je Tick in `InputState::wheel`; Verbraucher ist PhysiX (stufenloser Zoom) | `knorke-input`, `knorke-host` | 0022 |
| Schießstand als zweites Spiel (3D-5 Weg A und B, 2026-12-20): `knorke-range` mit Laufen, Mausblick, Schüssen, Marken und Funken im Hof aus virtualisierter Geometrie, Wachen, die zurückschießen; `Host::capture_mouse`, `InputEvent::MouseMove` | [Stand und Test](3d/3d-5-shooter.md) | 0021, 0031 |
| Taumeln und weicher Sturz (2026-12-26): Die Figur macht nach einem Stoß Schritte und fängt sich oder fällt; Gelenke bremsen weich, Hände und Arme schützen den Kopf ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation`, `knorke-figure` | – |
| Schreck und Warten (2026-12-26): ducken und Kopf schützen bei naher Explosion, Stirn wischen und Ausschau halten beim Herumstehen, Bewegungen aus Text erzeugt ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-figure` | – |
| Füße auf Steinen und Schrägen (2026-12-26): Sohle liegt auf, Hüfte und Knie gleichen aus, der Rumpf neigt sich; Station „Steinpfad“ ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation` (`Tread`), `knorke-range` | – |
| Hand an jede Körperstelle (2026-12-26): 27 Stellen, an der Haut jeder Figur ausgemessen; Rumpf und Knie beugen sich so weit wie nötig, die Schulter geht mit; Übungsreihe auf Taste 9 ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation` (`Goal`, `Poser::reach`), `knorke-figure` (`Spot`) | – |
| Aufheben und Tragen (2026-12-26): hingehen, bücken, zugreifen, heben; Griff und Lage folgen aus der Größe des Dings, ob Stange, Kiste oder Ball ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-range` (`play::carry`), `knorke-animation` (`Goal::Thing`) | – |
| Kisten heben nach Gewicht (2026-12-26): Hocke, Griff unter die Kante, hochdrücken, an der Brust tragen und zurücklehnen; zu Schweres bleibt stehen ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-range` (`play::carry`), `knorke-animation` (`Poser::lean`), `knorke-figure` (`steer::leans`) | – |
| Weiches Gewebe gibt unter Druck nach (2026-12-27, [3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-scene3d` (`Press`), `knorke-render3d`, `knorke-animation` (`Wobble`), `knorke-figure` | – |
| Hüfte als weiches Gewebe für jede Beinstellung, enger Stoff faltet sich, wo er gestaucht wird (2026-12-27, [3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-figure` (`hips`, `tools/hips.py`), `knorke-render3d` | – |
| Beweglicher Fuß: Sohle kippt flach, Zehen knicken ab (2026-12-27, [3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation` (`give_toes`, `Tumble`) | – |
| Yoga-Haltungen, Körperteile liegen auf statt einzudringen (2026-12-26, [3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation` (`Poser`, `Stance`), `knorke-figure` (`moves::yoga`) | – |
| Aufstehen aus der echten Lage (2026-12-26): der Weg nach oben beginnt mit der Haltung, in der die Figur liegt ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-animation` (`Tumble::stance`), `knorke-figure` (`Actor::lies`) | – |
| Hindernisse, Rutschiges, Rempler (2026-12-26): duckt sich von selbst unter Balken, breitet auf Eis, schmalen Balken und nach einem Rempler die Arme aus, legt beim Schieben die Hände an ([3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24)) | `knorke-range` (`play::carry`, `Among::low`), `knorke-figure` (`Steer::steady`) | – |
| Bewegungen prüfen und reparieren (2026-12-26): `judge` misst Rutschen, Schweben, Zittern; `smooth`, `plant`, `follow` beheben es; Beispiel `motions` gibt Zahlen und Bilderbogen aus. Für Bewegungen von KI ([Auswertung](3d/animation-videos.md)) | `knorke-animation`, `knorke-figure` | – |

Entscheidungen aus Gesprächen:
- Sagax und Chiaro werden **erst nach den Grundlagen** umgebaut.
- Chiaro wird **später in Rust neu gebaut** (`knorke-lighting`). Die Chiaro-Pfade mit eigenem Submit/Present/Readback werden nicht übernommen (ADR 0002). Ob der Vergleichs-Spike mit dem C++-Chiaro (Weg A, Abschnitt 5) noch nötig ist, ist offen.
- **Browser als Auslieferungsziel offen** (ADR 0040, 2026-12-13). Die Festlegung vom 2026-11-23 ist für den Vergleich in 17.19 aufgehoben. WASM als Prüfziel und mögliche Mod-Schnittstelle bleibt davon unabhängig.
- Kompatibilität zu Sagax-Ergebnissen ist in Phase 0 nicht nötig; nach dem Sagax-Umbau sind Seed-Ableitung und Fingerprint eingefroren.
- Abhängigkeiten der Basis-Crates sind geschlossene Listen: `knorke-types` keine, `knorke-math` nur `bytemuck`/`mint`/`knorke-types`/`libm`, `knorke-observe` und `knorke-replay` nur `knorke-types`, `knorke-exec` nur `rayon`.
- Chiaros Rust-Neubau kommt als **eigene Crate `knorke-light2d`** (mit `knorke-gpu`, `knorke-post`); GPU ist der Hauptweg, das CPU-Licht wird eingefroren (ADR 0014, ersetzt ADR 0013 §9).
- Befund Rayon: Aufrufe von außerhalb des Pools allozieren in Rayons Scheduler (ein Block pro 63 Aufträge). Unser Code alloziert nicht. Frames deshalb mit `Rayon::install` im Pool laufen lassen (ADR 0008).

## 17. Backlog: Ideen, Konzepte und noch fehlende Grundlagen

**Pflegeregel:** Jede neue Idee, jedes Konzept und jede vertagte Entscheidung kommt hierher, mit Status. Status: **offen** (noch nicht entschieden), **geplant** (Phase/Auslöser bekannt), **vorbereitet** (Grundlage existiert), **verworfen** (mit Grund). Erledigtes wandert nach Abschnitt 16.

### 17.1 Querschnitt – aus der Architekturdiskussion

| Idee | Status | Auslöser / nächster Schritt |
|---|---|---|
| **Snapshot/Restore des Simulationszustands** (Replays, Rollback-Netcode, Time-Travel-Debugging) | erledigt (Abschnitt 16, ADR 0010) | beim Sagax-Umbau: jedes neue Modul implementiert `Snapshot` |
| **Task-Graph-Scheduler** (Systeme nach Lese-/Schreibzugriff parallel) | geplant | ADR 0009; die feste Tabelle (`run_systems`) reicht, bis ein Tick gemessen parallel lohnt |
| **Wachmann-Szene mit Bild**: `guard_scene` über die Laufzeit zeichnen (GPU-2D-Licht, Phasen „Render vorbereiten“/„Render“ aus ADR 0009) | erledigt 2026-11-25 (Abschnitt 16) | – |
| **Licht beeinflusst Wahrnehmung**: der Wachmann sieht in `guard_scene` unabhängig vom gezeichneten Licht; `SenseMap::light` aus den Lichtern der Szene speisen (CPU-Seite, deterministisch, nicht von der GPU zurücklesen) | offen | sobald Schleichen im Dunkeln gespielt werden soll |
| **Leistung der Medium-Lichtstreifen**: Szene `shafts` ist in Knorke in drei von drei Läufen langsamer als in Chiaro (Median etwa +34 %, bei ±25 % Streuung pro Seite; Messwerte in `docs/chiaro-port/ABLAUF.md`, 2026-11-25) | offen | Pässe und Zielwechsel im Polar-/Scatter-Pfad gegen Chiaro zählen, dann messen |
| **Chiaro-Port: Medium, Rauch, Ringlicht** (P12, P21, P29, P30, Medium-Draw, vier Medium-Szenen) | erledigt 2026-11-25, alle bitgleich (Protokoll in `docs/chiaro-port/ABLAUF.md`) | Abschluss „Ende“ erledigt 2026-11-27 (Kelvin, Wolken-Helfer, Muster-Warnungen nachgezogen; C++-Chiaro archiviert). Rest für später: D3D12/MSL, Damage-Grade/Arcade-CRT/CRT-Krümmung |
| **2D-Licht grundsätzlich neu denken** (Manuel, 2026-11-25): `knorke-light2d` war mit ~29 000 Zeilen plus ~6 000 Zeilen HLSL zu groß; Radiance Cascades (17.11 Nr. 6) als Kern verworfen | erledigt 2026-11-27 (Beleg: ADR 0019 angenommen, Lichtzeilen L1–L7 umgesetzt, Chiaros Schatten-Weg und Distanzfeld gelöscht; Abschnitt 16, 17.13) | – |
| **Füllpfad des Software-Renderers**: nach der Beschleunigung bleiben ~11 ns pro geschriebenem Pixel (Vermutung des Agenten: Division `1/inv_z` und getrennte Speicherungen in mehrere `Vec` mit Grenzprüfungen); `begin`/`end` kosten bei 640×360 allein ~3 ms | offen | nur mit Profil und Messung (`--bench render`) |
| **Fenster und Echtzeit-Host**: die Szene läuft offscreen und schreibt PNGs; Gerät und Shader-Pack kommen noch aus `knorke_gpu::test_support` | erledigt 2026-11-28 (ADR 0022 angenommen, Schritte 1–8: Regeln, `knorke-input`, `knorke-host` mit Fenster, Uhr, Ereignissen, Gerät, Swapchain, Shader-Paket; Stealth-Hof im Fenster mit Pfeiltasten, Beispiel `stealth_yard`; `--record`/`--replay` mit `verify` und Szenen-Kennung; Ton mit Feature `audio`) | – |
| **`knorke-scene` und Agenten-CLI** (Phase 3): Szene als Daten statt als Rust-Code, `discover`/`inspect`/`mutate`/`validate`/`execute` | Stufe 1 erledigt 2026-11-25 (Abschnitt 16, ADR 0018) | – |
| **Agenten-Ebene Stufe 2**: `render` als Operation (Bild aus der Kommandozeile) | erledigt 2026-11-25 (Abschnitt 16, ADR 0018) | – |
| **Agenten-Ebene Stufe 3**: `query`/`observe`/`verify`, Replay-Operationen, Agenten-Skript als ein Batch, MCP-Adapter; Bild auf D3D12/Metal (heute nur Vulkan, weil das Paket SPIR-V ist) | geplant | nach dem Abschluss des Chiaro-Ports |
| **Profile melden sich an** (Capability-Manifest, ADR 0004): `knorke-agent` kennt fest das Profil `stealth` | offen | mit dem zweiten Profil |
| **Szenen-Kennung im Replay-Kopf**: ein Snapshot passt nur zu der Szene, aus der die Simulation gebaut wurde; heute prüft `restore` nur Zahl der Wachen und Positionen | erledigt für das Stealth-Profil (2026-11-28, ADR 0022 Schritt 6: `stealth::replay_header`/`read_replay`); andere Profile offen | mit `replay.verify` als Agenten-Operation |
| **Prefabs, Assets, Referenzen zwischen Entities, Schema-Migration** in `knorke-scene` | offen | sobald eine zweite Szene sie braucht |
| **Agent ändert laufende Simulation** (Hot-Reload am Sync-Punkt statt Neubau pro `execute`) | offen | mit einem interaktiven Host |
| **Pipelining** Simulation Tick N+1 ∥ Render Frame N | geplant | nach erstem Vertical Slice messen |
| **Handle-Reservierung aus parallelen Chunks** (atomarer Zähler in `Slots`) | offen | sobald ein System parallel spawnt |
| **Gemeinsamer Raum-Index** (Broadphase/Spatial Hash für Navigation, Wahrnehmung, Culling, Audio) | offen | wenn zwei echte Module ihn brauchen |
| **Frame-/Render-Graph** (Pässe mit deklarierten Ressourcen) | teils erledigt: Pass-Plan für das 2D-Licht (ADR 0017, `knorke_light2d::stages::pass_plan`); ein allgemeiner Graph in `knorke-gpu` bleibt geplant | ADR 0002; allgemeiner Graph erst mit einem zweiten Verbraucher (3D, 17.14) |
| **GPU-getriebenes Rendering** (Culling/Sortierung per Compute) | offen | nach Identifikation der Grafikbibliothek; SDL3-GPU hat Compute |
| **GPU-Timings** | offen | SDL3-GPU-Möglichkeiten prüfen (ADR 0007) |
| **Hot-Reload** von Assets, Shadern, Parametern | geplant | mit `knorke-scene`, Anwendung an Sync-Punkten |
| **Entity-Relationen** („Kind von“, „zielt auf“) als eigene Struktur | offen | bei Bedarf in KI/Szenengraph |
| **Kleines Asset-System** (Einschätzung A2): PNG und WAV über Asset-IDs aus einem Ordner, genaue Schreibweise auf allen Systemen, synchron beim Start, Diagnosen `knorke.assets.*` | erledigt 2026-11-28 (Beleg: ADR 0023 angenommen und umgesetzt, `knorke-assets`, Abschnitt 16; eigener WAV-Leser, IDs aus Dateinamen) | – |
| **Asset-System** (asynchrones Laden, Referenzzählung, Streaming) | geplant | Phase 3 mit `knorke-scene`, baut auf den IDs aus ADR 0023 auf |
| **Frame-Scratch-Allocator** | offen | nur wenn Messungen zeigen, dass Host-Puffer nicht reichen |
| **`knorke-abi`** (`repr(C)`-Slice-/Strided-Views für C/C#/WASM) | offen | erster FFI-Verbraucher |
| **Billigere Profiling-Uhr** (heute 68 ns pro Scope) | offen | wenn feinere Scopes gebraucht werden |
| **Lokale Verifikation Linux/WASM** | WASM erledigt (Node/V8 über `xtask/wasi-run.mjs`, gleicher Fingerprint); Linux/ARM offen | WSL-Ubuntu hat kein Rust; bis dahin prüft nur die CI |
| **Prüfsummen günstiger** (gemessen +10 % bei Prüfsumme jeden Tick in der Fingerprint-Welt; ein früherer Einzelwert von +22,6 % ließ sich nicht wiederholen) | offen | inkrementell pro Modul oder nur geänderte Abschnitte, falls `checksum_every = 1` im Alltag gebraucht wird |
| **Agenten-Transaktionen über `CommandBuffer::pending()`** validieren | vorbereitet | Phase 3/5 |
| **`RandomState` über `HashMap::default()`, `collect()`, `HashMap::from`** entging Clippy | erledigt (Abschnitt 16, ADR 0003) | `HashMap`/`HashSet` sind als Typen verboten; alle vier Formen werden gemeldet |
| **Hash-Map-Iterationsreihenfolge plattformübergreifend** nicht festgelegt | erledigt durch das Typverbot (ADR 0003) | – |
| **Schnelle Schlüssel-Tabelle für Simulationscode** (`BTreeMap::get` kostet bei 1 Mio. Einträgen 236–430 ns, eine Hash-Map 21–37 ns) | offen | erst bei gemessenem Bedarf: Lookup-Map ohne Iteration (Hash-Map hinter einer Schnittstelle, die keine Reihenfolge preisgibt) oder der gemeinsame Raum-Index |
| **`ColumnMut` parallel beschreiben** (`project_mut` lässt sich nicht in Chunks teilen; `for_each_chunk_mut` braucht `&mut [T]`) | offen | erstes Modul, das Ergebnisse parallel direkt in Host-Structs schreiben will; bis dahin Host-Puffer als Slice |
| **2D-Raster als geliehene Sicht** (`Grid<T>`: Breite, Höhe, Schrittweite) für Navigation, Wahrnehmung, Lighting | offen | sobald zwei Module dasselbe Raster lesen; Sagax `CellMap` ist ein Query-Trait, kein Massendaten-Vertrag |
| **Rechnen mit `At<S, V>`** (`At + At`, `map`) fehlt; Module greifen auf `.value`/`.raw()` zu | offen | mit dem ersten Fachmodul entscheiden, welche Operationen raumtreu sind (Punkt − Punkt = Vektor) |
| **`Seed::derive` vermischte Seed und Stream linear** | erledigt (Abschnitt 16, ADR 0003): zwei Mischrunden | eingefroren mit dem Sagax-Umbau; die KI-Module nutzen `Seed::derive` statt `sagax_core::mix` (ADR 0012) |
| **`normalize_or_zero` mit fester Schwelle** (`len > f32::EPSILON`): in Welten mit sehr kleinen Einheiten werden kurze Vektoren zu Null; ab ~1,8e19 läuft `length_squared` über | offen | Schnitt-Tests sind schon maßstabsunabhängig; hier erst mit einem Verbraucher ändern (ändert Simulationsergebnisse) |
| **Snapshot-Längen bei nullgroßen Elementen** (`Vec<()>` mit Länge 2³² kostet beim Lesen Milliarden Schleifendurchläufe ohne Daten) | erledigt 2026-11-30 – `SnapshotValue::MIN_ENCODED_LEN`, `Reader::check_len` lehnt Längen ab, die nicht in die restlichen Bytes passen; Elemente ohne Daten höchstens `Reader::MAX_EMPTY_ELEMENTS` (2²⁴), sonst `knorke.types: …` (Test `crafted_lengths_are_rejected_without_looping`) | – |
| **`minimize` kopiert den Start-Keyframe pro Kandidat** (`filtered` klont den Startzustand) | offen | bei großen Welten: Kandidat als Sicht auf das Original statt als eigenes Log |
| **`ProgressWatch` nach `seek`/Rollback** (gemerkter Tick liegt in der Zukunft, Meldungen bleiben bis dahin aus) | erledigt 2026-11-30 – ein gemerkter Tick nach dem beobachteten gilt als Rücksprung und beginnt neu, ohne Zutun des Hosts; dazu `ProgressWatch::clear` (Test `progress_watch_survives_going_back_in_time`) | – |
| **Snapshot-Vertrag in eigene Crate** | verworfen (vorerst) | Begründung ADR 0001 §5; neu bewerten, wenn Kompression oder Migration alter Versionen dazukommt |
| **Zu früh vorhanden** (kein Verbraucher): `Mat4`, `mint`-Feature, Bildheuristiken ohne Capture, `ScopedThreads` (0,8–0,95 ms Fork-Join-Overhead) | offen (Einschätzung) | behalten, solange sie nichts kosten; beim ersten Verbraucher prüfen, ob die Form passt |
| **Lizenz** | erledigt: `MIT OR Apache-2.0`, `LICENSE-MIT` + `LICENSE-APACHE` | gleiche Lizenz wie Sagax; Chiaro ist zlib (beim Übernehmen von Code Hinweis erhalten) |
| **C-Schnittstelle von pixelraum** (`capi.rs`, `include/pixelraum.h`) | erledigt 2026-11-28 (Beleg: ADR 0024, `bindings/knorke-pixel-c` mit der `pr_*`-API; Wizardry 7 läuft darauf, Abschnitt 16, 17.14). Offen: `knorke-abi` als allgemeine Form | mit `knorke-abi` (C-ABI-Views, 17.1) |
| **Lineares Licht im Software-Renderer** (Texturen → linear, Licht/Nebel linear, sRGB einmal am Ende) | erledigt (Abschnitt 16, ADR 0013 §6) | 51 Golden Images neu erzeugt; Tabellen liegen in `knorke-render/src/srgb.rs` statt in `knorke-math` (Verschieben offen); Frame ~10–20 % langsamer, auf belastetem Rechner gemessen – auf ruhigem Rechner nachmessen; Textur-Decode beim Shading statt beim Laden, weil der G-Buffer 8-Bit-sRGB speichert |
| **Golden Images plattformübergreifend** (heute nur Windows/x86-64 belegt; `sin`/`cos`/`tan`/`atan2`/`log2` aus `std` im Renderer) | offen | CI-Lauf auf Linux/ARM; bei Abweichung `det`-Varianten oder Golden Images pro Plattform (ADR 0013 §5) |
| **Band-Liste in `end_lit` mit `threads > 1`** (eine Allokation pro Frame; seriell 0) | offen | wiederverwendbare Bandstruktur, sobald `Parallel` geliehene Teilslices ohne `Vec` verteilen kann (vgl. „`ColumnMut` parallel beschreiben“) |
| **pixelraum-Beispiele** (`examples/demo.rs`, C-Beispiel) nicht migriert | offen | mit dem ersten Knorke-Beispielprogramm |
| **MSRV 1.88 nicht mit echter Toolchain geprüft** (lokal nur über Clippy `incompatible_msrv`, 0 Meldungen) | offen | erster CI-Lauf des `msrv`-Jobs |

### 17.2 Linux und weitere Plattformen

**Stand:** Alle Basis-Crates sind reines Rust ohne Plattformcode; `cargo check` für `x86_64-unknown-linux-gnu` läuft, CI baut Windows und Linux.

| Thema | Status | Was es braucht |
|---|---|---|
| Fenster, Eingabe, GPU, Audio auf Linux | vorbereitet | SDL3 abstrahiert das (Vulkan auf Linux, D3D12 auf Windows, Metal auf macOS); Shader pro Backend (SPIR-V/DXIL/MSL) – Chiaro erzeugt alle drei bereits |
| GPU-Tests auf Linux | offen | Chiaro hat keine Linux-Tests (Inventur); CI braucht einen Software-Vulkan-Treiber (lavapipe) für Headless-Bildtests |
| **Plattformübergreifender Determinismus** | **erledigt (ADR 0011)**, CI-Lauf auf Linux/macOS-ARM/WASM steht aus | Außer `sqrt` sind `f32::sin/cos/powf/exp` nicht garantiert bitgleich zwischen Plattformen und Bibliotheken. Für deterministische Pfade (Simulation, Netzwerk, Replay zwischen Rechnern): Ganzzahl/Fixpunkt (Sagax-Stil) oder eigene plattformunabhängige Implementierungen (z. B. `libm`). Entscheidung als ADR vor Netzwerk und Replay |
| Dateipfade/Assets | erledigt 2026-11-28 (ADR 0023: genaue Schreibweise, `/` als Trenner, `AssetId` statt Pfaden) | – |
| Steam Deck, ARM (aarch64, macOS) | offen | CI-Matrix erweitern, sobald GPU-Code existiert |

### 17.3 Stabiles Netzwerkspiel

Zwei Modelle, beide brauchen dieselben Grundlagen:

- **Deterministischer Lockstep / Rollback** (Kampfspiele, RTS): nur Eingaben werden übertragen; jede Maschine simuliert identisch, bei Abweichung zurückspulen und neu simulieren.
- **Server-autoritativ mit Replikation und Vorhersage** (Action, Koop): Server simuliert, Clients sagen voraus und korrigieren.

| Grundlage | Status | Bemerkung |
|---|---|---|
| Fester Tick, Seeds, stabile Hash-Reihenfolge | vorhanden | ADR 0003, 0008 |
| Eingaben als Commands | vorbereitet | `CommandBuffer` – Netz-Eingaben sind Commands mit Tick |
| Bitgleich unabhängig von der Thread-Anzahl | vorhanden | Vertragstest |
| **Plattformübergreifend bitgleiche Mathematik** | erledigt (ADR 0011) | 17.2 – Voraussetzung für Lockstep/Rollback zwischen Windows und Linux |
| **Snapshot/Restore pro Modul** | erledigt (ADR 0010) | Netz-Rollback nutzt denselben Vertrag |
| **Zustands-Prüfsumme pro Tick** (Desync-Erkennung) | erledigt (ADR 0010) | pro Modul-Abschnitt; plattformübergreifend erst mit 17.2 |
| Netzwerk-IDs (über Maschinen stabile Entity-Identität) | offen | eigener Typ neben Authoring-ID und Runtime-Handle (ADR 0001 §7) |
| Delta-Kompression, Interessenbereiche (wer sieht was) | offen | baut auf `Revision`, `BitSet` und Raum-Index auf |
| Transport (UDP, Zuverlässigkeit, Verschlüsselung) | offen | eigenes Modul `knorke-net`, außerhalb der Simulation |

### 17.4 Animation

| Thema | Status | Bemerkung |
|---|---|---|
| Zeit: Tick + Interpolationsfaktor pro Frame | vorbereitet (`FixedStep::alpha`, `Frame::alpha`) | ADR 0003/0009; Animation läuft in „Render vorbereiten“ |
| Sprite-/Frame-Animation, Kurven, Easing | offen | deterministisch, wenn Gameplay davon abhängt; erst bei einem Verbraucher |
| Gameplay-Ereignisse aus Animationen (Treffer-Frame, Schritt) | vorbereitet | als `EventQueue`-Events |
| Skelett-Animation in 3D, Überblenden | erledigt 2026-12-21 (Manuel: vor dem Licht) | Crate `knorke-animation`: `Skeleton`, `Clip`, `Animator` mit Überblenden, `skin` (bis vier Gelenke je Punkt) auf der CPU in ein `Mesh`. Ein Weg für CPU- und GPU-Renderer und für Schatten. Rechnet mit `knorke_math::det`. Verbraucher: die Wachen in `knorke-range` |
| Skelett und Clips aus GLB laden | erledigt 2026-12-21 (Manuel: vor den Sonden) | Format `knorke-mesh/2` (ADR 0028): `Folder::mesh` liefert `Mesh::rig` (Gelenke, Clips) und `MeshPart::skin` (bis vier Gelenke je Ecke). Gelenke bewegen sich starr; eine einheitliche Skalierung über dem Skelett wird eingerechnet. Abgelehnt mit Grund: zweiter Skin, ungleiche oder animierte Skalierung, `STEP`/`CUBICSPLINE`, Animation auf Knoten ohne Gelenk, JPEG-Texturen. Verbraucher: `shooting_range` lädt `models/guard.glb`. Praxistest mit den Khronos-Beispielen `Fox`, `RiggedFigure`, `RiggedSimple` (laden und spielen ab), `CesiumMan` (JPEG) und `BrainStem` (Knoten-Animation) werden mit Grund abgelehnt |
| Kleidung wechseln: Körper, Kleidung und Haare als getrennte Dateien | geplant (Format `knorke-figur/1` mit Figure abgestimmt 2026-12-22, Leser offen) | [Figurenformat](3d/figurenformat.md). Zuerst: ein enges und ein loses Stück aus Figure laden, im Spiel wechseln, verdeckte Haut ausblenden. Probe mit fertiger MakeHuman-Kleidung (CC0) gelungen |
| Figuren aus der eigenen 3D-Pipeline mit Skelett | offen | `mv-3dgen` (TRELLIS) liefert Meshes ohne Skelett. Ein Skelett braucht heute Blender oder einen Auto-Rigger; Wahl offen |
| Vertexfarben für Figuren | erledigt 2026-12-22 | der Schießstand mittelt sie je Dreieck ([Praxistest](3d/3d-5-shooter.md#praxistest-mit-einer-echten-figur-2026-12-22)) |
| JPEG-Texturen für Figuren | offen | viele fertige Modelle haben JPEG; `knorke-assets` liest nur PNG (ADR 0023) |
| Glatte Schattierung für Figuren (Normale je Punkt) | erledigt 2026-12-22 | [3D-3 C13](3d/3d-3-gpu-licht.md#c13-figuren) |
| Skinning auf der GPU | erledigt 2026-12-22 | [3D-3 C13](3d/3d-3-gpu-licht.md#c13-figuren) |
| Schwingende Haare, Kleidung mit Falten | erledigt 2026-12-22 | [Kleidung und Haare](3d/3d-5-shooter.md#kleidung-und-haare-2026-12-22) |
| Kleidung sticht nirgends mehr durch | erledigt 2026-12-23, Rest offen | `Cloth` trennt feine Haut und grobe Stoffdreiecke nach DAT (17.11), ohne Netz. Durchstechende Fläche rund ein Viertel von vorher, Messwerte in [3D-5](3d/3d-5-shooter.md). Rest: Saum und Bund bei schnellen Bewegungen; dafür im Bild die verdeckte Haut nach innen ziehen. |
| Kleidung in Extremfällen | erledigt 2026-12-23 | Handstand und Gebläse von unten, Einzelheiten in [3D-5](3d/3d-5-shooter.md). Stoffrechnung dabei schneller als vor der Hautprüfung |
| Stoffrechnung auf mehrere Kerne verteilen | erledigt 2026-12-23 | Die Suchen laufen über `Parallel`, ein Stück Stoff kostet rund ein Drittel weniger ([3D-5](3d/3d-5-shooter.md)). Offen: die Fadenrechnung, sie ist jetzt der größte Rest |
| Spielbare Figur als Baustein | erledigt (2026-12-23) | `knorke-figure` mit Puppe und 236 Bewegungen, siehe [Stand](3d/3d-5-shooter.md#standardfigur-2026-12-23). Offen: Bewegungen und Outfits im laufenden Spiel neu laden; auf der Stelle drehen, kriechen. Quellen geprüft: Mesh2Motion (CC0) genommen, enthält viele Bewegungen von Quaternius; KayKit (CC0) frei nur mit 6 Gelenken ohne Knie; 100STYLE (CC BY 4.0, Namensnennung) nicht nötig; LaFAN1 und Bandai Namco nur nicht-kommerziell |
| Eckige Schatten auf Figuren | erledigt (2026-12-24) | Ursache waren vor allem die Punkte der Schattenkarte, siehe [Stand](3d/3d-5-shooter.md#schatten-bremsen-haltung-2026-12-24). Offen: dasselbe für Boden und Wände (heute gleich der CPU) und für Taschenlampe und Punktlichter |
| Aufrecht stehen | erledigt (2026-12-24) | [Stand](3d/3d-5-shooter.md#schatten-bremsen-haltung-2026-12-24) |
| Brustbewegung | erledigt (2026-12-23) | Feder an den Brustgelenken, drei BHs, siehe [Stand](3d/3d-5-shooter.md#brust-bewegt-sich-mit-2026-12-23). `support` ist mit Figure abgestimmt, aber noch in keinem Stück des Exports. Offen: Arme drücken nicht darauf |
| Rennen gegen eine Kiste | erledigt (2026-12-24) | bremst vorher ab, [Stand](3d/3d-5-shooter.md#schatten-bremsen-haltung-2026-12-24) |
| Dreiecke in den dunklen Ecken runder Netze | erledigt (2026-12-24) | [Stand](3d/3d-5-shooter.md#nacht-taschenlampe-glatte-abdunkelung-2026-12-24) |
| Kinolicht: Nebel mit Lichtstrahlen, automatische Belichtung, unscharfer Hintergrund | erledigt 2026-12-24 (Auftrag Manuel): Dunst (3D-3 C16), Belichtung und Unschärfe (3D-3 C17) | Abnehmer `stroll` und Schießstand; 17.20 A6, A8, A9 und Tiefenunschärfe. Abnahme: Strahl der Taschenlampe und der Sonne in der Luft sichtbar, Schatten schneiden ihn; Kosten gemessen |
| Kleidung, die Licht zurückwirft oder selbst leuchtet | erledigt 2026-12-24 (Auftrag Manuel), [3D-3 C18](3d/3d-3-gpu-licht.md#c18-reflexstoff-und-leuchtstoff) | Abnehmer `stroll`. Reflexstoff wirft das Licht der Taschenlampe zum Auge zurück, Glanzstoff spiegelt, Leuchtstoff ist auch im Dunkeln hell; 17.20 A16. Abnahme: im Dunkeln leuchtet der Streifen nur im Lampenlicht, der Leuchtstoff immer |
| Lebendigere Welt: Spiegelungen von Bewegtem, Licht je Ort, Decals | erledigt 2026-12-24 (Auftrag Manuel): Spiegelungen erledigt ([3D-3 C19](3d/3d-3-gpu-licht.md#c19-spiegelungen-von-bewegtem)), Licht je Ort erledigt ([3D-3 C20](3d/3d-3-gpu-licht.md#c20-licht-je-ort)), Spuren erledigt ([3D-3 C21](3d/3d-3-gpu-licht.md#c21-spuren-auf-flächen)) | 17.20 A4, A11, A12 |
| Treffermodell | erledigt 2026-12-24 ([Stand](3d/3d-5-shooter.md#treffermodell-2026-12-24)), Schritt 3 von 3 | Faust, Ball, Auto gegen Figur: je nach Wucht und Trefferstelle zucken, taumeln mit Ausfallschritten, in die Knie gehen, fallen, wegschleudern. Mit Reflexen: Hände fangen den Sturz ab, Arme schützen den Kopf; nicht wie ein Sack. Baut auf `knorke_animation::tumble` auf |
| Gruselstimmung und Horror-Beleuchtung mit Nebel | erledigt 2026-12-24 (Auftrag Manuel) | `View::dread`; Geräusche (Wind, Brummen, Knistern, Herzschlag) und Zonen (`view::Haunts`) erledigt 2026-12-24 |
| Sonniger Badestrand mit weitem Meer und realistischen Wellen | erledigt 2026-12-24 (Auftrag Manuel) | Beispiel `beach`, `Options3d::sea` und `sky` |
| Fußspuren, nasse Kleidung, Spritzer | erledigt 2026-12-24 (Auftrag Manuel) | allgemein in Knorke: `knorke_figure::trace`, `MeshDraw::wet`, `Burst`, `Stain::dent` ([3D-3 C24](3d/3d-3-gpu-licht.md#c24-nässe-und-spritzer)) |
| Schwimmen: Wellen schieben und tragen die Figur | erledigt 2026-12-24 (Auftrag Manuel) | Wasser in `knorke_scene3d::sea::Moment`, Bewegung in `knorke_figure::stroll` ([3D-5 Badestrand](3d/3d-5-shooter.md#badestrand-2026-12-24)) |
| Tauchen mit Unterwasser-Ansicht, Brecher werfen um, Haare und Stoff schweben im Wasser, Sprühnebel | erledigt 2026-12-24 (Auftrag Manuel) | [3D-5 Badestrand](3d/3d-5-shooter.md#badestrand-2026-12-24), [3D-3 C23](3d/3d-3-gpu-licht.md) |
| Luftblasen, Atem, Kamera durch die Wasserlinie, Kraft der Wellen nach Messungen | erledigt 2026-12-24 (Auftrag Manuel) | [3D-5 Badestrand](3d/3d-5-shooter.md#badestrand-2026-12-24) |
| Wasser spritzen: Strahlen, Wucht, Pfützen | erledigt 2026-12-25 (Auftrag Manuel) | [3D-5 Wasserstrahlen](3d/3d-5-shooter.md#wasserstrahlen-2026-12-25) |
| Kleidung wird dort nass, wo Wasser trifft: liegt enger an, scheint leicht durch | erledigt 2026-12-25 (Auftrag Manuel) | [3D-5 Nasse Kleidung](3d/3d-5-shooter.md#nasse-kleidung-2026-12-25); ohne Glättung, blickdicht nur über echter darunterliegender Kleidung |
| Nasse Röcke und Umhänge hängen schwerer, nasse Haare auch | erledigt 2026-12-25 (Auftrag Manuel) | [3D-5 Nasse Kleidung](3d/3d-5-shooter.md#nasse-kleidung-2026-12-25): `Cloth::soak`, `Swing::soak` |
| Zähe Flüssigkeiten (Schleim) verspritzen | erledigt 2026-12-25 (Auftrag Manuel) | [3D-5 Schleim](3d/3d-5-shooter.md#schleim-2026-12-25); offen: Fäden beim Gehen, klebender Schleim auf beweglichen Körpern, Durchscheinen, Geräusch |
| Kraulen, Stoß der Wellenfront | offen (2026-12-24) | Grenzen des Schwimmens |
| Einzelhaare nah an der Kamera, sonst Haarflächen | erledigt 2026-12-25 (Auftrag Manuel) | Knorke legt sie selbst über jede Frisur ([3D-3 C25](3d/3d-3-gpu-licht.md#c25-einzelhaare)) |
| Einzelhaare aus einer Datei des Figureneditors | erledigt 2026-12-25 (Auftrag Manuel) | `.haar`, Version 1; sechs Frisuren, vier davon mit Datei ([Figurenformat](3d/figurenformat.md#einzelhaare-haar)) |
| Kahle Stellen einer Frisur auffüllen, Haarschatten bei nahen Lampen | erledigt 2026-12-25 (Auftrag Manuel) | `Hairs::filled`, `LAMP_TEXEL` ([3D-3 C25](3d/3d-3-gpu-licht.md#c25-einzelhaare)) |
| Haarrichtung aus der Modell-Datei | erledigt 2026-12-25 | `_STRAND` steht in `MeshPart::strands`; Vorzeichen beliebig ([Figurenformat](3d/figurenformat.md)) |
| Kleiderschrank aus dem Figureneditor: ein Stück für jeden Körper | erledigt 2026-12-25 (Auftrag Manuel) | `.sitz`-Dateien, gerechnet in `knorke_figure::seat`; 15 Personen, 157 Stücke, 33 Frisuren, freie Auswahl im Spiel ([Figurenformat](3d/figurenformat.md#der-schrank-ein-stück-für-jeden-körper)). Offen: weite Ärmel als loser Stoff |
| Hub-Bereich mit Portalen zwischen Spielplatz, Badestrand und Schießstand | erledigt 2026-12-25 (Auftrag Manuel) | Beispiel `hub` (`knorke_range::hub`, [3D-5 Hub-Bereich](3d/3d-5-shooter.md#hub-bereich-mit-portalen-2026-12-25)): begehbare Portale + `Tab` zurück, Figur und Outfit bleiben beim Wechsel erhalten |
| Haare liegen auf Haut und engen Kleidern | erledigt 2026-12-25 | Langes Haar ging bei gehobenen Armen durch das Shirt. `Swing::step_over` nimmt jetzt auch eine grobe Hülle des Körpers (alle 3 cm ein Punkt, so weit das Haar reicht) und prüft die Mitte jedes Haarstücks; rund 1,5 ms je Bild in `figure_pictures` (i7-12700F, 2026-12-25, drei Läufe im Wechsel: 5,6–6,0 ms vorher, 7,3 ms nachher) |
| Weicher Schatten der Taschenlampe | offen (2026-12-24) | Neun Messpunkte reichen für Haare nicht. Möglich: auf runden Netzen mitteln wie `RoundSunShadow`. |
| Feine Oberflächen für Haut und Stoff | offen (Vorschlag 2026-12-23) | Normal-Maps, danach Haut, durch die Licht scheint; siehe 17.20 A16 |
| Anatomisches Lehrmodell in eigener, neutraler Ansicht | offen (Wunsch Manuel 2026-12-22) | nach der bekleideten Figur; Ebenen einzeln schaltbar; wartet auf die Datei aus dem Projekt Figure |
| Skalierung in Gelenken, Inverse Kinematik, Animationen zwischen Figuren übertragen | offen | erst bei einem Verbraucher |
| Bewegungen von KI prüfen und reparieren | erledigt 2026-12-26 (Auftrag Manuel) | `judge`, `smooth`, `plant`, `follow`, Beispiel `motions`; 23 Videos ausgewertet in [animation-videos.md](3d/animation-videos.md) |
| Taumeln, weiche Gelenke, Abfangen im Sturz | erledigt 2026-12-26 (Auftrag Manuel) | [3D-5](3d/3d-5-shooter.md#treffermodell-2026-12-24) |
| Bewegung aus Text erzeugen (Kimodo) | erledigt (2026-12-26) | [kimodo.cpp](https://github.com/localai-org/kimodo.cpp) über Vulkan auf der RX 6700 XT, 10 bis 20 s je Bewegung; Werkzeug und Anleitung im Skill `mv-animation`. Rutschen rund 2 cm, nach `--mend` höchstens 0,2 cm. Hinken misslang zweimal |
| Bewegung aus Absichten statt aus festen Aufnahmen | geplant: Regeln und Beispiele zusammen (Manuel, 2026-12-26); zuerst irgendwo hinfassen und auf Berührung reagieren | Ziele (Hand hierhin, Fuß dorthin, Blick) statt Clips. Versuch: aus Händen und Füßen Hüfte und Rumpf raten, geprüft an Bewegungsarten, die nicht zum Lernen dienten (11 000 Haltungen aus den Aufnahmen). Mittlerer Fehler Hüfte/Kopf: Körperregeln allein 11,5/14,2 cm, Beispiele nachschlagen 8,4/11,1 cm, kleines Netz (zweimal 48) 10,1/12,1 cm, Regeln mit Beispielen 9,1/11,3 cm. Unmöglich (Arm oder Bein zu kurz, Körper im Boden) waren bei Beispielen allein 21 %, mit Regeln 2 %. Yoga trifft keins davon gut (Hüfte 24 bis 44 cm daneben): Hände und Füße allein sagen dort nicht genug. Tempo der Hand: Glocke, Spitze 1,87-mal der Durchschnitt, 0,55 bis 0,7 s fast unabhängig vom Weg. Nur Standbilder und ohne Knie und Ellbogen gemessen; die Skripte liegen nicht im Repo |
| Kleidung an der Hüfte in extremen Haltungen | teilweise erledigt 2026-12-27 | Haut und Kleidung folgen derselben Gewebetabelle (nächste Zeile), Säume gehen von allein mit. Offen: kleiner Zipfel am Badeanzug unten beim hohen Tritt; in die Hauttextur ist eine dunkle Hose gemalt, die am Beinausschnitt des Badeanzugs hervorschaut (Figure-Projekt); nasse Figuren zeigen die Haut ohne Gewebetabelle; Oberteile stecken an wenigen Stellen in den Retro-Shorts, die Tunika mit Schärpe in Röcken und weiten Hosen |
| Form der Hüfte in extremen Haltungen | erledigt 2026-12-27, Feinschliff offen | Weiches Gewebe um feste Knochen vorab gerechnet und nach Beinstellung gemischt (`knorke-figure/tools/hips.py`, `hips.rs`), statt in jedem Bild zu glätten. Den Weg empfehlen auch [Pose-Space Subspace Dynamics](https://viterbi-web.usc.edu/~jbarbic/multiModal/XuBarbic-SIGGRAPH2016.pdf) (2016, belegt) und [Multi-Resolution Real-Time Deep Pose-Space Deformation](https://dl.acm.org/doi/10.1145/3687985) (nur Sekundärquelle), dort mit Netz statt Tabelle. Umriss um die Hüfte gegen Manuels zweites Zielbild (KI-Bild, sieben Haltungen, nach Verschieben und Skalieren): vorher 87,6 %, jetzt 90,6 % Deckung. 100 % sind nicht erreichbar, das Bild ist gemalt und zeigt andere Körpermaße. Beide Beine zugleich haben eine eigene Tabelle. Offen: dieselbe Tabelle im Figure-Editor nutzen, damit beide gleich aussehen |
| Falten in engem Stoff | Hüfte erledigt 2026-12-27, Rest offen | Falten je Bildpunkt, wo die Hüfte den Stoff staucht (`Crease`). Offen: Kniekehle, Ellbogen und Taille; Oberteile bleiben glatt (Urteil Manuel vom 2026-12-25) |
| Matter Boden im Schießstand | verworfen 2026-12-27 (Manuel: der Boden gehört nicht zum Ziel) | Der polierte Stein spiegelt die braunen Wände, im Zielbild ist er matt und blaugrau. Milder Weg: `metallic` 0 statt 0,25 in `knorke-range/src/view.rs`; mehr Rauheit als 0,2 bricht den Test, der Spiegelung verlangt (`gpu_range.rs`). Vergleichsbilder entstehen bis dahin mit `dull` |
| Beweglichkeit je Figur | offen (Wunsch Manuel 2026-12-27) | Geübte Figuren (Yoga) kommen mit Hüfte, Rücken und Schultern weiter als andere: ein Wert in `figur.json`, der die Gelenkgrenzen weitet. Feste Grenzen kennt bisher nur der berechnete Sturz (`Tumble`); Yoga-Haltungen sind Orte ohne Grenze. Verbraucher ist das Bewegen nach Zielen (eine Figur, die ein Ziel nicht erreicht, beugt anders oder lässt es) |
| Bewegung aus Video erzeugen (GEM-X) | geplant (Auftrag 2026-12-26, als Nächstes) | [gem-x.cpp](https://github.com/localai-org/gem-x.cpp) über Vulkan, höchstens 120 Bilder je Video, bisher nur unter Linux getestet; Zuordnung der 77 SOMA-Gelenke fehlt, Lizenzen von Meta (SAM 3D Body, DINOv3) vor Nutzung im Spiel prüfen |
| Ein Schlag trifft jedes nahe Ziel, Schritt-Ereignis aus dem Fußkontakt, Flugbahn prüfen, Wesen mit vielen Beinen | offen (2026-12-26) | Verfahren stehen in [animation-videos.md](3d/animation-videos.md); erst bei einem Verbraucher |
| Skelett-Animation in 2D (Bones für Sprites) | offen | erst bei einem Verbraucher |
| Integrationsprofil `character.motion.animation` | geplant | Abschnitt 4.2 |

### 17.5 Ingame-KI

| Thema | Status | Bemerkung |
|---|---|---|
| Weltabfragen über Query-Traits, Traces über `Sink` | vorbereitet | Sagax-Muster (`CellMap`, `SenseMap`) passt zu ADR 0006/0007 |
| Parallele KI über `Parallel`, Entscheidungen als Commands | vorbereitet | ADR 0008 |
| **Arbeitsbudget / Zeitscheiben** (KI über mehrere Ticks verteilen) | offen | Sagax hat `Budget`; als gemeinsamen Begriff prüfen |
| Gemeinsamer Raum-Index für Wahrnehmung | offen | 17.1 |
| Sagax-Neuschnitt (`navigation`, `perception`, `ai`) | erledigt (Abschnitt 16, ADR 0012) | `knorke-grid`, `-navigation`, `-perception`, `-ai`, `-integration` |
| **Bindings `sagax-abi`/`-ffi`/`-wasm`** (C-ABI 23,8 kLOC, WASM 4,8 kLOC) | teils erledigt 2026-12-01 | Verbraucher gefunden: Syndicate (C) lädt `sagax.dll`. Die Teilmenge, die es nutzt (Wegsuche `sx_nav_*`, Entscheidungen `sx_decider_*`), gibt es jetzt als `knorke-nav-c` mit gleichen `sx_*`-Namen und Werten (ADR 0035). Seit 2026-12-02 auch die Gedächtnis-Bausteine für Syndicates Polizei (API 17, ADR 0035 Nachtrag). Weiter verworfen (vorerst): übrige C-Funktionen (Flow-Felder, D* Lite, Formationen, `sx_grid`, Wahrnehmung, `sx_machine_*`, `sx_inbox_*`, `sx_areas_*`, Crew, Squad, Mission, `sx_nav_continue`) und WASM – erst mit Verbraucher; Neuentwurf mit `knorke-abi` (17.1) |
| **Syndicate-Wunschliste allgemeiner KI-Bausteine** (2026-12-02) | teils erledigt 2026-12-02 | Bestand vorher: Decider ohne Ende-Meldung und ohne Zweitbesten (Syndicate rechnete beides selbst aus dem Trace, STOP von Hand), `Combine::Maximum` nur für die ganze Option und nicht in C, keine Leine, `Budget` und `Partial`/`Unreachable` in der Wegsuche aber kein Vorab-Test, `Timers`/`Knowledge` mit Ablauf (C seit 17), Sammeln mit `Trigger::AllArrived { max_wait }` nur im Trupp (nicht in C), `Areas` mit `cell_cost` nur im Kern. Gebaut: 1, 2, 3a, 4, 5a, 6 (ADR 0035 Nachtrag 2). Vorhanden, nicht gebaut: 3b (`sx_timers_*` / `sx_knowledge_*` mit eigener Art). Entwürfe: 3c und 5b, eigene Zeilen. |
| **Gefahrenzonen in C (`sx_areas_*`, Wunsch 5b)** – Entwurf 2026-12-02 | offen | Kern fertig (`memory::Areas`: `add`/`expire`/`contains`/`blocks`/`cost`, `cell_cost` für `CellMap::move_cost`, Snapshot). Fehlt nur die C-Form wie `sagax.h` (`sx_areas_new/free/add/expire/contains/contains_kind/blocks/cost`, `sx_area`, fertige `sx_areas_move_cost` mit `sx_areas_cost_ctx`) samt Bitgleichheits-Vergleich gegen `sagax.dll` wie bei den übrigen Gedächtnis-Bausteinen. Aufwand: ~1/2 Tag (8 Funktionen, ~300 Zeilen + Tests). Bis dahin: Syndicates `sx_map.move_cost` rechnet die Zonen selbst. Erst auf Abruf von Syndicate. |
| **Mehrere Fortbewegungsarten mit Umsteigekosten (Wunsch 3c)** – Entwurf 2026-12-02 | offen | Heute schon abbildbar ohne Code: Fortbewegungsart als Ebene (`level = höhe * arten + art`), Umsteigen als Treppe/Link an den Orten, wo es geht (Auto, Haltestelle), Umsteigekosten und Geschwindigkeit über `move_cost` der Ebene; die Suche findet dann den günstigsten Mix (Syndicate rechnet „laufen oder fahren“ heute vorab aus zwei Suchen). Eigene API erst, wenn das nicht reicht: Knoten `(Cell, Art)`, Kostentabelle je Art, Umsteigekosten-Matrix, Schätzung mit der schnellsten Art (bleibt zulässig), Ausgabe mit Wechselpunkten, C-Struktur dafür. Aufwand dann 2–3 Tage (Suche, Glätten je Abschnitt, Snapshot, C, Tests). |
| **Schießen oder herangehen** (2026-12-16, Worktree `ai-engage`) | erledigt 2026-12-16 (Rust) | `memory::engage`: in Reichweite und freier Schuss wird auf einen, der zurückschießt, geschossen, sonst herangegangen. Der Schuss (`Shot::Hits/Other/Blocked`) kommt vom Host. Syndicate (API 6 `line_of_fire`): Datei 22 im Mittel 12,4 statt 8,5 Gegner, 2 von 8 statt 0 von 10 gewonnen. Offen: C-Form `sx_engage`, sobald Syndicate die eigene Kopie ablösen will. Anleitung zum Feinjustieren: [`docs/ki-feinjustieren.md`](ki-feinjustieren.md) |
| **Werkzeug zum Messen einer Spiel-KI** (Vorschlag 2026-12-16) | offen | Aus Syndicate: Varianten × gestörte Läufe (Startverzögerung) parallel, Ergebnis je Lauf als JSON-Zeile, Tabelle mit Siegen, Mittel, frühen Toden und Streuung, Hinweis „Unterschied unter dem Zufall“. Erst bauen, wenn ein zweites Spiel es braucht; heute Shell-Skripte in Syndicate |
| **Chiaro-C-Schnittstelle** (`CHI_*`, `CHI_Api` 0.5.3) für Syndicate | teils erledigt 2026-12-01 | `knorke-light2d-c` (ADR 0036): die 33 Einträge, die Syndicate nutzt, plus 12 einfache; 116 Stubs. Befund von Syndicate zu v1 (m1 auf D3D12 fast dunkel, 9/9/8 gegen Chiaro 50/48/35) behoben: SDL3 3.4 legt Storage-Buffer-Views auf D3D12 immer RAW an, Knorkes eigene `StructuredBuffer`-Lesezugriffe lasen dort für jeden Index Element 0 (jede Lampe eines Draws = die erste). Lösung `knorke-gpu/shaders/shared/storage.hlsli` (siehe 17.17), D3D12 jetzt bitgleich zu Vulkan. Frame-Dump von m1 gegen `Chiaro.dll` im selben Prozess: ohne Schatten bitgleich, mit Schatten k/c 0,878 (Zeilenüberlauf, 17.17, offen; der Wert enthielt den Alphakanal, nur RGB 0,640; zweiter Dump mit Himmelslicht, Akteuren, Profilen und Animationen: 0,651 wie Syndicates Bildschirmfoto, nach Zwillings-Zusammenlegung 0,765; mit Fülllichtern der Größe 0 0,869, nach Decke und gleicher Oberkante 0,927). Offen: m10 (Dunstschäfte, Nässe-Glanz) erneut prüfen; Ebenen, Masken und weitere Statistikfelder erst auf Wunsch. |
| **Snapshot der übrigen KI-Zustandstypen**: `DStarLite`, `GoalGuess`, `Mission`, `Crew`, `Squad`, `GoalKeeper`, `Areas`, `Timers`, `Inbox`/`Outbox`, `Route`/`Progress`, `Spots`, dazu `Decider`, `Interval`, `Metric`, `GridRules` | erledigt (Abschnitt 16, ADR 0012) | alle als `SnapshotValue`, Restore ohne Allokation, ungültige Daten → `SnapshotError::Invalid`; Replay-Test erweitert |
| **Snapshot-Uneinheitlichkeit**: `Mission` muss in eine Mission mit gleicher `MissionConfig` zurück (`Mission::get` nur mit Standard-Config), `Squad`/`Crew` sichern ihre Kapazitäten mit | offen | vereinheitlichen, sobald ein Host Missionen mit eigener Config sichert; außerdem: Playbook-Plan als laufender Plan im Round-Trip-Test nicht abgedeckt |
| **`Parallel`-Vertrag in den KI-Modulen** | offen | Sagax rechnet pro Figur seriell; parallel heute nur der Host über Figuren. Kandidaten: `look` über viele Beobachter, Flow-Field-Abfragen, Decider über Figuren – mit Messung (Chunk ≥ 10 µs) |
| **`Column`-Eingaben statt Slices** (`&[Candidate]`, `&[Target]`, Decider-Eingabezeilen) | offen | ADR 0006; mit dem ersten Host, der diese Daten in eigenen Structs hält |
| **`Seed`/`Tick` in KI-Signaturen** | erledigt 2026-11-30 (17.17: `Tick`, `Seed`, `Tick::age`/`after`; kleine konfigurierte Dauern bleiben `u32`) | – |
| **`Invariants`/`ProgressWatch` für KI-Module** (z. B. Squad hängt fest, Mission ohne Fortschritt) | erledigt 2026-11-30 (17.17: 13 Codes in `knorke_ai::invariants`, dazu navigation und perception; `ProgressWatch` nach Rücksprung) | ADR 0010 |
| **Benchmarks gegen Sagax** | offen | Sagax hat keine Bench-Ziele; mit `cargo bench -p knorke-contract-tests` neu aufbauen |
| **`knorke-ai` weiter teilen** (`memory`, `mission`, `group` als eigene Crates) | offen | erst bei einem Verbraucher, der einen Teil ohne den Rest braucht (ADR 0012) |
| LLM-gestützte NPCs (Dialog, Absichten) | offen | nicht deterministisch und asynchron: nur außerhalb der Simulation; Ergebnisse kommen als Commands an einem Sync-Punkt herein und werden für Replays aufgezeichnet (17.10) |

### 17.6 Sound

| Thema | Status | Bemerkung |
|---|---|---|
| **Echtzeit-Audio-Thread** | erledigt 2026-11-27 (ADR 0020, `knorke-audio-sdl`: Rückruf wartet nie, alloziert nicht; `try_lock` auf festen Befehls-Eingang statt lock-freier Queue, Befehle wirken bei Kollision einen Rückruf später) | Eine lock-freie SPSC-Queue (`rtrb`) nur, wenn die Verzögerung stört |
| Ausgabe | erledigt 2026-11-27 (`knorke-audio-sdl`, Abschnitt 16) | SDL3-Audio-Streams; Mixer als eigenes Modul `knorke-audio` oder bestehende Crate (z. B. `kira`) prüfen |
| Räumlicher Klang (Position, Dämpfung, Verdeckung) | erledigt (Raumklang Stufe 1, Stufe 2 teilweise, siehe unten; ADR 0020) | Positionen aus `knorke-math`; Verdeckung/Ausbreitung kann das Hör-Modell von Sagax (`hear`, `SenseMap`) wiederverwenden |
| Abgrenzung | – | Audio ist Darstellung, nicht Simulation; was ein NPC hört, läuft über Wahrnehmung, nicht über den Mixer |
| **Sample-Musik: SFZ-Sampler, MIDI, Sequenzer** (Manuel 2026-12-16: eigener Sampler statt `rustysynth`) | erledigt 2026-12-16 (ADR 0041, `knorke-music`, Doku [`musik.md`](musik.md), Messwerte [`stand.md`](stand.md#musik-probe-2026-12-16)) | Multi-Sample-Instrumente aus SFZ mit WAV/FLAC, MIDI Typ 0/1, Beispiel `render` (MIDI + SFZ-Satz → WAV). Bitgleich (auch Debug gegen Release), ohne Allokation beim Rendern (`no_alloc_music`), im Mixer als vorgerenderter Stereo-Puffer (`music_in_mixer`) |
| Musik als Datenstrom im Mixer | offen | heute nur vorgerendert (`Player::bake`, eine Minute ≈ 23 MB). Live-Quelle im Mixer (`Player::render` im Rückruf) zusammen mit den Musikbefehlen |
| Musikbefehle im Spiel | offen | Start, Stopp, Überblenden auf den nächsten Takt, Schichten zu-/abschalten, Stinger; als Commands eines Ticks (ADR 0003). Erst mit einem Spiel, das sie braucht |
| SF2-Lader | offen (ADR 0041 §5: für Rock reichen die CC0-SFZ von Karoryfer) | füllt dieselben `Region`-Daten, Sampler bleibt gleich. Kandidat FluidR3_GM (MIT) als vollständiger GM-Satz |
| SNES-Modus | offen | 32 kHz, BRR-artige 4-Bit-Kompression der Samples, Gauß-Interpolation statt kubisch, Echo mit 8-Tap-FIR wie der S-DSP; als Einstellung des Samplers, nicht als eigene Crate |
| ARIA-Erweiterungen fürs Klavier | offen | Salamander lädt und spielt, nutzt aber Pedal-/Resonanzschichten und Veltrack-Kurven, die fehlen |
| Zwei WAV-Leser (`knorke-assets`, `knorke-music`) | offen | `knorke-music` braucht 24 Bit, Float und den Loop-Chunk und darf `knorke-assets` (zieht `png`) nicht nutzen (ADR 0041 §1). Zusammenlegen, wenn eine kleine gemeinsame Crate für Audio-Formate einen zweiten Verbraucher hat |

**Entwurf `knorke-audio` (2026-11-27; Stufe 1 umgesetzt, ADR 0020, siehe Abschnitt 16):**

| Baustein | Status | Bemerkung |
|---|---|---|
| Zuschnitt wie GPU (ADR 0002) | erledigt (Stufe 1) | Host besitzt Gerät und Takt (SDL3 oder `cpal`); `knorke-audio` rendert nur in einen geliehenen `&mut [f32]`-Puffer. Ohne Gerät testbar: N Frames rendern, Prüfsumme vergleichen (bitgleich, da eigene Mathematik) |
| Steuerung | erledigt: `Command` + `Mixer::apply`; die Queue wählt der Host (z. B. `rtrb`), Host-Anbindung an SDL3 offen | Spiel schickt semantische Befehle (`Play { sound, at, gain }`, `Stop`, `SetListener`) über eine SPSC-Queue an den Audio-Thread; Sim-Events → Klänge am Sync-Punkt. Replay erzeugt dieselben Klänge, kein eigener Snapshot nötig |
| Alte Formate | offen; nächster Schritt: Generator-Quelle für Datenströme (OPL-Musik, Synthesizer) statt nur PCM | Lader pro Spiel, nicht in der Engine: VOC (8-Bit unsigned PCM, 4–22 kHz), Wizardry `SOUND*.SND`, OPL/AdLib-Musik über Emulator (Lizenz prüfen: Nuked OPL3 ist LGPL, `ymfm` BSD). Engine kennt nur PCM |
| Aufbessern zur Laufzeit | teilweise: Varianten über `Play::pitch`/`gain` (Zufall wählt das Spiel), Hall je Raum, Filter je Bus (2026-11-27); offen: besseres Resampling (heute linear), EQ, Kompression, Bass-Schicht, Stereo-Verbreiterung | gutes Resampling (Sinc statt linear), Varianten (Tonhöhe/Lautstärke aus eigenem Zufall – Darstellung), EQ, Kompression/Sättigung für „wuchtiger“, Bass-Schicht, Stereo-Verbreiterung von Mono, Hall je Raum. Umschalter Original/Verbessert pro Spiel |
| Aufbessern offline | offen | Asset-Pipeline: Entrauschen, KI-Upsampling, neu eingespielte Ersatzklänge; Ergebnis als normales PCM-Asset |
| Raumklang Stufe 1 | erledigt (plus Wände, „hinter mir“, Ohr-Versatz) | Panning + Entfernungsdämpfung relativ zu Hörerposition/Blickrichtung (`knorke-math`) |
| Raumklang Stufe 2 | teilweise: Wände wirken (`Command::Occlude`), das Zählen auf dem Raster macht noch das Spiel | Verdeckung über `knorke-grid` (Wand dazwischen = Tiefpass), Weg um Ecken über `knorke-navigation`/Sagax-`hear`, Hall aus Raumgröße |
| Raumklang Stufe 3 | offen | HRTF (binaural für Kopfhörer), ggf. Ambisonics; Kandidaten Firewheel (17.11 Nr. 17) oder Steam Audio – erst nach Spike mit Messung |
| Aus = kostenlos (ADR 0011) | erledigt: ohne `Mixer` keine Kosten; Echo ohne Raum wird übersprungen, ferne Stimmen laufen virtuell | ohne Audio kein Thread, keine Queue; Effekte als Option pro Bus |

**Erfahrung aus Wizardry 7 `revised/` (Antwort der Codex-Session 2026-11-27, Code `wizardry7/revised/platform/sdl/audio_sdl.c`, gelesen):**
- Alte Mono-Samples bleiben unverändert; der Mixer gibt je nach Position und Blickrichtung Pegel, Dämpfung, eine kurze Laufzeitdifferenz links/rechts (bruchteilige Verzögerung bis ~29 Samples plus Kopfschatten) und einen dumpfen Eindruck für „hinter mir“.
- Leise Raumreflexionen je Raumart (kleiner Raum, Mauerwerk, Höhle) als kurze Stereo-Echo-Muster – billig, ohne Hallgerät.
- UI-Signale und OPL-Musik hängen nicht an der Weltposition (eigener Bus). OPL-Musik bekommt leichte Bass- und Raumanreicherung.
- Musikwechsel: zwei OPL-Chips, der alte klingt aus, während der neue startet (Überblenden).
- Pegelreserve vor dem Resampling des Geräts, wenn laute Klänge sich überlagern.
- Lizenz: dort Nuked OPL3 (LGPL-2.1). Für Knorke (MIT/Apache) nicht fest einbauen – `ymfm` (BSD-3) prüfen oder OPL nur im Spiel-Lader.
- Prüfvorschlag: wenige A/B-Szenen (vorne/hinten, links/rechts, nah/fern, mehrere Stimmen gleichzeitig), mit Kopfhörern und Lautsprechern anhören. Dazu bei uns: dieselben Szenen offline rendern und per Prüfsumme festhalten.

**Was moderne Engines können – und wohin es bei uns gehört (Recherche 2026-11-27):**

Quellen: Unreal 5 Doku (MetaSounds, Audio Modulation, Quartz, Sound Concurrency) – belegt; Rockstar GDC 2014 „Sound of GTA V“ (Distanz, Verdeckung, Reflexionen, Hall, Mix-Kategorien, Musik-Quantisierung, Stimmen-Virtualisierung) – belegt; GTA VI: keine offiziellen Audio-Angaben, alles darüber nur Sekundärquelle/Spekulation; Wwise Spatial Audio (Rooms & Portals, Beugung → Obstruction) – belegt; Steam Audio (HRTF, gebackene Reflexionen und Pfade, Rust-Binding `audionimbus`) – belegt.

| Fähigkeit | Was sie tut | Engine oder Spiel |
|---|---|---|
| Stimmen-Verwaltung (Concurrency, Priorität, Virtualisierung) | Höchstzahl gleichzeitiger Klänge je Gruppe; unwichtige leise Klänge laufen „virtuell“ weiter, ohne Rechenzeit | Engine |
| Busse, Mix-Zustände, Ducking | Gruppen (Musik, Sprache, Effekte); Zustand „Dialog“ senkt Musik ab; Seitenkette: Explosion drückt kurz alles andere | Engine (Mechanik), Spiel (Werte) |
| Parameter/Modulation (RTPC) | Spielwert (Tempo, Gesundheit, Regenstärke) steuert Lautstärke, Filter, Tonhöhe, Musikschichten | Engine (Mechanik), Spiel (welcher Wert) |
| Verdeckung und Hindernis | Wand/Tür zwischen Quelle und Hörer: leiser und dumpfer; Tür auf = Klang kommt durch die Öffnung | Engine, aus Raster/Szene |
| Räume und Portale | Hall je Raum; Klang aus Nachbarraum kommt aus Richtung der Tür, um Ecken gebeugt | Engine; mit Raster/Navigation |
| Physik der Luft | Entfernungsdämpfung, Höhenverlust über Entfernung, Schallverzögerung (Blitz vor Donner), Doppler | Engine |
| HRTF / 3D für Kopfhörer, Objekt-Audio (Atmos) | Oben/unten/hinten hörbar | Engine, spät |
| Ray-traced bzw. gebackene Akustik | Reflexionen aus echter Geometrie, vorab berechnet oder live | später, nur nach Messung; Steam Audio als Kandidat |
| Prozedurale Klänge (MetaSounds) | Regen, Wind, Motoren, Klicks aus Synthese statt Samples; Klanggraph aus Bausteinen | Engine (Graph + Bausteine), Spiel (Klänge) |
| Varianten | Zufällige Tonhöhe/Lautstärke/Sample-Auswahl gegen „Maschinengewehr-Effekt“ | Engine |
| Musik-Taktgeber (Quartz) | Klänge sample-genau auf Takt oder Schlag legen | Engine |
| Adaptive Musik | Überblenden ins nächste Stück auf dem nächsten Takt, Schichten zu- und abschalten (Kampf = Trommeln dazu), kurze Einwürfe (Stinger) | Engine (Überblenden, Takt, Schichten), Spiel (welches Stück wann) |
| Reaktion auf Spiel-Events | Event „Tür auf“, „Alarm“, „Treffer“ → Klang; Abbildung Event → Klang als Daten | Spiel/Host; Engine nimmt nur Commands |
| Sound verfälschen | Funk-, Telefon-, Unterwasser-, Betäubt-Filter; Zeitlupe senkt Tonhöhe | Engine (Effekte), Spiel (wann) |
| Debug | Anzeige aktiver Stimmen, Pegel je Bus, Verdeckungsstrahlen; Aufnahme des Mix für Tests | Engine (`Inspect`, `Probe`) |
| Retro-Synthesizer (8/16 Bit) | Stufe 1 erledigt 2026-11-28 (`knorke_audio::chip`: Puls mit PWM, Stufen-Dreieck, Säge, NES-Rauschen, 2-Operator-FM, ADSR, Arpeggio, Vibrato, Slide; Chip-Charakter NES/Game Boy/C64/AdLib/Amiga über Lautstärkestufen, Bits, Sample-and-Hold, Tiefpass; rendert Noten in PCM für den Mixer; Beispiel `chiptune` schreibt WAVs). Echter OPL2 über `oplon` (Feature `opl`) ebenfalls erledigt. Offen: SID-Emulation (Kandidat `sidera`, gleicher Autor wie `oplon`, prüfen), SID-Filter mit Resonanz, Ringmodulation/Sync, Tracker-Format, Abspielen als Datenstrom. Wunsch 2026-11-27: Chiptune-Klänge nachahmen: Rechteck mit Pulsbreite, Dreieck, Rauschen, Hüllkurven, Arpeggio, Bitcrusher/Sample-Rate-Reduktion; FM-Klang wie AdLib/OPL kommt über den OPL-Emulator (siehe „Alte Formate“). Sound-Blaster-Familie: FM-Teil = OPL2 (AdLib, SB 1/2), 2× OPL2 links/rechts (SB Pro 1), OPL3 (SB Pro 2, SB16) – ein OPL3-Emulator deckt alles ab; Digital-Teil (VOC) ist normales PCM, Klangcharakter der alten Karte optional über Bitcrusher + Tiefpass | Engine als optionaler Baustein im Klanggraph (eigene Crate erst bei Verbraucher), Spiel liefert Klänge/Noten |

**Umsetzungsstand dieser Liste (2026-11-27, Stufe 2, siehe Abschnitt 16):**

| Fähigkeit | Status | Bemerkung |
|---|---|---|
| Musik-Taktgeber: sample-genauer Start | erledigt (`Play::start`, `Mixer::clock`) | Wie Quartz: Befehl im Voraus schicken, Start fällt mitten in einen Rückruf. Tempo und Takt rechnet das Spiel; ein eigenes Metronom erst bei Verbraucher |
| Schall-Laufzeit (Blitz vor Donner) | erledigt (`Config::sound_speed`) | Verzögerung nur beim Start, aus der Entfernung zum Hörer |
| Doppler | offen | billig machbar (Tonhöhe aus Änderung der Entfernung je Block), aber bei Raster-Spielen springen Positionen pro Zug → Tonhöhe würde wackeln; erst mit Glättung und echtem Verbraucher (3D, ADR 0021) |
| Höchstzahl je Klang (Concurrency) | erledigt (`Play::limit`) | ersetzt die Stimme, die am weitesten durch ist; Gruppen über mehrere Klänge offen |
| Seitenketten-Ducking | erledigt (`Command::Duck`) | hört den Bus vor dessen Bus-Lautstärke ab: auch ein stumm gedrehter Sprach-Bus duckt die Musik |
| Sound verfälschen (Unterwasser, Funk, Betäubt) | teilweise: Filter je Bus (`Command::Filter`) | Verzerrung, Bitcrusher, Zeitlupe-Tonhöhe für alle Stimmen offen |
| Parameter/Modulation (RTPC) | offen | heute über `Gain`/`Pitch`/`Filter`-Befehle je Tick; Kurven als Daten erst mit Verbraucher |
| Pegelanzeige je Bus (Debug) | offen | `Stats` kennt nur den Gesamtpegel |
| Besseres Resampling | offen | heute linear; kubisch (4 Stützstellen) erst nach Hörvergleich (ADR 0020) |

Zusatzquelle: Unreal-Doku „Overview of Quartz“ (sample-genaue Planung auf dem Audio-Thread, Start mitten im Puffer) – belegt; Forenhinweis, dass die Blueprint-Seite nur bildrate-genau ist – Sekundärquelle.

### 17.7 Erweiterbarkeit

| Weg | Status | Bewertung |
|---|---|---|
| Rust-Crates (statisch gelinkt, Traits) | vorhanden | schnellster Weg, Standard für eigene Module |
| **WASM-Module** (Sandbox, Ressourcenlimits) | offen | passt zur agentischen Idee: von Agenten erzeugte Spiellogik läuft isoliert (Plan Phase 6) |
| C-ABI-Plugins (DLL/SO) | offen | Rust hat kein stabiles ABI; nur über `knorke-abi` |
| Skriptsprache (Lua, Rhai) | offen | für Modder/Designer; Agenten brauchen sie nicht zwingend |
| **Modul-Lebenszyklus** (registrieren, Systeme anmelden, herunterfahren) | geplant | mit `knorke-runtime` |
| **Capability-Manifest, Schemas, stabile IDs** | vorbereitet | ADR 0004; Diagnosecodes sind schon stabil |

### 17.8 Physik

**Erledigt (2026-12-02):** Das 3D-Physiklabor zeigt Stapeln und Zusammenstoß, Einschlag in eine Wand aus 140 Starrkörpern, Sensoren, CCD, Seil/Stab/Feder, Greifen und Werfen, Figurenbewegung über eine Stufe und entlang einer Wand, abgeschirmte Explosion sowie eigene Szenen für Raycast, Shape-Cast und Überlappung.

Plan-Prinzip 9: Knorke erzwingt keine Physik-Engine. Physik ist ein austauschbares Modul (eigene Implementierung oder z. B. `rapier2d`), angebunden über dieselben Verträge wie alle anderen Module. Eigene Umsetzung seit 2026-12-01: `knorke-physics` (ADR 0033), ein Solver für 2D und 3D, 2.5D als 3D-Welt.

| Thema | Status | Bemerkung |
|---|---|---|
| Fester Tick, Sub-Steps, Interpolation für die Darstellung | erledigt (2026-12-01) | Tick: `knorke-runtime`; Sub-Steps: `Settings::substeps` (ADR 0033); `Pose::lerp` mischt zwei Ticks (ADR 0034), die vorige Lage hält der Host |
| Positionen/Geschwindigkeiten ohne Kopie austauschen | vorbereitet | Körper liegen in `Slots<Body<D>>`, lesbar über `World::bodies()`; eine `Column`-Sicht für Massen-Lesen ist offen |
| Kollisionsereignisse (Beginn/Ende, Trigger) | erledigt (2026-12-01) | `Event::Began` mit Aufprallgeschwindigkeit und Impuls, `Event::Ended`; Sensoren mit `Event::Entered`/`Left` (ADR 0034) |
| Kräfte, Impulse, Teleport von außen | erledigt (2026-12-01) | Methoden am Sync-Punkt und `Command<D>` (Insert, Remove, Impulse, SetVelocity, Teleport, Explode, SetGravity) |
| **Gemeinsame Geometrie-Grundformen** (`Aabb2`, Kreis, Kapsel, Segment, Strahl + Schnitt-/Abstandstests) | erledigt (`knorke-math`, ADR 0010) | Nicht nur Physik: Navigation (Sichtlinien), Wahrnehmung (Sichtkegel, Verdeckung), Lighting (Schattenwerfer), Culling, Auswahl per Maus. Seit ADR 0033 auch `Rot2`, `Quat`, `Mat3` |
| **Abfrage-Vertrag „Physik-Welt“** (Raycast, Shape-Cast, Überlappung) | erledigt (2026-12-01) | `World::{raycast, shape_cast, overlap, bodies_at}` in 2D und 3D über GJK und Conservative Advancement; `knorke-integration` Feature `physics`: `PhysicsQuery` hinter `knorke-collision::Query` (ADR 0034) |
| Gemeinsamer Raum-Index (Breitphase) | teilweise | `knorke-physics`: Sweep-and-Prune auf der ersten Achse, jeden Schritt neu sortiert (deterministisch). Bei vielen Körpern mit gleicher x-Lage (hohe Türme) quadratisch; Gitter oder BVH mit 17.1 |
| **Determinismus** | erledigt (2026-12-01) | Eigene Umsetzung ohne Winkelfunktionen im Schritt; Fingerprint `determinism_physics` (2D und 3D) eingefroren, Debug = Release, Serial = Rayon = ScopedThreads. Paralleler Solver (Inseln oder Graph-Färbung in festen Chunks) offen |
| Snapshot/Restore | erledigt (2026-12-01) | `World<D>: Snapshot` mit Körpern, Schlafzustand und Kontakt-Cache samt Warm-Start- und Rollimpulsen; Replay-Test 2D/3D (aufnehmen → verify → seek) |
| Durchtunneln schneller Objekte (CCD), Stabilität von Stapeln | erledigt gegen statische Körper (2026-12-01) | Spekulative Kontakte (ADR 0033) plus Sweep gegen statische Körper für Körper, die weiter als ihre halbe dünnste Breite kommen (ADR 0034): Kugel 0,05 m mit 400 m/s bleibt vor einer 0,02 m Platte. Offen: schnelle bewegte Körper untereinander (Grenze aus ADR 0033 bleibt) |
| Integrationsprofil `world.obstacle.navigation` | geplant | Abschnitt 4.2: Änderungen an Hindernissen → inkrementelle Navigation über `EventQueue`/`Revision`. Rasterwände als statische Körper: `World<D2>::insert_cells` (ADR 0034) |
| **Figurensteuerung** (move-and-slide, Stufen, Neigung, Bodenkontakt) | erledigt (2026-12-01) | `World::move_character`/`drive_character` für kinematische Körper, 2D und 3D (ADR 0034). Mitfahren auf bewegten Plattformen löst `knorke_range::play` für seine Figur (2026-12-23); in der Crate selbst fehlt es noch |
| Rollwiderstand | erledigt (2026-12-01), korrigiert 2026-12-29 | `BodyDesc::rolling_resistance`, Winkelreibung nach Box2D v3.1. Feste und kinematische Flächen verwenden die Ausdehnung des dynamischen Körpers. Gleicher Bremsweg auf kleinen und großen Bodenplatten in 2D und 3D geprüft. |
| Explosion nach Angriffsfläche und mit Verdeckung | erledigt | `World::explode_pressure` skaliert den Druckimpuls mit der projizierten Begrenzungsfläche in 3D oder Breite in 2D. `Explosion::occluded` lässt statische Körper abschirmen. |
| Druckwellen | erledigt für Spielphysik | `PressureWave` breitet sich mit vorgegebener Geschwindigkeit und begrenzter Reichweite aus. Pro Tick erfasst das Replay-Kommando den neu erreichten Abstandsbereich. Abschirmung und Impulsberechnung entsprechen dem Explosionsdruck. |
| Wind, Hitze, Kälte und Laser | erledigt für Spielphysik | `Wind` liefert globalen oder gerichteten Luftstrom. `ThermalZone` tauscht Wärme mit einer hostseitigen `ThermalBody`-Komponente aus. `Laser` liefert Kontakt und Energie für den ersten festen Treffer. Die vier Windaufbauten und die übrigen Effekte laufen mit `cargo run -p knorke-physics --example environment`. |
| Gelenke (Scharnier, Abstand, Feder), Ragdolls | teilweise | Erledigt (ADR 0034): Greifen (Tragen, Werfen), Abstand als Stab, Seil, Feder. Ragdoll nur für das Bild erledigt 2026-12-22 ([Berechneter Sturz](3d/3d-5-shooter.md#figur-zum-steuern-2026-12-22)). Offen: Scharnier mit Winkelgrenzen und Motor, Ragdolls in der Simulation |
| Konvexe Hüllen und Dreiecksnetze in 3D | offen | Für Level-Geometrie aus Meshes (ADR 0028); heute nur Kugel, Kapsel, Quader |
| Prüfweg Rapier | offen | Prototyp gegen dieselben vier Prüfungen (Fingerprint auf zwei Architekturen, Snapshot-Roundtrip mitten im Stapel, Allokationsvertrag, Messung) |
| Physik im Hof (erstes Spiel) | offen | Geworfener Stein in 2.5D lockt Wachen (Aufprall-Ereignis → Geräusch); Verbraucher in `knorke-stealth` oder einem Beispiel |
| Klebecode Physik → Audio und Wahrnehmung | offen | Aufprall-Ereignis nach Stärke als Klang und als Lärm für die Wahrnehmung, in `knorke-integration` |
| Gemeinsamer Raum-Index für Abfragen und Breitphase | offen | Heute ein Bounds-Test je Körper pro Abfrage; BVH oder Raster mit 17.1 |
| Physikmaterialien und lokale Eindrückung | offen | Dichte, Reibung, Rückprall und Rollwiderstand gibt es bereits. Für Polster und ähnliche Oberflächen zuerst eine reversible, lokale Mesh-Verformung mit Steifigkeit, Dämpfung und maximaler Eindrücktiefe erproben. Erst bei Spielbedarf eine nachgiebige Kollision ergänzen. |
| Schwingende Aufhängung und Weichkörper | offen | Boxsack als Referenz: zuerst aufgehängter Starrkörper mit vorhandener Gelenkfeder und lokaler Eindrückung. Für sichtbare Verformung des ganzen Körpers danach Shape Matching oder XPBD mit Volumenerhalt vergleichen (17.11). |
| Gummiring und dickwandiger Schlauch | erledigt als Laborversuch | Ein elastischer Kreis beziehungsweise neun radial gekoppelte Kreise auf festen Höhen. Spitzstab und Kugelkopf drücken die Öffnung nach außen. Der Wandquerschnitt behält seine Fläche und wird beim Dehnen dünner. Allgemeine Kollision und Verformung bleiben offen. |
| Reibung bei axialem Vorschub | erledigt für eindimensionale Kontakte | `SlidingFriction` (Modul im Beispiel `physics_lab`) nimmt Haft- und Gleitkoeffizient und Normalkontaktimpuls pro Masse. Das Labor schätzt die Normallast aus radialer Kompression und berücksichtigt die Neigung der Körperoberfläche. Eine begrenzte Antriebskraft kann den trockenen Kugelkopf am Schlaucheingang zum Stocken bringen. Trocken/feucht sind zwei illustrative Koeffizientenpaare. Eine dynamische Flüssigkeitsschicht und materialabhängige Messwerte bleiben offen. |
| Anatomische Kontaktskizze | erledigt als Laborversuch | Äußere und innere Labien, Scheidenvorhof, Klitoris und markierte Harnröhrenöffnung. Die Außenansicht zeigt die Wirkung der Kontaktkraft mit ausgeblendetem Schaft im Trocken-Feucht-Vergleich. Der Vaginalkanal beginnt mit nahezu anliegenden Wänden und ist im synchronen Beckenschnitt mit Uterus, Zervix, Blase, Harnröhre, Rektum, Schambein und Kreuzbein sichtbar. Die innere Wand folgt der Schaftbiegung am Kontakt, während die äußere Wand nur einen Teil der radialen Aufweitung übernimmt. Tests prüfen Ruheform, Kontakt, Modellmaße, Wandkompression, Faltenbewegung und Rückstellung. |
| Stoff | als Kleidung für das Bild erledigt 2026-12-22 | [Kleidung und Haare](3d/3d-5-shooter.md#kleidung-und-haare-2026-12-22). Offen: Stoff als Teil der Simulation (Fahne, Netz) mit `Tick`, Snapshot und Wind als Eingabe; Rückwirkung auf Körper; Rechnen auf mehreren Threads oder der GPU. Erst mit einem Verbraucher angehen. |
| Flüssigkeit | 2,5D-Höhenfeld und 3D-Voxelmodell umgesetzt ([ADR 0037](adr/0037-fluessigkeiten.md)) | Offen bleiben mehrphasige Flüssigkeit, eine globale Druckprojektion und der GPU-Szenenpass. |
| Eimer und Nassreibung | im 3D-Physiklabor umgesetzt | Zwei Durchläufe mit je drei Eimern, gleichen Auslässen und periodisch angeschobenen Würfeln. Vergleichstests prüfen Viskosität und Nassreibung unabhängig voneinander und messen den Unterschied zwischen trockener und benetzter Rampe. |
| Kippbecher und Becherwand | im 3D-Physiklabor umgesetzt | Offene Becher sind Starrkörper mit fünf konvexen Teilen. Neigung und Beschleunigung bestimmen den Überlauf, Kugelaufprall wirft den Stapel um, tiefere Becher fangen einen Teil der Tropfen. Der Rest erzeugt Spritzer und eine Pfütze. Der Regressionstest prüft die Wasserbilanz und vergleicht bei gleichem Wurf die Bewegung gefüllter und leerer Becher. |
| Inertiale Strömung, Spritzen und Trocknung | umgesetzt als optionale 3D-Modelle | Hydrostatische Druckhöhe und Flächengeschwindigkeiten für Wellen und verbundene Wasserbecken. Bewegte Körper verdrängen Wasser. Düsen, programmierte Schwallimpulse, Einschlag, Rückprall und Filme tauschen Flüssigkeit mit demselben Tropfenvorrat aus. Trocknung und Schwerkraft sind konfigurierbar. |
| Lokale Benetzung im elastischen Kontaktversuch | im 3D-Physiklabor umgesetzt | Ein `BodyFilm` pro Kontaktquerschnitt skaliert den Reibungsanteil seiner Normallast. Bei gleicher Antriebskraft vergleicht die Galerie trockenen Kontakt, einen zeitlich aufbauenden Eigenfilm und einen beim Start aufgetragenen Gleitfilm. |
| Namen, Struktur und Räume in `knorke-physics` | erledigt (2026-12-03) | Durchsicht nach dem Flüssigkeitsausbau: Namenskonflikte (`Liquid` doppelt, `World2`/`World3` gegen die Räume, `Drop`), zwei Flüssigkeits-APIs ohne gemeinsame Form, fehlende Invarianten beim Volumen, Optik im Physik-Crate, `world.rs` mit 1400 Zeilen. Umgesetzt siehe Abschnitt 16 und ADR 0037 Nachtrag |
| `Transform3` in `knorke-math` | offen | Mit `GridFrame3` (ADR 0032 Nachtrag) gibt es Voxel ↔ `World3`, aber keine allgemeine 3D-Raumabbildung. Kommt mit dem ersten Verbraucher ohne Raster (Kamera in 3D-1) |
| Höhenfeld-Tropfen und Kontaktpunkte typisieren | offen | `Parcel` und die Starrkörper-API bleiben rohe `Vec3` (eine Welt, ADR 0032 Punkt 4); sollte `World3` breiter eingeführt werden, mit `knorke-physics` insgesamt entscheiden |
| `SlidingFriction` in den Solver | verworfen (2026-12-03) | Eindimensionales Laborwerkzeug ohne zweiten Verbraucher; liegt im Beispiel `physics_lab`. Der Solver rechnet Coulomb-Reibung pro Kontakt selbst |
| Zerstörung mit Verbindungen | im Labor erledigt (2026-12-29) | Die Laborwand nutzt 512 brechbare Verbindungen an 140 Klötzen und sichtbare Splitter. Für Teilchengitter gibt es Dehnungsgrenzen, Bruchereignisse und Restgruppen. |
| Schüttgut und Materialverhalten | CPU-Fassung im Labor erledigt (2026-12-29) | [Materiallabor](3d/granularity.md) mit trockenem und feuchtem Sand, Schlamm, Tuch, elastischem Gitter und Glasbruch. Zeichendetails auch für Spritzer im Physiklabor. |
| Trockener Sand auf der GPU | im Browserlabor erprobt (2026-12-29) | WebGPU mit 8.000, 32.768 und 110.592 simulierten Körnern. Die CPU bleibt zuständig für den Spielzustand und Replays. Erste Messwerte und Grenzen im [Materiallabor](3d/granularity.md). |
| Ausbau des Materiallabors | offen | GPU-Verhalten gegen die CPU-Referenz prüfen, Böschungswinkel über Korngrößen vergleichen. Zeitbudget in einer Spielszene messen. Native Anbindung, automatische Kopplung an Starrkörper, Netze aus dem Import und Blender-Ausgabe nach Spielbedarf. |

### 17.9 Automatische Bug- und Glitch-Erkennung

Ziel: Fehler finden, bevor ein Mensch sie sieht, und jeden Fund **reproduzierbar** machen (17.10). Für eine agentische Engine zentral, weil Agenten nur prüfen können, was maschinell messbar ist.

| Konzept | Status | Was es braucht |
|---|---|---|
| **Invarianten pro Tick** (keine NaN-Positionen, Entities in Weltgrenzen, nicht in Wänden, Geschwindigkeit unter Maximum, Handles gültig) | erledigt (`Invariants`, ADR 0010) | Module registrieren ihre Prüfregeln, sobald es sie gibt |
| **Determinismus-Wächter** (gleiche Eingaben zweimal simulieren, Prüfsummen vergleichen) | erledigt (`verify`) | Prüfsumme pro Tick (17.10); findet versteckte Nichtdeterminismus-Bugs sofort mit Tick-Angabe |
| **„Stuck“-Erkennung** (NPC mit Ziel bewegt sich N Ticks nicht, Wegsuche schlägt dauernd fehl) | erledigt (`ProgressWatch`) | KI-Module füttern es mit der Restdistanz |
| **Telemetrie-Anomalien** (Frame-Spitzen, Zähler außerhalb des Üblichen) | vorbereitet | `Recorder::stats` (p50/p95); Schwellwerte oder Vergleich mit Baseline |
| **Visuelle Glitch-Heuristiken** (NaN-/Inf-Pixel, schwarze/leere Frames, Flackern zwischen Frames, fehlende Texturen) | Heuristiken erledigt (`image`), Capture offen | Offscreen-Capture in `knorke-render`; Bilddiff gegen Golden Images mit Toleranz (Chiaro-Erfahrung: GPU-Ausgabe schwankt leicht) |
| **Screenshot-Bewertung durch Bildmodelle** (Agent sieht Bild und Erwartung) | offen | ergänzt, ersetzt keine exakten Prüfungen (Plan 8.4) |
| **Automatisches Playtesting** (Zufalls-/„Monkey“-Eingaben, Bots, die Ziele verfolgen, Abdeckung neuer Zustände) | offen | Eingaben als Commands; Headless-Simulation schneller als Echtzeit |
| **Property-Based Testing der Simulation** (`proptest`: zufällige Szenen, Invarianten müssen halten) | offen | headless Module + Invarianten |
| **Fehlerfall minimieren** (Eingabefolge automatisch kürzen, bis der Fehler gerade noch auftritt) | erledigt (`minimize`) | deterministisches Replay; Delta-Debugging über die Eingabespur |
| **Automatisches Crash-Logging** (Wunsch Manuel 2026-11-25; nur wer die ganze Engine nutzt): bei Absturz eine Crash-Datei mit den wichtigen Infos, wenn möglich mit Screenshot | offen | Panic-Hook und OS-Absturzbehandlung im Host-Profil (`knorke-integration`), nicht in Fachcrates; Inhalt: Version, Plattform, GPU, letzter Tick, letzte `Diagnostic`s, `Inspect`-Auszug, Replay-Spur und letzter Snapshot (17.10), damit der Absturz nachspielbar ist; Screenshot = letzter fertiger Frame, den der Host bereithält (ADR 0002: kein Readback im Absturz); abschaltbar (ADR 0011) |
| **Fehlerbericht ohne Absturz** (Wunsch Manuel 2026-11-25): belegbare Taste → Screenshot, Spiel pausiert automatisch, kleines Textfenster für die Beschreibung, Markierwerkzeug für Bildschirmbereiche mit eigenem Text; Meta- und Speicherinfos werden mitgesammelt | teilweise (2026-12-05): Schreibteil fertig in `knorke-report` + C-Hülle `knorke_report_c.dll` (ADR 0039: Ordner `NNNN/` mit Bild, markiertem Bild, `report.md`, Sammelliste `issues.md`); erster Nutzer Syndicate (F12, eigenes SDL-Fenster). Offen: UI-Schicht in Knorke, Snapshot/Replay-Spur, gleiches Format wie Crash-Datei | Auslöser als Command (Eingabegrenze); Pause als Tick-Stopp; Screenshot über Offscreen-Capture (Zeile „Visuelle Glitch-Heuristiken“); UI für Text und Markierungen (braucht UI-Schicht); Bericht = Ordner oder Archiv mit Bild, Markierungen, Text, denselben Daten wie die Crash-Datei (Snapshot, Replay-Spur, `Inspect`, Speicherverbrauch); gleiches Format wie Crash-Datei, damit Werkzeuge und Agenten beide lesen |

### 17.10 Replay, Snapshots und Time-Travel

**Antwort auf „brauchen wir noch etwas für Replays?“:** Ja. Tick, Seeds, stabile Hash-Reihenfolge und thread-unabhängige Ergebnisse sind da. Es fehlen vier Bausteine, die **vor dem Umbau von Sagax** festgelegt werden sollten, weil jedes Modul sie mittragen muss:

1. **Snapshot/Restore-Vertrag pro Modul:** Zustand in einen Byte-Puffer schreiben und daraus wiederherstellen, ohne Allokation im Dauerbetrieb. Module halten ihren Zustand dafür kopierbar (Pod-Typen, `HandleMap`, keine Zeiger).
2. **Prüfsumme pro Tick** (`StableHasher` über Snapshot-Bytes oder pro Modul): Replay und Netzwerk erkennen eine Abweichung im ersten abweichenden Tick und im betroffenen Modul.
3. **Grenze für alle nicht-deterministischen Eingaben:** Spieler-Eingaben, Agenten-Transaktionen, Netzwerk, LLM-Antworten, **Fertigstellung asynchroner Asset-Loads**, Echtzeit → alles kommt nur als aufgezeichneter Command an einem Sync-Punkt in die Simulation. Was diese Grenze umgeht, macht Replays kaputt.
4. **Aufzeichnungsformat:** versioniert, nur anhängend: Engine-/Content-Version, Startzustand (Szenen-Revision + Seed oder Snapshot), Commands pro Tick, Prüfsummen pro Tick, **Keyframe-Snapshots alle N Ticks** zum Springen (wie I-Frames im Video).

Darauf aufbauend:
- **Flight Recorder:** immer laufender Ringpuffer der letzten N Sekunden (Commands + Keyframes). Bei Absturz, Invariantenverletzung oder Agenten-Meldung wird er als reproduzierbarer Fehlerbericht gesichert.
- **Time-Travel-Debugging:** zu Tick T springen (nächster Keyframe + Commands nachspielen), Zustand per `Inspect` ansehen, KI-Traces dieses Ticks abrufen. Für Agenten eine Operation wie `replay.seek` / `replay.inspect`.
- **Replay als Regressionstest:** gespeicherte Replays laufen in CI; Prüfsummen müssen gleich bleiben oder bewusst neu festgeschrieben werden.
- Grenzen: GPU-Ausgabe ist nicht bitgleich (nur Toleranzvergleich); Replays zwischen Plattformen brauchen plattformunabhängige Mathematik (17.2).

**Stand:** Bausteine 1, 2 und 4 sowie Flight Recorder und Time-Travel (`seek`) sind umgesetzt (ADR 0010, Abschnitt 16). Baustein 3 (Eingabegrenze) ist als Regel festgeschrieben (`CLAUDE.md`) und wird mit dem Scheduler technisch durchgesetzt.

Offen:
- plattformübergreifend gleiche Mathematik: umgesetzt (ADR 0011); Bestätigung durch den ersten CI-Lauf auf Linux, macOS/ARM und WASM steht aus;
- Lebenszyklus von Golden Replays in CI: Vergleichsstufen (bitgenau / Event-Assertions / Bilddiff) und `replay rebase` nach bewusst akzeptierten Änderungen;
- Exploration über Snapshot-Fork (Go-Explore, Deterministic Simulation Testing), parallel über `Parallel`, Navigation als Orakel;
- Agenten-Operationen `replay.verify`, `replay.seek`, `replay.minimize`, `invariant.add`.

### 17.11 Aktuell diskutierte und erforschte Konzepte (Recherche 2026-11-23)

Web-Recherche durch einen Subagenten, Quellen 2025–2026. **Nicht von mir einzeln nachgeprüft**; „unbelegt“ heißt: nur Sekundärquellen. Reife: F = Forschung, E = frühe Anwendung, P = Produktion.

| # | Konzept | Reife | Bedeutung für Knorke | Status | Quelle |
|---|---|---|---|---|---|
| 1 | **Code Mode / programmatischer Tool-Aufruf:** Agent bekommt eine typisierte API und schreibt ein Skript, statt hunderte MCP-Tools aufzurufen; Kontextbedarf bleibt bei wachsender API fast konstant | E | Wichtigste Entscheidung für die Agenten-Schicht: **eine Schema-Quelle** (Rust-Typen) erzeugt CLI, skriptbare API und dünnen MCP-Adapter. Ein Agenten-Skript = ein Command-Batch (validierbar, replaybar, rückgängig zu machen) | offen – vor Phase 3 entscheiden | blog.cloudflare.com/code-mode-mcp |
| 2 | **Offizielle Engine-MCP-Server, Schwenk zur CLI** (Unreal 5.8 MCP-Plugin; Unity ersetzt MCP-Server durch CLI) | P/E | Bestätigt „CLI zuerst, MCP als Adapter“ (Plan 8). Lehre aus Godot: Hot-Reload darf die Agenten-Session nicht beenden → Session außerhalb des neu geladenen Prozesses | vorbereitet | unrealengine.com/news/unreal-engine-5-8-is-now-available (Unity-Angaben unbelegt) |
| 3 | **Benchmarks für Agenten-Spieleentwicklung** mit abgespielten Eingaben und Bild-Bewertung (GameCraft-Bench u. a.; bestes Ergebnis ~41 %, Schwäche: fehlendes visuelles Feedback) | F | Deterministisches Replay macht Knorke zum idealen Prüfer: `verify` = Eingabespur rein → Prüfsummen, Screenshots, Event-Log raus. Screenshot-/Frame-Capture als vollwertige Agenten-Operation | vorbereitet (`verify`, ADR 0010) | arxiv.org/abs/2606.17861 |
| 4 | **Laufzeit-Inspektion per Reflection-Protokoll** (Bevy Remote Protocol: Abfragen, Schema, zusammenfassende `inspect`/`summarize`-Aufrufe) | E | Typ-Registry/Reflection pro Modul erzeugt Schema, Inspektion und Mutation; zusammenfassende, token-sparsame Abfragen statt Roh-Dumps; Mutation nur über `CommandBuffer` | offen – baut auf `Inspect` (ADR 0007) und ADR 0004 auf | github.com/bevyengine/bevy/pull/25883 |
| 5 | **Automatisches Playtesting mit LLM-Agenten und abdeckungsgesteuertem RL** (TITAN: Bugs in MMORPG gefunden; SMART: Belohnung für neu erreichte Code-Pfade) | F/E | Headless, deterministisch, schneller als Echtzeit, parallel über viele Seeds; Funde kommen als Replay-Datei zurück; Engine liefert Abdeckung (erreichte Systeme/Events) als Telemetrie | offen (17.9) | arxiv.org/abs/2509.22170 |
| 6 | **Holographic Radiance Cascades** – 2D-Globalbeleuchtung ohne zeitliche Akkumulation und Entrauschen, konstante Kosten (1,9 ms bei 512², 7,7 ms bei 1024², RTX-3080-Laptop) | F, erste Implementierungen | Stärkster Kandidat für `knorke-lighting` neben den Chiaro-Verfahren: deterministisch pro Frame → kein Geisterbild, Screenshot-/Replay-Tests stabil. Reiner Compute → SDL3-GPU-Compute. Für schwache GPUs Kaskaden-Auflösung/Fallback. **Nachgeprüft 2026-11-25 (Paper gelesen, 17.13):** kennt keine Höhen, Schatten etwa 4 Probenabstände weicher, kleine Lichter fehlerhaft, alle gefundenen Umsetzungen brauchen Compute (hat `knorke-gpu` nicht) | verworfen als Kern des 2D-Lichts (ADR 0019); offen als spätere Zusatzstufe für leuchtende Flächen und indirektes Licht | arxiv.org/abs/2505.02041 |
| 7 | **SDL 3.4:** `SDL_CreateGPURenderer` (2D-Renderer und GPU-API teilen ein Device); `SDL_shadercross` weiter Preview; kein Bindless, kein Mesh-Shading | P | Debug-Overlays/Tool-UI ohne zweiten Render-Pfad; Shader offline mit shadercross, Reflection-Daten ins eigene Typsystem (Agent sieht Shader-Bindings typisiert) | vorbereitet (ADR 0002) | discourse.libsdl.org/t/announcing-sdl-3-4-0/65438 |
| 8 | **WebGPU-Stand:** in Chrome, Safari 26, Firefox (Windows/macOS) ausgeliefert | P mit Lücken | SDL3-GPU hat **kein Web-Backend**. Ist ein Browser-Build Ziel, braucht es einen zweiten Pfad (wgpu) oder eine Abstraktion über dem Renderer – früh entscheiden | offen gemäß ADR 0040 – vor einer Backendwahl Quellen aktualisieren, zuerst 17.19 | en.wikipedia.org/wiki/WebGPU |
| 9 | **Neural Texture Compression** (in einem AAA-Titel ausgeliefert, braucht Cooperative Vectors) | P (selektiv) | Für 2D auf SDL3 vorerst irrelevant | verworfen (vorerst) – nicht erreichbar über SDL3, kaum Nutzen für Pixel-Art | ubisoft.com/…/shipping-neural-texture-compression… |
| 10 | **Generative NPCs als Hybrid:** deterministischer Kern (FSM/GOAP/Behaviour Tree) entscheidet *was*, LLM formuliert *wie*; Aktionen als Tool-Calls, Kognition entkoppelt mit 1–2 Hz | E | Bestätigt 17.5: LLM-Ausgaben sind externe Eingaben → typisierte Commands mit Ziel-Tick, im Replay aufgezeichnet, im Netz nur der Command repliziert. KI validiert die LLM-Aktion gegen erlaubte Aktionen | vorbereitet | arxiv.org/pdf/2611.05427 |
| 11 | **Plattformübergreifender Float-Determinismus in Rust:** Physik-Engines leiten Transzendente über `libm`; einige `std`-Funktionen sind eigene Formeln und werden dabei übersehen | P | Konkret: Modul `detmath`; Clippy `disallowed-methods` für std-Transzendente in deterministischen Crates; CI vergleicht Prüfsummen über x86_64, aarch64, wasm32 → Determinismus-Verletzung wird maschinell prüfbarer Fehler | erledigt (ADR 0011) | github.com/rust-lang/rust/issues/150323 |
| 12 | **Code World Model:** Agent schreibt deterministische Weltlogik, ein Video-Modell rendert daraus die Optik | F | Sim/Render-Trennung hält die Tür offen für einen generativen Stil-Pass. Jetzt schon: ID-, Tiefen- und Normalen-Puffer als exportierbare Render-Ausgaben vorsehen | offen | arxiv.org/abs/2608.25927 |
| 13 | **Prozedurale Generierung: WFC + Evolution/RL** (globale Eigenschaften wie Erreichbarkeit bleiben schwer) | F | Deterministisches WFC-/Constraint-Modul mit Seed; Agent liefert Beispiel-Tiles und Regeln, Engine prüft Erreichbarkeit über Navigation und meldet strukturiert zurück | offen | arxiv.org/abs/2607.02082 |
| 14 | **Visuelle Regressionstests** (Pixel- und Wahrnehmungs-Diffs; Probleme: Antialiasing, Treiber, Timing) | P im Web | `capture`/`diff`-Operation mit Wahrnehmungsmetrik (z. B. NVIDIA FLIP) und Toleranz pro Plattform; Software-Rasterizer als Referenz-Backend für CI | offen (17.9) | argos-ci.com |
| 15 | **Rust-Hot-Patching mit Subsecond** (Funktionen zur Laufzeit austauschen; nicht bei geänderten Struct-Layouts, nur ein Crate) | E | Tick-Einstieg einmal über `subsecond::call`; bei Layout-Änderungen: Snapshot → neu laden → deterministisch nachsimulieren. Einschränkung kollidiert mit der Crate-Struktur (Spiellogik müsste in einem Crate liegen) | offen | dioxuslabs.com/blog/release-070 |
| 16 | **WASM Component Model für Mods** (wasmtime, WIT-Schnittstellen, Limits pro Mod; ~21 µs pro Aufruf mit frischer Instanz; Kopierkosten an der Grenze) | E | Bestätigt 17.7. WIT als dritte Ausgabe derselben Schema-Quelle. Mods bekommen Events rein, Commands raus (grobkörnig, also wenig Kopien). „Fuel“-Limits sind deterministisch → netz- und replaytauglich | offen | tartanllama.xyz/posts/wasm-plugins |
| 17 | **Firewheel** – Audio-Graph-Engine in Rust, unabhängig vom ECS, räumlicher Klang, WASM-Backend | E | Direkter Kandidat für `knorke-audio` (17.6); Parameter aus Sim-Events per Command | offen | github.com/BillyDM/firewheel |
| 18 | **Textuelle Szenen-Notation** (Bevy BSN) | E | Szenenformat von `knorke-scene` textuell, diff-bar, schema-validiert – für Agenten leichter als Binärformate | geplant (Phase 3) | bevy.org/news/bevys-sixth-birthday |
| 19 | **Netcode modularer:** Replikation/Interessenbereiche getrennt von Vorhersage/Rollback (lightyear + bevy_replicon) | E | Bestätigt die Aufteilung in 17.3 | vorbereitet | github.com/cBournhonesque/lightyear |
| 20 | **ML-Sprite-Pipelines** (Zwischenbilder, Sprite-Sheets per Diffusion) | F | Asset-Import bietet Paletten- und Raster-Prüfung als prüfbare Regeln | offen | arxiv.org/pdf/2610.27253 |
| 21 | **Gaussian Splatting** | E (3D) | Für 2D/2.5D nicht relevant | verworfen – kein Nutzen für 2D | github.com/ReconWorldLab/godot-gaussian-splatting |

**Nachtrag: Fehlererkennung und Replay** (gleiche Recherche, zweiter Teil)

| # | Konzept | Reife | Bedeutung für Knorke | Status | Quelle |
|---|---|---|---|---|---|
| 22 | **Property-based Testing der Simulation mit Shrinking:** zufällige Seeds und Command-Folgen, Invarianten nach jedem Tick, Fehlschläge auf minimale Folge schrumpfen. ddmin ist 1-minimal; Weighted DD braucht ~23 % weniger Läufe. Warnung: naives Schrumpfen erzeugt ungültige Command-Folgen | P (Technik) | Günstigste, wirksamste Maßnahme für den deterministischen Kern. Command-Generator und Shrinker zusammen entwerfen; Engine validiert Commands am Sync-Punkt | vorbereitet (`Invariants`, `minimize`) | arxiv.org/pdf/2411.19410 |
| 23 | **Deterministic Simulation Testing:** ganzes System deterministisch, Exploration verzweigt Zeitlinien, jeder Fund exakt reproduzierbar | P (verteilte Systeme), Demo (Spiele) | Knorke braucht keinen Hypervisor: Snapshot-Fork + `Parallel` ergibt `explore`/`fuzz` | offen | antithesis.com/docs/introduction/how_antithesis_works |
| 24 | **Go-Explore für Spieletests:** Checkpoints sichern, vielversprechende wählen, von dort erkunden; Navmesh als Heuristik und Orakel (Position außerhalb = Glitch, unerreichte Bereiche melden); schlägt Curiosity-RL ohne neuronales Training | F/P (große Studios) | Snapshots liefern das Zurückkehren; Navigation ist Orakel. Für ein kleines Team realistischer als RL | offen | arxiv.org/abs/2209.00570 |
| 25 | **Visuelle Glitch-Erkennung mit Bildmodellen:** referenzbasiert (Frame-Paar) schlägt referenzfrei deutlich; zeitliche Glitches aus Einzelbildern schwer erkennbar | F | Erst Pixel-/Wahrnehmungs-Diff gegen Referenz-Frame derselben Tick/Seed-Kombination, nur Auffälliges an ein Bildmodell. Zeitliche Glitches (Zittern, Teleport) über Invarianten statt Pixel | vorbereitet (`frame_diff`) | arxiv.org/abs/2604.11082 |
| 26 | **Anomalieerkennung auf Telemetrie** (Modelle auf fehlerfreien Event-Folgen; Baseline-Vergleich) | P (Live-Ökonomie), F (Gameplay) | Event-Histogramme pro Tick aus `EventQueue`/`Recorder` gegen Baseline der letzten grünen Version, als CI-Batch | offen | arxiv.org/pdf/2312.08418 |
| 27 | **Replay = Eingaben + Keyframes; Seek über nächsten Keyframe** (seit Jahrzehnten; Retro City Rampage nutzt dieselbe Infrastruktur für Tests und Replays) | P | Umgesetzt, mit Prüfsummen pro Modul zur Eingrenzung | erledigt (ADR 0010) | youtube.com/watch?v=W20t1zCZv8M |
| 28 | **Flight Recorder:** üblich als Video-Ringpuffer oder Prozess-Aufzeichnung (rr); als Zustands-/Eingabe-Ringpuffer kein Produkt gefunden | P (Video/Prozess) | Knorke macht es billiger und besser: Keyframes + Commands, bei Panic/Invariante/Hotkey Dump als Replay; Video bei Bedarf nachrendern | erledigt (`Recorder` mit `window`) | rr-project.org |
| 29 | **Golden Replays als Regressionstests** mit Vergleichsstufen und Neufestschreiben nach gewollten Änderungen | P | Siehe 17.10, offen | offen | – |

**Abgeleitete Leitlinien:**
1. **Eine Schema-Quelle für alles:** Rust-Typen + Reflection erzeugen CLI, Agenten-Skript-API, MCP-Adapter, WIT-Schnittstellen für Mods und Inspektions-Endpunkte (1, 4, 16). Ergänzt ADR 0004.
2. **Determinismus ist Prüf-Infrastruktur:** Eingabespuren, Prüfsummen, Frame-Captures und Bild-Diffs zusammen sind der Prüfer für Agenten-Builds und Playtest-Bots (3, 5, 11, 14). Stützt die Priorität von 17.10.
3. **LLM-Ausgaben sind externe Eingaben** wie Spielereingaben: aufgezeichnet, repliziert, die Simulation bleibt rein (10).
4. **Deterministische 2D-Beleuchtung** ohne zeitliche Akkumulation erleichtert Bildtests (6).
5. **Ein Artefakt für alles:** Das Replay ist Bug-Report, Regressionstest, Fuzzing-Fund, Flight-Recorder-Dump und Agenten-Eingabe (22–29).
6. **Orakel nach Kosten:** Invarianten → Navigations-/Erreichbarkeitsorakel → Bilddiff gegen Referenz → Bildmodell nur zur Einordnung (22–25).

**Recherchelücken:** Kein Spiele-Werkzeug gefunden, das Replay-Logs mit Delta-Debugging kombiniert, und kein Zustands-Ringpuffer-Recorder als Produkt; Prozentzahlen der Glitch-Benchmarks teils nur aus Sekundärquellen. Außerdem nicht belegt: Stand von wgpu 2026, spielespezifische Praxis visueller Regressionstests und Details zu SMART/CA2/GBQA sind nicht belegt. Bei Bedarf gezielt nachrecherchieren.

**Granularity und Knorke (29.12.2026) · erste Fassung im Labor umgesetzt, externe Referenz Reife E.** [Video](https://www.youtube.com/watch?v=AgJ2MdbUCdE), [Quellcode 0.3.5](https://github.com/msa206/Granularity/tree/cbdf62260417525539e553c23d2a40378c68aca9), [eigene Versuche und Grenzen](3d/granularity.md). Im Quellcode belegt sind die Verteilung nach Nachbardichte, geglättete Volumendaten und gemeinsame Eckpunkte entlang intakter Verbindungen. Knorke berechnet Kontakte, Haftung und Bruch in Rust. Die Detailstufe ist frei wählbar. [ADR 0043](adr/0043-materiallabor.md), Ausbau in 17.8.

**Verformung und Flüssigkeit (Recherche 2026-12-02, Primärquellen, offen):**

| Verfahren | Reifegrad und Befund |
|---|---|
| [Small Steps in Physics Simulation, Macklin et al. (2019)](https://diglib.eg.org/items/322424d5-a24f-490a-a6bb-542233852032/full) | Publiziert. Viele kleine Zeitschritte mit je einem Durchgang sind besser als ein großer mit vielen Durchgängen (nur Zusammenfassung gelesen). Umgesetzt in `Cloth`; ein Durchgang nur in eine Richtung zitterte, darum hin und zurück. |
| [Clothing Tool, Unreal Engine](https://dev.epicgames.com/documentation/unreal-engine/clothing-tool-in-unreal-engine), [APEX Clothing, NVIDIA](https://docs.nvidia.com/gameworks/content/gameworkslibrary/physx/apexsdk/1.3.1/APEX_Clothing/Clothing_Module_Doc.html) | Produktion, nur Suchauszüge gelesen. „Max Distance“ (wie weit darf ein Punkt vom Körper weg) und „Backstop“ (nicht nach innen). Umgesetzt als `freedom`. |
| [The Secrets of Cloth Simulation in Alan Wake, Enqvist (2010)](https://www.gamedeveloper.com/programming/the-secrets-of-cloth-simulation-in-i-alan-wake-i-) | Produktion (Remedy), gelesen. Der Stoff bekommt nur einen Teil der Bewegung der Figur zu spüren (dort 10 bis 30 %), sonst reißt es ihn bei Spielbewegungen herum. Umgesetzt als `Fabric::carried`. |
| [Simulating Wind Effects on Cloth and Hair in Disney's Frozen, Wilson et al. (2014)](https://media.disneyanimation.com/uploads/production/publication_asset/115/asset/cloth_hair_wind.pdf) | Produktion, gelesen. Luft zieht und hebt jedes Dreieck mit dem Quadrat der Geschwindigkeit. Umgesetzt in `Cloth::blow`. |
| [Simulation of Clothing with Folds and Wrinkles, Bridson et al. (2003)](https://www.cs.ubc.ca/~rbridson/docs/cloth2003.pdf) | Publiziert, gelesen. Biegung über den Winkel zwischen zwei Dreiecken, Kollisionen so nachbessern, dass Falten bleiben. Offen: Biegung nach Winkel. |
| [Long Range Attachments, Kim, Chentanez und Müller (2012)](https://matthias-research.github.io/pages/publications/sca2012cloth.pdf) | Publiziert, hält langen Stoff billig ungedehnt. **Verworfen:** NVIDIA hält darauf das Patent [US 9,070,220](https://patents.google.com/patent/US9070220). |
| [Fast Simulation of Inextensible Hair and Fur, Müller et al. (2012)](https://matthias-research.github.io/pages/publications/FTLHairFur.pdf) | Publiziert, nur Auszüge gelesen. Einzelne Haarsträhnen in großer Zahl; offen, falls Ketten nicht reichen. |
| [NeDO, Zhou et al. (12/2026)](https://zhoujingyu.com/nedo/), [Code](https://github.com/zhojyu/nedo), [TinyNeDO](https://github.com/wrong-nebula/tinyNeDO) | Ganz neu, Projektseite und README gelesen, das Paper selbst nicht. Ein kleines Netz (rund 114.000 Werte) rechnet den Stoff. Das Durchstechen verhindert nicht das Netz, sondern ein klassischer Schritt dazwischen: „Divide and Truncate“ (DAT, aus NVIDIA Newton) kürzt jede Bewegung, bevor sich Dreiecke kreuzen. Löst nichts, was schon verhakt ist. Code Apache 2.0, amtlich nur für NVIDIA/CUDA; Lizenzlage der Gewichte ungeklärt (Trainingsdaten u. a. SMPL). Keine Messwerte auf AMD gefunden. |
| [Divide and Truncate, Chen, Hsu, Macklin u. a. (2026), arXiv 2604.15513](https://arxiv.org/abs/2604.15513) | Belegt. Je Paar aus Punkt und Dreieck eine Trennebene; jede Verschiebung wird davor gekürzt. Kein Netz, keine Lizenzfrage. Umgesetzt in `Cloth::look_below`/`part`, mit Abweichung: der Körper hält nicht an. |
| [XPBD, Macklin, Müller und Chentanez (2016)](https://matthias-research.github.io/pages/publications/XPBD.pdf) | Publiziertes Verfahren mit Beispielen für Stoff, elastische Körper und Volumenerhalt. Nachgiebigkeit ist invers zur Steifigkeit und wird explizit mit dem Zeitschritt skaliert. Für Knorke vorgeschlagen, noch ohne Prototyp oder Messung. |
| [Meshless Deformations Based on Shape Matching, Müller et al. (2005)](https://cgl.ethz.ch/Downloads/Publications/Papers/2005/Mue05/Mue05.pdf) | Publiziertes Verfahren, das Punktgruppen zur passenden Ruhelage zurückzieht. Kandidat für einen grob diskretisierten Boxsack mit Rückstellung. Eignung für örtlich begrenzte Eindrückung separat prüfen. |
| [Position Based Fluids, Macklin und Müller (2013)](https://matthias-research.github.io/pages/publications/pbf_sig_preprint.pdf) | Publizierte Partikelmethode mit iterativen Dichtebedingungen. Kandidat für kleine Mengen frei fließender Flüssigkeit. Kosten, deterministische Nachbarsuche und Kopplung an Starrkörper sind in Knorke offen. |

**Maße der anatomischen Kontaktskizze (2026-12-03, publizierte Messdaten, im Labor umgesetzt):** Ein gemeinsamer Maßstab orientiert sich an [Veale et al.](https://pubmed.ncbi.nlm.nih.gov/25487360/) mit 13,12 cm erigierter Länge und 11,66 cm erigiertem Umfang. Die Kanalachse im Modell misst 8,1 cm und liegt zwischen den von [Luo et al.](https://pmc.ncbi.nlm.nih.gov/articles/PMC4916004/) per MRT gemessenen mittleren Ruhelängen der vorderen und hinteren Vaginalwand (6,3 bzw. 9,8 cm). Für die Eichel dienen 3,04 cm im gestreckten Zustand aus [Mehraban et al.](https://www.nature.com/articles/3901532) als Längenreferenz. Die modellierten rund 4 cm am Eichelrand sind vom Verhältnis zwischen Ruhedurchmesser und Schaftumfang bei [Nguyen Hoai et al.](https://pubmed.ncbi.nlm.nih.gov/33484108/) abgeleitet. Anatomie, Belastung und Materialparameter bleiben vereinfacht.

**Außenansicht der Kontaktskizze (2026-12-03, Lehrmaterial des NCI, im Labor umgesetzt):** Der Blick folgt der anatomischen Orientierung aus [SEER External Genitalia](https://training.seer.cancer.gov/anatomy/reproductive/female/genitalia.html). Die Klitoris liegt über der Harnröhrenöffnung und dem Vaginaleingang. Die leicht seitlich versetzte Außenansicht zeigt den trockenen Kontakt mit sichtbarem Schaft und nutzt denselben Kraftantrieb und dieselben Reibwerte wie der Beckenschnitt.

**Virtualisierte Geometrie (2026-12-18, Produktion, durch Primärquelle belegt):** [Epic beschreibt Nanite](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-virtualized-geometry-in-unreal-engine) als Hierarchie von Dreiecksgruppen. Die Kameraansicht bestimmt die Detailstufe jeder Gruppe. Benachbarte Gruppen schließen auch bei verschiedenen Stufen lückenlos aneinander an. Die Engine lädt Geometrie bei Bedarf nach. Knorkes eigene Umsetzung und Grenzen stehen in [17.14](#1714-3d-engine-aus-pixelraum-entwurf-2026-11-27).

**Unreal-Übersicht zu Rendering und Grafik (2026-12-20, Primärquelle, nur die Übersichtsseite gelesen):** Die Seite [Designing Visuals, Rendering, and Graphics](https://dev.epicgames.com/documentation/unreal-engine/designing-visuals-rendering-and-graphics-with-unreal-engine) (Unreal 5.9) wurde per Subagent nach Funktionen durchsucht, die Knorke übernehmen kann. Die Einordnung ist meine Einschätzung, keine Messung.

| Funktion | Status in Knorke |
|---|---|
| Virtualisierte Geometrie, Schattenkarten, Nebel, Himmel, Grading, Bloom, Verdeckung | vorhanden |
| Orthografische Kamera | offen im 3D-Renderer – Korrektur 2026-12-21: Die Projektion gibt es in `knorke-math`, `knorke-scene3d::Camera` kennt nur die Perspektive |
| Materialien mit Rauheit und Metall | erledigt 2026-12-20 (3D-3 C7) |
| Decals | vorbereitet – Einschussmarken im Schießstand sind Flächen über der Oberfläche, kein allgemeines Decal |
| Partikel-Effekte | vorbereitet – Funken und Mündungsfeuer im Schießstand über `DrawItem::Particle` |
| Skelett-Animation | erledigt 2026-12-21 – Plan 17.4 |
| Shader-Cache gegen den langsamen ersten Aufbau (Wizardry: erstes Bild 1,4 bis 1,8 s) | offen |
| Diagnose-Ansichten (Tiefe, Normalen, Detailstufen) | erledigt 2026-12-22 ([3D-3 C11](3d/3d-3-gpu-licht.md#c11-diagnose-ansichten)) |
| Textur-Streaming, volumetrische Wolken | erledigt 2026-12-28 (17.20) |
| Spiegelungen, einfaches indirektes Licht | erledigt 2026-12-21 für feste Szenen: Umgebungslicht aus drei Farben (3D-3 C8) und eine Sonde mit Bildern der Szene ([3D-3 C9](3d/3d-3-gpu-licht.md#c9-sonde)). Offen: Spiegelbild für Bewegtes (Spiegelung aus dem fertigen Bild, in Unreal und Unity „Screen Space Reflections“, oder ebene Spiegel) – erst wenn ein Spiel es braucht |
| Dunkle Ecken (SSAO) | erledigt 2026-12-22 ([3D-3 C10](3d/3d-3-gpu-licht.md#c10-dunkle-ecken)). Verfahren GTAO nach Jimenez, Wu, Pesce, Jarabo: „Practical Real-Time Strategies for Accurate Indirect Occlusion“, SIGGRAPH 2016. Reifegrad: weit verbreitet (Einschätzung). Aus dem Gedächtnis umgesetzt und selbst nachgerechnet, Quelle nicht neu gelesen, also **nicht belegt** |
| Lumen, Raytracing, Path Tracer, TSR, Substrate, Film-Rendering, Mobil-Renderer | Path Tracer als Referenz erledigt, TSR erledigt 2026-12-28, Strahlen in Software (wie Lumen) offen, erster Versuch nicht übernommen (17.20); der Rest verworfen – zu groß für den Nutzen |

**Nachtrag 2026-12-21 (Primärquelle, 19 Unterseiten von Unreal 5.9 gelesen):** Die Übersichtsseite nennt fast nur Überschriften. Deshalb per Subagent gelesen und in eigenen Worten zusammengefasst: `features-and-properties-of-lights`, `shadowing`, `reflections-environment`, `global-illumination`, `environmental-light-with-fog-clouds-sky-and-atmosphere`, `light-types-and-their-mobility`, `post-process-effects`, `anti-aliasing-and-upscaling`, `rendering-components`, `physically-based-materials`, `unreal-engine-materials`, `forward-shading-renderer`, `optimizing-and-debugging-projects-for-realtime-rendering`, `visibility-and-occlusion-culling`, `creating-and-using-lods`, `fshadercache`, `mesh-distance-fields`, `virtual-texturing` und `texture-streaming` (jeweils `https://dev.epicgames.com/documentation/unreal-engine/<name>-in-unreal-engine`, die Material-Seite ohne den Zusatz). Die vollständige Arbeitsliste daraus steht in [17.20](#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Befund für Knorke, weil auch Knorke vorwärts zeichnet: Unreals Forward-Renderer kann laut seiner Seite MSAA, mehrere gemischte Reflexionssonden mit Parallaxe-Korrektur, ebene Spiegel, Decals, Licht-Masken und Kapsel-Schatten, und er sortiert Lichter und Sonden in ein Raster. Er kann keine Verfahren aus dem fertigen Bild (SSR, SSAO, Kontaktschatten). Nicht gelesen sind die Unterseiten der einzelnen Effekte und die Karten zu Lumen, Nanite, Substrate, Path Tracer, Texturen, Skelett-Meshes, Niagara, Gelände, Lightmaps, Mobil, den Werkzeugen und der Grafik-Programmierung.

**Bewegungen aus Text und Video (2026-12-26, Projektseiten und Modellkarten, nicht ausprobiert):** [Kimodo](https://research.nvidia.com/labs/sil/projects/kimodo) macht aus Text Bewegungen, [GEM-X](https://github.com/NVlabs/gem-x) aus einem Video (77 Gelenke). Reife E. Code Apache 2.0, Gewichte unter NVIDIA-Lizenz (Verkauf erlaubt: nur Sekundärquelle), [Kimodo-SMPLX](https://huggingface.co/nvidia/Kimodo-SMPLX-RP-v1) nur Forschung. Weicher Sturz nach [Lincoln Margison](https://www.youtube.com/watch?v=yY6vck8SuCY) (umgesetzt). Alle 23 Videos: [animation-videos.md](3d/animation-videos.md).

**Unity-Übersicht (2026-12-21, Primärquelle, drei Handbuchseiten gelesen):** Per Subagent gelesen wurden der [Vergleich der Render-Pipelines](https://docs.unity.com/en-us/engine/6000.0/manual/render-pipelines/choose-a-render-pipeline/feature-comparison), die [Handbuch-Startseite](https://docs.unity.com/en-us/engine/6000.0/manual) und die [Animationsseite](https://docs.unity.com/en-us/engine/6000.0/manual/animation-section) von Unity 6. Die Seiten zu Grafik-Übersicht und Navigation lieferten 404. Navigation, LOD, ECS, Timeline und Werkzeuge sind deshalb nicht aus der Quelle belegt. Die Einordnung ist meine Einschätzung, keine Messung. Manuel hat noch nicht entschieden, was davon gebaut wird.

| Funktion in Unity | Status in Knorke |
|---|---|
| Animator mit Zustandsautomat und Überblenden, Übertragen von Animationen zwischen Figuren | Überblenden erledigt 2026-12-21 (`knorke-animation`, Plan 17.4); den Zustand wählt das Spiel; Übertragen offen |
| Lichtsonden und Adaptive Probe Volumes (indirektes Licht für bewegte Figuren), gebackenes Licht | erster Schritt erledigt 2026-12-21: Streulicht nach Flächenrichtung, erst aus Himmel, Horizont und Boden ([3D-3 C8](3d/3d-3-gpu-licht.md#c8-umgebungslicht)), dann aus einer Sonde mit Bildern der Szene ([3D-3 C9](3d/3d-3-gpu-licht.md#c9-sonde)). Offen: mehrere Sonden mit Überblenden, damit eine Figur beim Gehen das Licht ihres Ortes bekommt; gebackenes Licht |
| Reflexionssonden | erledigt 2026-12-21 mit einer Sonde je Szene ([3D-3 C9](3d/3d-3-gpu-licht.md#c9-sonde)): Flächen mit `Surface` spiegeln die Szene, Box-Projektion, Schärfe nach Rauheit; ohne Würfel-Texturen gebaut (Tabelle im Storage-Buffer). Offen: mehrere Sonden mit Überblenden, helle Lichter über Weiß (HDR), Spiegelbild für Bewegtes |
| Decal-Projektor | vorbereitet – wie in der Unreal-Tabelle |
| VFX Graph (Partikel auf der GPU) | vorbereitet – Partikel über `DrawItem::Particle`, auf der CPU erzeugt |
| GPU Resident Drawer, GPU-Verdeckung, SRP Batcher | vorhanden in anderer Form (virtualisierte Geometrie, Tiefenpyramide) |
| Kaskaden-Schatten, weiche Schatten | vorhanden mit einer Karte für die Sonne, dazu eine feine nahe am Auge (3D-3 C14); bis zu drei Stufen erledigt 2026-12-28 (17.20 A13) |
| Nachbearbeitung: Bloom, Grading, Tonemapping | vorhanden (`knorke-post`); SSAO (dunkle Ecken) erledigt 2026-12-22 ([3D-3 C10](3d/3d-3-gpu-licht.md#c10-dunkle-ecken)); Tiefenunschärfe erledigt 2026-12-24 ([3D-3 C17](3d/3d-3-gpu-licht.md#c17-linse-belichtung-und-unschärfe)); Bewegungsunschärfe erledigt 2026-12-28 ([Linse](3d/unreal/lens.md#bewegungsunschärfe)) |
| Hochskalieren (STP, FSR) und TAA | offen – erst bei einem Spiel, das die Bildrate nicht hält |
| Gelände mit Bäumen und Details | offen – erst bei einem Spiel im Freien |
| Rendering Debugger, GPU-Profiler | Ansichten und Zähler erledigt 2026-12-22 ([3D-3 C11](3d/3d-3-gpu-licht.md#c11-diagnose-ansichten)); GPU-Zeit je Pass gibt SDL-GPU nicht her (17.20 B) |
| Shader Graph, Hardware-Raytracing, Wasser-Simulation, DLSS | verworfen – zu groß für den Nutzen, Shader schreibt bei Knorke der Agent als Text. Wolken mit Körper und ein Path Tracer zum Prüfen gibt es seit 2026-12-28 (17.20). Meer und Wolken als reines Bild gibt es seit 2026-12-24 (3D-3 C23) |

### 17.12 Chiaro-Port nach Rust und Integration (vorgesehen 2026-11-23)

Status: **erledigt** 2026-11-27 (Port abgeschlossen, C++-Chiaro archiviert, ADR 0014, 0015; ADR 0017 angenommen). Abschnitt archiviert: [`docs/archiv/17-12-chiaro-port.md`](archiv/17-12-chiaro-port.md); laufender Stand der Pakete in `docs/chiaro-port/ABLAUF.md`.

Noch offen:
- **Dirty-`BitSet`s im `ObstacleStore`** (aus P23): behalten oder mit einer Snapshot-Version entfernen – entscheiden, sobald ein Verbraucher „geändert seit meinem letzten Blick“ braucht.
- **Projektionen außer Identität/Ortho** ohne GPU-Test (aus P25).
- **Leistung der Lichtstreifen** (Szene `shafts`, P30; siehe `ABLAUF.md`).
- **MSL für eigene Shader** (DXC kann kein MSL).
- **D3D12-Lauf der eigenen Shader** (nur Vulkan getestet).
- **Muster (P15/P28), Reste:** Atlas-Textur schrumpft mit dem Store (Wirkung nicht gemessen); Rotation nur bei 30° und 17° gegen Chiaro gemessen.
- **`encode_surface_sprite` parallel** – erst messen, wenn große Atlanten da sind.
- **Klassen-Texturen (E53) in `Inspect`**.
- ~~**Ein Shader-Paket für alles** (`knorke-chiaro`) statt eines Pakets pro Crate (ADR 0014 §3).~~ **Erledigt 2026-11-30** (17.17): je Crate ein Paket, `ShaderPacks`.
- ~~**`Projection` doppelt in light2d/post** – zurückgestellt (API-Änderung).~~ **Erledigt 2026-11-30** (17.17): `knorke_math::Projection`, Codes `knorke.math.projection.*`.
- **Stabile `Allocator`-API** (`Vec::new_in`) für Arenen in Pfaden ohne Allokation – Idee.

### 17.13 2D-Licht neu denken (Entwurf 2026-11-25)

Status: **erledigt** 2026-11-27 – ADR 0019 (Lichtzeilen) angenommen und umgesetzt (L1–L7), Chiaros Schatten-Weg und Distanzfeld gelöscht (Abschnitt 16). Abschnitt archiviert: [`docs/archiv/17-13-2d-licht-neu.md`](archiv/17-13-2d-licht-neu.md).

Noch offen:
- **Versuch Schritt 1, Reste:** Lichtkeil auf einem Autodach, schwebende Hindernisse weich, Nachlauf-Pass verbilligen.
- **Versuch Schritt 3:** Draufsicht mit dünnen Wänden.
- **L2:** Wahrheitsbild der Probe kennt keine Masken.
- **L3:** zweiseitige und liegende Rechtecke nur im Unit-Test; ein dritter Lauf wird mit dem zweiten verbunden; weiche Enden eines Laufs nehmen beide den Abstand seines Beginns; zwei aneinanderstoßende Läufe zählen als zwei Kreuzungen (Chiaro: eine).
- **L4:** kein GPU-Test für weiche Lampe mit durchscheinender Wand und für Kachel-Zellen mit Deckkraft; Polygon-Fall im Lichtpass ungetestet.
- **L5/L7:** Lichtstreifen der Medium-Stufe aus Zeile und Karte statt Polar- und Sonnen-Höhen-Atlas samt Umrechnung (`medium_light`/`medium_directional` lesen direkt).
- **L6:** feste/bewegte Zeile für Lampen mit beweglichen Hindernissen in Reichweite; Grundlicht plus Korrektur (Grundlicht + Bildlicht); Neubau nur der betroffenen Winkel, wenn ein Hindernis durch den Rand-Streifen in die Reichweite kommt.
- **L7:** 512 Winkel für kleine Lampen (nicht umgesetzt).
- **Schräge Dächer/Rampen** (gehen nur als Stufen).
- **Schatten in die Lichtkarte malen statt marschieren** – Idee.
- **Tricks für wenig Arbeit pro Pixel:** enge Formen statt Rechtecke; Lampen-Schleife pro Kachel; wandernde Lampen billig halten; halbe Auflösung (vertagt).
- **Eine Lampensorte mit Parametern** – vorbereitet (ADR 0019 Abschnitt 2).
- **Kaskaden als abschaltbare Zusatzstufe** für leuchtende Flächen und indirektes Licht – erst nach dem Kern.
- **Lichtpuffer unbewegter Lampen in Bodenkoordinaten zwischenspeichern**.
- **Aufräumen:** `LightDesc::inside_obstacle` (Snapshot-Format).

### 17.14 3D-Engine aus pixelraum (Entwurf 2026-11-27)

Ziel (Manuel, 2026-11-27): pixelraum (`knorke-render` + `knorke-lighting`) wird Schritt für Schritt eine vollwertige 3D-Engine für verschiedene Spiele: zuerst Wizardry 7 (Gitter-Dungeon, Pixel-Look), später ein Ego-Shooter. Beschlossen in **ADR 0021** (angenommen 2026-11-27): eine gemeinsame Szene, zwei Renderwege (CPU für Pixel-Look und als Referenz, GPU als Hauptweg), Schatten über Schattenkarten, `knorke-post` für beide, Einsatzprofile in `knorke-integration`.

| Schritt | Inhalt | Status |
|---|---|---|
| 3D-1 | Szenenmodell aus `knorke-render` herauslösen, Meshes gleichberechtigt | erledigt 2026-12-16: C1–C5b (Crate `knorke-scene3d`, `Textures`, `GridMesh`, `Mesh`/`MeshDraw`, `Scene3d`/`DrawList`, `RendererCore`; Goldens, `parity.rs`, Vertragstests grün; Emitter und Backdrops bleiben bis 3D-2 im Renderer); Wizardry 7 linkt gegen den Stand. Nächster Schritt: 3D-2 – Details `docs/3d/3d-1-szenenmodell.md` |
| 3D-2 | GPU-Raster derselben Szene, danach `knorke-post`, Vergleich gegen CPU-Goldens | erledigt 2026-12-16: C0–C7 ( `View`, Backdrop-Layer und 1/16-Projektion gemeinsam in `knorke-scene3d`; Tiefe und Cull in `knorke-gpu`; Crate `knorke-render3d` mit `ViewUniform`, `TexelPool` und `Renderer3d`: opake Gitter in 8×8-Chunks und Meshes auf der GPU, Vulkan und D3D12 gleich, höchstens 0,33 % Pixel über ±2 gegen die CPU; C4 dazu Sprites, Backdrop und Schnee; Emitter jetzt in der Szene; C5: 20 Goldens auf der GPU, `RASTER3D` = 0,4 % Ausreißer über ±2, Post-Kette pixelgleich; C6: Glas, Alpha- und additive Sprites, Meshes und Partikel, pro Eintrag von fern nach nah sortiert, Ausreißer weiter höchstens 0,31 %; C7: Textur-LOD mit Fern-Stufen im Texel-Pool, Stufenwahl wie die CPU, 3 Kontur-Goldens). Nächster Schritt: 3D-3 – Details [3D-2](3d/3d-2-gpu-raster.md) |
| 3D-3 | GPU-Licht mit Schattenkarten, Materialien, Nebel, Pixel-Look auf der GPU | erledigt 2026-12-18 bis auf Materialien: E1–E5 entschieden 2026-12-18 (Empfehlungen, ADR 0021 Schnitt 3D-3); C0 (Lichtmodell nach `knorke-scene3d`) erledigt 2026-12-18; C1 (`Scene3d::lights` als eine Quelle für CPU und GPU, Licht ohne Schatten auf der GPU mit Umgebung, Sonne, Punktlichtern, Flackern, Lichtstufen und Partikel-Licht, `LIT3D` = 0,4 %, gemessen höchstens 0,32 %, 2 beleuchtete Goldens auf der GPU) erledigt 2026-12-18; C2 (Sonnenschatten auf der GPU: Karte in `R32F` mit linearer Tiefe, Box und Bias wie die CPU, Schattenquader mit `SIDE_SUN_ONLY`, Karte nur bei neuem Schlüssel; 11 Goldens mit harter Sonne auf der GPU, höchstens 17 Ausreißer, Vergleichsszene höchstens 0,35 %, `LIT3D` unverändert) erledigt 2026-12-18; C3 (Punktlicht-Schatten auf der GPU: Würfelseiten im `R32F`-Atlas, eine Zeile je Licht, Normalen-Versatz, Billboards je Licht gedreht und an der Achse abgefragt, Schlüssel je Licht; 3 Goldens mit Fackelschatten auf der GPU, je 8 Ausreißer, Vergleichsszene höchstens 0,36 %, `LIT3D` unverändert) erledigt 2026-12-18; C4 (weiche Schatten im 3×3-Muster der CPU für Sonne und Punktlichter, Stipple durchsichtiger Werfer im Schatten-Shader: Glas, Alpha-Sprites und -Meshes; 5 Goldens neu auf der GPU, zusammen 21 beleuchtete; Vergleichsszene mit Stipple und weichen Kanten höchstens 0,42 %, `LIT3D` gemessen auf 0,5 %) erledigt 2026-12-18; C5 (Nebel, Himmelsverlauf, Himmelstönung, Grading und Backdrop-Tönung auf der GPU, Tönung in `Scene3d::lights`, `Look` in `knorke-scene3d`; `doom_light` auf der GPU, Vergleichsszene mit Look höchstens 0,41 %, `LIT3D` unverändert) erledigt 2026-12-18; C6 (Look-Pass mit Palette, Dither und Konturen, altes Richtungslicht, `Palette` in `knorke-scene3d`, `DrawItem::Particle`; alle 55 Goldens auf der GPU, höchstens 0,18 % Ausreißer, Vergleichsszene mit Look-Pass höchstens 0,35 %, `LIT3D` unverändert) erledigt 2026-12-18; volle Abnahme 2026-12-18 grün. C7 Materialien (Rauheit und Metall je Textur, `Textures::set_surface`, nur GPU, standardmäßig aus) erledigt 2026-12-20 auf Wunsch von Manuel. C8 Umgebungslicht (`Options3d::environment`: Streulicht und Spiegelung aus Himmel, Horizont und Boden, nur GPU, standardmäßig aus) erledigt 2026-12-21 auf Wunsch von Manuel. C9 Sonde (`Renderer3d::take_probe` und `Options3d::probe`: Streulicht und Spiegelung aus sechs Bildern der Szene, Box-Projektion, nur GPU, standardmäßig aus) erledigt 2026-12-21 auf Wunsch von Manuel. C10 Dunkle Ecken (`Options3d::ambient_occlusion`: Schatten in Ecken und Fugen aus dem Tiefenpuffer, nur GPU, standardmäßig aus) erledigt 2026-12-22. C11 Diagnose-Ansichten (`Options3d::inspect`, `Renderer3d::map`, mehr Zähler) erledigt 2026-12-22. Nächster Schritt: 3D-5 (Manuel 2026-12-20: nach den Materialien) – Details [3D-3](3d/3d-3-gpu-licht.md) |
| 3D-4 | Wizardry 7 auf Knorke (C-ABI `knorke-abi`, 17.1) | erledigt 2026-11-28 über `knorke-pixel-c` (ADR 0024); `knorke-abi` offen |
| 3D-4b | Wizardry 7 mit GPU-Bild | Weg 1 erledigt 2026-12-18 (Manuel: erst das Bild, die CPU liefert weiter Tiefe und Picking): `pr_set_gpu`, Test `bindings/knorke-pixel-c/tests/gpu.rs` (Wizardry-Szene mit Licht, Schatten, Nebel, Blending und Palette, höchstens 0,34 % Ausreißer, `LIT3D`; ohne Wände 48 %), im Spiel mit `W7_GPU=1` auf Branch `knorke-gpu` von Wizardry gleich aussehend, auch Ultrawide. Langsamer, weil beide zeichnen: Median 38 → 45 ms je Bild bei 176 × 112, 87 → 107 ms bei Ultrawide 1716 × 720, erstes Bild 1,4–1,8 s (Gerät und Pipelines). Weg 2 (Tiefe und Picking von der GPU, CPU-Raster aus) offen – nur wenn Wizardry schneller werden soll ([stand.md](stand.md)) |
| 3D-5 | Shooter-Grundlagen (Kollision 17.8, Sichtbarkeit, Animation 17.4, Maus), Demo | in Arbeit: Weg A (Schießstand) und Weg B (Wachen, die aufwachen, herankommen und zurückschießen) erledigt 2026-12-20 nach Manuels Entscheidungen, Wachen als Körper mit Skelett-Animation und wahlweise aus einer GLB-Datei 2026-12-21 – Crate `knorke-range` mit Laufen über `knorke-collision`, Mausblick (`Host::capture_mouse`, `InputEvent::MouseMove`), Schüssen auf Scheiben, Marken und Funken, Hof als virtualisierte Geometrie, Boden spiegelt den Hof über eine Sonde (3D-3 C9); Tests ohne Fenster und Bildtest auf Vulkan und D3D12. Offen: Spieltest und Werte der Wachen, Sichtbarkeit, Level-Format, Wegsuche, `Profile` – Details [3D-5](3d/3d-5-shooter.md) |
| knorke-1 | Virtualisierte Geometrie nach dem Vorbild von Nanite ([17.11](#1711-aktuell-diskutierte-und-erforschte-konzepte-recherche-2026-11-23)) | Ziel C von Manuel (2026-12-18), erste Fassung umgesetzt. Automatische Detailstufen innerhalb eines Modells, GPU-Auswahl, Kompression und Nachladen unter Speicherlimit. [Ausbau und Prüfkriterien](3d/virtualisierte-geometrie.md#ausbau-nach-ziel-c), [ADR 0042](adr/0042-virtualisierte-geometrie.md). |
| C1 | Seitenpuffer nach tatsächlichen Geometriegrößen aufteilen | erledigt 2026-12-18 – [Messung](stand.md#c1-seitenpuffer) mit zwei Speichergrenzen, Kamerawechsel auf Vulkan und D3D12 |
| C2 | Mehrere Modelle und Instanzen in einer begehbaren Szene unter gemeinsamem Speicherbudget | erledigt 2026-12-19 für statische Verschiebungen und eine gemeinsame Textur – [Messung](stand.md#c2-innenhof) und [Start](3d/virtualisierte-geometrie.md#innenhof-starten) |
| C3 | Verdeckte Geometrie von der GPU ausschließen | erledigt 2026-12-19 für vorangestellte Hindernisse – [GPU-Tiefenpyramide](stand.md#c3-gpu-tiefenpyramide) für komplexe und virtualisierte Modelle. Keine gegenseitige Verdeckung innerhalb desselben Handles |
| C4 | Schatten und Detailwechsel | [Schatten und Hysterese](stand.md#c4-schatten-und-bewegung) sowie [16 Übergangsstufen unter Speicherdruck](stand.md#c4-detailübergänge) geprüft 2026-12-19. Sichtbare Wechsel bei Seitenmangel bleiben möglich |
| C5 | Vergleich mit Unreal und einem echten Spiel | [Knorke-Messung und Szenenexport](stand.md#c5-innenhof) 2026-12-19. Direkter Unreal-Vergleich und Spieltest offen |
| – | CPU-Bild an `knorke-post` geben | verworfen 2026-11-27 – Post braucht ohnehin die GPU, also gleich alles auf der GPU (ADR 0021) |
| – | Lichtzeilen (ADR 0019) als Sonderweg für reine Gitter-Welten | offen – nur nach Messung |

**Allgemeines aus Wizardry 7 `revised/view3d` (Durchsicht 2026-11-28, Manuel: nur Verallgemeinerbares in die Engine, die Gestaltung bleibt im Spiel):**

| Punkt | Status |
|---|---|
| Kamera-Gleiten zwischen zwei Posen (Schritt/Drehung, sanftes Auslaufen, kurzer Drehweg): `Camera::glide` | erledigt 2026-11-28 |
| Lage eines Punkts zur Kamera von oben (Tiefe, seitlich) für Nah- und Flanken-Ausblendung: `Camera::ground_offset`; Grenzwerte setzt das Spiel | erledigt 2026-11-28 |
| Tageszeit-Licht (Sonne, Mond, Umgebungslicht, Wert `day` für eigene Lichter wie eine Fackel), Uhrzeit von außen, alle Werte als Felder: `knorke_integration::daylight::DayCycle` | erledigt 2026-11-28 |
| Texturen mit Detailstufen (automatisch und vom Aufrufer) | war schon da (`Texture::add_level`) |
| Linsenversatz für Breitbild | war schon da (`Camera::shift_x/y`) |
| Gruben, Leitern, Treppen: allgemeiner Teil (Stockwerke, Boden-/Deckenhöhen, Stufen, Türarten) | war schon da (`GridMap::with_levels`, `Span`, `DOOR_*`) |
| Einzelne auffällige Texel glätten (`despeckle`), Farbangleich ferner Detailstufen | offen – erst bei einem zweiten Nutzer |
| Türen, Tore, Türrahmen, Bögen, Bäume/Gras, Himmel, Abgreifen der Originalgrafik | verworfen für die Engine: Gestaltung des Spiels |
| C-Schnittstelle als Ersatz für `pixelraum.h` (ADR 0024): `bindings/knorke-pixel-c`, gleiche `pr_*`-API; ohne Licht/Nebel/Mischung bytegleich zu pixelraum (`tests/parity.rs`), mit Licht anders (lineares Licht, ADR 0013), von Manuel 2026-11-28 angenommen | erledigt 2026-11-28 |
| Wizardry-Build auf `knorke-pixel-c` umgestellt (wizardry7 `9e1f82c0`, Fackel an lineares Licht angepasst), pixelraum nach `D:\Entwicklung\_Archiv\pixelraum` | erledigt 2026-11-28 |
| Wünsche von Wizardry (2026-11-28): `pr_emitter_set` wirkt (`Renderer::set_emitter`); Tageszeit-Licht über C (`pr_default_day_cycle`, `pr_set_daylight`); Nah-Ausblendung `NearFade` / `pr_near_fade` | erledigt 2026-11-28 |
| C-Setter `pr_set_day_min_elevation` (Mindesthöhe von Sonne/Mond, `PR_DayCycle` bleibt eingefroren) | erledigt 2026-11-30 |
| Wünsche von Wizardry (2026-12-15): Himmelsverlauf mit Dunst am Horizont, Nebelfarbe nach Tageszeit statt Schwarz, Nacht-Farbkorrektur. In der Engine nur der allgemeine Teil (`set_sky_gradient`, `set_grade`, `day_color` und die `pr_*`-Setter); Farben und Stärken setzt das Spiel. Fackelschatten brauchten nichts Neues (`PR_Light.shadows`). Befund: Punktlicht-Schatten auf Billboards werden auf der Sprite-Achse nachgeschlagen; steht die Achse hinter einer Gitterwand (Baum in fester Waldzelle), wird der Sprite in waagrechten Streifen dunkel. | erledigt 2026-12-15; Billboard-Befund offen |
| Einzelne `// SAFETY:`-Kommentare in `knorke-pixel-c` fehlen; `DayCycle` ohne Mindesthöhe der Sonne am Horizont (Wizardry hatte eine) | erledigt 2026-11-30 – jeder `unsafe`-Block mit `// SAFETY:`, Crate-Doku `# Safety`, Lints `unsafe_op_in_unsafe_fn`/`undocumented_unsafe_blocks` auf `deny`; `pr_set_options` liest erst das Größenfeld (vorher `&PR_Options` auf evtl. kleinerer Struct). `DayCycle::min_elevation` (Standard 0, bitgleich). **Offen (Manuel):** `PR_DayCycle` hat das Feld nicht – neue C-Struct-Version oder eigener `pr_*`-Setter? |

### 17.15 Einschätzung und Arbeitsliste (2026-11-28)

Gesamtblick auf den Stand mit einer geordneten Liste der nächsten Schritte: `docs/archiv/einschaetzung-2026-11-28.md` (archiviert 2026-11-30). Status: **weitgehend erledigt** (2026-11-30: A1, A2, A3, B1 und C1 erledigt, als Nächstes A4; Stand-Block oben in der Datei) – entschieden (Manuel, 2026-11-28): Reihenfolge C1, dann A1–A3, dann B1 (Kollision) – Stand 2026-11-28: A1 (ADR 0022), A2 (ADR 0023), A3 (ADR 0025) und B1 (ADR 0026) erledigt, als Nächstes A4 –, dann das erste Spiel (A4), danach Wizardry 7. **Erstes Spiel:** kleines Schleich- und Schießspiel im Hof der Wachmann-Szene – Figur steuern, Wachen sehen im Licht besser, Ziel erreichen oder erwischt werden, Neustart; Schießen schaltet eine Wache aus, ist aber laut und lockt andere an. Zweck: die typischen Grundmechaniken (Bewegen, Sehen, Hören, Treffer, Sieg/Niederlage) einmal ganz durchspielen. Schießen braucht Kollision, deshalb B1 vor A4. Neu gegenüber dem bisherigen Backlog (standen nirgends): **Schrift und einfache Oberfläche** (erledigt 2026-11-28, ADR 0025; offen bleiben GPU-Textpfad für 3D, Kerning/Shaping, Layout-System, Maus im Menü), **Spielstände als Dateiformat mit Version und Szenen-Kennung** (offen), **Dauer der Prüfkette messen** (offen), **Plan-Abschnitt 16 kürzen, Berichte auslagern** (erledigt 2026-11-28: Berichte in `docs/stand.md`, Abschnitt 16 hat eine Zeile je Baustein).

Offene Punkte der Einschätzung (übernommen beim Archivieren, 2026-11-30):

| Punkt | Status |
|---|---|
| A4 erstes Spiel (Stealth-Hof als Schleich- und Schießspiel) | in Arbeit – Abnahme siehe 17.19, ADR 0031 |
| B2 Sprite-Animation (`knorke-animation`, Ereignisse als Events) | offen – 17.4 |
| B3 Spielstände als Datei (Version, Szenen-Kennung) | offen – Grundlage in ADR 0031 (Welt-Snapshot aus Komponenten) |
| B4 Agenten-Ebene Stufe 3 (`query`, `observe`, `verify`, MCP); Profile ohne Änderung an `knorke-agent` | teils – Profil-Vertrag in ADR 0031; Operationen offen |
| B5 3D-1 bis 3D-3 | erledigt 2026-12-18 (Materialien vertagt) – 17.14 |
| C2 CI mit lavapipe für Bildtests | offen |
| C3 D3D12 für eigene Shader | offen |
| C4 `knorke-light2d` durchsehen, Module gruppieren, `shafts` ~34 % langsamer als Chiaro | teils erledigt 2026-11-30 (Module nach Rolle gruppiert, Abschnitt 16); `shafts`-Leistung offen |
| C5 Dauer der Prüfkette messen | teils 2026-11-30 – warm: fmt 3 s, clippy 5 s, test (GPU) 385 s, no-default 65 s, deps 2 s, standalone 13 s; release offen (`docs/stand.md`) |
| C6 Rest: `Column` statt Slices, `Invariants` für KI | offen – mit A4, nur wo das Spiel es braucht |

### 17.16 Zusammenarbeit mit RelicForge (Vorschlag 2026-11-29)

RelicForge (`D:\Entwicklung\Foundry-DSA\RelicForge`, eigenes Repo, entschieden von Manuel 2026-11-29) ist das Werkzeug für 3D-Assets (KI-Pipeline Bild → GLB, Bauteile, Farben, abgetrennte Teile wie Wasser, später Animation). Es nutzt Knorke von außen (`knorke-render` als Vorschau, seit 2026-11-29); Knorke kennt RelicForge nicht (ADR 0001).

| Punkt | Status |
|---|---|
| Austauschformat GLB-Teilmenge `knorke-mesh/1` + `Folder::mesh` in `knorke-assets` (ADR 0028) | erledigt 2026-11-29 (Schritte 1–2) – entschieden (Manuel): eigener JSON-Leser statt `serde_json`, Laden vor 3D-1; Wandbrunnen aus RelicForge lädt (2 Teile, UV + PNG) |
| Wandbrunnen im Wizardry-Look (ADR 0029): `pixelate` erledigt 2026-11-29. Offen: Pixelraster-Einrasten gegen Flimmern beim Drehen; Gesicht über kräftigere Textur in RelicForge; Mesh in der Szene (ADR 0028 Schritt 3) | teils erledigt, Rest offen |
| Szenen-Komponente mit Mesh-ID, Teile im Renderer | offen – hängt an 3D-1 (17.14) |
| Animationsangaben `uv_scroll`/`ripple` abspielen (Wasser des Wandbrunnens) | offen – mit 17.4 |

### 17.17 Konsolidierung (2026-11-30)

**Unfertiger Stand von Teil 3:** [`docs/offen-2026-11-30.md`](offen-2026-11-30.md) (abgebrochene Farbumstellung light2d/post, fehlende volle Prüfkette, offene Entscheidungen).

Durchsicht des ganzen Repos vor dem ersten Spiel (A4): Doku-Stand, Doppelungen zwischen Crates, Regelkonformität. **Rahmen (Manuel, 2026-11-30): keine Rückwärtskompatibilität nötig, alle sinnvollen Breaking Changes erlaubt** – außer an der C-Schnittstelle, die externe Hosts (Wizardry 7) linken. Querschnittsregeln dazu in ADR 0030 (angenommen 2026-11-30). Prüfkette vorher und nachher grün (Windows x86_64, Rust 1.100.0; SDL3 statisch mit CMake 4.4 aus pip und VS 2019 Build Tools).

| Punkt | Status |
|---|---|
| Doku: ADR-Index (0016, 0024–0026 fehlten; 0027 nie vergeben), Status 0002/0017/0023, README-Crate-Tabelle, Plan-Kopf; 17.12/17.13 nach `docs/archiv/`, lange Zeilen aus 16 nach `stand.md` (Plan 175 → 119 KB) | erledigt 2026-11-30 |
| `splitmix64`/`unit_f32` in `knorke-types` statt drei Kopien; Navigation nutzt `StableHasher` statt eigener FxHash-Kopie | erledigt – Werte bitgleich, Fingerprint unverändert |
| sRGB-Kurve (`f32`), `LUMA_709`, `BAYER4` nur in `knorke-math`; post, render nutzen sie | erledigt – Bilder bitgleich |
| Determinismus-Lücke: `knorke-integration/clippy.toml` lockerte Float-Regeln crate-weit (auch Stealth-Simulation) | erledigt – Datei entfernt; Simulation war sauber, nur `daylight` und zwei Testdateien lockern lokal |
| `knorke-audio-sdl`: `Result<_, String>` → `Diagnostic` (`knorke.audio_sdl.open`); `knorke-host` ohne ungenutzte Abhängigkeit `knorke-input` | erledigt |
| `SnapshotError::Invalid`-Texte mit Modul-Präfix (light2d, stealth, replay, types) | erledigt – nur Texte, keine Formate |
| `knorke-ai`: Utility-KI aus `lib.rs` in Modul `decide` (öffentliche Pfade unverändert) | erledigt |
| Regel „jedes Modul implementiert `Snapshot`“ präzisiert: Besitzer → `Snapshot`, Komponenten → `SnapshotValue` (KI, Wahrnehmung erfüllen das schon) | erledigt (ADR 0030 Punkt 3, CLAUDE.md) |
| Fehlerstil, Code-Präfixe für Profile, Feature-Namen `sdl`/`gpu`/`sdl-build-static`/`std`, Farben an Crate-Grenzen | festgelegt in ADR 0030 – bestehender Code folgt dem schon bis auf die erledigten Punkte oben |
| **Geprüft und verworfen:** gemeinsamer Wand-Trait für `navigation::DenseGrid` / `collision::GridWorld` | verworfen – verschiedene Daten (Wegkosten, Zonen, Übergänge vs. Wand-Bitset); ein Trait würde Kollision an `knorke-grid` koppeln |
| **Verworfen:** `ai::memory::Progress` mit `observe::ProgressWatch` zusammenlegen | verworfen – Spielzustand einer Figur vs. Debug-Orakel |
| Eigenen PNG-Writer `knorke_render::png` löschen; Testvorschauen über die `png`-Crate, `png` als Workspace-Abhängigkeit | erledigt 2026-11-30 (Breaking Change erlaubt, Manuel) |
| **Verworfen:** Diagnostic→JSON nur einmal (`knorke-scene` per `serde_json`, `knorke-observe` ohne serde) | verworfen – gleiche Felder, aber zwei Ebenen ohne gemeinsame Abhängigkeit; eine Zusammenlegung zöge serde in `knorke-observe` |
| **Verworfen:** Luma auf Rec. 709 vereinheitlichen | verworfen – Rec. 601 in `knorke-render` wirkt auf Bilder (Palette, Pixelate); im Code begründet |
| `now: u32` → `Tick` in `knorke-ai` und `knorke-perception`, Zeitstempel-Felder als `Tick`, `seed: u64` → `Seed`; `Tick::age`/`Tick::after` (sättigend) statt `wrapping_sub` | erledigt 2026-11-30 (C6 vorgezogen: keine Rückwärtskompatibilität nötig, Manuel) – Snapshot-Formate der KI geändert, Fingerprint unverändert; kleine konfigurierte Dauern bleiben `u32` |
| Profile als eigene Crates statt Features in `knorke-integration` | erledigt 2026-11-30 – ADR 0031: `knorke-stealth` (Spiel, Bild, Fenster-Programm, Tests aus integration, host, runtime), `knorke-game` (`Profile`, `Timed`, Replay-Kopf; Codes `knorke.game.replay_*`), `knorke-agent` generisch über `Profile` |
| `Invariants` für KI, Wahrnehmung, Navigation, Licht | erledigt 2026-11-30 (allgemein, nicht nur für A4) – Codes und `check_*` in navigation (`search_tree`, `flow_field`, `navigator`, `dstar`), perception (`awareness`, `contagion`), ai (13 Codes in `knorke_ai::invariants`, Zeitstempel nicht nach `now`); `Inspect` für deren Zustandstypen; Licht hatte `PassPlan::check_invariants` schon. Kein Bug gefunden; Nebenbefund: `Knowledge`-Restore lehnt doppelte (subject, kind) nicht ab, der Check fängt es |
| `knorke-light2d`: 39 flache öffentliche Module gruppieren | erledigt 2026-11-30 (Beleg: Abschnitt 16, Commit `4cf6c7e`; Rest der Durchsicht: `shafts`-Leistung, 17.15 C4) |
| `knorke-render/src/grid.rs`: Tür-/Teil-Konstanten als `i32` → `DoorMode`, `Part` | erledigt 2026-11-30 – C-Schnittstelle rechnet an der Grenze um; Seiten (`SIDE_*`, Array-Indizes mit Sonderwerten −1/−2) und `SHADOW_SOLID` bleiben Zahlen |
| **Verworfen:** `knorke-collision` mit `IVec2` statt `[i32; 2]` | verworfen – Treffer werden nach Zelle sortiert (`Target: Ord`); `IVec2` hat keine Ordnung und soll als Vektor keine willkürliche bekommen |
| Test-Helfer doppelt (Golden-Lader 3×, Bilddiff 6×, Test-`Rng` 4×) | teils erledigt 2026-11-30 – Golden-Lader `parity::chiaro_golden`, Bilddiff `test_support::byte_diff`; bewusst getrennt: Probe-`compare` (Schranken darauf gemessen), `gpu_light_rows::diff` (mit Alpha), die vier Test-`Rng` (Wechsel änderte die Testkarten) |
| Shader je Crate statt eines Pakets `knorke-chiaro` in `knorke-integration` (Verstoß gegen ADR 0014 §3, ADR 0000, ADR 0001) | erledigt 2026-11-30 – Pakete `knorke-gpu` (`fullscreen.vert`, `common.hlsli`), `knorke-light2d`, `knorke-post`, `knorke-integration`; `ShaderPacks` in `knorke-gpu` (`ShaderLibrary::from_packs`, Codes `knorke.gpu.shader_pack.mixed_formats`/`duplicate_program`); `check_compiled_sources` je Crate; Blobs unverändert, nur neu gruppiert (`sources.sum` neu gerechnet) |
| GPU-Tests aus `knorke-integration` nach light2d verlagern | verworfen – sie prüfen `Light2dRenderer`, `Layers`, `SpriteBatch` (light2d + post + integration zusammen), sind also echte Integrationstests |
| `gpu_lightrow_probe.rs` löschen (ADR 0019: „Wegwerf-Code“) | verworfen – inzwischen Genauigkeitsorakel der Lichtzeilen gegen eine exakte Referenz (`*_truth.frag`, `BOUNDS`), läuft in jedem Testlauf |
| Figuren mit fester Anzahl (`Vec<GuardState>`, `restore` lehnt andere Anzahl ab) | erledigt 2026-11-30 – ADR 0031: Wachen in `Slots<GuardState>`, `GuardId = Handle`, Szenen-Daten in `GuardSpec`; `Actors` Snapshot-Version 2; `Slots`-Restore liest in vorhandene Werte (`get_into`, ohne Allokation bei gleicher Form) |
| **Befund:** GPU-Tests mit Shader-Paket liefen lokal nicht – ohne `target/shaders` (kein `cargo xtask shaders`) überspringen sie still, wenn `KNORKE_REQUIRE_GPU` fehlt | erledigt 2026-11-30 – „Fertig heißt“ in CLAUDE.md um `cargo xtask shaders` und `KNORKE_REQUIRE_GPU=1` ergänzt (Entscheidung an Claude delegiert) |
| **Befund:** mit Paketen und `KNORKE_REQUIRE_GPU=1` sind schon auf `3d428d9` 12 Chiaro-Bitgleichheitstests rot (integration: `gpu_iso_night` ×5, `gpu_lightrow_probe::light_rows_against_the_reference`, `gpu_medium`, `gpu_smoke_blast`, `gpu_wet_street`; light2d: `gpu_atlas_zones` ×2, `gpu_composite_stage`, `gpu_lighting_stage`, `gpu_medium_map`, `gpu_occluder_raster`, `gpu_patterns`), z. B. `iso_night_plain` max diff 25, 12 % der Pixel | erledigt 2026-11-30 – Referenz-GPU ist die RX 6700 XT (Port-Protokoll); `tests/golden/reference-gpus.txt`, `Device::adapter()`, `test_support::expect_parity`: streng nur dort, sonst Hinweis mit Messwerten; `KNORKE_REFERENCE_GPU=1/0` erzwingt. Lichtzeilen-Probe: Schranken streng auf Referenz, sonst ×1,5. Auf der Intel UHD liegen alle Szenen bis auf `gitter` (Kachel-Raster mit Muster) auf drei Stellen bei den RX-Werten; `gitter weich` 0,897 / 3,56 % gegen Schranke 0,97 / 3,18 – GPU-abhängige Muster-Interpolation: auf der RX 6700 XT am 2026-11-30 grün (strenge Schranken), kein Rückschritt |
| **Befund:** `sun_map_against_the_reference` scheiterte einmal an `submit_and_wait` (`read_texture`), während parallel gebaut wurde; im nächsten Lauf grün | erledigt 2026-11-30 – Ursache Windows-TDR: der exakte Referenz-Shader lief auf der Intel UHD länger als ~2 s pro Submit (`VK_ERROR_DEVICE_LOST`, reproduzierbar auch ohne Last). Die Probe zeichnet die Referenz jetzt in 60 Bändern mit je eigenem Submit (`KNORKE_PROBE_BANDS`), Bild unverändert |
| `Projection` doppelt in light2d und post | erledigt 2026-11-30 – eine `knorke_math::Projection` (mit Chiaro-zlib-Hinweis), light2d und post re-exportieren sie, `post_projection` entfällt; Codes `knorke.light2d.projection.*` → `knorke.math.projection.*` |
| Plan 9/10/13 veraltet, Einschätzung abgearbeitet | erledigt 2026-11-30 – 9 auf Ist-Stand, Phasen 0–3 und 13 nach `docs/archiv/10-13-phasen-0-3.md`, Einschätzung nach `docs/archiv/`, offene Punkte in 17.15 |
| C-Schnittstelle `knorke-nav-c` für Syndicate (ADR 0035): `sx_*`-Teilmenge von `sagax.h` über `knorke-navigation` und `knorke-ai`, Tests gegen den Kern (gleiche Wege und Kosten, gleiche Scores) und ohne Allokation nach dem ersten Aufruf | erledigt 2026-12-01 – offen: Syndicate auf `knorke_nav.dll` umstellen (Name in `SDL_LoadObject`, Header), danach `sagax.dll` dort entfernen |
| Polizei-KI für Syndicate, Stufe 1 (2026-12-02, Worktree `polizei`): Gedächtnis-Bausteine als `sx_*` (API 17), allgemeine Kern-Bausteine statt Syndicate-Regeln (`Streak`, `supersedes`, `Route::Closer`, `route_into`, `decay_every`), Vergleich gegen `sagax.dll` bitgleich | erledigt 2026-12-02 – offen: C-Form für `Streak`/`supersedes` erst bei Bedarf; `sx_inbox_*`, `sx_areas_*`, `sx_machine_*` bewusst nicht; Einbau in Syndicate liegt bei Syndicate |
| KI-Bausteine auf Syndicates Wunschliste (2026-12-02, Worktree `bausteine`, API 18, ADR 0035 Nachtrag 2): Ende einer Handlung und Zweitbester (`Decider::decide_detailed`, `Change`, `DecideTrace::Changed`; C `sx_decider_last`, `SX_DECIDE_TRACE_CHANGED` nach Opt-in), „oder“-Gruppen (`Apply::Max/Or(n)`; C `sx_decider_add_weighted`, `sx_decider_set_combine`), Leine (`memory::middle`, `leash`), Treffpunkt (`memory::Rendezvous`), schnelles „unerreichbar“ (`knorke_navigation::components::Components`) | erledigt 2026-12-02 – nur allgemeine Mechanismen, Syndicate-Zahlen nur in Tests; offen: C-Form `sx_areas_*` (Gefahrenzonen) und mehrere Fortbewegungsarten (17.5), Rückfragen an Syndicate in `docs/stand.md` |
| Schießen in der Gruppe aus Syndicates Autopilot (2026-12-05, Worktree `squad-fire`, API 19): Schusslinie frei von Schutzbefohlenen (`memory::in_line_of_fire`, C `sx_line_of_fire`), gemeinsames Ziel, das die Gruppe behält, bis es wegfällt (`memory::focus_target`, C `sx_focus`) | erledigt 2026-12-05 – Syndicate nutzt beides statt eigener Kopien (`friend_in_line`, `squad_focus`) |
| Gemeinsames Vorrücken aus Syndicates Autopilot (2026-12-05, Worktree `squad-cohesion`, API 20): wer weiter zum Ziel geht, wer auf die Hintersten wartet und wer zur Mitte aufschließt (`memory::pace`, `Pace`, C `sx_pace`, `SX_PACE_*`) | erledigt 2026-12-05 – Syndicate lässt den Trupp so auf bewaffnete Gegner vorrücken |
| C-Schnittstelle `knorke-light2d-c` für Syndicate (ADR 0036): `CHI_*` über `knorke-integration::light2d`, SDL3 dynamisch, Shader eingebettet, Tests über die Tabelle gegen den direkten Weg (bitgleich) | erledigt 2026-12-01 – Bildvergleich mit Chiaro 2026-12-02 im selben Prozess über einen Frame-Dump aus Syndicate (`tests/frame_dump.rs`): ohne Schatten bitgleich, mit Schatten 12 % dunkler (Zeilenüberlauf, eigener Punkt unten); offen: Syndicate umstellen |
| **Zeilenüberlauf: Lichtzeilen mit mehr als vier Läufen pro Winkel (Befund 2026-12-02)** – *Beleg:* Frame-Dump aus Syndicate (m1, Tick 3830, 162 Lichter, davon 54 Fülllichter; Raster 128 × 96, Zelle 256, Ebene 128; Knorke und `Chiaro.dll` 0.5.3 im selben Prozess, `bindings/knorke-light2d-c/tests/frame_dump.rs`, RX 6700 XT; Vulkan und D3D12 liefern für den ganzen Frame und 47 von 48 Varianten dieselben Werte, nur die Variante „Fülllicht 9 mit Radius 2000“ weicht reproduzierbar ab, Knorke-Mittel 70,29 gegen 70,30, nicht weiter untersucht): ohne Schatten bitgleich (k/c 1,000, größte Abweichung 0), mit Schatten Mittel 84,64 gegen 96,41 (k/c 0,878), schlechtestes Pixel (339, 11) k [35, 34, 38] gegen c [205, 196, 180]. *Ursache:* eine Zeile hält K = 4 Läufe (mit einem halbdurchsichtigen Lauf nur 3); der Rest wird zur Hülle mit dem Produkt der Durchlässe und damit undurchsichtig. Ein Strahl eines Fülllichts kreuzt Lampengehäuse (schwebende Zelle 10/9 über der Lampe auf 1144), Stücke der Straßenplatte (2/1, Basis 128, nie als Bodenläufer verworfen), halbdurchsichtige Bordsteine (3/1, Deckkraft 77) und Wände. *Varianten (k/c):* nur Fülllichter mit Schatten 0,893, nur Lampen 0,993, ohne Fülllichter 0,978, Fülllichter Größe 0 0,895, Straßenplatte entfernt 0,936, Platte und Gehäuse entfernt 1,006, ohne `cell_opacity` 0,910, ohne Kanten 0,877. Künstliche Szene (Bordstein-Ringe um eine Lampe, Läufe = 2N+1): 0–1 Ringe gleich, 2 Ringe 0,950, Gehäuse + 1 Ring 0,936. *Verworfen:* (a) **acht Läufe in zwei Seiten** (gebaut, gemessen, zurückgenommen): k/c 0,931 (Ringe bis 2 = 1,000, ab 3 0,988), aber bis +80 % Zeit bei weichen Lampen (`gpu_lightrow_probe`, Median: weich letzte Ebene 573 → 1046 µs, weich normal 218 → 347 µs, hart normal 178 → 219 µs, viele hart 1648 → 2204 µs) und Speicher pro Lampe Zeile 32 → 64 KB, Kanten 32 → 48 KB; `gitter` gegen die Wahrheit schlechter (hart 0,763 → 0,558). (b) **Relevanzregel** (Lauf fällt weg, wenn er nachweislich keinen Empfänger verdecken kann; Host meldet die Spanne der Empfängerhöhen): greift im echten Frame nicht. Höhenschritt 8 (`CHIARO_HEIGHT_STEP`); Empfänger reichen von 112 (R 14, 1 Pixel) und 120 (R 15, 602 Pixel: Unterkanten der Plattenseiten, G = 255) über die Plattenseiten 128–256 bis 1536 (Wände). Die Platte (128–256) und das Gehäuse (1152–1280) liegen beide in dieser Spanne, also fällt kein Lauf weg. Die 27 Pixel mit R = 0 haben A = 0 (Fugen zwischen Iso-Kacheln, Szene, Glow, Material 0); laut `Chiaro.h` sind sie Boden auf Höhe 0 und ändern an der Spanne nichts Entscheidendes. *Optionen:* (1) zweite Seite nur für überlaufende Winkel in einem eigenen Zug schreiben und nur dort lesen (Vermutung: die Kosten von (a) kommen vom Schreiben der zusätzlichen Ziele in jedem Bau; nicht gemessen); (2) bewusste Abweichung von Chiaro bei Überlauf (z. B. entferntesten Lauf statt Hülle), braucht ADR-0019-Änderung; (3) auf Syndicate-Seite den Untergrund anders beschreiben (ändert auch Chiaros Bild). Nächster Schritt: Messung zu (1). **Nachtrag 2026-12-02 (zweiter Dump `frame-dump2/t03652`: 164 Lichter, Himmelslicht, 4 Akteure, Profile, Animationen; Test `syndicate_full_frame_against_chiaro`):** (i) Die Verhältnisse oben enthielten den Alphakanal (immer 255) und zogen k/c Richtung 1; nur RGB war der alte Dump 0,640, nicht 0,878. Der neue Dump trifft Syndicates Bildschirmfoto: Spielfläche k [31,8; 31,1; 23,7] gegen c [49,7; 47,8; 35,4], k/c 0,651 (Foto 0,651). Himmelslicht, Akteure und Animationen ändern k/c um höchstens 0,011; ohne Schatten bitgleich. (ii) Hauptursache sind die **Lampengehäuse (10/9, 1152–1280) knapp über den Lampen (1144)**: für fallende Strahlen wirkungslos, aber sie belegen Plätze, und die Hülle mit der Straßenplatte (128–256) dahinter reicht über die Lampenhöhe und sperrt fast alles. Gehäuse entfernt: k/c 0,937 (Chiaro ändert sich kaum); Platte auf den Boden gelegt: 0,737. (iii) **Teilbehebung (Kern, `lightrow_build.frag.hlsl`):** bei Überlauf, wenn `Squeeze` nichts findet, schließt sich ein undurchsichtiger Lauf an einen gehaltenen mit gleichem Intervall an (`Twin`), sonst werden zwei gehaltene Zwillinge vereint (`Twins`, auch bei Winkeln mit halbdurchsichtigem Lauf); erst danach die Hülle im letzten Platz. Verdeckt höchstens die Lücke zwischen den Zwillingen auf deren Intervall, nie weniger als vorher. k/c 0,651 → 0,765 (alter Dump 0,640 → 0,759); 799 Tests von light2d, integration und light2d-c grün (Release, `--all-features`, `KNORKE_REQUIRE_GPU=1`, RX 6700 XT), `gpu_lightrow_probe` gegen die Wahrheit unverändert (gitter hart 0,763, weich 0,882); Zeiten im Rauschen (Messung unten). (iv) CPU-Modell der Zeile (Fülllichter 9, 10, 13, 15, 17, 21; Straßenempfänger auf 256, gegen Strahl pro Probe): Anteil Licht mit Hülle 0,32–0,54, mit Zwillingen 0,58–0,85, mit K = 8 und Hülle 0,51–0,68, **mit K = 8 und Zwillingen 0,90–1,00**. Die verworfenen acht Läufe (a) scheiterten also auch an der Hülle, nicht nur an den Kosten. Verbleibend: Winkel mit Gehäuse, halbdurchsichtigem Mast/Bordstein und zwei weiteren Intervallen (drei Plätze). *Optionen jetzt:* (1) wie oben, mit Zwillingen; (2) Läufe ganz über der Lampe (Basis > Lampenhöhe) getrennt halten, z. B. ein eigener Platz für „nur steigende Strahlen“ (ungemessen); (3) Syndicate setzt die Lampe ins Gehäuse (Höhe ≥ 1152, dann überspringt die Zeile den eigenen Lauf wie Chiaro) – hilft nur beim eigenen Gehäuse, nicht bei denen der Nachbarlampen. **Nachtrag 2 (2026-12-02, Worktree `rest`, Fülllichter mit `source_size` 0 wie Syndicate jetzt; Test `syndicate_spots`, Messwerte in `docs/stand.md`):** Syndicates drei Restflecken (k/c 0,869) gehen alle auf den Überlauf zurück, dazu kommt Chiaros Horizont (eigener Punkt unten). (1) Treppe zwischen Plattform und unterer Straße: keine Plattformkante – Plattform und Straße sind im Raster beide Platte 2/1, die Empfänger beide auf 256; das Licht der Fülllichter verliert sich an Treppe 2/0, Geländern 3/2 (Deckkraft 77), Pfosten 6/1 (179) und Gehäuse. Nur diese Zellen um Licht 17 auf leerer Platte: Rampe k/c 0,562 (0,866 mit acht Läufen aus `rows2`). (2) Kachelgroße Rechtecke auf der Plattform: Winkelsektoren der Fülllichter, in denen die Hülle die halbdurchsichtigen Gittertürme (12/0, 179) undurchsichtig macht; Gehäuse entfernt: Bereich 0,928 → 0,977. Keine Zelle zählt sonst falsch als undurchsichtig (ohne Überlauf: Geländer allein 0,985, Pfosten allein 0,994). (3) Gebäude rechts oben (Bereich 0,240): das **eigene** Gehäuse über der Lampe nimmt einen der drei Plätze eines Winkels mit halbdurchsichtigem Lauf, die Hülle macht den Gitterzaun 3/1 (77), in dem die Empfänger stehen, undurchsichtig; nur das eigene Gehäuse von Licht 13 entfernt: 0,426 → 1,001. *Behoben (Kern, `lightrow_build.frag.hlsl`, `lightrow.hlsli`, `lightrow_runs.hlsli`, ADR 0019 Nachtrag):* (a) `Twin`/`Twins` vereinen auch undurchsichtige Läufe mit gleicher Oberkante unter der Lampe und verschiedener Basis (Treppe 0–256 neben Platte 128–256); (b) ein Winkel mit halbdurchsichtigem Lauf legt einen undurchsichtigen Lauf ganz über der Lampe als **Decke** in die bisher leere Zahl neben den Durchlässen (gelesen ab der Lampe, unendlich hoch), statt die letzten zwei Läufe zu verhüllen. Beides verdeckt höchstens zu viel. k/c ganzer Frame 0,869 → **0,927** (nur (a): 0,879; `rows2` mit acht Läufen: 0,935); Treppe 0,445 → 0,749, Straße darunter 0,792 → 0,899, Gebäude 0,240 → 0,846, Plattform 0,928 → 0,949. `gpu_lightrow_probe` gegen die Wahrheit in allen 62 Fällen unverändert; Zeiten im Rauschen (Neubau aller Zeilen bis etwa +5 % bei „weit hart“). Eine weitere Regel (Läufe auf derselben Seite der Lampe mit verschiedener Oberkante vereinen) machte es schlechter (0,854) und ist verworfen. Rest: Winkel ohne halbdurchsichtigen Lauf mit Gehäuse und drei weiteren Intervallen; Optionen wie oben (zweite Seite nur für überlaufende Winkel, ungemessen). **Nachtrag 3 (2026-12-18, Pixel (312, 44), Test `syndicate_spots`):** Nach dem Befund „Empfänger knapp unter der Oberkante“ (unten, behoben) bleiben dort die Fülllichter 17 und 103 und Licht 18 zu hell (alle Lichter k 39,3 gegen c 12,0). Belegt: jeweils allein das **eigene** Gehäuse der Lampe ist schuld (nur diese Zelle entfernt: alle drei gleich Chiaro, 12,00; fremde Gehäuse entfernt: unverändert). Lampenhöhe von Licht 17: 1000, 1100, 1144 (unter dem Gehäuse ab 1152) zu hell, 1160 (im Gehäuse, als eigener Lauf übersprungen) und 1300 gleich Chiaro. Mit `noopacity` unverändert, also kein Winkel mit Durchlässen. *Verworfen:* Decke (`PackCeiling`) auch für undurchsichtige Winkel bei Überlauf (gebaut, gemessen): Syndicate-Bild und Chiaro-Vergleiche bitgleich unverändert, greift hier nicht; Überlauf ist vermutlich nicht die Ursache [Vermutung]. In der Abfrage (`lightrow_light.hlsli`) gibt es keine Sonderregel für Läufe an der Lampe. *Nächster Schritt:* Zeile dieses Winkels von der GPU zurücklesen (Testwerkzeug, fehlt) und mit dem Strahl vergleichen. | teils behoben 2026-12-02 |
| **Befund 2026-12-02: Chiaros Horizont von 64 Schritten auf Hindernistexeln** – Chiaros Schattenstrahl (`shadow_trace.hlsli`, `kMaxTraceSteps` = 64) läuft vom Empfänger zur Lampe und schreitet auf Hindernistexeln (Feld < 0,5) je einen Texel; mit `shadow_resolution` 1 (Syndicate) sieht er dort nur 64 Szenenpixel weit. In m1 liegt fast alles auf der Straßenplatte 2/1 (11 120 von 12 288 Zellen) oder der Treppe 2/0, also übersieht Chiaro fernere Hindernisse und wird zu hell; Knorkes Zeile marschiert bis zum Lichtradius. *Belegt:* Platte mit einem undurchsichtigen Pfosten (6/1) und Licht 17: Knorkes Pfostenschatten reicht auf der Rampe weiter als Chiaros (Bereich k/c 0,924), ohne Platte gleich (1,007). Platte und Treppe entfernt (für Empfänger auf 256 neutral: Knorke mit acht Läufen 41,45 → 41,71): Chiaro ganzer Frame 44,32 → 42,88, Treppe 36,73 → 32,27. Etwa 2–3 % von Chiaros Helligkeit in m1 kommen daher. *Entscheidung:* Knorke baut das nicht nach (Näherung von Chiaro). | geklärt 2026-12-02 |
| **Befund 2026-12-02: Empfänger knapp unter der Oberkante des Hindernisses, auf dem er steht** – Syndicate-Pixel (312, 44), senkrechte Fläche auf Höhe 248 (R 31) über einer Straßenplattenzelle (128–256): Chiaro dunkel (Umgebungslicht [9, 10, 17]) für jede Lampe, Knorke lässt Licht durch (Fülllicht 9: k [35, 34, 36], ohne Schatten [47, 45, 46]). Gegenproben mit Licht 9 allein: Empfänger auf 256 → beide hell (47), Empfänger auf 240 → beide dunkel, Platte entfernt → beide hell. Vermutung: der Strahl taucht erst auf den letzten paar Welteinheiten vor dem Empfänger unter 255,92; Knorke zählt den letzten Zeilentexel nicht (`RowSize.z`, wie Chiaros letzter Texel), sein Texel ist aber länger als dieses Stück, Chiaro erkennt den Treffer noch. Im Kern (Nachschlagen), nicht in der Hülle. **Behoben 2026-12-18** (`NearEnd` in `lightrow_light.hlsli`, Messung in [stand.md](stand.md)): Chiaros erste Probe prüft die Höhen bis zum Empfänger (`zBack`), Knorkes Zeile jetzt auch für den Lauf, in dem der Empfänger steht (nur unter einer Lampe darüber und bei mindestens vier Texeln Hindernis zur Lampe, sonst weichen `wet_street` und `iso_night cutaway` ab). Licht 9 allein jetzt gleich Chiaro (12,00); mit allen Lichtern 75,7 → 39,3, der Rest ist der Zeilenüberlauf (Gehäuse). | erledigt 2026-12-18 |
| **Befund 2026-12-02: Halbschatten der Fülllichter dunkler als Chiaro** – Syndicate m1 (`frame-dump2/t03652`): Chiaro zeichnet die Fülllichter (Höhe 1144, Quellgröße 96, Falloff 1) mit Größe 0 und 96 gleich hell, Knorke wird mit 96 um rund 12 % dunkler. *Ursache (belegt, Test `syndicate_fill_penumbra` in `bindings/knorke-light2d-c/tests/frame_dump.rs`, Messwerte in `docs/stand.md`):* zwei unabhängige Dinge. (1) **Knorke:** eine Lampe mit Größe ist ein aufrechtes Quadrat, quer ± Größe und senkrecht Höhe ± Größe (ADR 0019 Runde 4, ebenso `lightrow_truth.frag`). Bei 1144 ± 96 liegt die obere Hälfte (1152–1240) im eigenen Lampengehäuse (10/9, 1152–1280), das 8 Einheiten über der Lampe beginnt; diesen Teil verdeckt das Gehäuse für jeden Strahl. Nur das eigene Gehäuse der Lampe entfernt: Größe 96 / Größe 0 bei Knorke 1,007 (Licht 10) und 1,008 (Licht 15) statt 0,880 / 0,895; alle Gehäuse entfernt, ganzer Frame: 1,001. Kein Port-Fehler, Knorke rechnet sein Lampenmodell richtig (dasselbe Modell wie die Wahrheit in `gpu_lightrow_probe`). (2) **Chiaro** zeichnet hier gar keinen Halbschatten: `shadow_trace.hlsli` verengt die Öffnung nur an Proben mit Feldabstand h ≥ 0,5, also außerhalb von Hindernistexeln; die Straßenplatte (2/1, 11 120 von 12 288 Zellen) liegt fast überall in der Maske, das Feld ist dort 0. Platte entfernt: Chiaro 96/0 ganzer Frame 0,982, Licht 10 0,996, Platte und Gehäuse entfernt 0,966 / 0,979. Chiaro kennt außerdem keine senkrechte Ausdehnung (ein Strahl zur Lampenmitte, Öffnung nur in der Ebene). Nebenbefund: Platte entfernt macht Chiaro *dunkler* (harte Fülllichter, Frame 43,54 → 42,52), obwohl ein Hindernis wegfällt. Vermutung: in der Platte schreitet Chiaros Strahl je 1 Texel und endet nach 64 Schritten (`kMaxTraceSteps`, ARCHITECTURE.md „Bekannte Grenzen“), sieht also nur rund 64 Maskentexel (≈ 460 Welteinheiten) vor dem Empfänger; ohne Platte werden die Schritte länger und er sieht mehr. Das wäre ein Teil der verbleibenden Lücke bei harten Fülllichtern (k/c 0,866), nicht gemessen. *Entscheidung:* Knorke nicht ändern (Chiaros fehlender Halbschatten ist eine Näherung, die Knorke absichtlich nicht nachbaut). *Optionen für Syndicate, ohne Knorke-Änderung:* (a) Fülllichter mit `source_size` 0: Chiaros Bild unverändert (43,53 → 43,54), Knorke ganzer Frame k/c 0,759 → 0,866 (auf `main`; mit `rows2` laut dortiger Messung 0,910); (b) Fülllichter um ihre Größe tiefer (1048): Knorke k/c 0,865, Chiaro aber 1,1 % dunkler; (c) Lampe ins Gehäuse setzen (siehe Zeilenüberlauf, Option 3). *Möglich in Knorke (nicht gebaut, braucht ADR-0019-Nachtrag):* das Lampenquadrat oben an der Basis eines Laufs kappen, der an der Lampe beginnt und über ihr liegt (Licht entsteht nicht im Festkörper), in `SoftSight` und in `lightrow_truth.frag` gleich; wirkt nur auf Lampen direkt unter einem schwebenden Hindernis. | geklärt 2026-12-02 |
| **Fund (2026-12-01): SDL3 3.4 legt Storage-Buffer-Views auf D3D12 immer RAW an** (`SDL_gpu_d3d12.c`: `DXGI_FORMAT_R32_TYPELESS`, `D3D12_BUFFER_SRV_FLAG_RAW`, Stride 0). Knorkes eigene, mit DXC übersetzte Shader lasen `StructuredBuffer<T>` strukturiert und bekamen auf D3D12 für jeden Index Element 0: jede Lampe eines Draws war die erste (Syndicate m1 9/9/8 statt 32 auf Vulkan), ebenso Sprites und Oberflächen-Geometrie von `knorke-integration`. Chiaros shadercross-Blobs lesen `ByteAddressBuffer` und waren nicht betroffen. Lösung: `knorke-gpu/shaders/shared/storage.hlsli` (`STORAGE_BUFFER`/`STORAGE_LOAD`: SPIR-V unverändert `StructuredBuffer`, DXIL `ByteAddressBuffer.Load<T>`); SPIR-V-, MSL- und JSON-Blobs bytegleich (SHA-256 vorher/nachher), 34 DXIL-Blobs neu. Regel: Speicherpuffer in eigenen Shadern nur noch über `storage.hlsli`, Elemente aus 16-Byte-Vektoren. Tests: `knorke_gpu::test_support::on_each_backend` (Vulkan und D3D12, mit `KNORKE_REQUIRE_GPU=1` unter Windows Pflicht); `many_lights.rs` (2/8/148 Lichter), `gpu_sprites.rs`, `gpu_surface.rs` vorher rot, jetzt bitgleich. | erledigt 2026-12-01 |
| Farben an Rust-APIs von render, lighting, integration (`pixel`, `daylight`) als `Srgba8` statt `u32 0xRRGGBB` | erledigt 2026-11-30 – `u32` nur noch in `knorke-pixel-c`; Bilder bitgleich. Offen: `Vec3`/`[f32; 3]` als Farbe in light2d und post (lineares Licht, eigene Entscheidung) |
| Koordinatenräume und Raster (ADR 0032): `knorke_math::GridFrame` als einzige Abbildung Raster ↔ Welt, `Cell::tile`, `GridWorld` nimmt ein `GridFrame`, Stealth-Hof ohne `+ 0.5` von Hand | erledigt 2026-11-30 – `TileGridDesc` (light2d) ebenfalls erledigt 2026-11-30 (`TileGridDesc::frame`, Snapshot Version 4) |
| **Befund:** `gpu_composite_stage` (`direction`, `iso`) auf der Intel UHD von Prozess zu Prozess um ±1 ULP (half) an 40–190 Texeln verschieden, im selben Prozess bitgleich | erledigt 2026-11-30 – auf der RX 6700 XT in 5 Prozessen bitgleich zur Referenz; das Schwanken gehört zur Intel UHD (Treiber), kein Code-Fehler. Eingegrenzt: hängt an halber Lichtauflösung (`plain` mit 0,5 schwankt, `direction` mit 1,0 nicht); Vorbelegung des GPU-Speichers mit 0 bzw. 1000 ändert die Texel nur um 1 ULP, liest also keinen Müll – vermutlich Treiber (Fast-Clear/Kompression des mit Umgebungslicht geleerten Lichtpuffers). Prüfen: auf der RX 6700 XT dieselben zwei Läufe; Lichtpuffer testweise ohne `cycled` oder per Draw statt Clear füllen |

### 17.18 Allgemeine Simulationsbausteine und TouchLab-Port (2026-12-03)

Frage Manuel: Soll Knorke einen allgemeinen Simulationskern bekommen, ohne konkreten Bezug? Anlass: TouchLab (`D:\Entwicklung\TouchLab`, JS, qualitatives Berührungsmodell). Ergebnis: Der Kern (fester Tick, Seed, Snapshot, Replay, Commands, `Parallel`) steht schon in Knorke; TouchLab hat keinen allgemeinen Kern, nur ein Modell mit fester Systemreihenfolge. Es fehlten nur kleine Bausteine für zeitabhängigen Zustand.

| Punkt | Status |
|---|---|
| `knorke_math::det64` und `dynamics::{approach, noisy_or, Dwell, Real}` (für `f32` und `f64`) | erledigt 2026-12-03 (16) |
| TouchLab-Modell (`src/model`) nach Rust: Crate `touchlab-sim` im TouchLab-Repo (`TouchLab/rust/`), nutzt Knorke per Pfad; Daten und Modell bleiben dort, nicht in Knorke. Prüfung gegen 15 JS-Referenzläufe: 319 085 Werte bitgleich, Experimente 9/9 gleich (JS selbst 8/9), Snapshot-Test grün | erledigt 2026-12-03 (nicht committet). Offen: Gleichstand beim Kontakt-Sortieren ungetestet; Restore alloziert; Vorschläge `SnapshotValue` für `String`/`BTreeMap<String,_>`, `det64::clamp` |
| TouchLab-Modell als Crate `knorke-touch` in Knorke (Manuel, 2026-12-27; ersetzt „bleiben dort, nicht in Knorke“). Verbraucher: der Spielplatz in `knorke-range`. Abnahme: 20 JS-Referenzläufe gleich, Tests für `Feeling`, Snapshot und Replay | erledigt 2026-12-27 (16). Darstellung im Spielplatz und Einzelzyklus siehe [3D-Reaktionen](3d/touch.md) |
| Körper und Gesicht auf Berührung reagieren lassen, mit hörbaren Lauten, Atembewegung, Profilen und isoliertem Einzelzyklus mit sichtbarer Erholung, überarbeiteter Mimik und mit dem Atemtempo synchronisierten CC0-Aufnahmen und durchgehendem Filmtest, inklusive Mixer für Atem und Stimme mit Profilen, automatischer Aufbereitung und wechselnden Lautlängen sowie einem lokalen Generator mit drei Profilen, WAV-Vorschau und Bankwechsel, zusätzlich Profile für Atmung, Hände, Blick und räumlichen Klang (Manuel, 2026-12-27). | umgesetzt, siehe Abschnitt 16 und `knorke-range/tests/reactions.rs` |
| Berührung an beliebigen 3D-Modellen (Manuel, 2026-12-27). Zonen am Netz, automatische Zuordnung über das Skelett, anhaltende Physikkontakte. Verbraucher ist Range. | umgesetzt, siehe Abschnitt 16 und `knorke-integration/tests/touch.rs` |
| TouchLab auf `knorke-touch` umstellen, damit das Modell nicht doppelt gepflegt wird | offen |
| Sanfte Berührung und Kitzeln an der Figur im Spielplatz auslösen | offen |
| Ereignisse zu beliebigen Zeitpunkten (Drake-Witness, FMI-Event-Mode) statt nur fester Tick | offen – erst mit Nutzer |
| Co-Simulation mit FMI 3.0 (FMU importieren/exportieren) | offen – erst mit Nutzer |
| Instanz-Batching (viele Welten parallel, MuJoCo `mjBatch`, Brax `vmap`) | offen – mit `Parallel` heute schon von außen möglich |
| Allgemeines Rauschen über der Zeit (wie TouchLabs `signal`, aber auf `splitmix64`) | offen – TouchLab behält seine JS-kompatible Variante |

Recherche (Stand 2026-12-03; P = Primärdoku gelesen, S = nur Sekundärquelle):

| Engine | Bauprinzip | Beleg |
|---|---|---|
| MuJoCo | `mjModel` (fest, geteilt) / `mjData` (Zustand je Instanz); Zustand per Bitfeld wählbar (`mj_getState`), gleicher Integrationszustand → gleiche Ausgabe; `mjBatch` = serielles Ergebnis | P, mujoco.readthedocs.io/en/stable/programming/simulation.html |
| Drake | `System` const, Zustand im `Context` (kontinuierlich/diskret/abstrakt); Schritt: Updates → Integration bis Ereignis → Publish; Witness-Funktionen | P, drake.mit.edu/doxygen_cxx/classdrake_1_1systems_1_1_simulator.html |
| Gazebo gz-sim | ECS, Systeme als Plugins mit PreUpdate/Update/PostUpdate (PostUpdate nur lesen) | P, gazebosim.org/api/sim/9/createsystemplugins.html |
| FMI 3.0 | Model Exchange / Co-Simulation / Scheduled Execution; `fmi3Get/SetFMUState` für Rollback; Clocks | P, fmi-standard.org/docs/3.0.2/ |
| Newton (NVIDIA/DeepMind/Disney) | Warp-GPU, OpenUSD, austauschbare Solver, differenzierbar | P (Herstellerblog), developer.nvidia.com/blog/announcing-newton-an-open-source-physics-engine-for-robotics-simulation/ |
| Bevy / Flecs | Schedules/Phasen, Commands an Sync-Punkten; Bevy ohne Ordnung nicht deterministisch | P/S, bevy-cheatbook.github.io/programming/schedules.html |
| Brax | JAX, `vmap` über Tausende Umgebungen; heute MJX/MuJoCo Warp empfohlen | P/S, arxiv.org/abs/2106.13281 |

Nicht belegt: Isaac Sim/Omniverse-Interna, Modelica, DEVS, Genesis.

### 17.19 Arbeitsreihenfolge

**Stand 2026-12-15 · [ADR 0040](adr/0040-spiele-zuerst.md).** Bei offenem Auftrag hier beginnen. Die älteren Phasen und Listen, besonders 17.14–17.18, liefern Hintergrund und Optionen. Nach jedem Schritt den Beleg verlinken und die nächste Lücke benennen. Verbraucher sind echte Projekte, zuerst Syndicate. Der Stealth-Hof ist nur Testsystem: den laufenden Blackout-Stand erhalten, nicht weiter ausbauen.

**Modellwahl.** Das günstigste Modell nehmen, das die Aufgabe zuverlässig schafft. Inventur und vorgegebene Tests: Haiku low. Abgegrenzte Umsetzung, Tests, normale Fehler: Sonnet medium. Architektur, schwierige Fehler, Review: Opus high. Strategie und festgefahrene Fälle: Opus xhigh. Hochstufen erst bei konkretem Fehler. Ergebnisse kleiner Modelle prüfen. Keine bezahlten API-Aufrufe.

#### P0 – Fehlersuche für Agenten über die CLI (erledigt 2026-12-15)

Befund 2026-12-15: `knorke execute --orders` läuft deterministisch. Aufnahme, `verify`, `seek` und `minimize` gibt es in `knorke-replay`, sie fehlen aber in der CLI (ADR 0018). Invarianten- und `ProgressWatch`-Befunde erreichen den Agenten nicht.

1. `knorke execute` schreibt auf Wunsch ein Replay (mit Szenen-Kennung im Kopf). `knorke replay verify <scene> <replay>` meldet als JSON, ob der Lauf gleich bleibt, und sonst den ersten abweichenden Tick.
2. `execute` liefert Invarianten- und Festhänge-Befunde als `Diagnostic` mit stabilem Code im JSON.
3. **Abnahme** – Am Stealth-Hof: Lauf aufnehmen, Regel ändern, `verify` nennt den ersten abweichenden Tick; die Korrektur wird per Test belegt. Befehle in [stand.md](stand.md).
4. **Ergebnis** – `execute --record`, `verify`, `seek <tick>` und `minimize --until <code>` stehen in der CLI (ADR 0018), Invarianten kommen über `Profile::check`. Offen: `ProgressWatch` (Festhängen) in der CLI, erst bei einem Verbraucher mit festhängenden Figuren.

#### P1 – Syndicate: KI-Testspieler auswertbar machen (erledigt 2026-12-15, Syndicate `5557cfc`)

Befund 2026-12-15: Der Autopilot (`SYNDICATE_AUTOPLAY`, `docs/autoplay.md` in Syndicate) spielt Missionen und Kampagne, schreibt aber nur ein Text-Log. Syndicate läuft nicht deterministisch, Replays sind dort vertagt. Datei 22 und Fernost werden noch nicht gewonnen.

- Je Lauf eine maschinenlesbare Zusammenfassung: Mission, Ergebnis, Dauer, festhängende Figuren mit Position und Zeit. Agenten unterscheiden damit „Test-KI spielt schlecht“ von „Spiel ist fehlerhaft“.
- Knorke-Teil nur, wo Syndicate ihn braucht, etwa Festhänge-Erkennung über die C-Schnittstelle von `knorke-nav-c`.
- **Abnahme** – Ein Agent startet eine Kampagne, liest die Zusammenfassung und benennt für Datei 22 die Stelle, an der der Lauf scheitert.
- **Ergebnis** – `SYNDICATE_AUTOPLAY_SUMMARY` schreibt je Mission eine JSON-Zeile. Datei 22 scheitert in zwei Läufen am Kampf der Test-KI (einmal alle tot nach 3851 Frames, einmal pendelt der Letzte im Zug), ohne Hinweis auf einen Spielfehler. Die Läufe unterscheiden sich stark, weil Syndicate nicht deterministisch läuft. Nächste Lücke: Kampfverhalten des Autopiloten in Datei 22 (Syndicate-Arbeit, kein Knorke-Bedarf).

#### P2 – Änderungszyklus messen (erledigt 2026-12-15)

- Kaltbau, inkrementellen Rust-Build und reinen Szenenwechsel getrennt messen. Nur tatsächlich störende Wartezeiten optimieren.
- Balancing-Werte, die heute Rust-Konstanten sind, nur dann in Szenendaten verschieben, wenn ein Verbraucher sie häufig ändert. Hot-Reload am Sync-Punkt nur bei störendem Neustart erproben.
- **Abnahme** – Eine gültige Szenenänderung wird ohne Rust-Neubau sichtbar, eine ungültige liefert eine verständliche Diagnose. Vorher-/Nachher-Zeiten in [stand.md](stand.md).
- **Ergebnis** – Kaltbau 39 s, inkrementell 3 s, Szenenänderung per `mutate` plus `execute` unter 0,1 s ohne Neubau. Ungültige Änderungen (Posten in der Wand, unbekannte Richtung) liefern `knorke.stealth.in_wall` bzw. `knorke.scene.invalid_component`, die Datei bleibt unverändert. Keine Wartezeit stört, daher kein Hot-Reload und keine Verlagerung von Konstanten ohne Verbraucher.

#### P3 – Wiederverwendung und Browser bewerten (Vergleich erledigt 2026-12-15, zweites Spiel offen)

- **Versuch begrenzen.** Testfall aus einem echten Projekt wählen, etwa Hollywood Dreams (Browser) oder NSC-Logik für Foundry über WASM, statt einer künstlichen Demo. Vorab gleiche Aufgaben, Karte, Eingaben, Erfolgskriterien und Zeitbudget festlegen. Schlichte Darstellung genügt.
- **Drei Wege vergleichen.** A direktes Browserspiel ohne Knorke, B native Rust-Anwendung mit Knorke, C derselbe Rust-Simulationskern wie B über WASM im Browser. Für C zuerst einen Simulationsschritt im echten Browser ausführen und mit B vergleichen. Falls schon dafür ein großer Umbau nötig wird, Aufwand dokumentieren und den Versuch begrenzen.
- **Auswerten.** Zeit bis zur spielbaren Version, Aufwand einer identischen Regeländerung und Fehlersuche, Bauzeiten, stabile Figurenanzahl beim vereinbarten Tickbudget, neue Abhängigkeiten und zu pflegenden Code erfassen. Datum, Hardware, Toolchain, Browser, Messverfahren und Grenzen in [stand.md](stand.md) angeben. An einem zweiten Spiel prüfen, was sich unverändert übernehmen lässt und welche Anpassungen Zeit kosten.
- **Entscheiden.** Für kleine Webspiele den direkten Weg wählen, wenn der gemeinsame Kern keinen Vorteil bringt. Einen dauerhaften Browser-Host nur bei belegtem Nutzen für ein konkretes Spiel und tragbarer Pflege per neuer ADR beschließen. Bei unklarem Ergebnis bleibt nativ der Standard.
- **Ergebnis 2026-12-15** – Simulationsschritt im echten Browser bitgleich zu nativ, 1,5- bis 2-mal langsamer, 162 kB gzip, ohne Änderung am bestehenden Code. Vergleich an einer Ortschaft mit Tagesablauf ([stand.md](stand.md)): direkter Weg A etwa zehnmal schneller fertig bei einem Drittel des Codes, Laufzeit gleichwertig. **Entscheidung:** kleine Webspiele direkt bauen. Kein dauerhafter Browser-Host, keine neue ADR. Knorke im Browser nur, wenn ein konkretes Spiel bitgleiche Simulation mit nativ, Replay-Fehlersuche oder vorhandene Knorke-Module braucht; die Probe (`knorke-wasm-probe`) zeigt, dass der Weg dann offen ist. Nativ bleibt Standard. Offen: Prüfung an einem zweiten Spiel, sobald eines in Frage kommt.

### 17.20 Grafik-Arbeitsliste aus der Unreal-Liste (2026-12-21)

**Weiter geht es hier:** [was nach dem Vergleich mit dem Sun Temple offen ist](3d/unreal/vergleich.md#offen).

**Zweck (Manuel, 2026-12-21):** Alles aufschreiben, was aus Unreals Grafik-Liste sinnvoll in Knorke gehört, damit nichts vergessen wird und die Punkte der Reihe nach abgearbeitet werden. Quelle und gelesene Seiten stehen in [17.11](#1711-aktuell-diskutierte-und-erforschte-konzepte-recherche-2026-11-23). Einordnung, Reihenfolge und Aufwand sind meine Einschätzung, keine Messung. Die Reihenfolge entscheidet Manuel.

**Regeln:** [17.19](#1719-arbeitsreihenfolge) bleibt der Einstieg bei offenem Auftrag. Nach [ADR 0040](adr/0040-spiele-zuerst.md) bekommt jeder Punkt vor dem Bau Abnehmer, Problem und Abnahmetest. Ist ein Punkt fertig, wandert er nach Abschnitt 16 und bekommt hier den Status „erledigt“ mit Datum.

**Lesehilfe:** Aufwand klein ≈ ein Schritt wie das Umgebungslicht (3D-3 C8), mittel ≈ wie die Sonde (3D-3 C9), groß = mehrere solche Schritte. Abnehmer: S = Schießstand (`knorke-range`), W = Wizardry 7.

**Stand 2026-12-28:** A ist fertig, B bis auf die als offen genannten Zeilen. Alles Neue ist im Standard aus, kostet dann nichts und lässt das Bild bitgleich; einzige Ausnahme sind die Flächen mit `Surface`, siehe [Kosten](3d/unreal/surface.md#kosten-wenn-nichts-davon-benutzt-wird). Verfahren, Tests, Kosten und Grenzen stehen je Paket in `docs/3d/unreal/`.

**A – Empfohlene Reihenfolge:**

| Nr | Funktion (Name bei Unreal) | Was es bringt | Abnehmer | Aufwand | Status |
|---|---|---|---|---|---|
| 1 | Dunkle Ecken (Ambient Occlusion) | Ecken, Fugen und Standflächen werden dunkler; Dinge wirken nicht mehr aufgeklebt | S, W | mittel | erledigt 2026-12-22 ([3D-3 C10](3d/3d-3-gpu-licht.md#c10-dunkle-ecken)) |
| 2 | Diagnose-Ansichten und Zähler (View Modes, Stat Commands, GPUDump Viewer) | Tiefe, Normalen, Detailstufen, Licht ohne Textur, Schattenkarten und Zwischenbilder eines Bildes als Datei; mehr Zähler je Bild; Auswahl-Kamera einfrieren. Agenten finden Bildfehler schneller | alle | klein bis mittel | erledigt 2026-12-22 ([3D-3 C11](3d/3d-3-gpu-licht.md#c11-diagnose-ansichten)) |
| 3 | Kegel-Licht (Spot Light) mit Schatten | Taschenlampe, Lampen, Scheinwerfer; eine Schattenkarte je Licht statt sechs | S, W | mittel | erledigt 2026-12-22 ([3D-3 C12](3d/3d-3-gpu-licht.md#c12-kegel-licht)) |
| 4 | Decals (Decal Component) | Einschusslöcher, Blut und Schmutz auf beliebigen Flächen, auch über Kanten | S | mittel | erledigt 2026-12-24 ([3D-3 C21](3d/3d-3-gpu-licht.md#c21-spuren-auf-flächen)); an Bewegtem haften sie, wenn das Spiel `at`, `normal` und `along` mitbewegt |
| 5 | Kantenglättung (FXAA, MSAA) | Treppenkanten verschwinden; im Pixel-Look aus. Erst FXAA als Nachbearbeitung, MSAA nur, wenn das nicht reicht | S | klein (FXAA), mittel (MSAA) | erledigt 2026-12-28: [`smooth_edges`](3d/unreal/lens.md#glatte-kanten); der Schießstand nutzt es oberhalb von 2560×1440, darunter zeichnet er weiter doppelt groß. MSAA verworfen: Es glättet nur Kanten der Geometrie und kostet jeden Durchgang, der die Tiefe liest, ein zweites Verfahren |
| 6 | Höhennebel (Exponential Height Fog) | Nebel liegt am Boden und wird nach oben dünner | W, S | klein | erledigt 2026-12-24 ([3D-3 C16](3d/3d-3-gpu-licht.md#c16-dunst-mit-lichtstrahlen)) |
| 7 | Pipelines vorab bauen (FShaderCache) | Kein langes erstes Bild und kein Ruckeln beim ersten Auftritt eines Effekts (Wizardry: erstes Bild 1,4 bis 1,8 s) | W, S | klein bis mittel | erledigt 2026-12-28: [`Renderer3d::warm`](3d/unreal/tools.md#pipelines-vorab-bauen-unreal-pso-precaching), im Schießstand benutzt. Wizardry kann es übernehmen |
| 8 | Lichtstrahlen (Light Shafts) | Sichtbare Strahlen der Sonne durch Lücken | W, S | klein bis mittel | erledigt 2026-12-24, auch für Lampen ([3D-3 C16](3d/3d-3-gpu-licht.md#c16-dunst-mit-lichtstrahlen)) |
| 9 | Automatische Belichtung (Exposure) | Das Bild passt sich zwischen dunklem Raum und hellem Hof an; heute ein fester Wert in `knorke-post` | S, W | klein bis mittel | erledigt 2026-12-24 ([3D-3 C17](3d/3d-3-gpu-licht.md#c17-linse-belichtung-und-unschärfe)) |
| 10 | Linsen-Effekte (Film Grain, Chromatic Aberration, Dirt Mask, Lens Flare) | Filmkorn, Farbsäume, Schmutz auf der Linse, Linsenreflexe | S | je klein, Linsenreflexe mittel | erledigt 2026-12-28: Filmkorn und dunkle Ränder (3D-3 C22), [Farbsäume](3d/unreal/lens.md#farbsäume), [Linsenreflexe und Schmutz](3d/unreal/lens.md#lichtflecken-in-der-linse) |
| 11 | Mehrere Sonden mit Überblenden (Reflection Capture Actors) | Jeder Raum bekommt sein eigenes Licht und Spiegelbild; Figuren nehmen das Licht ihres Ortes an | S | mittel | erledigt 2026-12-28: Licht je Ort ([3D-3 C20](3d/3d-3-gpu-licht.md#c20-licht-je-ort)) und bis zu acht Räume mit [eigenem Spiegelbild](3d/unreal/surface.md#mehrere-spiegelbilder) |
| 12 | Spiegelbild für Bewegtes (Screen Space Reflections, Planar Reflections) | Wachen und Scheiben spiegeln sich im Boden | S | mittel bis groß | erledigt 2026-12-24 ([3D-3 C19](3d/3d-3-gpu-licht.md#c19-spiegelungen-von-bewegtem)) |
| 13 | Kaskaden-Schatten (Cascaded Shadow Maps) | Scharfe Schatten in der Nähe, Schatten auch weit weg | S | mittel | erledigt 2026-12-28: bis zu drei feine Kästen mit weichem Übergang, [`shadow_cascades`](3d/unreal/light.md#sonnenschatten-in-mehreren-kästen) |
| 14 | Licht-Masken (Light Functions, IES Light Profiles) | Muster im Licht: Fenstergitter, Kegel einer Taschenlampe, ziehende Wolkenschatten | S, W | klein bis mittel, nach Nr. 3 | erledigt 2026-12-28: [Dia, IES-Profil und Wolkenschatten](3d/unreal/light.md#masken-vor-dem-licht) |
| 15 | Partikel ausbauen (Niagara) | Leuchtspuren und Bänder, Rauch, der Licht annimmt, sehr viele Teilchen auf der GPU | S | mittel | erledigt 2026-12-28: [Schwärme und Bänder](3d/unreal/geometry.md#g5-schwärme-und-bänder) auf der GPU, auf Wunsch beleuchtet |
| 16 | Weitere Material-Eingänge (Material Inputs, Bump Mapping) | Normal-Maps für feine Unebenheit ohne mehr Dreiecke; Flächen, die selbst leuchten (Lampen, Bildschirme) | S | mittel | erledigt 2026-12-28: [Normal-Maps überall](3d/unreal/surface.md#normal-maps-überall), [eigenes Leuchten](3d/unreal/surface.md#eigenes-leuchten), dazu [Tiefe in flachen Texturen](3d/unreal/surface.md#tiefe-in-einer-flachen-textur) und [Klarlack](3d/unreal/surface.md#klarlack) |

**B – Später, erst wenn ein Spiel es braucht:**

| Funktion (Name bei Unreal) | Was es bringt | Aufwand | Status |
|---|---|---|---|
| Stufen der virtualisierten Geometrie einfärben | Zeigt auf einen Blick, welche Detailstufe wo gewählt ist | klein bis mittel | erledigt 2026-12-28: `Inspect::Geometry` ([Ansichten](3d/unreal/tools.md#weitere-prüfansichten-unreal-buffer-visualization-nanite--light-complexity--und-quad-overdraw-ansicht)) |
| GPU-Zeit je Pass (Stat GPU) | Zeigt, welcher Schritt eines Bildes wie viel kostet | mittel | nicht machbar (geprüft 2026-12-28): SDL-GPU 3.4 kennt keine Zeitstempel. Gemessen wird weiter die Zeit bis zum fertigen Bild, sonst mit RenderDoc oder dem Radeon GPU Profiler |
| Kegel-Licht in der C-Schnittstelle (`knorke-pixel-c`) | Wizardry 7 bekommt Laternen und Scheinwerfer mit Richtung | klein | offen – die C-Schnittstelle ist nach ADR 0024 eingefroren, bis Wizardry es braucht; dann eine Funktion `pr_light_set_cone` |
| Eigene Auflösung der Schattenkarte je Lampe | Eine Taschenlampe fein, viele kleine Lampen grob | klein bis mittel | erledigt 2026-12-28: [`shadow_res`](3d/unreal/light.md#schattenkarten-je-lampe) |
| Diagnose-Ansichten in der CLI (`knorke-agent`) | Agenten holen die Ansichten für jede 3D-Szene, nicht nur im Schießstand | klein bis mittel | offen – erst mit einem 3D-Spiel, das ein `Profile` hat |
| Dunkle Ecken in halber Auflösung | Senkt die Kosten in 4K (heute gut 2 ms auf der RX 6700 XT) | klein bis mittel | erledigt 2026-12-28: [`half_size`](3d/unreal/shade.md#dunkle-ecken-in-halber-größe), 1,8 statt 3,4 ms in 4K |
| Dunkle Ecken nur auf dem Umgebungslicht | Sonne und Lampen hellen Ecken voll auf, wie bei Unreal | mittel | erledigt 2026-12-28: [`ambient_only`](3d/unreal/shade.md#dunkle-ecken-nur-auf-dem-umgebungslicht) |
| Dicken-Schätzung für dünne Dinge (GTAO) | Kein dunkler Hof hinter Beinen und Stangen | klein | erledigt 2026-12-28: [`thickness`](3d/unreal/shade.md#dicke-der-dinge-in-den-dunklen-ecken) |
| Tiefenunschärfe (Depth of Field) | Unscharfer Hinter- oder Vordergrund für Zwischenszenen, Menüs und Zielen | mittel | erledigt 2026-12-28: hinten seit 3D-3 C17, vorn [`Focus::near`](3d/unreal/lens.md#unschärfe-davor) |
| Bewegungsunschärfe (Motion Blur) | Verwischen bei schneller Bewegung; braucht ein Bild der Geschwindigkeiten | mittel bis groß | erledigt 2026-12-28: [`motion_blur`](3d/unreal/lens.md#bewegungsunschärfe) für die Kamera und für Netze, die sich selbst bewegen, auch Figuren mit Gelenken. Mengen, Schwärme und einzelne Haare ohne eigene Bewegung |
| Farb-Tabellen (Color Grading mit LUT) | Ein fertiger Farb-Look aus einer Tabelle statt einzelner Regler | klein | erledigt 2026-12-28: [`Lut`](3d/unreal/lens.md#farbtabelle) |
| Eigene Bild-Effekte je Spiel (Post Process Materials) | Das Spiel hängt einen eigenen Schritt in die Nachbearbeitung | mittel | erledigt 2026-12-28: [`add_effect`](3d/unreal/lens.md#eigene-bildeffekte-eines-spiels) |
| Dynamische Auflösung und Hochskalieren (Dynamic Resolution, Screen Percentage, TAAU, FSR, DLSS, XeSS) | Hält die Bildrate, indem kleiner gezeichnet und vergrößert wird | mittel bis groß | erledigt 2026-12-28: [`Upscaler` nach FSR 1 und `DynamicResolution`](3d/unreal/lens.md#hochrechnen-und-mitlaufende-auflösung). DLSS, XeSS und TAAU nicht: brauchen Bewegungsbilder oder fremde Bibliotheken |
| Bild in eine Textur (Scene Capture 2D) | Überwachungsmonitor, Spiegel, Karte: eine zweite Ansicht als Textur auf einer Fläche | mittel bis groß | erledigt 2026-12-28: [`draw_into_texture`](3d/unreal/surface.md#ein-bild-in-einer-textur) |
| Text in der Welt (Text Render Component) | Schilder und Schadenszahlen im Raum | klein bis mittel | erledigt 2026-12-28: [G7](3d/unreal/geometry.md#g7-schrift-in-der-welt) |
| Viele gleiche Meshes (Instanced Static Mesh), Gras und Laub | Tausende Kopien billig | mittel | erledigt 2026-12-28: [Mengen](3d/unreal/geometry.md#g2-mengen-aus-einem-netz) mit Wind und Sichtweite |
| Mesh entlang einer Kurve (Spline Mesh) | Rohre, Kabel, Wege | mittel | erledigt 2026-12-28: [G4](3d/unreal/geometry.md#g4-netz-entlang-einer-kurve) |
| Kontaktschatten (Contact Shadows) | Feine Schatten genau an Berührstellen | mittel | erledigt 2026-12-28: [`contact_shadows`](3d/unreal/shade.md#kontaktschatten). Im Hof des Schießstands kaum zu sehen, dort aus |
| Volumetrischer Nebel, lokale Nebel-Volumen (Volumetric Fog, Local Fog Volumes) | Licht wird im Nebel sichtbar; Nebel nur an einer Stelle | groß | erledigt 2026-12-28: Licht im Nebel seit 3D-3 C16, [Nebelbänke](3d/unreal/air.md#nebelbänke) an einer Stelle |
| Flächenlicht (Rect Light) | Weiches Licht aus Fenstern und Leuchtröhren | mittel bis groß | erledigt 2026-12-28: [`Panel`](3d/unreal/light.md#flächenlicht) |
| Licht-Kanäle (Lighting Channels) | Ein Licht trifft nur ausgewählte Dinge | klein | erledigt 2026-12-28: [`channels`](3d/unreal/light.md#lichtkanäle) |
| Viele Lichter (Licht-Raster des Forward-Renderers) | Mehr als 16 Punktlichter je Bild | mittel bis groß | erledigt 2026-12-28: [`many_lights`](3d/unreal/light.md#viele-lampen), bis 1024 |
| Gebackenes Licht (Lightmass, Volumetric Lightmaps) | Indirektes Licht einmal vorab rechnen, zur Laufzeit ohne Kosten | groß | offen – Sonde, Licht je Ort und weitergegebenes Licht (`bounce`) decken den Bedarf; Backen braucht zweite Texturkoordinaten und einen Bauschritt je Szene |
| Weniger zeichnen (Precomputed Visibility, Cull Distance Volumes, View Frustum) | Vorberechnete Sichtbarkeit für Innenräume, Sichtweite nach Größe, Sichtkegel-Test für Chunks und einfache Meshes (im Code nicht gefunden) | mittel | erledigt 2026-12-28: Sichtkegel-Test und Sichtweite je Ding ([G1](3d/unreal/geometry.md#g1-unsichtbares-weglassen)). Vorberechnete Sichtbarkeit offen, nur nach Messung |
| Kapsel-Schatten (Capsule Shadows) | Sehr weicher Schatten unter Figuren ohne Schattenkarte | klein bis mittel | erledigt 2026-12-28: [`Scene3d::capsules`](3d/unreal/shade.md#kapselschatten) |
| Skinning auf der GPU (Skeletal Mesh Rendering Paths) | Viele animierte Figuren gleichzeitig | mittel | erledigt 2026-12-22 ([3D-3 C13](3d/3d-3-gpu-licht.md#c13-figuren)). Unterseite nicht gelesen |
| Gelände (Landscape Materials) | Große Außenflächen mit gemischten Böden | groß | erledigt 2026-12-28: [`Terrain`](3d/unreal/geometry.md#g3-gelände) mit vier gemischten Böden |
| Textur-Streaming, Virtual Texturing | Große Texturen nur dort laden, wo sie gebraucht werden | groß | erledigt 2026-12-28 mit Kompression und scharfem flachem Blick: [textures](3d/unreal/textures.md). Virtual Texturing verworfen, kein Abnehmer |
| Himmel aus Physik, HDR-Himmelsbild (Sky Atmosphere, HDRI Backdrop) | Himmel und Dunst nach Sonnenstand berechnet; Himmelsbild als Lichtquelle | mittel | erledigt 2026-12-28: [`Sky::air`](3d/unreal/air.md#luft), Sonnenstand nach Ort und Zeit, HDR-Bild als Himmel; am Strand benutzt |
| Lichtbrechung (Refraction) | Glas und Wasser verzerren, was dahinter liegt | mittel | erledigt 2026-12-28: [`MeshDraw::bend`](3d/unreal/surface.md#lichtbrechung); die Wasserfläche bricht nicht |
| Orthografische Kamera im 3D-Renderer (Orthographic Camera) | Ansicht ohne Fluchtpunkt für Karten und Iso-Spiele | klein bis mittel | erledigt 2026-12-28: [G6](3d/unreal/geometry.md#g6-bild-ohne-fluchtpunkt) |
| GPU-Speicherübersicht (Render Resource Viewer) | Liste, welche Textur und welcher Puffer wie viel Speicher belegt | klein | erledigt 2026-12-28: [`Renderer3d::memory`](3d/unreal/tools.md#liste-des-gpu-speichers-unreal-render-resource-viewer) |

**C – Schon da** (Name bei Unreal in Klammern): virtualisierte Geometrie (Nanite) mit Tiefenpyramide gegen Verdecktes (Hierarchical Z-Buffer Occlusion); Schattenkarten für Sonne und Punktlichter, weich und gestippelt, neu gezeichnet nur bei Änderung (Shadow Mapping); Entfernungsnebel; Himmel als Verlauf und als ziehende Himmelsbilder, Tageszeit-Licht (Sun and Sky); Streulicht und Spiegelung aus Umgebung und Sonde (Sky Light, Reflection Capture, Ambient Cubemap); Rauheit und Metall (Physically Based Materials); Bloom, Belichtung von Hand, Tonemapping, Sättigung, Kontrast, Tönung, Vignette, CRT und Skalieren in `knorke-post` (Post Process Effects); Sprites, die zur Kamera zeigen (Billboard); Partikel von der CPU; Skelett-Animation; Glas, Alpha und additiv, sortiert und beleuchtet (Lit Translucency); Detailstufen für Texturen; Sichtweite (Distance Culling). Ohne Vorbild bei Unreal: Palette, Dither, Umrisse und Lichtstufen für den Pixel-Look. RenderDoc sollte von außen gehen, das ist nicht geprüft.

**Aus D doch gebaut (Auftrag Manuel, 2026-12-28 „bau das ganze Zeug ein“):** [Wolken mit Körper](3d/unreal/air.md#wolken-mit-körper), [Licht, das Flächen weitergeben](3d/unreal/shade.md#licht-das-flächen-weitergeben) (Screen Space Global Illumination), [Path Tracer](3d/unreal/tools.md#nachgerechnetes-referenzbild-unreal-path-tracer) als Prüfwerkzeug auf der CPU, [Standbilder in höchster Güte](3d/unreal/tools.md#standbilder-in-höchster-güte-unreal-movie-render-queue) (Movie Render Queue).

**D – Nicht übernehmen (verworfen):**

| Funktion bei Unreal | Grund |
|---|---|
| Hardware-Raytracing | SDL-GPU gibt keine Raytracing-Befehle her. Indirektes Licht und Spiegelbilder aus Strahlen, die ein Shader selbst verfolgt (wie Lumen in Software): offen. Erster Versuch am 2026-12-28 nicht übernommen, Grund und Zahlen im [Vergleich](3d/unreal/vergleich.md#offen) |
| Mesh Distance Fields (Distance Field Shadows und AO, Global Distance Field) | Kein Abnehmer. Feine, behaltene Schattenkarten mit Rändern, die in der Ferne weicher werden (statt Virtual Shadow Maps): erledigt 2026-12-28 für die Sonne, [shadows](3d/unreal/shadows.md); behaltene Karten der Lampen offen |
| Substrate, Material-Editor (Instances, Functions, Layered Materials, Expressions, Analyzer) | Shader schreibt bei Knorke der Agent als Text; mehr Flächen-Modelle erst bei einem Spiel, das sie zeigt |
| Thin Geometry Detection | Kein Abnehmer. Glättung über die Zeit mit Hochskalieren (Temporal Super Resolution): erledigt 2026-12-28, [temporal](3d/unreal/temporal.md) |
| Heterogeneous Volumes, Sparse Volume Textures | Kein Abnehmer für Rauch aus Simulationsdaten; Nebelbänke und Schwärme decken den Bedarf |
| Detailstufen von Hand je Mesh (LODs), Hardware Occlusion Queries | Ersetzt durch virtualisierte Geometrie und Tiefenpyramide |
| Physical Lighting Units, Large World Coordinates | Kein Spiel braucht echte Einheiten oder Welten über die Genauigkeit von `f32` hinaus |
| Qualitäts-Stufen als Schalter der Engine (Scalability) | Optionen setzt das Spiel (`Options3d`); schneller ohne sichtbaren Unterschied wird fest eingebaut, ohne Schalter |
| Mobil-Renderer und Vorschau, VR-Funktionen (Round Robin Occlusion, Instanced Stereo), Neural Network Engine, Editor-Fenster (Light Mixer, UV Editor) | Kein Abnehmer |
