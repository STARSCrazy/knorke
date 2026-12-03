# ADR 0037 – Flüssigkeiten als Höhenfeld und Tropfen

- Status: angenommen
- Datum: 2026-12-03

## Kontext

Seen und Flüsse brauchen eine bezahlbare Darstellung über viele Zellen. Hähne,
Brunnen und Ausgüsse brauchen Luftphasen. Ein benetzter Boden braucht auch bei sehr
geringer Flüssigkeitsmenge einen auswertbaren Kontaktzustand. Die Physik bleibt
deterministisch und der Starrkörpersolver bleibt ohne Flüssigkeitsdomäne nutzbar.

## Entscheidung

`knorke_physics::liquid::Liquid` besitzt in Weltkoordinaten mit +Z nach oben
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
`step_with_liquid` koppelt eine
Domäne an `World3`. Der Solver schätzt Auftrieb aus der Überlappung der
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

`Liquid3` ergänzt das Höhenfeld für Bereiche mit Böden übereinander,
Überhängen, seitlichen Wänden und Wasserfällen. Kubische Zellen speichern
Füllgrad und feste Zellen sperren den Fluss. Fall und seitlicher Ausgleich
transportieren Wasser konservativ bis zur Gleitkommarundung. Die Domäne
begrenzt Quellen an der freien Zellkapazität. Bewegte Auslässe nutzen
`Reservoir::release_into_volume` oder geben frei fliegende Tropfen mit
`Reservoir::release_drop_into_volume` ab. Tropfen deponieren ihr Volumen
beim Kontakt und liegen ebenfalls im Snapshot. Regen trifft von oben ein und Wasser
sammelt sich auf Dächern oder fließt über deren Ränder ab.

`World3::step_with_liquid_volume` verwendet dieselben Materialwerte für
Auftrieb, Dämpfung und Schmierung. Die räumliche Optik nutzt Strahlproben,
reflektierte und gebrochene Richtungen sowie die Weglänge in Wasser und
Nebel. Der Kaustikschätzer akzeptiert eine beliebig orientierte Empfängerebene.
Die PNG-Referenz demonstriert einen oberen und einen unteren Wasserspiegel.

Die 3D-Domäne nutzt ein festes Voxelraster. Die Schwerkraft überträgt
Füllgrad zwischen Zellen ohne Geschwindigkeits- oder Druckfeld. Wandbewegung,
verdrängtes Volumen und ein GPU-Szenenpass bleiben offen. Für große
offene Gewässer bleibt das Höhenfeld die günstigere Darstellung.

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
Wasser in das Bodenraster und zeichnet gedämpfte Oberflächenwellen, die
durch den Aufprall angeregt werden. Die Wellen ändern den Volumentransport
im Raster nicht.

Kostenschalter liegen in `Options` und `Optics`. Ein Host kann eine ruhende
Fläche ohne Fluss und ohne Tropfenpool betreiben oder die Liquid-Domäne für
eine trockene Szene weglassen.

```powershell
cargo run --release -p knorke-physics --example liquid -- target/liquid3.png
cargo run -p knorke-physics --example liquid_heightfield -- target/liquid.png
cargo run -p knorke-physics --example liquid_heightfield -- target/liquid-weather.png --weather
```
