# Animation: Videos auswerten (Auftrag vom 2026-12-26)

**Auftrag von Manuel:** Alle Videos wirklich ansehen (Bilder und Transkript, Skill `watch`), je Video die Erkenntnisse aufschreiben und entscheiden:

1. Was gehört direkt in die Knorke Engine? Das gleich umsetzen.
2. Einen umfangreichen Skill für Animationen schreiben, mit `references/`. Ziel ist Knorke, Blender (MCP) nur, wenn Selberbauen nicht sinnvoll ist.

Datum der Videos beachten: Ältere Lösungen können überholt sein. Die erste Liste stammt von Lincoln Margison (Unreal Engine, Control Rig).

## Reihenfolge

- [x] A. Umbau `clean-render-figure` abschließen (eigener Branch, unabhängig hiervon)
- [x] B. Weicher Sturz, Taumeln und Auffangen (Branch `soft-ragdoll`, dieser hier)
- [x] C. Videos ansehen, Erkenntnisse unten eintragen
- [x] D. Entscheiden, was in die Engine kommt, und umsetzen
- [x] E. Skill schreiben: `mv-animation`, als Vorschlag in Aletheia eingereicht (Freigabe durch Manuel offen)

## Videos

| | Video | Datum | Länge | Titel |
|---|---|---|---|---|
| [x] | `yY6vck8SuCY` | 2026-10-27 | 8:31 | Improving ragdolls forever |
| [x] | `X1V_VeR0h4E` | 2026-10-31 | 6:51 | Ragdolls improved by YOUR suggestions |
| [x] | `MWgUnv4TFY4` | 2021-05-04 | 2:23 | Procedural Walk System |
| [x] | `QdETstMgJO8` | 2023-04-05 | 2:50 | Procedural Animation for Humans |
| [x] | `XLxIh3jfi4o` | 2023-04-11 | 17:17 | Trigger events from Control Rig |
| [x] | `uuFWqFExlW4` | 2024-01-22 | 17:38 | Make your animations dynamic using Control Rig |
| [x] | `6NvFM-9FKl4` | 2024-03-19 | 1:34 | Control Rig for Unreal Engine 5 |
| [x] | `Y44pKSXsCeM` | 2024-11-13 | 3:57 | Physics-Based Procedural Animation |
| [x] | `6w55wodJeEc` | 2025-07-19 | 35:57 | 5.6 New Control Rig features (Physik, FBIK, Locomotor) |
| [x] | `A3y58qEUBu0` | 2025-08-09 | 1:00:38 | Step by Step Procedural Animation Tutorial |
| [x] | `7yXqfESL5qo` | 2026-01-08 | 5:45 | Procedural Animation is EASY |
| [x] | `NuEZ4NXFpdw` | 2026-01-14 | 11:51 | Align ANYTHING to surfaces |
| [x] | `E23zeX0Mttc` | 2026-01-18 | 2:22:12 | Step by step Procedural Animation, FULL TUTORIAL |
| [x] | `79nDtIwLbkk` | 2026-04-27 | 1:36 | Hybrid Animation in Unreal Engine 5 |
| [x] | `U7X3A82qgsE` | 2026-05-13 | 12:24 | Direct Mesh Control (DMC) |

### Nachtrag vom selben Tag

Was davon ist für Knorke sinnvoll? Nicht alles betrifft Animation.

| | Video | Datum | Länge | Titel |
|---|---|---|---|---|
| [x] | `i4lCE-_Uem0` | 2026-10-14 | 24:03 | Finally, A Free 3D Animation Tool That Actually Works! (It's INSANE!) (askNK) |
| [x] | `2zF9qvnuslw` | 2026-12-08 | 8:07 | Finally, A New OpenSource Physics Solver That Changes Everything! (And It's Fast) (askNK) |
| [x] | `oHx2HyyG2ds` | 2026-12-22 | 17:03 | TreeGen Studio: OpenSource & Free Professional Environment Creation Tool For All! (askNK) |
| [x] | `yzLkWgAQMsk` | 2026-11-16 | 12:06 | Character Creator 5.2: New Features Are Here & Better Than Ever! (askNK) |
| [x] | `nOGkUxzVfdg` | 2026-11-05 | 4:48 | Quixel Megascans Are FREE Again! (Everything You Need To Know) (askNK) |
| [x] | `53WPjzkt59s` | 2026-10-29 | 15:01 | Claude kann jetzt unglaubliche Videos machen! (so geht’s) (Jonas Keil) |
| [x] | `7XuwPzNAYts` | 2026-11-14 | 10:40 | How I Make Any Custom Human Animation With AI (Can It Code?) **(besonders wichtig)** |
| [x] | `n86WObMfVkU` | 2026-05-06 | 49:27 | Cascadeur: Hype vs Reality - Live Animation Test (Grant Abbitt (Gabbitt)) |

- [x] <https://actionforge.app/>: Animationsprogramm im Browser. Ziel von Manuel: **von KI erzeugte Animationen besser machen**. Den Grundteil dafür in Knorke nachbauen, nicht die Oberfläche. **Der Code wurde nicht gelesen:** Die Lizenz (`THIRD-PARTY-NOTICES.txt`) verbietet Kopieren, Zurückentwickeln und abgeleitete Werke. Übernommen sind nur Ideen aus dem Video. Die Clips darin sind von Quaternius und CC0.

## Was in die Engine kam

| Idee | Stand |
|---|---|
| Weiche Gelenke, entspannte Haltung, Schwung je Glied | erledigt, `knorke_animation::Tumble` |
| Taumeln mit Chance, sich zu fangen | erledigt, `Stroller` (`Act::Stagger`) |
| Bewegung in Zahlen für die KI | erledigt, `knorke_animation::judge` |
| Zittern glätten, Boden finden, Füße festhalten | erledigt, `smooth`, `plant`, `Library::mended` |
| Nachschwingen von Kopf, Händen, Brust | erledigt, `follow` (noch kein Spiel nutzt es) |
| Bilderbogen einer Bewegung ohne Grafikkarte | erledigt, Beispiel `motions` in `knorke-figure` |
| Ein Schlag trifft jedes nahe Ziel (Oberkörper nachdrehen) | offen, wenn ein Spiel Nahkampf bekommt |
| Schritt-Ereignis aus dem Fußkontakt (Ton, Staub) | offen |
| Flugbahn und Drehimpuls prüfen | offen |
| Wesen mit vielen Beinen | offen |
| Acht Laufrichtungen aus einem Clip | offen; vier Richtungen liegen schon als Aufnahme vor |

Messung an den 236 Standardbewegungen (echte Aufnahmen, 2026-12-26): stehender Fuß rutscht vorher im Mittel (Median) 0,5 cm, bei jeder zehnten mehr als 6,6 cm. Nach `mended` 0,0 cm, schlimmster Fall 3 cm. Die Spiele nutzen weiter die unveränderten Aufnahmen.

Probe mit einem Faustschlag, den eine KI in Blender aus Haltungen gebaut hat (2026-12-26): Füße im Boden 5,2 → 0 cm, Rutschen 4,4 → 2,4 cm. Neben der Aufnahme `fighting-right-jab` bleibt er trotzdem steif. Reparieren ersetzt keine gute Quelle.

## Erkenntnisse

### Improving ragdolls forever (`yY6vck8SuCY`, 2026-10-27)

- **Weiche Gelenkgrenzen:** Vor dem Anschlag wird das Gelenk immer steifer, statt hart anzuschlagen und zurückzuprallen.
- **Zug in die entspannte Haltung:** Jedes Gelenk will leicht zur Haltung ohne Anstrengung zurück (NASA, „neutral body posture“, Winkel aus der Zeichnung im Video). Schwächer als die Schwerkraft.
- **Schwung für Glieder:** Ein Treffer dreht zusätzlich Schultern und Beine, mit etwas Zufall. Die Beine bleiben zurück, weil die Füße am Boden standen.
- **Aktiver Sturz:** Erst wird der Oberkörper schlaff, die Beine setzen noch Schritte unter den Schwerpunkt, dann geben auch sie nach.
- **Entscheidung:** kommt in die Engine (`Tumble`, `Stroller`).

### Ragdolls improved by YOUR suggestions (`X1V_VeR0h4E`, 2026-10-31)

- Fünf Fassungen einer Explosion im Vergleich. Am besten gefällt Nummer 4: weiche Grenzen, Spannung, Schwung je Glied **und** eine Fall-Animation, zu der der Körper leicht hinzieht. Sie läuft beim Aufsteigen schneller, beim Fallen langsamer.
- Kopfschutz als Zielhaltung (Hände an den Kopf, Knie angezogen), eingeblendet nach Fallgeschwindigkeit und Abstand zum Boden. Haben wir (`cover`).
- Abfangen mit den Händen sieht bei ihm noch nicht gut aus. Sein Plan: Schrittplanung wie bei den Füßen, nur für die Hände.
- Ausgleichsschritte wirken falsch, wenn die Beine beliebig schnell sind und zu früh reagieren. Darum haben unsere Schritte eine Reaktionszeit und eine feste Dauer.
- Ausgekugelte Gelenke: technisch nur eine verschobene Grenze. **Verworfen**, passt zu keinem unserer Spiele.
- Offen: Geräusche aus der Stärke jedes Aufpralls erzeugen.

### Procedural Walk System (`MWgUnv4TFY4`, 2021) und Procedural Animation for Humans (`QdETstMgJO8`, 2023)

- Beides Werbung für Kurse, aber mit gutem Anschauungsmaterial. Laufen aus **einer** Haltung und Reglern: Schrittlänge, Hub, Wippen, Schwung von Becken und Schultern, Armschwung, Beckenneigung, Versatz der Füße.
- Der Fuß sucht sich einen **guten Platz** (Balken, Stufe), statt nur aus dem Boden geschoben zu werden. Die Bahn des Beins wird vorher geplant.
- Fußsohle und Bahn folgen der Neigung des Geländes.

### Trigger events from Control Rig (`XLxIh3jfi4o`, 2023)

- Schritt-Ereignis für Ton und Staub aus dem **Kontakt des Fußes** auslösen, nicht aus der Zeit im Clip. Sonst kommt es auf einer Kiste zu spät. Mit Sperrzeit gegen doppelte Töne.
- Der Umweg über die Skalierung eines Knochens ist nur wegen Unreal nötig, für uns hinfällig: `EventQueue`.
- Fuß nie unter den getroffenen Boden: Höhe nach unten begrenzen, plus Höhe des Knöchels.

### Make your animations dynamic (`uuFWqFExlW4`, 2024)

- **Ein Clip, viele Ziele:** Von der Brust aus die Drehung vom ursprünglichen Treffpunkt zum gewünschten Treffpunkt berechnen und auf den ganzen Oberkörper anwenden. So trifft ein Schlag oder Knopfdruck jedes nahe Ziel.
- Grenze: Bei großen Winkeln einen anderen Clip nehmen.
- Für KI-Animationen besonders wertvoll, weil sie selten genau treffen.

### Physics-Based Procedural Animation (`Y44pKSXsCeM`, 2024)

- Werfen und Fangen: Stehende Beine schieben, das schwingende Bein fängt. Landepunkt = Ruhehaltung plus Geschwindigkeit in die Zukunft, dann Strahl von oben nach unten.
- Beine paarweise über Kreuz, Dauer nach Tempo.
- Fehlerquelle: Die Bewegung des Beins verändert die Geschwindigkeit, aus der sein Ziel kommt. Abhilfe: Geschwindigkeit nur am **Rumpf** messen und dämpfen.

### 5.6 New Control Rig features (`6w55wodJeEc`, 2025)

- Reihenfolge: erst Haltung, dann IK, **zuletzt** Physik, und davon nur einen Anteil einblenden (10 bis 25 Prozent genügen oft). Umgekehrt entstehen verdrehte Gelenke.
- IK mit begrenzter Kette: Erst bewegt sich nur der Arm, der Körper folgt erst, wenn der Arm nicht mehr reicht.
- Fertige Schritt-Bausteine sollten ihre **Phase** herausgeben, damit Becken, Arme und Ton daran hängen können.

### Step by Step Procedural Animation (`A3y58qEUBu0`, 2025)

- Eine Uhr von 0 bis 1 treibt alles. Zweites Bein um 0,5 versetzt. Weg je Durchgang = 2 × Schrittweite; Tempo der Uhr = Geschwindigkeit ÷ dieser Weg. Dann rutscht nichts.
- Hub über den **Abstand Fuß–Hüfte**, nicht über die Höhe: Das Bein knickt natürlich ein.
- Becken am tiefsten, wenn die Füße weit auseinander sind, am höchsten, wenn der Fuß unter dem Körper steht.
- Folgebewegung: gleiche Kurve für Kopf, Brust, Arme, aber zeitlich versetzt und klein. Zum Einstellen erst übertreiben, dann verringern.
- Geschwindigkeit in den Raum der Figur umrechnen und über eine Feder glätten, sonst springen die Beine beim Richtungswechsel.

### Procedural Animation is EASY (`7yXqfESL5qo`, 2026)

- Drei Regeln genügen für ein Wesen: verzögerte Drehung entlang der Kette, Füße auf Kreisen mit Versatz, verzögerte Position der Hände. Ein leichtes Überschwingen gibt Gewicht.

### Align ANYTHING to surfaces (`NuEZ4NXFpdw`, 2026)

- Drehung von „oben“ zur Bodennormalen vor die Fußdrehung setzen, dann den Knöchel **um den Auftreffpunkt** drehen, nicht um sich selbst. Höchstwinkel begrenzen.

### Control Rig for UE5 (`6NvFM-9FKl4`, 2024) und Hybrid Animation (`79nDtIwLbkk`, 2026)

- Kurswerbung. Brauchbar ist die Richtung: **Clips und Berechnung mischen**, nicht eins von beiden. Beispiele: Kopf folgt einem Ziel und der Clip dreht den Körper mit; Griff an zufällige Orte; Ducken unter Hindernissen; Laufclip für andere Tempi dehnen; Übergang zwischen beliebigen Haltungen.

### Direct Mesh Control (`U7X3A82qgsE`, 2026)

- Reine Bedienung im Unreal-Editor (Körperteil anklicken statt Griffe). **Verworfen**, wir bauen keinen Editor.

### ActionForge (`i4lCE-_Uem0`, 2026-10-14, <https://actionforge.app/>)

- Freie Clips (laut Video CC0), eigene Figuren, Übertragen, Schichten, IK mit Schlüsselbildern, Überblenden.
- Spannend ist **Motion Lab**: vorhandene Bewegung über wenige Regler verändern. Haltung, Nachschwingen von Brust und Kopf, Schrittlänge, Takt, Gewicht, Seitenschwung, Armschwung, Wippen. Dazu aus einem Laufclip **acht Laufrichtungen** erzeugen und Spuren der Gelenke anzeigen.
- **Wichtigster Fund:** Neben der Figur steht ein Befund in Worten: „0,97 m/s, Schritt 1,30 m, 90 Schritte je Minute. Ein stehender Fuß rutscht 41 mm. Schritt verkürzen oder Hüfte senken.“ Genau das braucht eine KI, die Bewegung nicht sehen kann. **Umgesetzt** als `knorke_animation::judge`.
- Für KI passend: Regler mit Namen und Zahlen kann ein Agent bedienen, Schlüsselbilder von Hand kaum.

### How I Make Any Custom Human Animation With AI (`7XuwPzNAYts`, 2026-11-14, besonders wichtig)

Vergleich von vier Wegen zu einer Bewegung:

1. **Bibliothek** (Mixamo, CMU, Quaternius …): Gibt es die Bewegung, nimm sie. Echte Aufnahme, kostenlos.
2. **KI schreibt Schlüsselbilder** (Claude in Blender): wirkt wie ein Roboter. Alle Schritte gleich lang, kein Gewicht, Hüfte und Schultern fehlen.
3. **Text zu Bewegung** mit [Kimodo](https://research.nvidia.com/labs/sil/projects/kimodo) (NVIDIA): gut für Gehen und Laufen in Varianten, schlecht bei Seltenem. Der Faustschlag wurde ein Schubsen (1,0 bis 2,2 m/s Handtempo).
4. **Bild → Videogenerator (Kling) → [GEM-X](https://github.com/NVlabs/gem-x)** (NVIDIA, 77 Punkte) → übertragen: für alles, was es nirgends gibt. Vorgabe an den Videogenerator: eine feste Kamera, kein Zoom, kein Schnitt, jede Teilbewegung ausschreiben.

Lizenzen (nur Suchergebnisse und Modellkarten, Texte nicht selbst geprüft): Code beider Werkzeuge Apache 2.0, die Gewichte unter „NVIDIA Open Model License“ (Verkauf erlaubt). Ausnahme: die Fassung `Kimodo-SMPLX` ist nur für Forschung. Bandai Namco ebenfalls nur Forschung, Unreals Sammlung nur in Unreal, Cascadeur kostenlos ohne Export. Die Originale sind für NVIDIA-Karten gebaut. Kimodo läuft hier trotzdem, als [kimodo.cpp](https://github.com/localai-org/kimodo.cpp) auf der AMD-Karte (erprobt 2026-12-26): Gehen, Schleichen, Sprung und gerader Schlag gelangen, Hinken nicht. GEM-X ist geplant (Plan 17.4).

Dazu zwei Grundregeln: **Wer bewegt die Figur?** Beim Gehen und Laufen der Code (Clip auf der Stelle, Abspieltempo angepasst), bei Angriff und Sprung der Clip. Und: Figuren ohne Skelett kann **UniRig** (offene KI) automatisch mit Gelenken versehen; Kandidat für Modelle aus `mv-3dgen`, nicht ausprobiert.

Immer nötige Nacharbeit: Unterschied der Ruhehaltung (T gegen A) herausrechnen, in jedem Bild den **tiefsten Fuß auf den Boden** setzen, Zittern von Kopf und Brust **glätten**, sauber überblenden.

### Step by step Procedural Animation, FULL TUTORIAL (`E23zeX0Mttc`, 2026-01-18)

Spinne mit acht Beinen, zwei Stunden. Das Verfahren gilt für alles mit mehr als zwei Beinen:

- Je Fuß: Ort in der Welt festhalten, Ziel, Startzeit, Landezeit. Dazwischen überblenden und anheben.
- Neuer Schritt, wenn der Fuß zu weit weg ist **und** er gerade steht. Gemessen wird zum letzten **Ziel**, nicht zum Start, sonst hüpft er doppelt.
- Beine in zwei Gruppen im Wechsel (links 1, rechts 2, links 3, rechts 4 – dann die anderen). Die Entfernung bleibt als Notauslöser.
- Ziel = Ruheort + Geschwindigkeit × Zeit bis zur Landung + ein Stück voraus. Danach ein Strahl von oben nach unten.
- Hub nach der **Länge des Schritts**, nicht nach dem Tempo. Sonst rutschen die Füße beim Anhalten.
- Rumpf: zur Hälfte zur Mitte der Füße ziehen, mit Feder; Neigung nach dem Boden mitteln; Hinterleib eine zweite Feder dahinter.
- **Viele kleine Schichten** (Feder, Rauschen, Versatz) wirken lebendig. Eine einzige erkennbare Formel wirkt künstlich.
- Status: **offen**, sobald ein Spiel ein Wesen mit vielen Beinen braucht.

### Cascadeur Live-Test (`n86WObMfVkU`, 2026-05-06)

- Wenige Haltungen vorgeben, das Programm füllt dazwischen und **säubert die Füße immer am Ende**. Eine zu ruhige Haltung in der Mitte bringt die Figur zum Stehen: Eine Durchgangshaltung muss Schwung zeigen.
- **Physik als Prüfer:** In der Luft folgt der Schwerpunkt einer Wurfparabel, und der Drehimpuls bleibt. Angezogen dreht der Körper schneller, gestreckt langsamer. Ausholen und Nachfedern beim Landen gehören dazu.
- Drehungen in der Luft über Gelenkwinkel rechnen (FK), Kontakte über Orte (IK).
- Werkzeug selbst: kostenlos ohne Export, braucht jemanden, der klickt. **Verworfen** für uns. Idee „Flugbahn prüfen“ ist **offen**.

### Nicht direkt Animation

- **TreeGen Studio** (`oHx2HyyG2ds`, 2026-12-22): laut Video frei und offen, über 2000 Pflanzen, mit Varianten, Jahreszeiten und Wind, im Browser. Kandidat für Pflanzen in Szenen. Lizenz und Ausgabe nicht geprüft.
- **Character Creator 5.2** (`yzLkWgAQMsk`, 2026-11-16): kostenpflichtig. Brauchbare Idee: KI-Modell auf ein festes Grundnetz ziehen (Wrap), dann passen Skelett, Gesicht und Kleidung sofort. Betrifft die Figur, nicht die Engine.

- **NeDO** (`2zF9qvnuslw`, 2026-12-08): gelernter Löser für Stoff von NVIDIA und der TU Dalian, 110 000 Parameter, laut Seite 134 Bilder/s bei 12 700 Dreiecken. Interessant für `Cloth`, aber auf der GPU und nicht bitgleich. Nur fürs Bild denkbar. Status: beobachten.
- **Megascans wieder kostenlos** (`nOGkUxzVfdg`, 2026-11-05): gescannte Felsen, Pflanzen, Oberflächen, laut Video für jede Software. Vor Nutzung die Lizenz auf Fab selbst lesen.
- **Claude macht Videos** (`53WPjzkt59s`, 2026-10-29): Nützlich ist die Arbeitsweise: Standbilder ansehen, prüfen, nachbessern, in Schleife. Genau das braucht der Skill für Bewegungen.

