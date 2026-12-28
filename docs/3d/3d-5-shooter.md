# Schritt 3D-5: Shooter-Grundlagen und Schießstand

Stand: 2026-12-21 (Weg A erledigt: Schießstand; Weg B erledigt: Gegner, erst als flache Bilder, seit 2026-12-21 als Körper mit Skelett-Animation; Entscheidungen Manuel 2026-12-20 und 2026-12-21) · Bezug: ADR 0021 Nr. 5, ADR 0031, ADR 0022, ADR 0026, Plan 17.14

## Entscheidung

Zur Wahl standen zwei Schnitte:

- **A: Schießstand im Hof.** Laufen mit Kollision, Umsehen mit der Maus, Schießen auf Scheiben. Schnell spielbar, nutzt die virtualisierte Geometrie und die Materialien. Keine Gegner.
- **B: Kleines Level mit Gegnern.** Ein echtes Spiel, aber deutlich größer. Animierte 3D-Figuren fehlen noch.

Manuel hat A gewählt, B folgt darauf.

Für B standen flache Bilder (Sprites) oder vorher Skelett-Animation zur Wahl. Manuel hat die flachen Bilder gewählt. Am 2026-12-21 hat Manuel die Skelett-Animation als nächsten Schritt gewählt. Die flachen Bilder sind seitdem durch Körper ersetzt.

## Was es gibt

Das Spiel ist die Crate `knorke-range` (ADR 0031).

- **Hof als Zahlen** (`arena`): vier Wände mit Relief, 56 Säulen, flacher Boden. `clearance(p)` sagt, wie weit ein Punkt von der nächsten Fläche weg ist. Schüsse und Bild nutzen dieselben Funktionen. Eine Einschussmarke sitzt deshalb auf der Fläche, die gezeichnet wird.
- **Spiel** (`Sim`): 60 Ticks je Sekunde, ein `Command` je Tick (Laufen, Drehen, Neigen, Schießen, Zurücksetzen). Deterministisch über `knorke_math::det`, mit `Snapshot`.
- **Laufen:** Der Körper ist ein Kreis in `knorke-collision` (`GridWorld::shape_cast`). Er gleitet an Wänden und Säulen entlang. Das ist der erste 3D-Verbraucher der Kollisionsabfragen (Plan 17.8).
- **Schießen:** Ein Strahl vom Auge. Scheiben werden als Rechtecke getroffen, der Hof durch Abtasten von `clearance` in Schritten von 4 cm und Halbieren. Eine getroffene Scheibe fällt vom Schützen weg. Ein Treffer am Hof hinterlässt eine Marke. Die 32 neuesten Einschläge bleiben.
- **Gegner:** Vier Wachen stehen im Norden. Der erste Schuss weckt alle, sonst bemerken sie den Spieler ab 26 m Sichtweite. Wach laufen sie auf 8 m heran und schießen alle 80 Ticks. Die Trefferchance sinkt mit der Entfernung (4 von 5 aus der Nähe, 1 von 6 am Rand der Reichweite von 24 m), der Wurf kommt aus Tick und Nummer der Wache. Eine Säule verdeckt den Spieler (`GridWorld::raycast`), dann läuft die Wache seitlich um sie herum. Zwei Treffer töten eine Wache. Der Spieler verträgt fünf Treffer, danach steht das Spiel bis zum Zurücksetzen.
- **Bild** (Feature `view`): Hof als virtualisierte Geometrie (5 Modelle, 224 Instanzen), Sonne mit Schatten, glänzender Boden und glänzende Scheiben (3D-3 C7), Licht aus einer Sonde in der Hofmitte statt eines festen Grundwerts: Der glatte Boden spiegelt Mauern, Säulen und Himmel (3D-3 C9; die Sonde wird einmal im ersten Bild aufgenommen, beleuchtet mit Himmel- und Bodenlicht aus C8), dunkle Ecken in Fugen, an Wandfüßen und unter Figuren (3D-3 C10, `View::ambient_occlusion`), Marken als kleine Flächen dicht über der Oberfläche, Funken und Mündungsfeuer als Partikel, Mündungslicht als Punktlicht, Fadenkreuz und ein Punkt je Scheibe. Die Wachen sind Körper aus 17 Quadern an 11 Gelenken (`view/figure.rs`). `knorke-animation` bewegt sie: stehen, laufen, zielen, Rückstoß beim Schuss, umfallen. Zwischen den Bewegungen wird weich übergeblendet. Welche Bewegung läuft, liest das Bild aus dem Spielstand; die Spielregeln kennen die Animation nicht. Die Körper werfen Schatten und werden beim Treffer kurz hell. Oben steht ein Punkt je Treffer, den der Spieler noch verträgt. Ein Treffer färbt das Bild kurz rot.
- **Fenster** (Beispiel `shooting_range`, Feature `window`): WASD, Maus, linke Maustaste, R fängt neu an, Esc beendet. F schaltet die Taschenlampe, N Tag und Nacht ([3D-3 C12](3d-3-gpu-licht.md#c12-kegel-licht)). F1 schaltet durch die Diagnose-Ansichten, F2 friert die Detail-Auswahl ein ([3D-3 C11](3d-3-gpu-licht.md#c11-diagnose-ansichten)). Der Blick läuft der Maus zwischen zwei Ticks voraus, die Position wird zwischen zwei Ticks gemischt.

Neu im Host und in der Eingabe:

- `Host::capture_mouse` hält den Mauszeiger im Fenster fest.
- `InputEvent::MouseMove` meldet die Bewegung der Maus, `InputState::motion` sammelt sie bis zum nächsten Tick.

## Starten

```sh
cargo xtask shaders
KNORKE_SHADER_DIR=target/shaders cargo run --release -p knorke-range --features window,sdl-build-static --example shooting_range
```

Eine Zahl am Ende beendet das Programm nach so vielen Sekunden.

## Tests

- `crates/knorke-range/tests/range.rs`: Laufen endet an Wand und Säule, Schüsse fällen jede Scheibe, Marken an Wand, Boden und Säule mit passender Richtung, Schuss über die Mauer, Aufzeichnung mit `verify` und `seek`, kaputter Snapshot wird abgelehnt. Wachen: wachen beim Schuss auf, kommen näher, treffen den Spieler bis zum Ende, sterben nach zwei Treffern, schießen nicht durch eine Säule und laufen um sie herum.
- `crates/knorke-range/tests/gpu_range.rs`: Bilder auf Vulkan und D3D12. Der Boden spiegelt vor der Mauer die Mauer und nah am Spieler den Himmel. Die dunklen Ecken machen Teile des Bildes dunkler und nichts heller. Die gefallene Scheibe, eine Wache, ihr Umfallen, die Marke und das Mündungsfeuer ändern das Bild in der erwarteten Richtung. Mit `KNORKE_SAVE=1` liegen die Bilder unter `target/tmp/range_*.png`.

Gemessen am 2026-12-20 (AMD Radeon RX 6700 XT, Windows 11): Das Fenster braucht vom Aufruf bis zum Ende eines Laufs von 0,1 s etwa 5,5 s. Den Anteil von Geometrie-Aufbereitung und Shader-Aufbau habe ich nicht getrennt.

Gemessen am 2026-12-21 (gleiche Hardware, Release, ohne Fenster, Blick vom Start leicht nach unten): Ein Bild in 1920×1080 braucht im Median 0,4 bis 0,6 ms zum Aufzeichnen und 1,2 bis 1,8 ms von der Abgabe bis die GPU fertig ist. In 3840×2160 sind es 3,0 bis 3,2 ms. Davon kostet die Sonde 0,13 bis 0,18 ms und in 3840×2160 knapp 0,5 ms ([3D-3 C9](3d-3-gpu-licht.md#c9-sonde)). Seit dem 2026-12-22 kommen die dunklen Ecken dazu: 0,4 ms in 1920×1080 und 2,1 ms in 3840×2160 ([3D-3 C10](3d-3-gpu-licht.md#c10-dunkle-ecken)).

## Grenzen

- Kein Ton, keine Waffe im Bild.
- Der Boden spiegelt nur, was fest steht: Mauern, Säulen und Himmel. Wachen, Scheiben, Marken und Funken haben kein Spiegelbild. Die Säulen spiegeln sich leicht versetzt (Grenzen der Sonde, 3D-3 C9).
- Die Wachen suchen keinen Weg (`knorke-navigation` ist nicht angeschlossen). Im offenen Hof reicht Ausweichen um Säulen. Sie gehen nicht in Deckung und stehen ineinander, wenn sie sich treffen.
- Die eingebauten Wachen sind Klötzchen-Figuren. Eine eigene Figur kommt aus `models/guard.glb` (siehe unten); im Repo liegt keine, weil es noch kein eigenes Modell mit Skelett gibt.
- Getroffen wird weiter ein Zylinder, nicht der Körper. Arme und Kopf außerhalb zählen nicht.
- Die Werte der Wachen (Tempo, Trefferchance, Schusstakt) sind geschätzt und nicht ausgespielt.
- Die Scheiben stehen fest im Code, es gibt kein Level-Format (offene Frage in ADR 0021).
- Kein `Profile` für die CLI: Agenten können das Spiel nur über Rust-Tests bedienen.
- Die Anzeige besteht aus Punkten. Text im 3D-Bild gibt es nicht.
- Die Kollision beim Laufen ist 2D. Springen und Höhenstufen gibt es nicht.
- Sichtbarkeit aus 3D-5 fehlt. Der Hof braucht sie nicht.
- Von Hand gespielt habe ich nicht. Geprüft sind die Tests, die Bilder und ein kurzer Fensterlauf ohne Eingabe.

## Nächster Schritt

Spielen und die Werte der Wachen danach einstellen. Danach nach Bedarf: Ton, Level-Format, Wegsuche und Deckung, ein eigenes Wachen-Modell mit Skelett (Plan 17.4).

## Eigene Figur aus einer Modell-Datei

Das Fensterprogramm sucht `models/guard.glb` im Asset-Ordner (`KNORKE_RANGE_ASSETS`, sonst `crates/knorke-range/assets`). Fehlt die Datei, stehen dort die Puppen aus `knorke-figure`. Die Datei muss das Format `knorke-mesh/3` einhalten (ADR 0028):

- ein Skin; je Teil eine PNG-Textur, eine einfache Farbe oder Farben je Punkt (`COLOR_0`; jedes Dreieck bekommt das Mittel seiner Ecken),
- etwa 1,8 Einheiten hoch, steht auf dem Boden, schaut nach +z,
- Animationen mit den Namen `idle`, `walk`, `aim`, `fire`, `dead` (Groß- und Kleinschreibung egal); fehlt eine, bleibt die Wache in der Grundhaltung,
- optional ein Gelenk `muzzle` an der Mündung, dort blitzt der Schuss.

Die Umrechnung steht in `knorke_figure::model`; das Bild nimmt die Figur über `View::with_figure(…, Model)` an und kennt keine Dateien. Was nicht passt, meldet das Programm beim Start mit dem Grund.

Bilder ohne Fenster: `cargo run --release -p knorke-range --features view,sdl-build-static --example figure_pictures -- <Asset-Ordner> <Ordner>` zeigt die Figur im Stehen, Gehen, Zielen und Liegen von mehreren Seiten.

### Praxistest mit einer echten Figur (2026-12-22)

Eine bekleidete Figur aus dem Projekt Figure (MPFB2/MakeHuman, CC0): 50 626 Punkte, 98 198 Dreiecke, 57 Gelenke, Textur 2048 × 2048, Animationen `idle`, `walk`, `aim` (tiefe Hocke), `dead`. Die Datei liegt nicht im Repo.

- **Geht:** Laden ohne Meldung, Haltungen, Überblenden, Textur und Schatten. In den 14 Bildern reißt die Haut nirgends.
- **Kanten und Tempo:** Zuerst sah man nah die einzelnen Dreiecke, und vier Figuren kosteten 22 ms CPU je Bild. Beides ist mit [3D-3 C13](3d-3-gpu-licht.md#c13-figuren) behoben (Messwerte dort).
- **Nicht geprüft:** `fire` (fehlt in der Datei), das Fensterprogramm und Direct3D 12.

### Kleidung und Haare (2026-12-22)

Die Figur aus dem Projekt Figure gibt es auch mit langen Haaren, Rock und Umhang (`stoff.glb`, 169 Gelenke). Beides rechnet `knorke-animation`, nur für das Bild: Die Bewegung hängt von der Bildrate ab und darf nicht in die Simulation zurück.

- **Haare** (`Swing`): Ketten aus Gelenken, die kein Clip bewegt. Sie fallen, hängen nach, werden sanft in die modellierte Form gezogen und rutschen an Kapseln um den Körper ab. Nachbarketten halten sich.
- **Kleidung** (`Garment` = Schnitt, `Cloth` = wie er gerade hängt): Jeder Punkt weiß, wo der Körper ihn hintrüge, und wie weit er davon weg darf (`freedom`).
  - 0 = hauteng. Solche Teile laufen als normales Netz über die GPU und kosten keine Stoffrechnung.
  - ein paar Zentimeter = lockeres Shirt.
  - wächst vom Bund zum Saum = Rock. Vorn folgt er den Oberschenkeln, hinten der Hüfte, direkt unter dem Bund der Haut darunter. So liegt er in der Hocke vorn über den Beinen und hinten auf dem Boden.
  - so weit, wie der Punkt unter den Schultern sitzt = Umhang. Bei unendlich klappte er beim schnellen Hinhocken über den Kopf.
- **Zuschnitt** (`Garment::with_cut`): Ein Teil darf weiter geschnitten sein, als es modelliert ist. Dann wirft es Falten und hat Stoff übrig. Der Rock ist am Saum um die Hälfte weiter, sonst reicht er nicht über gespreizte Knie.
- **Arme** (`Garment::with_outer`): Sie liegen auf dem Rock und drücken ihn zum Körper. Beine heben ihn von innen. Ohne diese Regel schob ein Arm den Stoff über sich und ragte hindurch.
- **Durchhängen** (`Garment::with_sag`): Zwischen den Beinen hält nichts den Rock, dort darf er tiefer sinken, als er modelliert ist.
- **Ruhe:** Gedämpft wird gegen die Bewegung des Körpers, nicht gegen die Welt. Haare und Stoff laufen beim Gehen mit und kommen beim Anhalten schnell zur Ruhe.
- **Reibung** (`Fabric::friction`) gilt auch auf der gedachten Fläche am Körper (`freedom` nach innen). Ohne sie rutschte der Rock in der Hocke von den schrägen Oberschenkeln zum Bauch.
- **Modell:** Neben `models/guard.glb` liegt `models/guard.json` mit `pinned` (angenähte Punkte je Netz) und `chains` (Gelenknamen je Kette). Die Teile heißen `Rock`, `Umhang`, `Haare`. Die Kapseln misst `examples/shooting_range/dress.rs` am Körper aus, die `colliders` der Datei bleiben ungenutzt.
- **Ohne eigenes Modell:** `figure_pictures … rock` oder `… umhang` schneidert der Figur Kleidung und Haare zum Ausprobieren.
- **Kapseln stehen im Raum ihres Gelenks**, und die Gelenke dieser Figur sind gedreht. Ohne die Drehung standen die Beine schief, und der Rock blieb daran hängen.

### Fertige Bewegungen (2026-12-22)

Die Bewegungen liegen seit 2026-12-23 in `knorke-figure` ([Standardfigur](#standardfigur-2026-12-23)); eigene Dateien `models/motions*.glb` werden nicht mehr gelesen. `knorke_animation::retarget` überträgt sie beim Laden.

- **Quelle:** siehe [Standardfigur](#standardfigur-2026-12-23).
- **Übertragen:** Je Gelenkpaar zählt nur die Drehung gegen die Ruhehaltung. `Aim` gleicht aus, dass die eine Figur mit waagerechten, die andere mit hängenden Armen ruht. Danach wird der Körper je Bild so gehoben, dass der tiefste Fuß so hoch steht wie im Original.
- **Tempo:** `pace` misst, wie schnell der stehende Fuß im Clip nach hinten gleitet (Gehen 1,0, Joggen 2,9 Einheiten je Sekunde). Danach wählt der Schießstand Gehen oder Laufen und spielt den Clip passend schneller oder langsamer. Beim Laufen ist der Wert eine Näherung, weil auch die Flugphase mitzählt.
- **Lader:** `Folder::rig` und `Rig::from_glb` lesen nur Skelett und Bewegungen.
- **Ansehen:** `figure_pictures … <Ordner> walk sitting-idle` macht vier Bilder je Bewegung.
- **Offen:** Zwischen Gehen und Laufen wird überblendet, nicht im Schritt abgestimmt. Die Wache hält beim Zielen noch keine Waffe. Die Schleichhaltung ist schon im Original sehr tief gebeugt.

### Gesicht und Blick (2026-12-22)

- **Formen:** 52 Gesichtsformen mit den Namen von Apples ARKit und 15 Mundformen fürs Sprechen (Oculus-Viseme) aus den MakeHuman-Paketen [faceunits01](https://static.makehumancommunity.org/assets/assetpacks/faceunits01.html) und [visemes02](https://static.makehumancommunity.org/assets/assetpacks/visemes02.html), CC0 (belegt: Lizenz je Form in den Paketen). `crates/knorke-range/tools/face.py` baut sie in eine Figur mit MakeHuman-Körper ein, dazu Zähne, Zunge, eine runde Iris und die Augengelenke `eye_l`/`eye_r`. Nach jedem neuen Export aus dem Figurenprojekt einmal laufen lassen. Die Zuordnung läuft über die Texturkoordinaten, sie bleibt also bei jeder Verfeinerung des Netzes gültig.
- **Mimik** (`knorke_animation::Face`): Stimmungen, Blinzeln, kleine Zuckungen. Werte aus [TalkingHead](https://github.com/met4citizen/TalkingHead) (MIT, Hinweis in `face.rs`), einige verstärkt; Schmerz und Tod sind eigen. Fertige Gesichts-Clips unter CC0 waren nicht zu finden; die gefundenen Sammlungen sind kostenpflichtig oder nur für Forschung.
- **Sprechen:** `Face::say` bewegt die Lippen zu deutschem Text, nach Buchstaben und nicht nach Aussprachewörterbuch. Noch ohne Ton; im Spiel spricht noch keine Wache.
- **Blick** (`knorke_animation::Gaze`): Das Spiel meldet, was interessant ist (`Interest`: Ort und Stärke). Die Augen springen hin, der Kopf folgt langsamer und nur so weit wie nötig, Hals und Brust gehen etwas mit. Nach einigen Sekunden wird Bekanntes langweilig. Was hinter der Figur liegt, sieht sie nicht. Der Blick liegt über jeder Bewegung. Wände verdecken noch nichts.
- **Im Schießstand:** Schlafende Wachen schauen zum Spieler, zu anderen Wachen und zu frischen Einschlägen; wache nur zum Spieler, mit wütendem Gesicht. Treffer: Schmerz. Tot: schlaffes Gesicht, kein Blick.
- **Format:** `knorke-mesh/3` liest Morph Targets, auch dünn besetzte ([ADR 0028](../adr/0028-meshes-als-assets-aus-relicforge.md)).
- **Kosten:** rund 1,2 ms CPU je Bild für eine nahe Figur (3,5 auf 4,7 ms im Mittel, RX 6700 XT, Vulkan, Release, 2026-12-22, `figure_pictures` mit und ohne Gesicht, je zwei Läufe). Ab 8 m ist das Gesicht starr und kostet das nicht; Kopf und Augen drehen sich weiter.

**Kosten** (Rock 1 300 und Umhang 765 Punkte je Figur, 30 Bilder je Sekunde, RX 6700 XT, Vulkan, Release, 2026-12-22, `figure_pictures`): im Mittel 3,5 ms CPU je Bild, 95 % unter 5 bis 11 ms je nach Bewegung; ohne Kleidung 0,7 ms. Vier Wachen stehen im Hof; ab 12 Einheiten Abstand folgt die Kleidung nur dem Körper und wird nicht gerechnet. Bis zu einer Korrektur am selben Tag rechneten ferne Wachen trotzdem mit, daher die früheren 7,4 ms. Die Schritte sind fest (300 je Sekunde), bei 60 Bildern je Sekunde ist es je Bild also etwa die Hälfte (gerechnet, nicht gemessen).

**Grenzen:** Ein Vorhang von 1 m hängt etwa 2 cm durch; davon kommt rund 1 cm daher, dass die Fäden für mehr Tempo umsortiert sind (Fadenrechnung 98 → 57 µs je Schritt). Ein Stück spürt nur die Stücke, über denen es getragen wird (`Cloth::step_over`), sich selbst nicht, und das untere merkt nichts davon. Der selbst geschneiderte kurze Rock (`… rock`) rutscht in der Hocke vorn noch etwas hoch. Die Fadenrechnung läuft auf einem Thread.

### Figur zum Steuern (2026-12-22)

Beispiel `stroll`: eine Figur von außen gesehen, zum Ausprobieren von Körper, Bewegungen, Kleidung und Haaren. `examples/stroll.rs` nennt alle Tasten und Knöpfe.

```sh
cargo run --release -p knorke-range --features window,sdl-build-static --example stroll
```

- **Simulation** (`knorke_range::stroll`): ein `Wish` je Tick hinein, `Stroller::motion` sagt, was der Körper zeigt. Gehen 1,5, rennen 4,2, geduckt 1,0 Einheiten je Sekunde, Sprung gut 0,5 hoch, Klettern auf Kisten bis 1,3 über den Füßen. Eine Explosion wirft die Figur 3 Einheiten zurück, ein Schubs von hinten (F) knapp eine Einheit nach vorn. Sie liegt und steht wieder auf, nach dem Schubs über die Knie. Snapshot und Replay-Test wie beim Spiel.
- **Bewegungen:** Aus beiden Sammlungen, siehe [Standardfigur](#standardfigur-2026-12-23). Beim Klettern bewegt die Simulation die Figur, deshalb nimmt `steer.rs` den Weg aus dem Clip heraus.
- **Bild:** `View::led` führt Wache 0 und die Kamera, `View::set_crates` stellt Kisten auf, `View::laid_off` lässt lose Kleidungsstücke weg.
- **Kisten für Stoff und Haare** (`Around::blocks`): achsenparallele Kästen, Stoff liegt mit Reibung darauf.
- **Reibung am Boden begrenzt:** Vorher klebte Stoff am Boden fest. Der Rock einer liegenden Figur zog sich beim Aufstehen auf ein Mehrfaches in die Länge.
- **Dämpfung gegen die Aufhängung:** Loser Stoff wird gegen die Bewegung der angenähten Punkte gebremst, nicht gegen seinen eigenen Platz am Körper. Vorher stand der Umhang nach oben, wenn sich die Figur nach vorn beugte.
- **Ansehen ohne Fenster:** `figure_pictures <Assets> <Ordner> film [n] [ab]` spielt einen festen Ablauf und speichert ab Tick `ab` jedes `n`-te Bild.
- **Berechneter Sturz** (`knorke_animation::Tumble`, `Stroller::limp`): 20 Punkte an den Gelenken, Fingern und Zehen, mit festen Längen, Schwerkraft, Boden, Kisten, Wänden und Säulen. Nur für das Bild; wie weit und wie lange die Figur fällt, legt die Simulation fest.
  - Schwache Muskeln halten die Haltung, der Rumpf neigt sich in Richtung des Stoßes. Das hält sie davon ab, sich zu überschlagen.
  - Sie schätzt voraus, wo sie aufkommt, auf dem Boden oder auf einer Kiste, und streckt beide Hände dorthin. Die Arme geben unter dem Gewicht nach.
  - Am Boden erschlaffen die Muskeln, im Fallen lassen sie nach 0,35 s nach. Danach führt `Limp::hold` sie zurück in die fertige Bewegung.
  - **Gelenke:** Wirbelsäule, Hals, Schulter, Hüfte und Handgelenk haben Kegel, Ellbogen, Knie und Knöchel sind Scharniere (`SPINE` bis `ANKLE` in `tumble.rs`). Die Handfläche dreht sich flach zu dem, worauf sie liegt.
  - **Hindernisse:** Punkte und Knochen bleiben draußen. Zum Schluss schiebt `clear` die ganze Figur heraus, falls die fertige Haltung noch hineinragt. Hindernisse gelten, bis sie wieder steht.
  - **Kein erfundener Schwung:** Korrekturen an eigenen Gliedern verschieben und drehen den Körper nicht als Ganzes (`balance`), und der Boden wirft ihn nicht hoch. Ohne das wirbelte sie beim Aufstehen herum oder hob ab.
  - **Weich statt hart** (2026-12-26, nach [Video von Lincoln Margison](https://www.youtube.com/watch?v=yY6vck8SuCY)): Gelenke bremsen vor dem Anschlag (`soften`), schlaffe Glieder ziehen leicht zur Haltung ohne Anstrengung (NASA, `relax`), und ein Stoß wirft Arme und Beine mit eigenem Schwung (`fling`). Beine am Boden sind ausgenommen, sonst saß die Figur nach dem Sturz in der Hocke.
  - **Bei Bewusstsein** (`Limp::awake`) greift sie mit den Händen zum Boden und schützt den Kopf, vorwärts und rückwärts. Der Kopf schlägt im Mittel mindestens 10 % (vorwärts) und 25 % (rückwärts) langsamer auf als ohne (Test `only_who_is_awake_catches_itself`). Im Spiel ist sie immer bei Bewusstsein.
  - Geprüft in 5 Szenen mit je 24 Stürzen (`tests/tumble.rs`): Winkel im menschlichen Bereich, höchstens 2 cm in einem Hindernis.
- **Stoff über Stoff:** Der Umhang liegt auf dem Rock, wie er gerade hängt, und auf allem Engen (Haut, Hemd; `Tight`, etwa ein Punkt je 1,25 cm). Vorher kamen Rock und Schulter durch. Bei sehr schnellen Drehungen kann ein Arm noch kurz durchkommen. Haare fallen über den Umhang: Sie bewegen sich nach dem Stoff und rutschen auf ihm ab (`Swing::step_over`). Vorher hingen Strähnen darin.
- **Haut sticht nicht durch** (2026-12-23, nach „Divide and Truncate“, Quelle in Plan 17.11): Die Haut ist feiner als der Stoff und kam mitten in dessen Dreiecken durch. `Cloth` prüft darum beides: Stoffpunkte gegen die Haut und Hautpunkte gegen die Stoffdreiecke. Jedes Paar trennt eine Ebene. Auf welcher Seite etwas liegt, entscheidet das Ende des Bilds davor (die Paare werden gemerkt, gesucht wird einmal je Bild), sonst zieht ein schnelles Bein den Stoff nach innen.
  - *Abweichung vom Paper:* Dort hält jede Seite vor der Ebene an. Hier folgt der Körper der Animation, also gibt nur der Stoff nach, höchstens 5 mm je Schub. Ohne diese Grenze flog er weg, wo Arm und Bein ihn von beiden Seiten klemmen. Eine Garantie wie im Paper gibt es darum nicht.
  - *Messung* (`figure_pictures … teile1 film 0 <von> <bis>`, unabhängig gezählt in `pierce.rs`, i7-12700F, 2026-12-23): Fläche, die durchsticht, im Mittel über 17 Abschnitte: Rock 73 → 18 cm², Umhang 39 → 33 cm² (zwischendurch 11, mit zwei Suchen je Bild und ohne Wirbel im Wind). Beim Umhang zählt fast nur, was unter der liegenden Figur klemmt; im Bild war dort nichts zu sehen. CPU je Bild mit Zeichnen 21 → 14 ms (Mittel der Bilder 180 bis 260, je zwei ungestörte Läufe). Gespart haben: leere Teile überspringen, die Paare vom Ende des letzten Bilds weiter benutzen, erst nah und dann weit suchen.
- **Kugel** (Taste B): Die Maus führt eine Kugel, die die Kleidung an die Haut drückt (`View::poke`, `Around::balls`). Auch rollende und fliegende Bälle des Hofs stoßen an den Stoff. Haare spüren sie nicht, und enge Teile wie das T-Shirt geben nicht nach.
- **Extremfälle** (2026-12-23): Im Handstand (Taste H, `moves::handstand`, nur im Bild) fällt der Rock bis zur Brust und der Umhang auf den Boden. Am Gebläse weht beides hoch und flattert.
  - Die Leine (`freedom`) gilt nicht für den Weg zur Aufhängung hin und darüber hinaus (`leashed`). Eine rundum längere Leine ließ den Rock in der Hocke vom Knie rutschen.
  - Wind hat Wirbel (`Cloth::blow`). In glattem Wind hing ein Umhang, an dem die Luft entlangstreicht, wie bei Windstille.
  - Der Stoff spürt am Gebläse die doppelte Luftgeschwindigkeit: Luft, die einen Menschen trägt, wäre in echt viel schneller als die im Spiel.
  - Unter einem Rock trägt die Figur eine Unterhose (`BRIEFS` in `wardrobe.rs`): gefärbte Dreiecke des Körpers, kein eigenes Teil.
- **Mehrere Kerne** (2026-12-23): Die Suchen der Kleidung (nahe Haut, nahe Glieder, eigene Falten) laufen über `Parallel` (`gather` in `cloth.rs`), bitgleich auf jeder Kernzahl (`clothes_hang_the_same_on_every_executor`). Die Fadenrechnung bleibt auf einem Kern.
  - *Messung* (`cargo bench -p knorke-contract-tests --bench cloth`, 1800 Stoffpunkte über 10 000 Hautpunkten, i7-12700F, Median je Bild): vorher 10,6 ms; jetzt 9,7 ms auf einem Kern, 7,1 bis 7,7 ms auf vier, 6,3 bis 7,5 ms auf acht. Mit einem Faden je Kern waren es 45 ms, während nebenher kompiliert wurde, darum nimmt der Host vier (`view::THREADS`).
  - Ohne Gewinn und wieder entfernt: feinere Suchfächer (2 und 3 cm statt 4) und die Dreiecksprüfung ohne Division.
- **Umhang und Rock nach der Fachliteratur** (Quellen in Plan 17.11): Der Stoff geht einen Teil von Weg und Drehung der Figur direkt mit (`Fabric::carried`, Umhang 70 %, Rock 50 %), die Luft wirkt mit dem Quadrat der Geschwindigkeit und hebt auch, und der Stoff fällt nicht durch sich selbst (`Fabric::apart`). Der Umhang ist zum Saum hin weiter geschnitten. Vorher drehte er sich beim Rennen und Wenden zum Strick. Kosten: 12,4 → 12,8 ms CPU je Bild (i7-12700F, 2026-12-22, ein Lauf, Streuung ähnlich groß).
- **Klettern und Aufstehen** (`knorke_animation::{Stance, Poser}`, Abläufe in `knorke_figure::moves`): Haltungen aus festen Orten für Hände und Füße statt fertiger Clips. Was in zwei Haltungen gleich steht, bleibt dazwischen still, die Hand rutscht also nicht.
  - Drei Arten nach Höhe (`CLIMBS` in `stroll.rs`): bis 0,55 m eine Stufe, bis 0,85 m ein hoher Schritt mit der Hand am Knie, darüber beide Hände an die Kante, hochstützen, erst ein Knie, dann das andere, aufstehen. Ein über die Kante geschwungener Fuß warf den Rock hoch.
  - Aufstehen dauert 2,9 s. Vom Rücken: Beine anziehen, setzen, vorbeugen, Hocke, stehen. Vom Bauch: hochdrücken, Hände und Knie, ein Fuß vor, stehen. Vorbild ist die [Übersicht zum Aufstehen vom Boden](https://pmc.ncbi.nlm.nih.gov/articles/PMC7460168) (junge Erwachsene rund 2,6 s vom Rücken); der Weg vom Bauch ist eigene Herleitung.
  - Der Sturz rollt nicht mehr um die Längsachse (`Tumble::face`), sonst lag die Figur auf dem Bauch und stand wie vom Rücken auf.
  - Geprüft in `tests/moves.rs`: 10 Kistenhöhen von 0,25 bis 1,29 m, Hände auf der Kante, kein Gelenk tiefer als 4,5 cm in der Kiste; beim Aufstehen höchstens 20 cm neben dem Plan.
- **Gesicht beim Steuern** (`Led::mood`, `mood` und `exclaims` in `steer.rs`): Angst und Schmerz beim Sturz, Anstrengung beim Klettern, Freude oben. G zeigt das Gesicht von nahem, Q lässt die Figur etwas sagen, nur mit den Lippen, ohne Ton.
- **Grenzen:** Finger krümmen sich im Sturz nicht. Weite Kleidung (Hosensaum) kann beim Sturz einige Zentimeter in den Boden reichen. Nach einer Explosion stützt sich die Figur manchmal über eine Sekunde auf die Hände, bevor sie sich hinlegt. Die Abläufe rechnen mit ebenem Boden.
- **Kleidung wechseln** (K): Figur, Kleidung und Haare aus einzelnen Dateien unter `figur/`, siehe [Figurenformat](figurenformat.md). Was ganz unter einem engen Stück mit höherer `layer` liegt, wird nicht gezeichnet (`covered` in `wardrobe.rs`), sonst kommt die Socke am gebeugten Knie durch die Hose. Gegen durchstechende Haut hilft `hides` aus dem Editor.

### Physik zum Bespielen (2026-12-23)

Das Beispiel `stroll` spielt in einem Hof voller Versuche (`knorke_range::play`). Die Figur ist die aus dem Abschnitt davor, die Körper rechnet `knorke-physics`. Tasten: `examples/stroll.rs`.

- **Aufteilung:** `Play` besitzt Figur, Welt und Wasser. Ein `Wish` je Tick kommt hinein, `bodies`, `ropes`, `water`, `drops`, `beam` und `blasts` sagen, was zu zeichnen ist. `play/level.rs` stellt die Stationen auf, `view/play.rs` zeichnet sie. Die Steuerung der Figur kennt nur `stroll::Ground` und läuft auf dem Hof der Kisten genauso.
- **Figur und Körper:** Sie ist ein kinematischer Körper. Sie schiebt, was sie wegschieben kann, steht mit ihrem Gewicht auf losen Dingen, fährt auf Aufzug und Fähre mit, rutscht auf Eis und fällt um, wenn sie etwas Schweres trifft.
- **Hände:** Greifen über eine Verbindung mit begrenzter Kraft. Leichtes trägt sie, Schweres zieht sie langsam. `Poser::reach` legt die Hände daran.
- **Stationen:** Abrissbirne und Ziegelmauer, Sprengfässer mit Kettenreaktion, Seil, Stab und Feder, Wippe, Pendeltür, Stapel, Bälle, Kugeltrichter, Balkon mit Fähre und drei Rutschen (Eis, Holz, Gummi), Domino, Sprungbrett, Gebläse, Feuer, Kälte und Laser mit schmelzendem Eis, Becken mit Springbrunnen, Becher mit Wasser.
- **Überall:** Wind, Mond-Schwerkraft, Werfen, Schüsse (CCD), Explosion als Druckwelle mit Deckung.
- **Zustand:** Snapshot-Abschnitt `knorke.range.play`; `tests/play.rs` hat einen Test je Station und einen Replay-Test.
- **Zeichnen:** Alle losen Körper eines Materials sind ein Netz mit einem Gelenk je Körper. Neu gebaut wird es nur, wenn ein Körper dazukommt oder verschwindet.
- **Kosten:** 2,8 ms Physik und 0,9 ms Netze je Tick (`figure_pictures spiel`, ein Lauf auf der Eisrutsche, i7-12700F, Release, 2026-12-23); mit mehreren Läufen nebeneinander bis 4,7 ms.
- **Ansehen ohne Fenster:** `figure_pictures <Assets> <Ordner> spiel <Bilder> <jedes n-te> <x> <y> <z> <Blickrichtung> <Ablauf>`.
- **Grenzen:** Es gibt nur eine Art Wasser zugleich, deshalb fehlen Regen und Höhenfeld-Wasser. Die elastischen Versuche des Labors gehören nicht zu `knorke-physics` und fehlen. Schilder haben keine Kollision. Beim Ziehen und Rutschen läuft die Figur ihre normale Bewegung. Ein ruhender Sensor bemerkt einen kinematischen Körper nicht, der hineinversetzt wird und dann still steht; Hineinlaufen wirkt.

### Standardfigur (2026-12-23)

`knorke-figure` ist eine spielbare Figur für jedes Spiel: Steuerung (`stroll`, reine Simulation) und mit dem Feature `body` Körper, Kleidung, Mimik, Kamera und Bewegungen. Abnehmer sind `shooting_range` und `stroll`.

- **Ohne eigene Dateien spielbar:** Dem Baustein liegen eine Puppe (Quaternius, CC0) und 236 Bewegungen bei (`motions::{mannequin, standard}`), zusammen 5,7 MB. Die Bewegungen stammen aus [Mesh2Motion](https://github.com/Mesh2Motion/mesh2motion-app) (CC0, belegt: `LICENSE-CC0.MD`, viele davon von Quaternius), Commit `342da149`. Derselbe Stand dient dem Figuren-Editor; die Dateinamen sind auf beiden Seiten die Kennungen.
- **Packen:** `tools/unpack.mjs`, dann `tools/pack_motions.py`. Jedes Gelenk liegt höchstens 0,004 rad und 0,4 mm neben der Vorlage. Fassungen mit `-rm` laufen von selbst los und fehlen deshalb.
- **Seitwärts und rückwärts:** `Wish::face` hält den Blick, während die Figur geht; in `stroll` mit Alt oder solange sie etwas hält.
- **Eigene Bewegungen:** Ein Spiel gibt `Steer::new` seine eigene `Library` zuerst; die erste mit dem gesuchten Namen gilt. Weitere Bewegungen laufen über `Steer::gesture`; in `stroll` zeigt N sie der Reihe nach.
- **Noch nicht genutzt:** auf der Stelle drehen (`turn-left-90` …) und kriechen (`crawl`) sind im Satz, die Steuerung kennt sie nicht.
- **Alte Aufnahmen** des Spielplatzes gelten nicht mehr: Der Abschnitt der Figur heißt jetzt `knorke.figure.stroller`, Fassung 4.
- **Nachweis:** `crates/knorke-figure/tests/standard.rs`; der Umzug in den Baustein allein ließ 43 Bilder bitgleich, danach haben Stehen und Gehen andere Bewegungen bekommen.

### Schuhe und feine Oberflächen (2026-12-23)

- **Schuhe:** Der Gang richtet sich nach Absatz und Gewicht (`knorke_figure::gait`), mit denselben Zahlen wie in Figure: [Schuhe und Gang](figurenformat.md#schuhe-und-gang). Gerechnet wird einmal beim Laden.
- **Normalkarten:** `Textures::set_relief` gibt einer Textur eine Karte, die sagt, wohin die Fläche im Kleinen zeigt, auch oft wiederholt (Poren). Sichtbar auf glatten Texturen an Netzen mit Normalen je Punkt. Test: `a_normal_map_leans_the_surface` (Vulkan und D3D12, auch gespiegelt und von hinten).
- **Kosten:** kein Unterschied außerhalb der Schwankung. CPU und GPU je Bild in der Mitte 12,2, 13,5 und 15,7 ms ohne, 14,2 und 12,7 ms mit (Radeon RX 6700 XT, i7-12700F, `figure_pictures`, 1600 × 1600, 2026-12-23).
- Eckige Schatten und gebeugte Knie: behoben, siehe [Schatten, Bremsen, Haltung](#schatten-bremsen-haltung-2026-12-24).

### Brust bewegt sich mit (2026-12-23)

- **Was:** Die Gelenke `breast_l` und `breast_r` hängen an einer gedämpften Feder (`knorke_animation::Wobble`). Haut und enge Kleidung folgen, weil sie am selben Gelenk hängen. Ohne diese Gelenke passiert nichts. Nur fürs Bild, die Simulation merkt nichts davon.
- **BH:** `View::bra` (`Bra::{None, Everyday, Sports}`, Vorgabe Alltags-BH, in `stroll` Taste U) macht die Feder steifer, dämpft mehr und verkürzt den Weg. Ein Kleidungsstück kann mit `support` selbst halten.
- **Gemessen:** Rennen auf der Stelle im Test: 49 mm Hub ohne, 22 mm mit Alltags-BH, 11 mm mit Sport-BH. An der Figur beim Gehen anfangs 10, 5 und 3 mm; seit 2026-12-24 mit Alltags-BH etwa doppelt so viel, weil es im Spiel kaum zu sehen war (`SWAY` 3,0, `REACH` 0,5, Alltags-BH hält 0,3). Vorlage: 21, 9 und 4 mm über die Ruhelage hinaus (ISBS 2011, Artikel 4910, nur Kurzfassung gelesen). Eigenfrequenz und Höchstweg sind nach Augenmaß.
- **Grenze gegen Rucke:** Eine Spielfigur startet und stoppt in einem Bild. Deshalb spürt die Feder höchstens 40 m/s².
- **Grenzen:** Ohne BH schlägt sie beim Losrennen und Wenden am Höchstweg an. Arme und Gegenstände drücken nicht darauf.
- **Nachweis:** `crates/knorke-animation/tests/soft.rs`, vier Outfits im Bild ohne durchscheinende Haut.

### Ruhige Kleidung und Haare (2026-12-24)

Rückmeldung aus dem Spiel: Rock hängt an der Hand, Rock, Umhang und Haare zucken, Haare hängen wie Lappen, die stürzende Figur fliegt durch Kisten, Umziehen dauert Sekunden.

- **Größte Ursache war der Körper:** Folgte auf eine laufende Überblendung gleich die nächste (rennen → ein Bild gehen → stehen), fiel der Rest der ersten weg. Der Kopf sprang um 28 cm. `knorke_animation::Seam` blendet den Rest aus.
- **Stoff:** Was ein Punkt berührt, schiebt ihn nur noch begrenzt schnell heraus und gibt ihm kaum Schwung (`OUT`, `LEAN`, `KICK`, `MOST` in `cloth.rs`). Arme lehnen ohne Griff am Rock, ihre Haut zieht nicht mehr einzeln daran.
- **Haare:** Sie liegen auf der gemittelten Fläche der Kleidung statt auf dem jeweils nächsten Punkt und behalten ihre modellierte Biegung (`CURL` in `swing.rs`).
- **Hindernisse beim Sturz:** `Play::solids` liefert Kisten auch, wenn sie fliegen oder schräg liegen; `Block` hat dafür eine Drehung. Sprengung auf dem Kistenstapel: Körper vorher bis 18 cm in Kisten, jetzt in drei Versuchen nie.
- **Umziehen:** K öffnet den Kleiderschrank (seit 2026-12-25): Person, Frisur, Kleidung und Farbe einzeln. Ein eigener Thread zieht an, das Spiel läuft weiter. Ein Wechsel dauert etwa 1 s (Mitte über alle 190 Stücke an drei Personen), höchstens 1,75 s. `View::change` nimmt die alte Figur samt Texturen aus der Szene. Vorher las `stroll` alle Outfits beim Start: Das erste Anziehen kostet etwa 0,2 s zum Anpassen und 0,2 bis 0,4 s im ersten Bild (vorher rund 3 s, von Manuel geschätzt; i7-12700F, RX 6700 XT, 2026-12-24). Seit 2026-12-25 sucht die Prüfung, was unter anderem Stoff verschwindet, nur noch in der Nähe (`Cover`): Zopfpullover, Cargohose und Stiefeletten sind in 0,6 statt 5,3 s fertig, bei gleichem Ergebnis; Olga aus dem [Schrank](figurenformat.md#der-schrank-ein-stück-für-jeden-körper) mit sechs Stücken braucht 1,1 s (Laden und Anziehen ohne Grafikkarte, je drei Läufe).
- **Gemessen** (`cargo run … --example unrest -- 1 0 …`, ungleiche Bildfolge, schlimmster Punkt neben dem gleichmäßigen Weg, Mitte / höchstens, in mm):

| | Rock | Umhang | Haare |
|---|---|---|---|
| gehen, vorher | 20,6 / 78 | 5,4 / 77 | 7,4 / 73 |
| gehen, jetzt | 5,1 / 42 | 2,9 / 9 | 0,7 / 6 |
| rennen und anhalten, vorher | 17,3 / 166 | 8,1 / 327 | 5,1 / 184 |
| rennen und anhalten, jetzt | 3,2 / 62 | 3,2 / 25 | 0,7 / 19 |

- **Durchstechende Fläche** (`figure_pictures … film 0 60 400`): Rock im Mittel 63 cm², Umhang 6 cm²; mit dem Stoff von vorher 79 und 6 cm². Die neue Figur `2ea8524b` ist nur im neuen Wert enthalten.
- **Grenzen:** Der Fuß biegt sich in einzelnen Bildern bis 128°, wenn er an einer Kante hängt.

### Schatten, Bremsen, Haltung (2026-12-24)

- **Schatten auf runden Netzen** (`RoundSunShadow` in `scene3d_light.hlsli`): Die Klötzchen auf Gesicht und Hemd waren einzelne Punkte der Schattenkarte, die Flecken auf der Wange Dreiecke, die sich selbst beschatten. Netze mit Normalen je Punkt mitteln jetzt über ein Quadrat von `shadow_soft` Breite, jeder Kartenpunkt zählt mit seinem Anteil. Der Messpunkt ist 4 bis 16 mm von der Fläche abgehoben. Gilt nur für die Sonne. Flache Netze (Boden, Wände) rechnen weiter wie die CPU.
- **Kosten:** kein Unterschied außerhalb der Schwankung. CPU und GPU je Bild in der Mitte 53,0, 35,6 und 35,3 ms vorher, 38,0, 32,4 und 33,7 ms jetzt (abwechselnd gemessen, Nahaufnahmen 1600 × 1600, i7-12700F, RX 6700 XT, Rechner nebenher belastet).
- **Bremsen vor Hindernissen** (`Ground::ahead`): Vor allem, was die Figur nicht wegschieben kann, wird sie langsamer und steht einen halben Schritt davor (`BRAKE`, `GAP`). An einer Wand entlang läuft sie weiter. Körper in Kisten beim Gehen und Rennen dagegen: vorher bis 197 mm, jetzt 0. Beim Hochklettern streift ein Knie bis 36 mm die Kante.
- **Haltung:** `idle-subtle` verliert die dauernde Beuge der Knie nach vorn und zur Seite (`gait::upright`), die Füße bleiben, wo sie sind.
- **Lächeln:** halb so stark (0,3), mit dem vollen Gesicht von `2ea8524b` wirkte es aufgesetzt.
- **Nachweis:** `a_round_mesh_has_no_steps_in_its_shadow` (mit dem alten Schatten rot), `it_slows_down_before_a_heavy_case_and_still_climbs_it`, `it_stands_upright_at_ease`.
- **Aufnahmen** von früher spielen vor Kisten anders ab.

### Gesicht, Augen, Haare (2026-12-24)

- **Augen** (`Finish::Eye`, `EyeAt` in `scene3d_light.hlsli`): Die Hornhaut wölbt sich vor und spiegelt, die Iris liegt dahinter und verschiebt sich beim Blick von der Seite, zu den Lidern hin wird das Weiße dunkler und röter. Die Textur zeigt die Iris in der Mitte, Radius 0,24 der Breite. Der Lichtpunkt ist geschönt: Er rückt zur Mitte und bleibt auch im Schatten der Braue, sonst läge er meist unter dem Oberlid.
- **Haut:** Die Poren stehen voll im Glanz, aber nur halb im Streulicht. Dazu ein dünner Ölfilm, glänzende Lippen (erkannt an der Farbe der Textur) und rötliche Schattenkanten. Zu helle Stellen werden blasser statt grünlich.
- **Haare:** `Mesh::with_strands` sagt je Punkt, wohin die Strähnen laufen. Vorher kam die Richtung aus dem einzelnen Dreieck, und der Glanz sprang von Fläche zu Fläche. Die Richtung steckt in der Länge der Normale (`scene3d_strand.hlsli`), der Punkt wird nicht größer. Gegenlicht scheint in der Haarfarbe durch, die Umgebung spiegelt sich nicht mehr als grauer Fleck.
- **Feine Ränder** (`Options3d::soft_cutouts`): Von je 2 × 2 Bildpunkten werden so viele gezeichnet, wie die Deckkraft sagt. Nur für Hosts, die das Bild danach halbieren; `View` schaltet es mit `smooth_edges` ein.
- **Brauen** bekommen beim Anziehen einen dunklen Ton der Haarfarbe (`dye_brows`).
- **Dunkle Ecken:** Ein Bildpunkt sucht höchstens ein Viertel seiner Entfernung weit. Vorher warf die Anzeige vor der Kamera Flecken auf das Hemd, und an Nase und Lidern fehlte die Abdunkelung. Betrifft alles, was näher als viermal `radius` ist.
- **Schatten im Nahblick:** Ist ein Kopf näher als 1,5 m, wird der feine Schattenbereich 2,5-mal feiner.
- **Kosten:** kein Unterschied außerhalb der Schwankung. CPU und GPU je Bild in der Mitte 33,2, 33,1 und 30,2 ms vorher, 40,9, 31,9 und 33,1 ms jetzt (abwechselnd, nur die Shader getauscht, 1600 × 1600, i7-12700F, RX 6700 XT, Rechner nebenher belastet).
- **Nachweis:** `an_eye_has_a_spark`, `hair_shines_across_the_strands_of_its_vertices`, `soft_cutouts_cover_pixels_by_alpha`, `a_thing_before_the_eye_shades_no_wall` (alle vier mit den alten Shadern rot), `strands_run_along_v_and_bend_evenly`, `brows_take_a_dark_shade_of_the_hair`. Bilder: `figure_pictures … head_front head_side head_shade eyes`.
- **Grenzen:** Stärken nach Augenmaß. Über 2560 × 1440 bleiben Haarränder hart.

### Hängende Oberteile, Stoff, Haut im Schatten (2026-12-25)

Auftrag Manuel: Die ganze Person soll echter aussehen.

- **Oberteile hängen** (`knorke-figure`, `hang.rs`): Eine Datei liefert enge Oberteile wie eine zweite Haut. Beim Anziehen wird das Netz zweimal feiner und runder, und der Stoff überspannt die Mulden des Rumpfs. Wie er darunter fällt, sagt `stretch` je Teil (0 bis 1, Vorgabe 0,7): Dehnbarer Stoff kommt unter der Brust gleich wieder an den Körper und ist tailliert, ohne Dehnung fällt er fast gerade und liegt zum Saum hin in wenigen weichen Falten. Der Zopfpullover hat 0,35. Kragen und was in einem Rock steckt, bleiben am Körper. Gilt für alles im Slot `oben` oder `ganz`, das nicht `lose` ist.
- **Hosen und Badeanzüge ebenso:** Jedes Bein hat seine eigene Achse, zwischen den Beinen bleibt der Stoff am Körper. Vorgabe für `stretch`: `unten` 0,85, `ganz` 0,95; im Beispiel die enge Hose 1, die Cargohose 0,5. Wo die Beine sich teilen, geht der Rumpf nicht mehr nach außen, sonst steht dort eine Lippe ab.
- **Verdecktes fällt erst zum Schluss weg** (2026-12-27, `leave_out`): Was unter anderer Kleidung liegt, wird nicht gezeichnet. Früher fehlte es schon beim Hängen. Der Rest einer Hose stand dann an der Hüfte ab wie ein Fass, und der Saum des Oberteils versank darin. An Mia mit 17 Oberteilen über 33 Hosen und Röcken: vorher steckte das Oberteil in 142 von 561 Fällen sichtbar darin, jetzt in 41. 17 davon sind Absicht (loser Rock). Offen sind die Retro-Shorts und die Tunika mit Schärpe, dort sind es wenige Dreiecke und die Ursache ist eine andere. Test: `what_was_gone_before_it_hung_is_left_out_piece_by_piece`.
- **Aus dem Körper geschnitten** (`cut.rs`): Leggings, Yogahose und Badeanzug (`schnitt/…`, Outfits 7 bis 9) entstehen beim Anziehen aus der Haut selbst und passen so jeder Figur. Der Stoff folgt dem Körpernetz direkt ohne Glättung (nur um `THICK` von der Haut abgehoben). Die Höhen der Schnitte richten sich nach der Hüfthöhe der Figur, und der Beinausschnitt des Badeanzugs ist eine durchgehende Linie, die die aufgemalte dunkle Unterwäsche der Hauttextur verdeckt. Sie sind einfarbig und blickdicht. Einen Slip gibt es nur unter dem losen Rock.
- **Verworfen:** Knitterfalten über Hüfte, Achsel und Ärmeln und ein Maschenmuster. Sie machten das Hemd unruhig (Urteil Manuel: das glatte sah besser aus). Seit 2026-12-27 legen sich nur enge Hosen und Badeanzüge in Falten, und nur dort, wo die Hüfte sie staucht (siehe „Yoga und aufliegende Körperteile“).
- **`Finish::Cloth`:** Stoff ist von vorn matter und im Streiflicht heller als Farbe (Burley 2012, Näherung bei Rauheit 0,9). Alle Kleidung außer Schuhen, Reflektoren und Leuchtstreifen. Umgebungslicht ist auf Stoff zur Sonne hin heller und von ihr weg dunkler (Faktor 1,36 bis 0,68, nach Augenmaß, 2026-12-27): Die sechs Seiten der Probe unterscheiden sich zu wenig, ein Bein im Schatten war gleichmäßig grau.
- **Haut:** Umgebungslicht kommt etwas wärmer zurück, im Schatten war sie grau. Lippen glänzen mehr. Wimpern nehmen wie die Brauen einen dunklen Ton der Haarfarbe an.
- **Kosten:** 10 bis 14 ms je Umziehen (drei Läufe, vor `stretch` gemessen). Beim Zeichnen kein deutlicher Unterschied: Median 22,7 und 27,4 ms gegen 23,2 bis 24,6 ms mit dem alten Hemd (gleiche neue Shader, `figure_pictures`, 1600 × 1600, im Wechsel, i7-12700F, RX 6700 XT). Die Kosten der Shader sind nicht einzeln gemessen.
- **Nachweis:** `cloth_falls_from_the_widest_place`, `bands_send_light_back_or_shine`. Alle sechs Outfits gesehen im Stehen, Gehen und Zielen.
- **Grenzen:** Die Falten sind fest und ändern sich nicht mit der Bewegung. Stärke nach Augenmaß.

### Nacht, Taschenlampe, glatte Abdunkelung (2026-12-24)

- **Abdunkelung auf runden Netzen:** Sie nahm die Richtung der Fläche vom einzelnen Dreieck, an Wangen und Schultern sah man deshalb Ecken. Jetzt misst sie über 15 % des Umkreises (`Along`, `kRound` in `scene3d_ambient_occlusion.frag.hlsl`), seit 2026-12-27 in drei Weiten von nah nach fern: Mit nur einer bekam der Schatten an der Hüfte den zackigen Rand der Dreiecke. Jede Seite zählt nur, wenn sie zur selben Fläche gehört. Kanten und Ecken von Räumen bleiben scharf.
- **Nacht:** Mond und Himmel sind gut doppelt so hell wie vorher, die Figur war kaum zu sehen.
- **Taschenlampe:** Der Kegel traf die Bildmitte erst in 10 m und ging an einem nahen Gesicht vorbei. Jetzt dreht er sich zum nächsten Kopf (`torch_light`). Ist ein Kopf näher als 1,5 m, ist der Schattenrand 8 statt 30 mm breit, sonst sieht man jede Strähne mehrfach.
- **Tasten in `stroll`:** L Tag und Nacht, O Taschenlampe. `figure_pictures` nimmt `night` und `flashlight`.
- **Kosten der Abdunkelung:** kein Unterschied außerhalb der Schwankung. CPU und GPU je Bild in der Mitte 32,5, 34,2 und 35,3 ms vorher, 33,2, 33,6 und 38,3 ms jetzt (abwechselnd, nur die Shader getauscht, 1600 × 1600, i7-12700F, RX 6700 XT, Rechner nebenher belastet).
- **Nachweis:** `a_round_thing_shows_no_sides_in_its_shade` (Sprung an der Kante 6 Stufen vorher, 2 jetzt), `the_flashlight_finds_a_face_near_by`; beide ohne die Änderung rot.
- **Grenzen:** Der Lampenschatten hat weiter nur neun Messpunkte, feine Strähnen werfen harte Schatten.

### Treffermodell (2026-12-24)

- **Wucht:** Gezählt wird, wie schnell der Stoß den ganzen Körper macht (Masse mal Geschwindigkeit, 60 kg). `Figure::hit(Hit { push, at })` in `knorke_figure::stroll` nimmt ihn an, `Figure::throw` ist für Explosionen.
- **Stufen** (`BLOWS`, in m/s): darunter nur zucken, ab 0,35 Taumeln (siehe unten), ab 1,4 auf die Knie, wenn es den Bauch trifft, ab 1,9 Sturz, wenn es die Beine trifft, ab 2,6 immer. `WORSE` macht es schlimmer: von vorn 1,2, gegen die Beine 1,6, am Kopf 1,2, auf einem Bein, im Lauf oder in der Luft 1,25. Mehrere Stöße kurz nacheinander zählen zusammen.
- **Taumeln** (2026-12-26): Die Figur kippt wie ein umgekehrtes Pendel und setzt die Füße dorthin, wo ihr Gewicht hinfällt. Sie merkt es erst nach 5 Ticks, ein Schritt dauert 11, ist begrenzt weit und landet nicht genau. Darum fängt sie sich mal und mal nicht: bei 1,3 m/s in 97 von 100 Versuchen, bei 1,7 in 64, bei 1,9 in 45, bei 2,5 nie. Der Zufall hängt nur vom Treffer ab, ein Replay bleibt gleich (Snapshot Version 9, **alte Aufnahmen passen nicht mehr**). Die Schwellen sind gewählt, nicht gemessen.
- **Trefferstelle:** Oben getroffen fällt sie mit dem Stoß. An den Beinen getroffen werden die Füße weggezogen, und sie fällt dem Angreifer entgegen. In den Bauch getroffen krümmt sie sich.
- **Reflexe:** Hände gehen an Kopf oder Bauch, beim Taumeln zur Seite. Beim Sturz fangen die Hände ab. Wird sie schneller als 3,5 m/s geschleudert, schützen die Arme den Kopf und die Knie gehen hoch (`Tumble`).
- **Schreck und Warten** (2026-12-26, nur Bild): Eine Explosion näher als 12 m, die sie nicht umwirft, lässt sie in die Hocke gehen und den Kopf schützen (`Steer::startle`); im Gehen nimmt sie nur die Hände hoch. Steht sie 14 s herum, wischt sie sich die Stirn oder schaut in die Ferne. Die drei Bewegungen liegen in `assets/made.glb`, aus Text erzeugt (`motions::made`).
- **Füße auf unebenem Boden** (2026-12-26, nur Bild): `Steer::tread` fragt unter Knöchel und Ballen beider Sohlen des letzten Bilds nach der Bodenhöhe (`Play::ground`), auch kurz voraus, damit der Fuß vor der Kante hochkommt. `knorke_animation::Tread` hebt oder senkt jeden Fuß, dreht die Sohle (längs bis 32°, quer bis 17°), zieht die Hüfte weich nach und neigt den Rumpf in die Schräge. Auf ebenem Boden ändert sich nichts. Gemessen in `knorke-range/tests/figure.rs`, wie tief die Sohle steckt (Mittel des schlechtesten Zehntels, vorher → jetzt): Steine 2,9 → 1,8 cm, Buckel 15 → 0,4 cm, Schräge quer 2,7 → 0,7 cm. Die Geschwindigkeit bergauf bleibt gleich. Probiert wird es am „Steinpfad“ in der Südostecke des Spielplatzes.
- **Hand an den Körper** (2026-12-26, nur Bild): `Steer::touches` nennt je Hand eine Stelle (`spots::Spot`, 31 Stück vom Scheitel bis zum Fuß). `Steer::new` misst sie an der Haut der Figur aus. `Poser::reach` sucht durch Halbieren die kleinste Beuge, bei der der Arm reicht, setzt die Füße wieder an ihren Platz und legt die Handfläche an. Im Test (`knorke-range/tests/figure.rs`) kommen alle Stellen auf 4 cm genau an, gemessen von der Handmitte im Knochen. Die Schulter geht mit dem Oberarm mit (`shrug` in `tumble/hands.rs`), der Ellbogen geht vor den Körper, wenn die Hand hinübergreift, und an die Nase kommt nur die Spitze des Zeigefingers. Bauch und Oberschenkel kann die Hand auch streicheln (`Steer::moves`, je Hand eigens). In `stroll` startet Taste 9 die ganze Übungsreihe (`spots::EXERCISES`, 50 Übungen, links und rechts im Wechsel). Danach gleitet je eine Hand in 9 s ohne Absetzen von der anderen Schulter über Brustbein, Bauch, Hüfte, Oberschenkel, Knie und Schienbein bis zum Fuß (`Moves::Sweeps`, `Goal::Between`); im Test höchstens 2 cm Weg je Bild. In der Hocke zeigen die Knie jetzt dorthin, wohin der Fuß zeigt, vorher zitterte eines um 1,6 cm, jetzt 0,7 cm. Grenze: Geht die rechte Hand zum Fuß, rutscht der Rock etwas über das Knie. Nicht dabei: der Ellenbogen, denn dafür müsste der andere Arm mithelfen. In der tiefen Hocke kommt der Rücken wieder hoch und die Knie geben mehr nach: Der Hals bleibt mindestens 10 cm über der Hüfte (gemessen 24 und 26 cm, vorher 3 cm darunter), sonst rutscht der Umhang über den Kopf. Wo ein Rock dazwischenliegt, hält die Hand 1,4 cm mehr Abstand (`spots::CLOTH`), und zur Innenseite der Oberschenkel bleibt sie vorn auf dem Stoff. Geht nur eine Hand hinunter, dreht sich ihre Schulter leicht mit (`TURNS`). Am Ende streicht nur die Kuppe des Zeigefingers (`Moves::Traces`, `Touch::Pad`): an der Wange hinab, am Rand des Ohrs, am anderen Oberarm entlang und im Kreis auf Bauch und Knie. Der Finger liegt schräg auf und kommt von dort, wo der Ellbogen ist; seinen Weg misst `spots::spots` an den Dreiecken der Haut statt an den Eckpunkten. Im Test schwankt der Abstand zur Haut höchstens um 1 cm, der Handteller bleibt über 6 cm entfernt. Für Stellen über der Hüfte beugt sich die Figur nicht mehr, weil sie sich mitbewegen: Für den eigenen Oberarm ging sie sonst in die Hocke. Zu Oberschenkel und Knie beugt sie sich aus der Hüfte und schiebt sie zurück, die Knie geben nur wenig nach: In der Hocke läuft das Knie der Hand davon. Der Rand des Ohrs liegt bei allen vier vermessenen Figuren an derselben Stelle; langes Haar verdeckt ihn, die Übungspuppe hat keins. Beide Hände können Verschiedenes zugleich tun: Finger am Bauch und die andere Hand in der Hüfte, Finger am Ohr und die andere streichelt den Bauch, Finger am Knie und die andere liegt auf dem Rücken. Zum Schluss haken die Finger beider Hände zwischen den Schulterblättern ineinander, eine Hand von oben mit der Handfläche am Rücken, die andere von unten mit dem Handrücken (`Touch::Over`, `Touch::Under`); der Kopf dreht sich vom erhobenen Arm weg. Auf dem Weg dorthin geht die obere Hand außen neben dem Kopf hoch und die untere mit Abstand hinter den Rücken (`BESIDE`, `BEHIND`), sonst führen sie durch den Körper. Beide Hände liegen parallel zum Rücken, sonst gerät die untere vor die obere, und der Abstand wächst mit der Länge der Finger (`Palm::hooked` in `hands.rs`). Kein Finger kommt bei Mia einem der anderen Hand näher als 13 mm, von Knochen zu Knochen; die Daumen legen sich an. Die Handgelenke knicken im Test unter 50°. Der Oberarm dreht sich dabei höchstens 106° nach außen und 126° nach innen um sich selbst (`WRINGS` in `tumble.rs`, auch im Sturz): Vorher waren es am Nacken bis 145°, und die Haut der Schulter drückte durch das Shirt. Haut um das Schultergelenk, über der ein enges Stück liegt, wird nicht gezeichnet (`put_on` in `wardrobe.rs`), sonst kommt sie an der Achsel durch. Neben dem Hals führt das Schlüsselbein Haut und Kleidung statt des Oberarms (`free_neck`), sonst zieht ein gehobener Arm den Kragen in Stufen hoch. Der Badeanzug hat runde Armausschnitte (`swimsuit` in `cut.rs`); vorher folgte ihr Rand den Gewichten des Arms und war zackig. Unter einem Umhang liegt die untere Hand darunter und die obere darauf. Bilder nur vom Streichen: `Y` im Skript von `figure_pictures`, nur vom Finger: `z`.
- **Aufheben und Tragen** (2026-12-26, Simulation und Bild): Nach E geht die Figur bis an das Ding heran, bückt sich, fasst zu und hebt es (`play/carry.rs`). Stangen nimmt sie von oben mit beiden Händen und trägt sie quer, Kleines mit einer Hand, Bälle mit ganzen Händen seitlich und von unten. Das Ding dreht sich mit ihr, erst oberhalb des Bodens, damit lange Enden nicht verkanten. Solange sie es trägt, stößt es nicht an sie selbst (`World::set_filter`). Zu Schweres schleift sie wie bisher. Im Test hebt sie eine 1,9 m lange Stange auf und trägt sie 12 m über Steine und Buckel; die Hände sind höchstens 4 cm neben dem Griff. Alte Aufzeichnungen des Spielplatzes gelten nicht mehr. Offen: sanft ablegen, sich gegen schwere Last zurücklehnen.
- **Kisten heben nach Gewicht** (2026-12-26, Simulation und Bild): Sie geht vor der Kiste in die Hocke, fasst die unteren Kanten und trägt sie an der Brust. Je schwerer, desto länger dauert es (10 kg: 1 s, 30 kg: 1,8 s ab dem Zufassen). Schweres kommt erst auf Höhe der Oberschenkel, die Knie geben kurz nach, dann drückt sie es hoch. Beim Tragen lehnt sie sich so weit zurück, dass Last mal Abstand ausgeglichen ist (`steer::leans`), höchstens 17°; die Kiste liegt ebenso schräg an ihr. Im Test sind das bei 30 kg 13°, bei 10 kg steht sie gerade. Beladen geht sie langsamer (`Held::slows`). Ab 53 kg zieht sie eine Sekunde vergeblich, steht auf, legt die Hände auf die Kante und schleift. Zum Ausprobieren steht eine 30-kg-Kiste neben der Holzkiste. Der Schwerpunkt ist immer die Mitte der Kiste, einseitig beladene Kisten gibt es nicht. Alte Aufzeichnungen des Spielplatzes gelten nicht mehr (Snapshot-Version 9).
- **Aufstehen aus der echten Lage** (2026-12-26, nur Bild): `Tumble::stance` liest aus dem liegenden Körper eine Haltung ab, und das Aufstehen beginnt mit ihr statt mit einer festen Liegepose. Körpermaße im Sturz kommen jetzt aus dem Skelett statt aus der gezeigten Haltung; vorher änderten sie sich beim Wechsel der Haltung, und ein Arm sprang um. Gemessen über acht Stürze, vom Sammeln bis zur ersten Stütze: Weg von Hüfte, Kopf, Händen und Füßen 40,6 → 23,6 m, schnellster Ruck 16,8 → 3,6 m/s. Auf der Seite Liegende rollen weiterhin zuerst auf Rücken oder Bauch.
- **Yoga und aufliegende Körperteile** (2026-12-26, nur Bild): `moves::yoga` nennt 24 Haltungen, jede nur durch Hüfte, Neigung des Rumpfs, Hände und Füße. In `stroll` schaltet die Taste 0 (über den Buchstaben) weiter, in `figure_pictures` der Buchstabe `i`. Für jede `Stance` gilt jetzt: Brustkorb, Brüste und Kopf liegen auf den Beinen auf, Rumpf, Kopf, Knie, Ellbogen, Finger und Zehen bleiben über dem Boden (`Tumble::rests`). Dafür öffnet sich die Hüfte, der Rücken bleibt rund. Neu ist auch `Stance::twist`, die Drehung der Hüfte gegen den Brustkorb. Arme gehen nicht durch Rumpf, Kopf und Beine, Beine nicht durcheinander. Eine Hand nah am Schienbein fasst es unten und schließt die Finger, `Stance::fists` ballt Fäuste, `Stance::side` neigt den Rumpf zur Seite (hoher Seittritt), `Stance::points` streckt den Fuß, und der Blick geht zu Händen, Füßen oder voraus (`Poser::focus`). Tests: `nothing_is_in_the_floor_or_in_the_legs_in_yoga`, `the_weight_is_over_what_carries_it_in_yoga` (Schwerpunkt über Händen, Füßen oder Hüfte). Bei weit gespreizten Beinen zeigt die Kniescheibe zum Kopf (`thigh_front`), und die Haut der Hüfte verformt sich wie weiches Gewebe (`hips.rs`, 2026-12-27): `tools/hips.py` füllt eine enge Hose mit einem Gitter, hält Becken- und Schenkelknochen fest, lässt alles dazwischen so starr wie möglich bleiben, ohne dass es sich durchdringt, und rechnet das für 144 Stellungen des linken Schenkels (Beugung −60° bis 170°, Spreizung −20° bis 65°, Drehung um sich selbst −60° bis 45°). Für 108 Stellungen rechnet es dazu beide Schenkel zugleich, denn gemeinsam gebeugt nehmen sie sich Platz weg: Aus zwei einzelnen Beinen zusammengesetzt lag die Mitte im Mittel 4 bis 9 mm daneben. Was über die Gelenke hinausgeht, steckt zur Hälfte (`SHARE`) als je 24 Grundbewegungen in `assets/hips.bin`: Ganz angewendet wellt es die Schenkel, ohne reißt in der Leiste eine Lücke auf. Wo die Haut straff gezogen ist, sinkt sie dabei nicht nach innen, sonst wird der Po im Sitzen eckig. Dazu spannen sich Muskeln vom Becken zum Schenkel (`Tissue.spanned`, 2026-12-28), die dem Gitter fehlen: Ohne sie sank die Haut an der Seite tief ein, und die Leiste lief als scharfe Kerbe bis zum Sitz weiter. Was tiefer liegt als die Mitte zwischen Punkten 8 bis 16 cm darüber und darunter, wird dorthin gehoben (bis 7 cm), an der Seite ganz, vorn zu 70 %. Dadurch stecken auch Bauch und Schenkel in der Leiste nicht mehr ineinander. Im Spiel mischt `Hips::folds` sie nach der Stellung jedes Beins, rechts gespiegelt, und `Fold::bend` verschiebt damit Haut und enge Kleidung vor dem Beugen. Jeder Punkt richtet sich nach dem nächsten Stück des Gewebes, das in dieselbe Richtung zeigt; so passt es auf jede Figur und jede Lage, und Säume gehen von allein mit. Aus derselben Rechnung kommen die Gelenkgewichte an der Hüfte. Enger Stoff, der zwischen den Beinen durchgeht (Hosen, Badeanzüge), legt sich in Falten, wo die Hüfte ihn staucht (`Crease`): Jeder Punkt misst, wie weit zwei Punkte 7 cm über und unter ihm zusammenrücken. Die wievielte Falte dort liegt und wie tief sie ist, reist in der Länge der Normale zur Grafikkarte (`scene3d_strand.hlsli`), und der Shader zeichnet die Täler je Bildpunkt; das Netz ist mit 7 mm dafür zu grob. Es ist nur Schattierung, der Umriss bleibt glatt. Vorn in der Mitte und am Bund gibt es keine Falten, im Stehen gar keine. Wer mit erhobenen Beinen sitzt, bleibt sitzen: Zu weit entfernte Füße ziehen das Becken dann nicht mehr hoch, die Beine strecken sich nur. Die Tabelle ersetzt Hilfsgelenke, Mitrollen des Beckens und Glätten in jedem Bild; für extreme Haltungen kippt das Becken im Skelett (`Stance::lean`). Tests: `the_tissue_moves_alike_on_both_sides_and_without_jumps`, `hanging_thighs_leave_the_skin_to_the_joints`, `a_thigh_is_as_far_up_and_out_and_about_itself_as_it_was_turned`, `trousers_fold_before_a_raised_thigh_and_a_shirt_does_not`. Kosten: im V-Sitz 2,3–3,9 ms je Tick für die ganze Figur, mit dem alten Glätten 2,2–3,6 ms, also kein messbarer Unterschied (`figure_pictures`, i7-12700F, 2026-12-27, stark schwankend). Das läuft nur bei Beinen, die mehr als 14° gegen das Becken gedreht sind, und ruht bei weit entfernten und bei nassen Figuren: Wie nasser Stoff anliegt, zeigt nur die Grafikkarte. Verworfen: in der fertigen Pose glätten und auf eine runde Form schieben (bis 2026-12-27 so; Falten wanderten nur, jede Haltung brauchte eigene Werte). Mit zwei Fäusten geht der Blick zum tretenden Fuß, weit auseinanderliegende Hände schaut die Figur nicht mehr an (`Poser::focus`). Test: `feet_go_on_from_their_shins_and_hands_hold_them_in_yoga`. Grenzen: Der Boden gilt als eben, das Freihalten gilt nur für `Stance`, nicht für laufende Aufnahmen.
- **Fuß und Sprunggelenk** (2026-12-27, nur Bild): In einer `Stance` bleibt der Fuß in den Grenzen des Sprunggelenks (angezogen bis gestreckt, seitlich kaum). Die Sohle kippt zur Seite, bis sie flach steht, nach innen bis 34°, nach außen bis 17°, auch beim Fallen (`TIPS`). Zehen knicken an Boden und Kisten ab, nach oben bis 69°, nach unten bis 34°, in jeder Bewegung (`give_toes`), und krümmen sich am gestreckten Fuß. Test: `soles_lie_flat_with_the_legs_apart_and_toes_bend_on_the_floor`. Grenzen: Winkel gerundet nach üblichen Bewegungsumfängen, alle Zehen sind ein Gelenk, das Fußgewölbe ist starr, Steine und Schrägen ohne `Block` knicken die Zehen nicht.
- **Weiches gibt nach** (2026-12-27, nur Bild): Brust, Bauch, Po und Oberschenkel werden flach, wo Boden, Kisten, Wände oder Bälle drücken, und weichen daneben aus (`Press`, gerechnet in `scene3d_skin.comp`). Eigene Beine und Unterarme drücken nur Brust und Bauch. Die Brust wird außerdem beiseitegeschoben und federt zurück, ein BH hält dagegen (`Wobble::step`, `pushes`). Tests: `soft_skin_lies_flat_on_what_presses_and_hard_skin_does_not`, `a_push_shoves_it_aside_and_a_bra_holds_it`. Grenzen: höchstens 8 Dinge zugleich, runde Säulen drücken nur Brust und Bauch, Oberschenkel auf Wade gibt nicht nach. Lose Kleidung liegt auf der gedrückten Form (`Press::moved`, `Cloth::give`; Test `a_cloth_follows_what_gives_way_below_it`). Eine Shaderänderung wirkt erst nach `cargo xtask shaders --compile crates/knorke-render3d/shaders` und danach `cargo xtask shaders`.
- **Hindernisse, Rutschiges, Rempler** (2026-12-26): Ist auf Kopfhöhe etwas im Weg und darunter Platz, duckt sich die Figur von selbst und richtet sich dahinter wieder auf (Simulation, `Among::low`). Geht sie gegen eine Wand oder etwas Schweres, legt sie die Hände daran (`Play::grips`). Auf Eis und Schleim, auf einem schmalen Balken und nach einem leichten Rempler gegen Beine oder Hüfte breitet sie die Arme aus und schwankt leicht (nur Bild, `Steer::steady`). Gemessen: Hände beim Gehen 0,66 m auseinander, auf dem Balken 1,02 m, auf Eis 1,09 m; das Handgelenk liegt beim Schieben 10 cm vor der Fläche. Der Steinpfad hat dafür einen Schwebebalken bekommen. Alte Aufzeichnungen des Spielplatzes gelten nicht mehr. Offen: kürzere, vorsichtige Schritte auf Eis, bergauf langsamer gehen, sich im Vorbeigehen seitlich abstützen.
- **Bild und Simulation:** `Flinch` (Federn für Rumpf und Kopf) und `Tumble` rechnen nur für das Bild. Zustand, Weg und Stufe liegen in der Simulation und im Snapshot (Version 5). Ältere Aufnahmen passen nicht mehr.
- **Zum Ausprobieren** in `stroll`: 1 Faust, 2 Medizinball (8 kg), 3 Auto. Alles kommt von der Kamera her. In `figure_pictures` die Buchstaben `f`, `o`, `c`, mit `u` geht die Kamera herum.
- **Behobene Fehler im Sturz:** Die Figur stand auf den Fingerspitzen wie auf Stelzen, weil nur die Handfläche als Stütze zählte. Nach einem seitlichen Sturz drehte sie sich beim Aufstehen auf der Stelle.
- **Nachweis:** `blows_do_what_their_force_and_place_do`, `blow_after_blow_brings_it_down`, `who_loses_the_feet_falls_the_other_way`, `thrown_fast_it_covers_its_head`, `a_blow_bends_it_and_it_swings_back`. Die Gelenkgrenzen gelten auch bei weggezogenen Beinen und beim Auto (`no_joint_bends_too_far_and_nothing_goes_through_an_obstacle`), `a_recorded_round_replays` spielt alle drei Treffer ab.
- **Annahmen:** Die Schwellen sind gewählt, nicht gemessen. Die Überlegung dahinter ist das umgekehrte Pendel: Ein Stoß `v` trägt den Schwerpunkt um etwa 0,32 s · `v` weiter (Hof 2005, aus dem Gedächtnis, nicht nachgelesen). Vom Verlust des Gleichgewichts bis zum Aufprall vergehen etwa 0,7 s (Hsiao und Robinovitch 1998, nur Sekundärquelle: [PMC7054927](https://pmc.ncbi.nlm.nih.gov/articles/PMC7054927)). Versuche mit Zug an der Hüfte ([PMC6501204](https://pmc.ncbi.nlm.nih.gov/articles/PMC6501204)) nennen keine einzelne Schwelle.
- **Grenzen:** Keine Verletzungen und kein Schaden. Das Auto ist langsam (7 m/s) und hebt niemanden auf die Haube. Wer fällt oder liegt, spürt neue Stöße nicht.

### Gruselstimmung (2026-12-24)

- **Ein Regler:** `View::dread` von 0 bis 1. Ein Spiel dreht ihn für eine Passage in ein paar Sekunden auf und danach zurück. Geht am Tag und in der Nacht, bei 0 ist das Bild wie vorher.
- **Was er tut** (`view/dread.rs`): Sonne und Himmel gehen fast aus. Der Nebel wird dicht und niedrig und zieht in Schwaden. Die Farben werden blass und grünlich, die Bildränder dunkel, dazu Filmkorn. Fünf Lampen an den Säulen gehen an: drei mit Wackelkontakt, zwei rote, die langsam an- und abschwellen. Die Taschenlampe wird heller und setzt manchmal aus. Figuren sehen ängstlich aus.
- **Blitze:** Eine Lampe mit Wackelkontakt geht höchstens dreimal in der Sekunde an, weil schnellere Blitze bei Epilepsie gefährlich sein können (Grenze wie in WCAG 2.3.1, aus dem Gedächtnis). Der Test prüft jede Lampe einzeln, nicht alle zusammen.
- **Zonen** (`view::Haunts`): eine Liste von Rechtecken im Hof, jedes mit seiner Stärke. Je Bild einmal `follow(Ort der Figur, Sekunden)` aufrufen und das Ergebnis in `View::dread` legen. Der Übergang dauert 4 Sekunden, wo sich Zonen überlappen, gilt die stärkste. In `stroll` liegt eine Zone im Süden, zwischen Säulen und Mauer (`play::HAUNTED`, Schild „Gruselecke“). Test: `a_haunted_place_frightens_slowly_and_lets_go`. Grenze: nur Rechtecke ohne Höhe, und es wird der ganze Hof dunkel, nicht nur die Zone.
- **Zum Ausprobieren** in `stroll`: in die Gruselecke gehen oder J für den ganzen Hof (4 Sekunden Übergang), dazu O für die Taschenlampe. In `figure_pictures` die Wörter `dread`, `uneasy` (halb) und `haunted` (nur die Gruselecke).
- **Kosten** (RX 6700 XT, i7-12700F, 2026-12-24, Release, ein Lauf, 1920×1080 innen doppelt so groß, je 16 Bilder am Stück, Median aus 50 Runden, abwechselnd, CPU und GPU zusammen): Nacht mit Taschenlampe 10,5 → 14,4 ms (Vulkan) und 11,3 → 14,6 ms (D3D12). Das meiste davon sind die fünf Lampen.
- **Nachweis:** `dread_darkens_the_yard_and_goes_again`, `a_loose_contact_never_flashes_fast`.
- **Geräusche** (Feature `sound`, `view/sound.rs`): Wind, das Brummen jeder Lampe, ein Knistern beim Wiederangehen und ein Herzschlag (60 bis 110 Schläge je Minute, je nach Regler). Das Brummen hängt an der Helligkeit der Lampe und kommt aus ihrer Richtung. Alle Klänge werden beim Start berechnet, es gibt keine Dateien. Bei `dread` = 0 läuft keine Stimme. Das Modul liefert nur Befehle für `knorke-audio`; das Gerät öffnet `stroll`, ohne Lautsprecher läuft es stumm weiter.
- **Nachweis Ton:** vier Tests in `view/sound.rs` (still ohne Grusel, Richtung, Puls, keine Naht in den Schleifen).
- **Grenzen:** Säulen und Wände dämpfen den Ton nicht. Lautstärken nach Messwerten, nicht nach Gehör. Die Lampen haben kein Gehäuse, nur eine wirft Schatten. Alle Stärken nach Augenmaß.

### Badestrand (2026-12-24)

- **Was es ist:** ein sonniger Sandstrand mit Meer bis zum Horizont, Dünen, Palmen, Sonnenschirmen und Wasserball. Die Figur geht, rennt, springt und duckt sich dort watet ins Wasser und schwimmt, wo es tief ist.
- **Start:** `cargo run --release -p knorke-range --features window,sdl-build-static --example beach`, Tasten wie in `stroll` (WASD, Maus, Umschalt, Strg, Leertaste, G, K, R, Esc).
- **Aufbau:** `knorke_range::beach` (Boden, Grenzen, Stämme; Simulation), `view/beach.rs` (Sand, Palmen, Licht), `View::set_beach` stellt den Strand an die Stelle des Hofs. Das Wasser ist [3D-3 C23](3d-3-gpu-licht.md#c23-meer-und-himmel).
- **Geräusch:** Brandung, beim Start berechnet, leiser mit dem Abstand zum Wasser (`sound::surf`). Sie läuft nicht im Takt der sichtbaren Wellen.
- **Bilder:** `figure_pictures … strand <Bilder> <jedes n-te> <x> <z> <Drehung> <Neigung> <Tasten>`.
- **Nachweis:** Tests in `beach.rs`, `view/beach.rs` und `view/sound.rs`, `the_beach_shows_sea_and_sand` (Vulkan und D3D12).
- **Kosten** (RX 6700 XT, i7-12700F, 2026-12-24, Vulkan, Release, 1920×1080 innen doppelt so groß, CPU und GPU zusammen, drei Läufe, Median je Lauf aus 60 Bildern, Bild für Bild abgewartet): 15,0 bis 15,1 ms für das ganze Bild am Wasser. Der Anteil des Meers und D3D12 sind nicht einzeln gemessen.
- **Grenzen:** Nach 70 m im Wasser ist Schluss. Umziehen hält das Bild kurz an. Treffer, Stürze und das Spielzeug aus dem Hof fehlen, weil sie einen ebenen Boden voraussetzen. Lautstärke und Farben nach Augenmaß.
- **Spuren** (`knorke_figure::trace::Traces`, für jede Figur nutzbar): Der Host sagt je Ort, wie hoch Boden und Wasser stehen und ob der Boden weich ist. Heraus kommen Fußabdrücke (höchstens 160), Spritzer an den Füßen und wie nass die Figur ist. Wasser spült Abdrücke weg. Durchnässte Kleidung trocknet in 75 Sekunden. Tests in `trace.rs`. Grenze: Schuhe machen alle denselben Abdruck.
- **Schwimmen** (`knorke_figure::stroll`, für jede Figur nutzbar, 2026-12-24): Der Host nennt über `Ground::water` je Ort Höhe und Strömung des Wassers. Ab 1,4 m Tiefe schwimmt die Figur (`Act::Swim`), unter 1,2 m steht sie wieder. Dazwischen bleibt es, wie es war, sonst wechselte es mit jeder Welle. Waten bremst bis auf 40 %. Die Strömung nimmt sie mit, schwimmend ganz, stehend bis zu 35 %. Bewegungen: `swim-idle` und `swim-fwd` aus der CC0-Sammlung.
- **Wellen in der Simulation:** `beach.rs` rechnet je Tick einen `Moment` des Meers. Er folgt allein aus der Tick-Zahl und steht nicht im Snapshot. Bild und Simulation benutzen dieselbe Zeit.
- **Nachweis Schwimmen:** `where_it_gets_deep_it_swims_and_the_water_carries_it`, `one_swims_out_with_the_waves_and_comes_back_to_the_dunes`, `who_does_nothing_is_carried_by_the_waves`, `a_walk_repeats_from_a_snapshot` (im tiefen Wasser).
- **Tauchen:** Ducken lässt die schwimmende Figur sinken, bis kurz über den Grund. Losgelassen kommt sie von allein hoch, mit Springen schneller. Die Kamera gleitet mit (`Steer::dip`, 0,7 s); dazwischen ist das Bild geteilt.
- **Luft** (`Stroller::spent`): reicht 57 s in Ruhe und 46 s in Bewegung, Mittel von 50 Ungeübten (Sadler u. a. 2020, [PMC8026224](https://pmc.ncbi.nlm.nih.gov/articles/PMC8026224), belegt; auf dem Rad gemessen, nicht beim Tauchen). Ist sie alle, taucht die Figur von allein auf und holt erst neun Sekunden Luft. Ganz voll ist sie nach 60 s (gewählt). Zehn Blasen unten im Bild zeigen den Rest. Schaden gibt es keinen.
- **Luftblasen** (`Traces::breathe`, `knorke_scene3d::Bubbles`): beim Eintauchen und alle paar Sekunden aus dem Mund. Sie steigen mit rund 0,3 m/s.
- **Kraft des Wassers:** Es drückt auf die stehende Figur mit gemessenem Widerstand (cw 1,1). Sie hält mit dem Gewicht, das der Auftrieb übrig lässt. Was die Füße nicht halten, macht sie schneller, bis sie taumelt, kniet oder fällt. Quellen, beide gelesen: Endoh und Takahashi, [Personnel Danger due to Overtopping Waves](https://icce-ojs-tamu.tdl.org/icce/index.php/icce/article/download/5014/4694) (1994); Arrighi u. a., [Pedestrians' instability in floodwaters](https://hess.copernicus.org/articles/21/515/2017/hess-21-515-2017.pdf) (2017), Tabelle 2.
- **Vergleich mit Menschen** (`it_loses_its_hold_in_as_much_water_as_real_people`): sechs Messpunkte von Personen mit 57 bis 68 kg, 0,26 bis 1,0 m tief. Die Figur verliert den Halt bei 90 bis 111 % der gemessenen Geschwindigkeit. Der Abstand zur Kippkante (9 cm) ist daran angepasst.
- **Brecher:** Unter dem Kamm fließt so viel Wasser mit, wie der Kamm höher ist als das Mittel. Im Schaum ist oben alles so schnell wie die Welle (`Spot::rolls`) und trifft härter. Knietief passiert nichts. 11 m vor dem Ufer wirft in zwei Minuten etwa jede dritte Welle die Figur um. Wer sich duckt, bleibt stehen (`the_surf_knocks_over_who_stands_in_it`).
- **Strömung:** Schiebt das Wasser die stehende Figur, macht sie Schritte in diese Richtung (`Stroller::shoved`).
- **Haare, Stoff, fallender Körper** (`knorke_animation::Flood` in `Around::water`): Unter Wasser wiegen sie fast nichts und gehen mit der Strömung. Tests in `swing.rs`, `cloth.rs` und `tumble.rs`. Dazu kennt `body::Moment` jetzt die Höhe des Bodens (`floor`), vorher lag er für Haare und Stoff immer bei 0.
- **Grenzen Schwimmen:** nur Brustschwimmen. Die Messungen stammen aus gleichmäßiger Strömung, nicht aus Brechern; der Stoß der Wellenfront selbst fehlt. Halt auf nassem Sand ist wie Schuh auf Boden angenommen (0,37). Schwimmgeschwindigkeiten (0,8 und 1,3 m/s) und der Anteil für Geduckte sind gewählt. Der Snapshot der Figur hat Version 8.

### Wasserstrahlen (2026-12-25)

- **Was es ist** (`knorke_physics::jet`, für jedes Spiel nutzbar): ein Modell für fünf Stärken, vom Spielzeug bis zum Wasserwerfer. Ein Strahl ist eine Reihe von Wasserstücken, je Tick eines. Sie fallen, werden von der Luft gebremst, treffen, schieben und laufen zu Pfützen zusammen.
- **Zum Ausprobieren** in `stroll`: 4 bis 8 gedrückt halten (Spielzeugpistole, Pumpgun, Gartenschlauch, Feuerwehrschlauch, Wasserwerfer). P richtet das Wasser auf die Figur, von der Kamera aus. In `figure_pictures … spiel` die Buchstaben `p q g l n`, groß aus der eigenen Hand.
- **Werte:**

| Strahl | Wasser | Tempo | Reichweite im Test | Herkunft |
|---|---|---|---|---|
| Spielzeugpistole | 6 ml/s | 7 m/s | 3 m | angenommen |
| Pumpgun (CPS 2000) | 0,85 l/s | 15 m/s | 16 m | Wasser und 16 m: Wikipedia; Tempo angepasst |
| Gartenschlauch | 0,3 l/s | 9 m/s | 8 m | [18 l/min, üblich über 15](https://www.easygardenirrigation.co.uk/pages/calculating-garden-hose-flow-rate); Tempo angenommen |
| Feuerwehrschlauch | 700 l/min | 26 m/s | 44 m | Akron Brass; Rückstoß 303 N |
| Wasserwerfer (WaWe 10, ein Rohr) | 1200 l/min | 35 m/s | 65 m | [1200 l/min und 65 m](https://dewiki.de/Lexikon/Wasserwerfer_10000), nur Sekundärquelle; Tempo angepasst |

- **Zerfall:** Ein Strahl hält etwa das 317-Fache seiner Dicke zusammen (Sallam, Dai und Faeth 2002), dann sind es Tropfen. Der Luftwiderstand ist an 16 m und 65 m angepasst.
- **Wucht:** Jedes Stück gibt seinen ganzen Schwung ab. Körper der Physik bekommen ihn direkt. Die Figur bekommt ihn über `Stroller::press`: Was ihre Füße nicht halten, macht sie schneller, bis sie taumelt, kniet oder fällt, wie bei den Wellen. Nur Feuerwehrschlauch und Wasserwerfer werfen sie um.
- **Pfützen** (`Jets::puddles`): 3 mm dick, sie fließen zusammen und trocknen in zweieinhalb Minuten (gewählt, echt dauert es Stunden). `Fluid::viscosity` bremst das Ausbreiten (Huppert 1982). Was über eine Kante ragt, läuft herunter. Zähes steht unter [Schleim](#schleim-2026-12-25).
- **Kosten** (i7-12700F, 2026-12-25, Release, ein Lauf, Median aus 300 Schritten): 0,6 ms je Schritt mit dem Wasserwerfer in voller Weite (213 Stücke in der Luft) und 200 Kisten.
- **Nachweis:** `tests/jet.rs` in `knorke-physics` (Reichweiten, Schub, Rückstoß, Pfützen, Replay), `only_strong_water_knocks_it_over_and_all_of_it_leaves_puddles`, `it_sprays_what_it_aims_at`.
- **Grenzen:** Der Rückstoß wirkt nicht auf die Figur, die den Schlauch hält. Ein Strahl füllt das Wasserbecken nicht. Pfützen auf flachen Schrägen fließen nicht bergab. Wer schon liegt, wird nicht weitergeschoben.

### Schleim (2026-12-25)

- **Was es ist:** dieselben Strahlen wie beim Wasser, nur zäh (`Fluid::SLIME`). Der Strahl bleibt am Stück, klebt an Wänden, kriecht herunter und liegt als dicke, rutschige Pfütze am Boden.
- **Zum Ausprobieren** in `stroll`: 9 schaltet zwischen Wasser und Schleim um, dann 4 bis 8 halten. P richtet ihn auf die Figur. In `figure_pictures` das Wort `slime`, mit und ohne `spiel`.
- **Fliegen:** Ob ein Strahl zerfällt, entscheidet die Reynolds-Zahl (Schwung gegen Zähigkeit): über 2300 wie Wasser, darunter erst nach Weber (1931), bei Schleim also praktisch nie.
- **Kriechen:** Eine Schicht läuft mit g·h²/(3ν) die Wand hinunter: dicke schnell, dünne fast nicht mehr. Sie hinterlässt eine Spur. Was unten ankommt oder über eine Kante läuft, fällt auf den Boden darunter.
- **Rutschen:** `Fluid::grips` sagt, wie viel Reibung in einer Pfütze bleibt (Schleim 0,1, Wasser 0,65). `World::step_with_puddles` gibt das an alle Körper weiter, `Jets::grip` an die Figur. Eine Kiste, die nach einem Stoß trocken 0,37 m rutscht, kommt im Test auf Schleim 3,7 m weit.
- **Ausrutschen** (`stroll::SLIPS`): Wer auf so glattem Boden rennt, dem gehen die Beine weg: Er fällt auf den Rücken und rutscht weiter. Wer geht oder die Taste loslässt, bleibt auf den Füßen und gleitet. Das gilt auch für Eis.
- **Auf der Figur:** Schleim liegt auf der Kleidung, deckt sie ganz zu und kriecht langsam nach unten. Er legt den Stoff nicht an und lässt nichts durchscheinen. In den Haaren bleibt er auch hängen, das Gesicht bleibt frei. Farbe: `Actor::slime`, je Stelle `Soak::slime`, gezeichnet in `scene3d_surface.frag`.
- **Abwaschen:** Wasser nimmt ihn mit, vom Boden (`Jets::wash`) und von der Figur.
- **Werte:** Zähigkeit 2 Pa s (etwa Sirup), 8 mm Dicke, Reibung, zehn Minuten bis er am Boden trocken ist: gewählt, nicht gemessen.
- **Nachweis:** `slime_flies_in_one_piece_and_creeps_down_a_wall_to_the_ground`, `a_crate_slides_far_on_slime_and_water_washes_it_away`, `a_puddle_runs_over_the_edge_of_what_it_lies_on`, `who_runs_on_slime_slips_and_who_walks_slides`, `slime_hits_as_water_does_and_water_washes_the_ground`, `slime_creeps_stays_and_water_washes_it_off`, dazu das Bild in `soaked_cloth_clings…` (Vulkan und D3D12).
- **Grenzen:** Eine Pfütze ist rund und flach; an gewellten Säulen steht der Schleim etwas ab, weil sie in der Physik glatte Kästen sind. Auf beweglichen Kisten klebt er nicht, er fällt gleich zu Boden. Er bremst Körper nicht zäh ab und zieht beim Gehen keine Fäden. Schuhe tragen ihn nicht weiter. Er ist undurchsichtig, ohne Licht im Inneren. Kein eigenes Geräusch.

### Schleimwand und Schleimbecken (2026-12-25)

- **Wo:** im Spielplatz neben den drei Rutschen (`level::SLIME_AT`). Oben vom Rutschenturm oder über die Treppe dahinter, dann eine Schräge von 45° hinunter ins Becken (4,8 m × 7 m, 0,44 m tief). Gegenüber läuft Schleim eine Wand von 60° herunter. Stufen führen an der Seite hinaus.
- **Fließen:** ein `LiquidHeightfield` mit `with_creeping_flow`: Eine Schicht läuft mit g·h³/(3ν) je Meter Breite bergab (Nusselt). Der Test trifft die Dicke aus der Formel auf unter 2 %. `level::pump` holt Schleim aus dem Becken und gibt ihn oben wieder auf, hier mehr und dort weniger, daher die Wellen.
- **Einsinken:** Körper bremst er nach Stokes (Kugel, so breit wie der Körper im Mittel). Holz und Ball schwimmen, die Eisenkugel sinkt langsam.
- **Figur:** Auf der Schräge hat sie keinen Halt und rutscht mit gut 4 m/s hinunter. Im Becken watet sie mit einem halben Meter je Sekunde und kann nicht rennen. Der Schleim spritzt höher, je schneller sie ist, und bleibt an ihr hängen (`Play::slime_works`).
- **Werte:** Zähigkeit 40 Pa s, Reibung 0,12, Tempo im Becken: gewählt, nicht gemessen.
- **Nachweis:** `a_thick_layer_creeps_down_as_nusselt_says_and_holds_what_sinks`, `it_slides_down_the_slime_wades_through_the_pool_and_gets_out`, `slime_covers_both_slopes_and_things_float_or_sink_in_it`, Bilder mit `spiel`.
- **Grenzen:** Körper drücken keine Mulde hinein. Wasser wäscht das Becken nicht aus, und ein Schleimstrahl füllt es nicht.

### Lochwand und Gummilanzen (2026-12-25)

- **Aufgabe:** Eine Gummilanze durch ein Loch mit Gummiring schieben (`level::HOLED`). E nimmt die Lanze und legt sie weg, die Maus zielt, Gehen schiebt. Wer spritzt, legt sie dabei ab. Steckt sie im Loch, bleiben die Hände darauf gerichtet. War sie ganz durch, leuchtet über dem Loch eine Lampe.
- **Zwei Lanzen, vier Löcher:** Zur dünnen Lanze (44 mm) gehören Löcher von 30, 36 und 42,4 mm, zur doppelt so dicken (88 mm) eines von 60 mm. E nimmt die nächste. Die dicke ist so viel steifer, wie ihr Loch sie fester hält, und verhält sich deshalb wie die dünne im engsten. In ein Loch, das weniger als halb so weit ist wie sie, kommt eine Lanze nicht. Trocken geht die dünne nur durch das weiteste der drei. Im engsten knickt die Lanze nach etwa 10 cm zur Seite weg. Mit Schleim (9, dann 4 bis 8) gleitet sie hindurch, rund 1 m tief (Test verlangt 50 cm).
- **Stab** (`knorke_physics::rod::Rod`): Punkte mit Zug- und Biegefeder (XPBD, 16 kleine Schritte je Tick). Er hängt durch wie ein Balken (Test: höchstens 15 % neben w·l⁴/(8EI)), wird unter Druck kürzer und dicker und knickt über Eulers Knicklast.
- **Loch** (`rod::Hole::fit`): Presssitz nach Lamé. Der Ring wird weiter, die Lanze dünner, beide treffen sich dazwischen (30-mm-Loch und 44-mm-Lanze bei 40,9 mm, Druck 24 kPa). Aus dem Druck folgt die Reibung; dazu kommt die Arbeit, den Ring zu dehnen, auch mit Schleim. Die Wand bleibt für alle anderen Körper massiv.
- **Schleim auf Lanze und Ring** (`Rod::smear`): Jeder Punkt der Lanze und jedes Loch trägt einen Film, höchstens 2 mm. Er kommt aus Pfützen, die sie berühren. Beim Gleiten gleichen sich beide Filme an, die Lippe streift ab, was zu viel ist, und das wird wieder eine Pfütze. So wandert Schleim auf die andere Seite der Wand und in andere Löcher. Die Menge bleibt erhalten (Test). Die Reibung im Loch folgt aus beiden Filmen.
- **Gewählt, nicht gemessen:** Biegesteifigkeit 6 und 13,5 N m² (wie mit festem Kern, damit man zielen kann), Gummi 0,175 MPa, Reibung 0,9, Filmdicken.
- **Nachweis:** `crates/knorke-physics/tests/rod.rs`, `the_lance_goes_through_a_tight_hole_only_with_slime`, Bilder mit `spiel`.
- **Grenzen:** Zwei Lanzen im selben Loch spüren einander nicht. Der Stab schiebt keine Körper weg und drückt nicht auf die Figur zurück. Schleimtropfen im Flug treffen die Lanze nicht, erst die Pfütze. Der Film läuft auf der Lanze nicht nach unten und trocknet dort nicht. Im Bild ist er doppelt so dick. Das Schleimbecken benetzt die Lanze nicht.

### Nasse Kleidung (2026-12-25)

- **Was es ist:** Wo ein Wasserstrahl die Figur trifft, wird die Kleidung nass. Nasser Stoff ist dunkler, glänzt und legt sich an den Körper. Helle, dünne Oberteile lassen dort etwas Haut durchscheinen. Das Wasser läuft nach unten, nach 75 s ist alles trocken. Trifft es den Kopf, werden die Haare nass.
- **Durchscheinen und Anliegen:** Helle, dünne Oberteile lassen die Haut überall dort durchscheinen, wo kein anderes Kleidungsstück (etwa ein echter BH oder eine Hose) darunter liegt (`cling::clung`). Nasse und enge Kleidung folgt dem Körpernetz direkt ohne Glättung. Ein nasser BH selbst bleibt blickdicht (`sheer = 0`), und ein Oberteil über einem echten BH bleibt an diesen Stellen ebenfalls blickdicht. Der Stoff klebt fleckig, dazwischen stehen kleine Falten ab und bleiben heller (gerechnetes Muster in `scene3d_surface.frag`).
- **Röcke und Umhänge** (`Cloth::soak`): Nasser loser Stoff trägt bis zum Doppelten seines Gewichts an Wasser. Der Wind bewegt ihn weniger, er fällt weicher und haftet an dem, was darunter liegt. Die Haftung ist schwächer als sein Gewicht, sonst knüllt er sich hoch.
- **Haare** (`Swing::soak`): Nasse Haare hängen schwerer, Locken ziehen sich aus, und die Frisur liegt enger am Kopf (`cling::flat`).
- **Wie:** `Figure::struck` sucht die Trefferstelle an den Knochen und rechnet sie in die Ruhehaltung zurück. `soak::Soaked` hält dort bis zu 16 nasse Stellen, sie wandern also mit dem Körper mit. Beim Anziehen rechnet `cling::clung` für jeden Punkt aus, wo er nass liegt; ein Oberteil legt sich dabei auf die Hose, nicht hinein. Die Grafikkarte mischt beides beim Beugen der Haut (`Mesh::with_clung`, `Mesh::set_soaks`, `Wet::under`). Beides steht jedem Spiel offen.
- **Werte:** 0,4 l Wasser je m² Stoff, 75 s, das doppelte Gewicht und die Haftung sind gewählt, nicht gemessen.
- **Kosten** (i7-12700F, RX 6700 XT, 2026-12-25): je Kleidungsstück etwa 80 ms einmal beim Anziehen (ein Lauf). Je Bild war kein Unterschied zu messen, der größer ist als die Schwankung zwischen den Läufen (je drei Läufe trocken und nass). Seit Röcke, Umhänge und Haare schwerer hängen: Prozessorzeit je Bild trocken → nass 16,5 → 18,1 ms (Rock und Umhang) und 8,3 → 9,4 ms (lange Haare, Pullover), je ein Lauf; das kann zum Teil Schwankung sein.
- **Nachweis:** `soaked_cloth_clings_and_shows_what_is_below_unless_it_is_covered` (Vulkan und D3D12), `wet_cloth_comes_to_the_body_but_not_into_it`, `more_water_soaks_more_runs_down_and_dries`, `soaked_cloth_flutters_less_sticks_to_what_is_below_and_dries`, `wet_hair_hangs_lower_and_the_wind_moves_it_less`. Ansehen: `figure_pictures … teile2 idle_front wet`.
- **Grenzen:** Lose Röcke und Umhänge scheinen nicht durch. Wer durch tiefes Wasser watet, bekommt dunkle, aber keine schweren Röcke; schwer werden sie nur vom Strahl. Leggings und Badeanzug liegen schon an, sie werden nur dunkler. Die Nässe gehört zum Bild, nicht zum Spielstand: Nach dem Laden ist alles trocken. Der CPU-Renderer zeigt sie nicht.

### Hub-Bereich mit Portalen (2026-12-25)

- **Was es ist:** Das Beispiel `hub` (`crates/knorke-range/examples/hub.rs`, Modul `knorke_range::hub`) verbindet alle drei 3D-Testwelten — Physik-Spielplatz (`play`), Badestrand (`beach`) und Schießstand (`Sim`) — über begehbare, leuchtende Portale mit Schildern.
- **Nahtloser Übergang:** Läuft die Figur durch ein Portal, wechselt `View` direkt in den Zielbereich (`set_hub`, `set_play`, `set_beach`, `set_range`, `set_portals`). Figur und Outfit aus dem Kleiderschrank (`K`) bleiben dabei ohne Neuladen erhalten. In jedem Bereich steht hinter dem Startpunkt ein goldenes Rückportal (`Zum Hub`), alternativ springt `Tab` jederzeit zurück.
- **Nachweis:** `hub_portals_lead_to_every_world_and_back`, `gate_respects_arrival_cooldown_and_switches_zone`. Start: `cargo run --release -p knorke-range --features window,sdl-build-static --example hub`.
