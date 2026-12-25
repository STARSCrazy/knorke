# ADR 0037 – Flüssigkeiten als Höhenfeld und Tropfen

- Status: angenommen
- Datum: 2026-12-03

## Kontext

Seen und Flüsse brauchen eine bezahlbare Darstellung über viele Zellen. Hähne,
Brunnen und Ausgüsse brauchen Luftphasen. Ein benetzter Boden braucht auch bei sehr
geringer Flüssigkeitsmenge einen auswertbaren Kontaktzustand. Die Physik bleibt
deterministisch und der Starrkörpersolver bleibt ohne Flüssigkeitsdomäne nutzbar.

## Entscheidung

`knorke_physics::LiquidHeightfield` (bis 2026-12-03 `liquid::Liquid`) besitzt in Weltkoordinaten mit +Z nach oben
ein über `GridFrame` definiertes Höhenfeld und einen begrenzten Tropfenpool. Jede
Domäne hat ein konstantes Material. Die Zellen geben paarweise Volumen anhand der
Differenz der freien Oberflächen ab. Die paarweisen Flüsse werden aus dem
gleichen Anfangszustand berechnet und begrenzen den Abfluss je Kante auf einen
Anteil des Vorrats. Das ergibt näherungsweisen Volumenerhalt bis zur
Gleitkommarundung bei fester Dichte. Kapillarhöhe und Restfilm sind einstellbare
Ersatzgrößen für Oberflächenspannung, Kohäsion und Adhäsion.

Der Host übersetzt Quellen und Senken in `pour`, `drain`, `emit` oder `pump` am
Tickrand. Ein Hahn emittiert an seiner Düse, ein Brunnen kann Volumen aus einer
Reservoirzelle entnehmen, ein Becher verwaltet den Inhalt über `Reservoir` und
liefert die Position seiner Lippe und die Freigabemenge aus seinem Spielzustand.
`World::step_with_liquid` koppelt eine
Domäne an die 3D-Welt. Der Solver schätzt Auftrieb aus der Überlappung der
vertikalen Körpergrenzen mit der Wassersäule. Die Strömungsrichtung folgt dem
Gefälle. Körper bekommen Auftrieb und Strömungswiderstand. Kontaktpunkte am
benetzten Gelände verwenden den Reibungsfaktor des Materials.

Tiefe und Tropfen liegen im Snapshot. Der Host stellt beim Wiederherstellen
dieselbe Geometrie, Materialkonfiguration und Kapazität her und setzt Quellen
über seine Tickbefehle fort. Die Simulationspuffer entstehen bei der
Initialisierung.

Die CPU-Referenz der Optik liefert Richtungen und Gewichte für Proben im Renderer.
Sie berechnet Brechung und Reflexion nach [Snell und Fresnel](https://www.pbr-book.org/4ed/Reflection_Models/Specular_Reflection_and_Transmission)
und nutzt [Beer-Dämpfung](https://pbr-book.org/4ed/Volume_Scattering/Transmittance)
mit approximiertem Umgebungslicht für Streuung. Optionale Kaustiken schätzen die
Lichtkonzentration aus der auf eine horizontale Empfängerfläche projizierten
Fläche dreier benachbarter gebrochener Strahlen. Die Referenzdemo komponiert ein
PNG aus diesen Werten.

Regen trägt pro Tick eine Niederschlagshöhe auf die Zellen auf. Der Host
liefert die Raten, bei überdachten Zellen null. Der Eintrag speist Wasserstand
und Restfilm ohne zusätzliche simulierte Tropfen. Für sichtbare Regentropfen
kann der Host einen separaten Effekt zeichnen. Nebel wird als streuendes
Luftmedium vor der Szene komponiert. Für 2D-GPU-Szenen gibt es bereits
`knorke-light2d::MediumPreset::Fog`. Die CPU-Demo verwendet dafür die optische
Tiefe entlang des Sichtstrahls und eine konstante Streulichtfarbe.

## Konsequenzen

Ein Höhenfeld erlaubt eine freie Oberfläche pro XY-Zelle. Abfluss folgt
Höhenunterschieden ohne impulsbasierte Wellen. Tropfen bleiben einzelne
ballistische Volumenpakete und treffen das Höhenfeld mit Abtastung pro Substep.
Bewegte Innenwände, Überschläge, Vermischung von Materialien, Rückwirkung der
Körper auf das Wasser und ein Szenenpass im GPU-Renderer bleiben offen.

## Räumliche Domäne

`Liquid` (bis 2026-12-03 `Liquid3`) ergänzt das Höhenfeld für Bereiche mit Böden übereinander,
Überhängen, seitlichen Wänden und Wasserfällen. Kubische Zellen speichern
Füllgrad und feste Zellen sperren den Fluss. Fall und seitlicher Ausgleich
transportieren Wasser konservativ bis zur Gleitkommarundung. Die Domäne
begrenzt Quellen an der freien Zellkapazität. Bewegte Auslässe nutzen
`Reservoir::pour_into` oder geben frei fliegende Tropfen mit
`Reservoir::release` ab. Tropfen deponieren ihr Volumen
beim Kontakt und liegen ebenfalls im Snapshot. Regen trifft von oben ein und Wasser
sammelt sich auf Dächern oder fließt über deren Ränder ab.

`World::step_with_liquid` verwendet auch hier dieselben Materialwerte für
Auftrieb, Dämpfung und Schmierung. Die räumliche Optik nutzt Strahlproben,
reflektierte und gebrochene Richtungen sowie die Weglänge in Wasser und
Nebel. Der Kaustikschätzer akzeptiert eine beliebig orientierte Empfängerebene.
Die PNG-Referenz demonstriert einen oberen und einen unteren Wasserspiegel.

Im einfachen Modus überträgt das feste 3D-Voxelraster Füllgrad entlang
der Schwerkraft und gleicht Nachbarzellen an. Für große offene Gewässer
bleibt das Höhenfeld die günstigere Darstellung. Ein GPU-Szenenpass
bleibt offen.

Mit den Features `pixel` und `physics` kann der Host den fertigen
3D-Software-Frame über `knorke_integration::liquid3::compose` ergänzen.
Die Szenentiefe verdeckt Flüssigkeit und Tropfen hinter opaker Geometrie.
Der Pass nähert Brechung im Bildraum und Reflexion über eine Umgebungsfarbe an.
Der Host setzt Abtastbudget, Tropfenradius und Nebeldichte separat.

Offene quadratische Becher nutzen fünf starr verbundene Quader mit einem
gemeinsamen Massenzentrum. Abfragen und statische CCD prüfen ihre konvexen
Teile. Der Solverkontakt bündelt Punkte mit ähnlicher Normale zu einer
Stützfläche. Becher tragen eine konservierte Flüssigkeitsmenge mit
angenähertem Zusatzgewicht und Zusatzträgheit. Eine freie Ebene unter
gefilterter effektiver Schwerkraft bestimmt, wie viel bei der aktuellen
Pose im Becher bleibt. Ein Tropfen kann die Öffnung eines anderen Bechers
kreuzen und dort aufgenommen werden. Der Laborversuch leitet verbleibendes
Wasser in das Bodenraster, in dem Aufprall und Verdrängung die Strömung
anregen.

## Trägheit, Sprühquellen und Trocknung

`Liquid::with_inertial_flow` ergänzt horizontale Flüsse mit
Flächengeschwindigkeiten und hydrostatischer Druckhöhe. Vertikale Bewegung
nutzt fallende Flüsse. Überdeckte, gefüllte Passagen geben die Druckhöhe
benachbarter Wassersäulen weiter. Körper reduzieren den freien Zellraum
über Stichproben ihrer Kollisionsform und verdrängen Wasser in verfügbare
Nachbarzellen. Der Solver verwendet lokale Strömung für die Gegenkraft.
Weil in den Zellen des Körpers selbst kein Wasser mehr steht, zählt für den
Auftrieb der Füllstand direkt neben ihm; der Widerstand wächst mit dem
Quadrat der Geschwindigkeit (beides seit 2026-12-23, vorher sanken leichte
Körper auf den Boden).
In der Becherwand folgt die gezeichnete Oberfläche dem simulierten
Füllgrad. Die Rechenmethode bleibt eine begrenzte Voxel-Näherung ohne
globalen Druckprojektionssolver.

`Parcel` (bis 2026-12-03 `Drop`) bildet die gemeinsame Flugphase. `Nozzle` leitet Geschwindigkeit
und Durchsatz aus Druck und viskoser Drosselung ab. `JetPulse` beschreibt
eine beliebige zeitliche Quelle über Menge, Geschwindigkeit und Streuung
pro Ereignis. Einschläge übertragen Impuls und lösen je nach Viskosität und
Kapillarität Wasserpakete aus. Feste Rasterflächen benetzen sich beim
Treffer und geben einen Teil schneller Treffer als Abpraller zurück.
Die Zahl der Tropfen bleibt durch den vorab reservierten Pool begrenzt.

`BodyFilm` hält einen Flüssigkeitsfilm an einem bewegten Körper. Er kann
Wasser aufnehmen, wieder abtropfen und auf Wunsch trocknen.
`BodyFilm::seep` speist eine lokal begrenzte Oberfläche stetig, ohne dafür
Tropfen anzulegen. Die Adhäsion begrenzt die Schichtdicke. Der Host kann
überschüssige Flüssigkeit abführen und den aus der Filmdicke berechneten
Reibungsfaktor für Kontakte an dieser Oberfläche verwenden.
`Liquid::with_drying` bilanziert verdunstetes Volumen an freien
Oberflächen. Die Schwerkraft kommt aus den Welteinstellungen oder aus dem
expliziten Schrittparameter. In der Flüssigkeitsdomäne bedeutet Gravitation
derzeit Beschleunigung entlang −Z, einschließlich null.

Die Zustände der Flächengeschwindigkeiten und der verdunsteten Menge
liegen im Snapshot. Version 1 bleibt lesbar. Die Fachlogik bleibt in
`knorke-physics::liquid`, intern getrennt nach Transport, Aufprall, Quellen,
Filmen und Kopplung. Die Optik liegt seit 2026-12-03 in `knorke_lighting::optics`
(siehe unten). Der Renderadapter bleibt in `knorke-integration`.

Kostenschalter liegen in `Options` und `knorke_lighting::optics::Optics`. Ein Host kann eine ruhende
Fläche ohne Fluss und ohne Tropfenpool betreiben oder die Liquid-Domäne für
eine trockene Szene weglassen.

```powershell
cargo run --release -p knorke-integration --example liquid -- target/liquid3.png
cargo run -p knorke-integration --example liquid_heightfield -- target/liquid.png
cargo run -p knorke-integration --example liquid_heightfield -- target/liquid-weather.png --weather
```

## Nachtrag 2026-12-03: Namen, gemeinsame Schnittstelle, Optik

Entschieden mit Manuel nach einer Durchsicht von `knorke-physics/src`:

- **Namen.** `Liquid` ist das Voxelvolumen (wie in ADR 0038 als Standard vorgesehen), `LiquidHeightfield` das Höhenfeld; der frühere Alias `Liquid = Liquid3` neben einem zweiten Typ `liquid::Liquid` entfällt. `Drop` heißt `Parcel`, weil der Name das Prelude-Trait `Drop` verdeckte; entsprechend `parcels()`, `with_parcel_capacity`, `Options::parcel_substeps`.
- **Gemeinsame Schnittstelle** `LiquidDomain` (versiegelt) für beide Domänen: `material`, `parcels`, `volume`, `emit`, `pour_at`, `friction_ratio_at`, `step`, `check_state`. Darauf bauen `Reservoir::{release, pour_into}`, `BodyFilm::drip` und das eine `World::step_with_liquid` (vorher zwei Methoden). Beide Domänen haben jetzt Invarianten (`check_state`, Code `knorke.physics.liquid.invalid_state`) und `Inspect`; dem Volumen fehlten beide. Der Tropfenpool wird bei beiden mit `with_parcel_capacity` angelegt. `pour` liefert bei beiden die angenommene Menge, `rain` die eingetragene.
- **Räume** (ADR 0032 Nachtrag): Das Volumen liegt auf einem `GridFrame3` mit Würfelzellen; Voxel sind `At<Voxel, IVec3>`, Weltpunkte `At<World3, Vec3>`. Das Höhenfeld behält `At<Tile, IVec2>` auf einem `GridFrame`.
- **Fehlercodes** `knorke.physics.liquid.{invalid_domain, invalid_input, pool_full, invalid_state, unsupported_gravity}` und `knorke.physics.cup.invalid_load` statt `knorke.physics.invalid_liquid(_state)`. `step_with_liquid` meldet Schwerkraft nach oben als `unsupported_gravity`, statt sie still auf null zu setzen. Ein seitlicher Anteil bleibt erlaubt (Szenen in geneigtem Bezugssystem, z. B. die Rampen im Physiklabor): Er wirkt auf die Körper, die Flüssigkeit setzt sich weiter nur entlang −Z ab.
- **Optik** (Snell/Fresnel, Beer-Dämpfung, Nebel, Kaustikschätzer) wandert nach `knorke_lighting::optics`; `Material` ist rein physikalisch, `OpticalMaterial` wählt der Renderer (`knorke_integration::liquid3::Options::optical`). Das Höhenfeld liefert für Kaustiken nur noch Oberflächenproben (`surface_patch`). Die PNG-Beispiele `liquid` und `liquid_heightfield` liegen deshalb in `knorke-integration`.
- **Becher** in einem Modul `knorke_physics::cup`: `CupShape`, `CupWater` (vorher `liquid::CupWater`) und `World::set_cup_load`.
- Snapshot-Abschnitte heißen `knorke.physics.liquid` (Volumen, Version 1, ohne Lesepfad für das alte Format) und `knorke.physics.liquid_heightfield`; ein Snapshot mit anderem Trägheitsschalter als die Szene wird abgelehnt.
- **Pfützen aus Strahlen** (2026-12-25): `World::step_with_puddles` nimmt zusätzlich zur Domäne (oder ohne sie) die Pfützen von `Jets`; ihre Reibung multipliziert sich mit der der Domäne. `step_with_liquid` ist derselbe Schritt ohne Pfützen.
- **Zähe Schichten** (2026-12-25): `LiquidHeightfield::with_creeping_flow` rechnet den Fluss nach Nusselt (Tiefe hoch drei) und den Widerstand nach Stokes. Ohne den Aufruf bleibt alles wie zuvor. `World::step_with_puddles` nimmt eine Liste von Domänen; ihre Reibung multipliziert sich.
