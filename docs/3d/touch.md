# Berührungen an 3D-Modellen

Das optionale Feature `touch` von `knorke-integration` verbindet `knorke-scene3d`, `knorke-animation`, `knorke-physics` und `knorke-touch`. Pro Modellinstanz bleiben ein `Contacts` und ein `Feeling` mit eigenem `Person`-Profil und Seed beim Spiel. Die Netze können mehrere Instanzen gemeinsam nutzen.

## Ein Tick

1. Nach dem Physikschritt mit `Contacts::physics` die belasteten Kontaktpunkte eines Körpers übernehmen. Der Rückruf kann andere Körper ausfiltern, die Achsen ins Bildsystem drehen und zum Beispiel die Kraft in Newton in `Touch::force` setzen. Eigene Punkte kommen mit `Contacts::add` dazu. Die Reichweite ist der größte erlaubte Abstand vom Netz in Welteinheiten.
2. Je Teil das Ruhemesh mit `Contacts::mesh` abfragen. Für starre Objekte die Platzierung und eine leere Palette übergeben. Bei einer Gelenkpalette in Weltkoordinaten ist die Platzierung `Xform::IDENTITY`. Die Verformung nutzt `knorke_animation::skin`. Ohne Punkte entfällt die Netzberechnung.
3. Der Rückruf ordnet dem Treffer eine Zone zu. Am starren Modell können Dreiecksnummer oder Ruheposition entscheiden. Bei einem Skelett werden die Gelenkgewichte der drei Ecken am Treffer interpoliert. `Zone::humanoid` sucht vom stärksten Gelenk aufwärts nach einem Eintrag der Knorke-Gliederliste und übernimmt die Körperseite. Für andere Skelette definiert das Spiel seine Zuordnung selbst. `None` ignoriert das Dreieck. Pro Punkt gewinnt die nächste zugeordnete Fläche, bei Gleichstand die erste.
4. `Contacts::matches` liefert die Treffer auch für eigene Spielreaktionen. `Contacts::step` leert die Abfragen und liefert die Reaktion. Auch ohne Kontakt einmal pro Tick aufrufen, damit die Reaktion abklingt. Dauer entsteht durch erneute Meldung während des Kontakts.

## Spielplatz und Grenzen

Hub, Stroll und figure_pictures rufen `Nerves::step_play` auf. Die Spielfigur verwendet die letzte dargestellte Pose. Die Zuordnung ist damit für die Darstellung gedacht. Für eine reproduzierbare Simulation muss der Host die Palette aus dem festen Simulationstick liefern. Die Suche prüft bei Kontakt alle Dreiecke der eingereichten Netze. Lose Stoffe und Haare bleiben in Range außen vor. Die starre Gesichtsform dient als Näherung.

Range übernimmt bei einem neuen Schlag die bisherige Stärke und sechs Ticks Dauer. In diesem Tick hat der Schlag Vorrang vor den Kontaktlasten. Bei fehlender Zuordnung bleibt die bisherige Höhen- und Richtungsregel für Schläge erhalten. Für Druck braucht Range eine zuordenbare Fläche. Als Toleranz zwischen Kollisionskörper und Netz verwendet Range 0,20 Einheiten für Druck und 0,35 für Schläge. Das sind Spielparameter.

`World::contact_loads` schätzt die Normalkraft je Punkt aus dem größeren der beiden Impulse (letzter Teilschritt oder Spitzenimpuls) geteilt durch die Dauer des Teilschritts. Schlafende Kontakte behalten den gespeicherten Wert. Sensoren und unbelastete Punkte bleiben aus. Die Werte sind keine kalibrierten Messungen.

## Nachweis

`cargo test -p knorke-integration --no-default-features --features touch --test touch` prüft starre und bewegte Netze, mehrere Punkte, die Körperseite, anhaltenden Druck, Sensoren und Kontaktende. Der Spielcode steht in `crates/knorke-range/src/nerves.rs` und `view.rs`.

## Mimik, Bewegung und Laute

Im Spielplatz von `hub` und in `stroll` lassen sich drei feste Reize über die Funktionstasten ausprobieren. Jede Taste meldet den Kontakt, solange sie gehalten wird. Nach dem Loslassen reagiert die Figur weiter, bis sie sich beruhigt hat.

| Taste | Eingabe in figure_pictures | Probe |
|---|---|---|
| F6 | t | Etwa zwei Sekunden am Bauch kitzeln. Auf das Erschrecken folgen bei der Testfigur Lachen und Zappeln. |
| F7 | r | Kurz drücken. Schmerz, Aufstöhnen, Schutzbewegung und Zittern gehen in eine Erholungsphase über. |
| F8 | y | Den Unterarm mehrere Sekunden sanft streichen. Kribbeln und anschließend ein Lächeln. |

Die Proben geben die Körperregion vor. Die automatische Zuordnung für Physikkontakte läuft parallel. Die Eingaben steuern die Darstellung und ändern weder Kollisionskörper noch Spielstand.

`knorke_integration::performance::Performance` übersetzt die Reaktion einmal pro Simulationstick in eine `knorke_animation::Expression` und bei Bedarf einen neuen Laut. Die aktuelle Expression vor jeder Pose an `Actor::expression` übergeben. Die Figur kombiniert sie mit ihrer bestehenden Bewegung und Mimik. Für das Kauern braucht sie eine Gliederliste, für die Mimik passende Gesichtsformen. Sprechen behält die Kontrolle über den Kiefer. Eine vorhandene Haltung oder greifende Hände haben Vorrang vor der Schutzhaltung. Ohne Gliederliste bleibt bei passendem Gesichtsnetz die Mimik nutzbar.

Die integrierte Puppe zeigt Körperbewegungen. Gesichtswerte können unabhängig vom Netz über `Face::weights` gelesen werden. `knorke_range::view::sound` synthetisiert Lachen, Aufstöhnen, Luftholen und Atemgeräusch mit denselben Zeitkurven wie die Mundöffnung. Die synthetische Stimme benötigt keine externen Aufnahmen. Das Spiel übergibt die Starts an den Audiomixer, die tatsächliche Latenz hängt vom Ausgabegerät ab.

Die Tests laufen mit `cargo test -p knorke-range --features sound,sdl-build-static --test reactions`. Das Beispiel `reaction_probe` schreibt für die stehende Testfigur eine CSV-Datei mit den Gesichtswerten und die Stereoausgabe des Mixers (48 kHz, f32 little endian). Als Argumente erwartet es einen frischen Ausgabeordner und ein Zeichen pro Tick. `figure_pictures` verwendet dieselben Buchstaben, jeweils mit einer Anzahl davor. `1i` stellt die Kamera vor die Figur. `1I` zeigt das Gesicht mit engerem Bildwinkel und folgt dem Kopf. Im Spiel schaltet `G` auf die Kopfkamera um.

## Einzelzyklus

`cargo test -p knorke-integration --no-default-features --features touch --test cycle -- --nocapture` prüft einen isolierten Durchlauf mit 60 Hz. Die Testperson aus `knorke-integration/src/cycle.rs` erhält nach zwei Sekunden Ruhe zehn Sekunden lang ansteigende Eingaben ohne Berührung. Der Aufbauparameter beträgt 120 Sekunden. Beim ersten Ereignis fallen die Eingaben ab dem nächsten Tick weg. Das Modell läuft ohne Reset bis Sekunde 300 weiter. Der Test prüft die Phasenfolge einschließlich Plateau, genau eine Auslösung, die Erholungszeit und die Rückkehr zur Ruhe. Die Gegenprobe hält die Eingaben bei abgeschalteter Auslösung aufrecht.

Die Ausgabe erfasst auch Atemhub, zusätzliche Gesichtssignale und Lautstarts von `Performance`. Das ist ein Test der Steuerwerte ohne Rendering. Die Spielvorgaben bleiben unverändert. Die Zeitwerte gehören zum Testprofil.

## Körperreaktionen im Einzelzyklus

`Performance::step` verwendet dieselben Simulationsticks für die Körperhaltung, die Gesichtsformen und den Start eines Lauts. Die Atemgeräusche folgen dem Luftstrom. Der Brustkorb erreicht seinen höchsten Punkt zwischen Ein- und Ausatmen. Die Animation versetzt Brustgelenk und Schultern am Skelett. Für die Lunge gibt es kein eigenes Organmodell.

Das Profil `performance::Profile` steuert Atemtiefe, Zittern, Entspannung und Lächeln. Range leitet es aus der Person ab. Mit `relief = 0.` bleibt das Lächeln der Erholungsphase aus. Die Darstellung ändert die Touch-Werte nicht. Der Phasenwechsel verstärkt die Spannung in Armen und Händen und das Zittern. In der Erholung lösen sich die Knie, der Blick senkt sich und das Gesicht entspannt sich. Der Gelenklöser übernimmt die Fußziele aus der aktuellen Standpose. Beim Gehen, Greifen und in speziellen Haltungen entfällt diese Gleichgewichtskorrektur.

Der Einzelzyklus ist eine explizite Vorschau ohne Berührung. Normaler Spielstart und die Tasten F6 bis F8 aktivieren ihn nicht. In der Vorschau bleiben die Berührungsproben aus. `G` schaltet die Kopfkamera um, `R` wiederholt ab dem gewählten Einstieg.

| Aufrufargument für `stroll` | Einstieg bei 60 Hz |
|---|---|
| `cycle=0` | Ganzer Durchlauf ab Ruhe |
| `cycle=8952` | Anspannung ab 149,2 s |
| `cycle=10176` | Übergang in die Erholung ab 169,6 s |

Für Standbilder und Film in `figure_pictures` beispielsweise `spiel 135 2 0 0 16 180 cycle=10176:1i` verwenden. `1I` zeigt die Nahaufnahme. Der Vorlauf betrifft das Reaktionsmodell. Kamera, Blick und Stoff beginnen im jeweiligen Ausschnitt neu. Beim späten Einstieg in Stroll ist ein bereits begonnener Laut bis zum nächsten Start stumm. Für eine Aufnahme erzeugt `reaction_probe <neuer_Ordner> cycle=10176:270` die passenden 270 Ticks einschließlich vorlaufendem Mixer. Ein kompletter Testlauf hat 18 000 Ticks.

Die Tests `knorke-animation/tests/tumble.rs`, `knorke-integration/tests/cycle.rs` und `knorke-range/tests/reactions.rs` prüfen Fußpositionen, Übergänge, Profilunterschiede und die Ausgabe des Mixers.

## Details an der Figur

Zu Beginn des Höhepunkts verstärkt `Expression::awe` kurz den Ausdruck um Brauen, Wangen und Unterlippe und neigt den Kopf etwas zurück. Der Kiefer bleibt über die erste Atempause hinweg geöffnet und folgt anschließend wieder dem Luftstrom. Die Stimme beim Sprechen hat Vorrang. Die Bewegung an Handgelenken und Knien ist stärker als die des Brustkorbs, weil dessen Neigung bis zum Kopf weiterwirkt. `Profile::shake` steuert beides. Die Schutzreaktionen bei Stress und Schmerz bleiben davon unabhängig.

Bei schneller Atmung wechseln kurze und längere Atemzüge. Die Nasenflügel folgen dem Luftstrom über die vorhandenen Formen `noseSneerLeft` und `noseSneerRight`. Nach dem langen Ausatmen in der Erholung steuert `Expression::swallow` für etwa 0,38 s den Hals, die Kopfneigung und den Mund. Die örtliche Verformung der Haut am Hals entsteht beim Laden aus der Lage von Hals und Kopf. Mit steigender Ermüdung sinken die Schultern und der Kopf neigt sich. Arme, Hände und Gesicht lösen die Spannung zeitversetzt.

`Model::digits` enthält für jede Hand bis zu fünf optionale Ketten mit je drei Gelenken. Der Daumen beugt sich schwächer als die anderen Finger. Die Steuerung lässt fehlende Ketten aus und respektiert eine aktive Greifbewegung.

`MeshDraw::face` übergibt die Werte von `FaceLight` pro Figur und Material an die Smooth-Shader. Die Haut erhält eine örtliche Wangenrötung und einen leichten Glanz als Schweißanzeichen. Für die Pupille verändert der Shader die Texturkoordinaten am Auge. Dafür braucht das Modell die passenden Materialien und die UV-Belegung der Projektfigur. Es gibt keine Simulation einzelner Schweißtropfen. Der GPU-Test `face_response_is_per_draw_and_material` prüft die Trennung nach Material und Figur.

### Gesicht und Arme der Spielplatzfigur

Das gemeinsame Lademodul der Spielprogramme und `figure_pictures` ruft `shooting_range/portrait.rs` einmal beim Laden auf. Der Materialabgleich gilt nur für den 2048 × 2048 großen Hautatlas mit den beiden passenden Brauenpositionen. Die Brauen folgen auf der Haut direkt den vorhandenen Gesichtsformen. Der Abstand zur Lippenöffnung bestimmt die Helligkeit im Mund. Die Datei auf der Festplatte und Modelle mit anderer UV-Belegung bleiben unverändert.

Die Ellenbogen folgen dem zeitversetzten Griff der jeweiligen Hand. Bei der Gewichtsverlagerung gleicht der andere Arm stärker aus. Der Atemklang nutzt die vorhandenen Ein- und Ausatemzeiten. Die Luft klingt beim Einatmen heller, beim Ausatmen sinkt die Tonhöhe und der stimmhafte Anteil klingt ab. Die Synthese bleibt lokal und benötigt keine Aufnahmen.

Die zusätzlichen CSV-Spalten von `reaction_probe` heißen `swallow`, `nostrils`, `left`, `right`, `flush`, `sheen`, `pupil` und `fatigue`. Links und rechts bezeichnen die Fingerbeugung. Alle acht Werte sind Animationsgewichte. Für den Film die fünf Ausschnitte bei Tick 360, 4200, 8952, 10176 und 12108 beginnen und 60, 60, 90, 135 und 45 Bilder mit je zwei Ticks aufnehmen. Für beide Kameras jeweils 20 Ticks früher einsteigen und die ersten zehn Bilder als Vorlauf für den Stoff weglassen. Den Ton an den ursprünglichen Tickgrenzen aus dem durchgehenden Mix schneiden (800 Stereopaare pro Tick).
