# Mehr Dinge in der Welt: Geometrie-Paket für `knorke-render3d`

Stand 2026-12-28. Alles hier gibt es nur im GPU-Renderer. Unbenutzt kostet es nichts und ändert kein Bild. Test für alle Teile ist `knorke-integration/tests/gpu_scene3d_world.rs` (Vulkan und D3D12), dazu Rechentests in `knorke-scene3d`. `a_meadow` zeigt alles zusammen: mit `KNORKE_LOOK=1` landen die Bilder in `target/look/`.

## G1 Unsichtbares weglassen

- **Angabe:** nichts, es gilt immer. `MeshDraw::sight` setzt dazu eine Sichtweite je Netz (0 = keine).
- **Verfahren:** Je Netz und je Kachel eines Rasters steht ein Quader fest, neu gerechnet nur mit der Geometrie. `View::sees` prüft ihn gegen die Seiten des Bilds. Was außerhalb liegt, wird nicht gezeichnet, wirft aber weiter Schatten. `Stats3d::culled` zählt mit.
- **Test:** `what_does_not_show_is_not_drawn` (gleiches Bild wie ein einziges großes Netz) und `chunks_that_do_not_show_are_not_drawn` (auch die Zeichenweite eines Rasters von hoch oben).
- **Grenzen:** Ein Quader, der nur mit einer Ecke neben dem Bild vorbeigeht, kann mitgezeichnet werden. Was hinter einer Wand steht, wird nicht erkannt. Mit `sight` verschwindet ein einzelnes Netz auf einen Schlag. Virtuelle Geometrie wählt wie bisher selbst aus.

## G2 Mengen aus einem Netz

- **Angabe:** `Scene3d::crowds` mit `Crowd::new(netz, plätze)`, gezeichnet mit `DrawItem::Crowd(kennung, MeshDraw)`. Ein `Placement` hat Ort, Drehung, Größe und Farbton. `scatter` streut Plätze mit Mindestabstand auf den Boden, Kachel an Kachel ohne Naht.
- **Verfahren:** Ein Zeichenaufruf für alle. Der Puffer mit den Plätzen wird nur neu geschrieben, wenn sich `set_places` meldet. Schatten von Sonne und Lampen laufen ebenso.
- **Wind:** `Scene3d::wind` biegt, was `Crowd::bend` hat, zu einem Bogen, oben mehr als am Fuß. Böen wandern mit dem Wind. Es zählt allein die Bildzeit.
- **Ferne:** Im letzten Drittel von `MeshDraw::sight` verschwindet ein Halm nach dem anderen im Punktmuster.
- **Test:** `a_crowd_is_the_same_as_each_by_itself` (10 000 Halme gegen 10 000 einzelne Netze, Sonne und Kegellampe mit Schatten), `reeds_sway_and_the_far_ones_go`.
- **Messung** (RX 6700 XT, 2026-12-28, Testprofil mit `opt-level=1`, kein Release, andere Builds liefen nebenher): Das zweite Bild der Testszene mit 10 000 Halmen braucht 54 bis 57 ms mit einzelnen Netzen und 37 bis 39 ms als Menge, jeweils mit Zurücklesen und Umrechnen des Bilds auf der CPU. Die reine Zeichenzeit ist nicht gemessen.
- **Grenzen:** Eine Menge wird ganz oder gar nicht gezeichnet; große Flächen also in Stücke teilen. Nur deckende Netze ohne Pose. `scatter` füllt etwa jedes dritte Quadrat von der Seite des Mindestabstands.

## G3 Gelände

- **Angabe:** `Heights::new(ursprung, schritt, größe, höhe)` hält die Höhen, `Heights::at(x, z)` sagt die Höhe an einer Stelle, genau auf den gezeichneten Dreiecken. `Terrain::new` baut die Kacheln, `Terrain::draw` wählt je Kachel die Stufe nach der Entfernung.
- **Boden:** `Heights::paint` malt eine Textur mit den Anteilen von vier Schichten, zum Beispiel nach Höhe und Steilheit. `Textures::set_layers(id, Layers { textures, repeat })` macht sie zur Mischung. Jede Schicht behält Rauheit, Metall und Normalenkarte.
- **Verfahren:** Jede Stufe hat halb so viele Punkte je Seite. Wo zwei Stufen aufeinandertreffen, füllt eine Schürze am Rand jeder Kachel den Spalt. An den Übergängen der Schichten bleiben die Stellen am längsten stehen, die heller sind als der Rest ihrer Schicht, so ragen Steine aus dem Sand. Matte Schichten bleiben matt; wo sie an eine glänzende stoßen, läuft der Glanz aus. Die Mischung ist ein eigenes Programm (`scene3d_layers.frag`), das nur Netze mit einer solchen Textur benutzen.
- **Messung** (RX 6700 XT, 2026-12-28, Testprofil, 24 bildfüllende glatte Flächen übereinander, 1920 × 1080): Im gemeinsamen Programm für glatte Netze machte die Mischung jede glatte Fläche langsamer, auch ohne Schichten: 19,3 auf 21,6 ms (Vulkan) und 20,3 auf 21,8 ms (D3D12) ohne Normalenkarte, 31,1 auf 34,7 ms und 34,5 auf 35,9 ms bei Haut mit Normalenkarte. Mit dem eigenen Programm sind die alten Zeiten wieder da.
- **Test:** `terrain_has_no_gaps_and_shows_its_layers`, dazu `the_ground_is_where_its_triangles_are` und `the_skirts_reach_every_neighbour`.
- **Grenzen:** Der Wechsel der Stufe ist ein kleiner Sprung im Umriss. Die Texturen liegen von oben auf und ziehen sich an Steilwänden in die Länge. Keine Höhlen und Überhänge. Mengen (G2) zeigen keine Mischung, und eine Mischung kann keine andere enthalten. Die Höhe für die Übergänge ist nur die Helligkeit der Schicht. Weit weg sieht man, dass sich eine Schicht wiederholt.

## G4 Netz entlang einer Kurve

- **Angabe:** `Curve::through(punkte, geschlossen)`, `Curve::hanging(a, b, durchhang)` für Kabel, `stations(schritt, aufrecht)` und `Mesh::along(stationen, profil, wiederholung)`. Profile: `pipe`, `band`, `beam` oder ein eigener Umriss.
- **Verfahren:** Zentripetale Catmull-Rom-Kurve, Stationen in gleichem Abstand entlang der Länge. Die Richtung quer dazu wird ohne eigene Drehung weitergetragen (Wang u. a. 2008); `aufrecht` hält sie waagrecht, für Wege und Schienen. Die Textur läuft mit der Länge.
- **Test:** `stations_are_even_and_do_not_twist`, `a_profile_turns_its_outside_out`; im Bild Pfosten und Kabel in `a_meadow`.
- **Grenzen:** Die Enden sind offen. Ist der Bogen enger als das Profil breit, durchdringt es sich.

## G5 Schwärme und Bänder

- **Angabe:** `Scene3d::swarms` mit `Swarm { … }` und `DrawItem::Swarm`: Anzahl (bis 1 048 576), Startraum, Kegel, Schwerkraft, Luftwiderstand, Wirbel, Größe und Farbe über das Leben, Drehung, Bildfolge, Streifen, additiv oder deckend, beleuchtet, weich vor Flächen. `Births::Between` läuft dauernd, `Births::Once` ist ein Knall. `Scene3d::ribbons` mit `Ribbon` und `DrawItem::Ribbon`: ein Band durch Punkte mit Breite und Farbe, etwa für Leuchtspuren.
- **Verfahren:** Wo ein Teilchen ist, rechnet das Vertexprogramm allein aus Nummer und Bildzeit. Es gibt keinen Zustand und kein Zurücklesen. Für den weichen Rand wird die Tiefe des deckenden Bilds einmal kopiert, nur in Bildern mit Schwarm oder Band. `Emitter` und `Burst` bleiben, wie sie sind; sie laufen auch auf der CPU.
- **Test:** `a_swarm_follows_the_time_alone` (Flugbahn, Wind, Licht, weicher Rand, Anzahl in Zahlen), `a_ribbon_turns_to_the_eye`.
- **Messung** (wie bei G2): 1 048 576 kleine Teilchen, 480 × 300 Bildpunkte, vom Vorbereiten bis die GPU fertig ist: 8 bis 10 ms.
- **Grenzen:** Teilchen prallen nirgends ab. In den Bildern der Sonde fehlen sie. Deckende werden innerhalb eines Schwarms nicht sortiert, und ein Schwarm steht als Ganzes in der Tiefe seines Ursprungs. Licht gilt je Teilchen, ohne Schatten. Teilchen werfen keinen Schatten. Die Wirbel sind eine Näherung: Sie verschieben die Bahn, die Teilchen strömen nicht wirklich mit.

## G6 Bild ohne Fluchtpunkt

- **Angabe:** `View::parallel(kamera, mitte, höhe, tiefe, größe)` statt `View::new`. `höhe` ist die Bildhöhe in Welteinheiten.
- **Verfahren:** Das Auge steht 2000 Bildhöhen weit weg, mit entsprechend engem Winkel; die vordere Ebene rückt mit. Schatten, Lampenwahl, Nebel und Sichtweiten rechnen von der Bildmitte aus (`View::stand`).
- **Genauigkeit:** Bei 1080 Zeilen liegt ein Punkt am Bildrand je Bildhöhe Tiefe um 0,27 Bildpunkte daneben, dazu rund 0,15 durch Rundung.
- **Test:** `parallel_lines_stay_parallel`, `a_parallel_picture_has_no_vanishing_point` (gleiche Größe vorn und hinten, Schatten und dunkle Ecken), `a_grid_casts_in_a_parallel_picture` (Schatten eines Rasters).
- **Grenzen:** Es ist eine `View`, keine `Camera`: Der CPU-Renderer kennt sie nicht. Dunst, Meer und Spiegelung sind damit nicht geprüft. Eine Sonde nimmt man mit einer gewöhnlichen `View` auf, denn sie steht am Auge. Nebel beginnt an der Bildmitte.

## G7 Schrift in der Welt

- **Angabe:** `knorke_integration::sign::Sign::new(schrift, text, stil, farbe, rand)` gibt eine Textur mit Rand um die Buchstaben, `Sign::sprite` stellt sie mit einer Zeilenhöhe in Welteinheiten auf.
- **Test:** `a_sign_can_be_read`.
- **Grenzen:** Ein Text ist eine Textur; wer ihn jedes Bild ändert, lädt sie jedes Mal neu. Aus der Nähe wird er weich.
