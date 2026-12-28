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

Die integrierte Puppe zeigt Körperbewegungen. Gesichtswerte können unabhängig vom Netz über `Face::weights` gelesen werden. `knorke_range::view::sound` synthetisiert Lachen, Aufstöhnen und kurzes Luftschnappen. Für die vier Atemvarianten verwendet das Spiel [bearbeitete CC0-Aufnahmen](../../crates/knorke-range/assets/breath/README.md). Sie sind direkt eingebunden und funktionieren offline. Das Spiel übergibt die Starts an den Audiomixer, die tatsächliche Latenz hängt vom Ausgabegerät ab.

Die Tests laufen mit `cargo test -p knorke-range --features sound,sdl-build-static --test reactions`. Das Beispiel `reaction_probe` schreibt für die stehende Testfigur eine CSV-Datei mit den Gesichtswerten und die Stereoausgabe des Mixers (48 kHz, f32 little endian). Als Argumente erwartet es einen frischen Ausgabeordner und ein Zeichen pro Tick. `figure_pictures` verwendet dieselben Buchstaben, jeweils mit einer Anzahl davor. `1i` stellt die Kamera vor die Figur. `1I` zeigt das Gesicht mit engerem Bildwinkel und folgt dem Kopf. Im Spiel schaltet `G` auf die Kopfkamera um.

## Einzelzyklus

`cargo test -p knorke-integration --no-default-features --features touch --test cycle -- --nocapture` prüft einen isolierten Durchlauf mit 60 Hz. Die Testperson aus `knorke-integration/src/cycle.rs` erhält nach zwei Sekunden Ruhe zehn Sekunden lang ansteigende Eingaben ohne Berührung. Der Aufbauparameter beträgt 120 Sekunden. Die aktive Phase ist auf 34 Sekunden eingestellt, der Erholungstimer auf 46 Sekunden. Dazu kommen etwa zwei Sekunden bis zum Wechsel der Zyklusphase in Ruhe. Diese Werte betreffen ausschließlich die Testperson. Beim ersten Ereignis fallen die Eingaben ab dem nächsten Tick weg. Das Modell läuft ohne Reset bis Sekunde 300 weiter. Der Test prüft die Phasenfolge einschließlich Plateau, genau eine Auslösung, die Erholungszeit und die Rückkehr zur Ruhe. Die Gegenprobe hält die Eingaben bei abgeschalteter Auslösung aufrecht.

Die Ausgabe erfasst auch Atemhub, zusätzliche Gesichtssignale und Lautstarts von `Performance`. Das ist ein Test der Steuerwerte ohne Rendering. Die Spielvorgaben bleiben unverändert. Die Zeitwerte gehören zum Testprofil.

## Körperreaktionen im Einzelzyklus

`Performance::step` verwendet dieselben Simulationsticks für die Körperhaltung, die Gesichtsformen und den Start eines Lauts. Die Atemgeräusche folgen dem Luftstrom. Der Brustkorb erreicht seinen höchsten Punkt zwischen Ein- und Ausatmen. Die Animation versetzt Brustgelenk und Schultern am Skelett. Für die Lunge gibt es kein eigenes Organmodell.

Das Profil `performance::Profile` steuert Atemtiefe, Zittern, Entspannung und Lächeln. Range leitet es aus der Person ab. Mit `relief = 0.` bleibt das Lächeln der Erholungsphase aus. Die Darstellung ändert die Touch-Werte nicht. Der Phasenwechsel verstärkt die Spannung in Armen und Händen und das Zittern. In der Erholung lösen sich die Knie, der Blick senkt sich und das Gesicht entspannt sich. Der Gelenklöser übernimmt die Fußziele aus der aktuellen Standpose. Beim Gehen, Greifen und in speziellen Haltungen entfällt diese Gleichgewichtskorrektur.

Der Einzelzyklus ist eine explizite Vorschau ohne Berührung. Normaler Spielstart und die Tasten F6 bis F8 aktivieren ihn nicht. In der Vorschau bleiben die Berührungsproben aus. `G` schaltet die Kopfkamera um, `R` wiederholt ab dem gewählten Einstieg.

| Aufrufargument für `stroll` | Einstieg bei 60 Hz |
|---|---|
| `cycle=0` | Ganzer Durchlauf ab Ruhe |
| `cycle=8952` | Anspannung ab 149,2 s |
| `cycle=11016` | Übergang in die Erholung ab 183,6 s |

Für Standbilder und Film in `figure_pictures` beispielsweise `spiel 135 2 0 0 16 180 cycle=11016:1i` verwenden. `1I` zeigt die Nahaufnahme. Der Vorlauf betrifft das Reaktionsmodell. Kamera, Blick und Stoff beginnen im jeweiligen Ausschnitt neu. Beim späten Einstieg in Stroll ist ein bereits begonnener Laut bis zum nächsten Start stumm. Für eine Aufnahme erzeugt `reaction_probe <neuer_Ordner> cycle=11016:270` die passenden 270 Ticks einschließlich vorlaufendem Mixer. Ein kompletter Testlauf hat 18 000 Ticks.

Die Tests `knorke-animation/tests/tumble.rs`, `knorke-integration/tests/cycle.rs` und `knorke-range/tests/reactions.rs` prüfen Fußpositionen, Übergänge, Profilunterschiede und die Ausgabe des Mixers.

## Details an der Figur

Zu Beginn des Höhepunkts verstärkt `Expression::awe` kurz den Ausdruck um Brauen, Wangen und Unterlippe und neigt den Kopf etwas zurück. Der Kiefer bleibt über die erste Atempause hinweg geöffnet und folgt anschließend wieder dem Luftstrom. Die Stimme beim Sprechen hat Vorrang. Die Bewegung an Handgelenken und Knien ist stärker als die des Brustkorbs, weil dessen Neigung bis zum Kopf weiterwirkt. `Profile::shake` steuert beides. Die Schutzreaktionen bei Stress und Schmerz bleiben davon unabhängig.

Bei schneller Atmung wechseln kurze und längere Atemzüge. Die Nasenflügel folgen dem Luftstrom über die vorhandenen Formen `noseSneerLeft` und `noseSneerRight`. Nach dem langen Ausatmen in der Erholung steuert `Expression::swallow` für etwa 0,38 s den Hals, die Kopfneigung und den Mund. Die örtliche Verformung der Haut am Hals entsteht beim Laden aus der Lage von Hals und Kopf. Mit steigender Ermüdung sinken die Schultern und der Kopf neigt sich. Arme, Hände und Gesicht lösen die Spannung zeitversetzt.

`Model::digits` enthält für jede Hand bis zu fünf optionale Ketten mit je drei Gelenken. Der Daumen beugt sich schwächer als die anderen Finger. Die Steuerung lässt fehlende Ketten aus und respektiert eine aktive Greifbewegung.

`MeshDraw::face` übergibt die Werte von `FaceLight` pro Figur und Material an die Smooth-Shader. Die Haut erhält eine örtliche Wangenrötung und einen leichten Glanz als Schweißanzeichen. Für die Pupille verändert der Shader die Texturkoordinaten am Auge. Dafür braucht das Modell die passenden Materialien und die UV-Belegung der Projektfigur. Es gibt keine Simulation einzelner Schweißtropfen. Der GPU-Test `face_response_is_per_draw_and_material` prüft die Trennung nach Material und Figur.

### Gesicht und Arme der Spielplatzfigur

Das gemeinsame Lademodul der Spielprogramme und `figure_pictures` ruft `shooting_range/portrait.rs` einmal beim Laden auf. Der Materialabgleich gilt nur für den 2048 × 2048 großen Hautatlas mit den beiden passenden Brauenpositionen. Die Brauen folgen auf der Haut direkt den vorhandenen Gesichtsformen. Der Abstand zur Lippenöffnung bestimmt die Helligkeit im Mund. Die Datei auf der Festplatte und Modelle mit anderer UV-Belegung bleiben unverändert.

Die Ellenbogen folgen dem zeitversetzten Griff der jeweiligen Hand. Bei freiem Stand führt `Poser::steady_arms` die Handgelenke über `Poser::reach`. Mit zunehmender Spannung hebt sich der linke Unterarm. Beim Nachgeben der Knie öffnet sich der rechte Arm zum Ausgleich. Die Zielpositionen skalieren mit der Beckenhöhe der Figur. Greifen und vorgegebene Haltungen haben Vorrang.

`Performance::delivery` liefert Tempo und Pegel des eben ausgelösten Lauts. Spiel und Aufnahme übergeben den Start in demselben Tick an `sound::vocalize_at`. Atemzüge variieren im Tempo um bis zu 5,5 Prozent. Kiefer und Brustkorb folgen derselben Abspielzeit. Die lange Ausatmung beim Übergang in die Erholung behält ihre Dauer. In den letzten 5,5 Sekunden der aktiven Phase verlangsamt sich die Atmung. Der letzte Atemzug muss vor dem langen Ausatmen Platz haben. Die Lider schließen sich zuerst. Die Knie beginnen nach 0,10 s nachzugeben, das Lächeln setzt nach 0,35 s ein.

Die zusätzlichen CSV-Spalten von `reaction_probe` heißen `swallow`, `nostrils`, `left`, `right`, `flush`, `sheen`, `pupil` und `fatigue`. Links und rechts bezeichnen die Fingerbeugung. Alle acht Werte sind Animationsgewichte.

### Zweispurige Atem- und Stimmwiedergabe

`Performance::timbre` enthält das Stimmprofil einer Figur. `VoiceProfile::of`
leitet die Standardwerte aus der Person ab. `air` und `tone` steuern Atem und
Stimme unabhängig, `rate` verändert die gemeinsame Geschwindigkeit. Ein
Profilwechsel wirkt ab dem nächsten Laut. Die lange Ausatmung bleibt gleich lang.
Bei der Vorschau bleibt das gewählte Profil über einen Sprung hinweg erhalten.

`sound::actor_layers` liefert die Befehle für die beiden Stimmen 103 und 104.
Für weitere Figuren `sound::layers` mit einem eigenen Paar von VoiceIds verwenden.
Die sechs [Stimmvarianten](../../crates/knorke-range/assets/breath/README.md)
setzen erst beim Ausatmen ein. Bei Unterbrechung blendet der Mixer die
Stimmspur aus. Die Auswahl folgt dem Simulationszustand und ist reproduzierbar.
Das Kinn hebt sich nach dem Lidschluss. Kurze weitere Impulse bewegen den Kopf
schwächer. Die Blickrichtung und die Mundformen bleiben von der Sprechsteuerung abhängig.

`reaction_probe <neuer_Ordner> cycle=8640:3600` gibt eine Minute aus.
Als drittes Argument erzeugen `air`, `soft` und `clear` Vergleichsprofile
mit reiner Atmung, sanfter oder stärkerer Stimme. Das sind Mischungen derselben
Aufnahmen. Mit `track-air` oder `track-voice` gibt das Programm nur eine Spur des Standardprofils aus. Die Taktung und die Bewegung bleiben gleich. Die Spalten `chin`, `air_gain`, `tone_gain` und `take` zeigen den
Kinnwinkel in Radiant, die beiden relativen Pegel und die letzte gewählte Variante.
Die Pegel sind Steuerwerte, keine Pegelmessung des Audiosignals.

### Atem anhalten und ausatmen

Bei ruhiger Reaktion ohne unerwünschten Kontakt kann `Cue::Held` eine Gruppe
von Atemzügen einleiten. Nach 0,42 s Einatmen bleiben beide Tonspuren 0,54 s
still. Der Brustkorb hält währenddessen seine Höhe. Auf die 1,62 s lange
Ausatmung legt der Mixer eine der drei längeren Stimmaufnahmen. Die Zeitwerte
gelten bei normalem Tempo. Danach folgen kurze, unterschiedlich beabstandete
Atemzüge. Zum Ende der aktiven Phase verlangsamt sich die Atmung.

Der Mund öffnet sich bereits beim Einatmen. Die Grundöffnung klingt langsamer
ab als der Laut. Darüber liegt die kleinere Kieferbewegung aus dem Pegelverlauf
der Stimmaufnahme. Die Lider können zwischen den Lauten halb gesenkt bleiben.
Bei einer weiteren langen Ausatmung geht der Kopf zunächst leicht vor und
hebt sich wieder. Die Bewegung gilt für die stehende Figur. Dauer und Haltung
sind gestalterische Entscheidungen. Stille in einer Aufnahme allein beweist
kein angehaltenes Atmen.

In `face.csv` kennzeichnet `holding` die stille Haltephase, `tilt` die seitliche
Kopfneigung in Radiant. `chin` kann bei einer Vorwärtsbewegung negativ werden.
Die Tests prüfen unter anderem die stillen Abschnitte beider PCM-Spuren,
die Brustkorbhöhe, den verzögerten Kieferschluss und die Auswahl der Laute.

### Kopf und Blick in der Seitenansicht

In der stehenden Pose dreht sich der Kopf zuerst. Die Halswirbelsäule
trägt bis zu 0,29 Radiant zusätzlich bei. Der normierte Wert dafür
steht in `neck_arc`. Der erste Bogen kann länger als der zugehörige
Laut dauern. Spätere Ausatmungen bewegen den Kopf weniger stark.
Ein Rig ohne eigenständiges Halsgelenk behält die Kopfdrehung.

Im Aufnahmeskript stellt `1J` die Kamera seitlich. Die Figur behält das
Blickziel der Nahaufnahme `1I`, damit beide Ansichten denselben Blick zeigen.
Das normale Spiel folgt weiter der Kamera, solange `View::gaze_target` leer ist.

### Durchgehende Aufnahme

Für den Vergleich beider Kameras denselben Abschnitt ohne Wiedereinstieg aufnehmen.
Die ersten 30 Bilder jeder Kamera dienen als Vorlauf für Stoff und Blick.
Ab Bild 30 bleiben 2700 Bilder bei 30 Bildern pro Sekunde.
Die erste sichtbare Aufnahme zeigt den Zustand nach dem zweiten Tick ihres Bildintervalls.

| Ausgabe | Programm und Argumente |
| --- | --- |
| Körper seitlich | `figure_pictures <Assets> <Körperordner> spiel 2730 2 0 0 16 180 cycle=8580:1J` |
| Gesicht | `figure_pictures <Assets> <Gesichtsordner> spiel 2730 2 0 0 16 180 cycle=8580:1I` |
| Mixer und Messwerte | `reaction_probe <Tonordner> cycle=0:18000` |

Die Ansichten nebeneinanderstellen. Aus `voice.f32` bei 48 kHz mit zwei Kanälen
die Stereopaare ab Index 6 912 000 bis ausschließlich 11 232 000 verwenden
(Sekunde 144 bis 234, 800 Stereopaare je Tick).

## Eigene Stimmen

Der [Generator](../../crates/knorke-range/assets/breath/README.md) erzeugt je
Ordner sechs Laute gleicher Ziellänge wie in der eingebauten Bank. Unter
Windows vor dem Start in PowerShell setzen, zum Beispiel
`$env:KNORKE_VOICE_BANKS = 'D:\Stimmen\warm;D:\Stimmen\klar'`.
Ohne diese Variable bleiben die eingebauten Aufnahmen aktiv. Alle Beispiele
für Bild und Ton mit derselben Reihenfolge der Ordner starten.

Im Spielplatz wählt F9 die nächste Bank für den nächsten Laut. Nach der
letzten folgt die eingebaute Bank 0, dann wieder die erste eigene.
Beim Laden prüft Knorke die Größe und den Pegel und ermittelt die Hüllkurve
jedes Lauts in zehn Abschnitten. Diese steuert die Artikulation zusätzlich
zur Grundhaltung des Kiefers. Ein laufender Laut behält beim Wechsel seine
Hüllkurve. Die separate Atemspur bleibt erhalten. Bei einem fehlerhaften
Ordner bricht der Start mit dem betroffenen Dateinamen ab.

Für kurze Atemstöße kann die Bank zu `voice0.pcm` bis `voice2.pcm`
je eine leisere Variante `puff0.pcm` bis `puff2.pcm` enthalten.
Dauer und Format bleiben gleich. Die normierte Hüllkurve in zehn gleich
langen Abschnitten darf sich pro Abschnitt um höchstens 0,05 unterscheiden,
damit dieselbe Kieferbewegung passt. Bei fehlender Variante verwendet der
Mixer wie bisher die jeweilige kurze Aufnahme. Ältere Banken bleiben nutzbar.

## Atmung, Hände und Blick im Spielplatz

Die Figur liest Atemantrieb und Muskelspannung aus dem autonomen
Zustand der Simulation. Bei ruhigem Verlauf berücksichtigt sie außerdem
die Spannung aus dem Zyklus selbst. `Performance` kombiniert beides pro Tick mit der
bisherigen Reaktion. Die Stärke des Einatmens beeinflusst die zuerst
greifende Hand. Die andere reagiert stärker beim Ausatmen. Eine Hand mit
einer Greifaufgabe behält Vorrang. Kleine Zitterbewegungen folgen der
Belastung und klingen zwischen den Atemzügen ab.

Die Augen können beim zweiten langen Atemzug kurz zur Seite und nach oben
gehen. Das Kinn reagiert getrennt vom Kiefer. Lippenkontakt und Rundung
verändern die Mundöffnung, solange die Figur keinen Text spricht.
Für passende Hautnetze erzeugt der Lader aus den beiden Formen für die
Oberlippe eine kleine lokale Bewegung der Nasenflügel. Die Quelldatei
bleibt unverändert. Die Bewegung ist eine gestalterische Annahme. Dasselbe
gilt für die Pupillen, das Zittern und die Handbewegungen.

F10 wechselt das Reaktionsprofil. F9 wechselt unabhängig davon die Stimme.
Für einen reproduzierbaren Start die Umgebungsvariable `KNORKE_REACTION`
vor dem Start für Spiel, Bild und Ton gleich setzen.

| Wert | Bewegung und Ton |
| --- | --- |
| `balanced` (Standard) | Die linke Hand führt. Beide Hände lösen sich unterschiedlich schnell. |
| `quiet` | Kleinere Kopfbewegungen, weniger Stimme, längere Abstände zwischen kurzen Atemzügen. |
| `expressive` | Die rechte Hand führt, Blick zur anderen Seite, kräftigere Stimme. |

Das Profil verändert die Darstellung und die Abstände der Laute. Die
Simulation behält dieselben Phasen und Übergänge. Beim Sprung an einen
Zeitpunkt berechnet Knorke die vorherigen Reaktionen erneut. Für einen
exakten Vergleich das Profil vor dem Start wählen.

Im Spiel folgen beide Stimmen der Position der Figur in der horizontalen
Ebene. Auch im ruhigen Hof bestimmt die Kamera den Hörort. Die Tonprobe
`reaction_probe` setzt die Figur für den Vergleich mittig 1,5 m vor den
Hörer. Die Tabelle enthält zusätzlich Handzittern (`grip_shake`),
Atemantrieb (`drive`), Muskelspannung (`muscle`), seitlichen Blick
(`side_look` in Radiant), Lippenkontakt (`seal`), Rundung (`rounding`)
und Brauenspannung (`focus`). Die Spalte `shake` misst weiterhin das
wesentlich feinere Zittern des Rumpfs.

### Übergänge bei Augen und Mund

Lider und Kiefer folgen jeweils einem geglätteten Ziel. Beim Öffnen der
Augen und beim Schließen des Mundes lassen sie sich mehr Zeit als bei der
Gegenbewegung. Ein Blinzeln schließt nur den noch offenen Teil der Augen.
Die Oberlippe kann sich bei unveränderter Kieferstellung anheben. Wie viel
von der Zahnreihe sichtbar wird, hängt vom Modell und vom Licht ab.

Die Hüfte folgt dem Kinn verzögert nach hinten. Bei voller Auslenkung
verlagert sie sich um 2,8 cm, während die Beinsteuerung die Fußpositionen
aus der Standpose übernimmt. Beim Gehen oder Greifen entfällt diese
Verlagerung. In der CSV stehen dafür die normierten Steuerwerte
`upper_lip` und `recline`. Die Zeitabstände sind Animationsentscheidungen.

Bei ruhiger Annäherung bestimmt die Nähe zur Schwelle (`proximity` von
0,7 bis 1) den Abstand der kurzen Atemzüge und die Stärke der Stimme.
Die Brust hebt sich mit dem Einatmen, Kopf und Hüfte folgen leicht.
Beim Ausatmen sinken die Lider und der Mund öffnet sich weiter. Nimmt
die Nähe zur Schwelle wieder ab, lässt auch die Bewegung nach. Der
Phasenwechsel bleibt allein der Simulation überlassen.

Der Spielplatz legt unter die Stimme eine weichere Atemaufnahme und nimmt
ihren Pegel zurück. Die Pause beim Luftanhalten bleibt auf beiden Spuren
still. Für eine Hörprobe mit identischer Taktung und Klangbank bei
`reaction_probe` jeweils `track-air` und `track-voice` verwenden.

### Phasen im Film

Für einen Bildvergleich schreibt `reaction_probe` zu jedem Tick die Phase
(`phase`), die empfundene Erregung (`arousal`), die körperliche Erregung
(`body_arousal`) und die Intensität der Orgasmusreaktion (`intensity`).
Die drei Werte liegen zwischen 0 und 1. Der Abfall der Erregung kann
schon innerhalb der Phase `Orgasm` beginnen. Den Wechsel zu `Resolution`
zeigt die Spalte `phase` an.

Bei 60 Ticks pro Sekunde und 30 Bildern pro Sekunde zeichnet
`figure_pictures` jeweils den zweiten Tick auf. Für ein Video ab Tick
`start` gehört zum Bild `i` (ab 0) deshalb die Zeile mit
`tick = start + 2 * i + 1`. Die Tonspur beginnt bei `start / 60` Sekunden.
