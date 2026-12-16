# Spiel-KI feinjustieren – Vorgehen aus dem Syndicate-Autopiloten

Stand 2026-12-16. Quelle: Syndicate `docs/autoplay.md` (alle Läufe mit Zahlen), Autopilot `revised/autopilot/autopilot.c`.

Erfahrungen aus dem Autopiloten, der *Syndicate* (1993) allein durchspielt (Missionen, Einkauf, Forschung).
Gilt für jede KI, die mit Entscheidern (Utility-AI, `sx_decider`) in einem fremden Spiel handelt.

## 1. Erst die Regeln des Spiels lesen, dann Kurven drehen
Die größten Gewinne kamen nie vom Drehen an Gewichten, sondern von einer Spielregel, die die KI nicht kannte:
- Gegner schießen erst ab 9/10 ihrer Reichweite, die eigene Waffe trifft bis zur vollen Reichweite.
- Brustpanzer halbiert jeden Treffer und heilt nach; die Uzi reicht 7 Felder, die Minigun 11.
- Der Überzeugungsstrahl wirkt ohne Augen-Implantat nur auf dem eigenen Feld.
Vorgehen: Schadens-, Reichweiten- und Sichtregeln im Quelltext oder in den Spieldaten nachlesen, bevor eine
Kurve angepasst wird. Eine falsche Annahme („nahe Schüsse treffen besser“) lässt sich mit Gewichten nicht reparieren.

## 2. Ein Lauf zum Verstehen, viele Läufe zum Messen
- **Verstehen:** einen einzelnen verlorenen Lauf mit feinem Log (alle 20 Frames, Gesundheit aller Beteiligten,
  jede Entscheidung mit Wertung und zweitbester Option) Zeile für Zeile lesen. So fiel auf, dass drei von vier
  Agenten 150 Frames lang „herangingen“ und nie schossen.
- **Messen:** Spielläufe sind chaotisch. Derselbe Spielstand ergibt je nach winziger Störung 1 oder 15 erledigte
  Gegner. Darum jede Variante mit mindestens 10 gestörten Läufen messen (hier: die KI wartet am Start 0, 8, 16 …
  72 Frames). Mit 5 Läufen waren Unterschiede unter etwa 3 Gegnern nicht von Zufall zu trennen.
- **Mehrere Kennzahlen:** Siege, Mittel der erledigten Gegner, und wie oft der Trupp früh stirbt (erster Kampf).
  Eine Änderung, die nur eine Zahl verbessert, ist verdächtig.
- Zuerst zählen, **wer zuerst stirbt und wann**. Ein Muster wie „Agent 0 stirbt in 6 von 8 Niederlagen als Erster
  um Frame 1100“ zeigt die Ursache schneller als jede Kurve.

## 3. Feste Teststände und Rückfallprüfung
- Spielstände vor jeder schwierigen Stelle aufheben (vor Mission X, vor Mission Y). Jede Änderung zuerst am
  Problemstand messen, dann an allen früheren Ständen gegenprüfen. Eine Verbesserung, die eine frühere Mission
  verschlechtert, wird nicht übernommen.
- Den Vorher-Stand mit denselben Störungen neu messen, nicht alte Zahlen aus der Doku nehmen: Spielumgebung,
  Last und Zeitgrenzen ändern sich.
- Zeitgrenzen der Testumgebung (Echtzeit) großzügig wählen: unter Last brach das Testskript Läufe ab, die im Spiel
  noch liefen. Abgebrochene Läufe zählen nicht und werden wiederholt.

## 4. Sinne statt Sonderregeln
- Keine Regel „wenn Mission X, dann Y“. Fehlt der KI Wissen, bekommt sie einen neuen Sinn, den auch ein Spieler hat:
  „Trifft mein Schuss?“ (Schusslinie des Spiels), „Kommt der Gegner auf mich zu?“, „Wo ist eine erreichbare
  Stelle auf der Ebene des Ziels?“.
- Der Sinn kommt vom Host (das Spiel kennt Wände und Ebenen), die Entscheidung bleibt in der KI.
- Ein Sinn, den der Host liefern kann, schlägt jeden Schätzer in der KI: eine Beobachtung „48 Frames Feuer ohne
  Schaden“ half wenig, die echte Schusslinie des Spiels viel.

## 5. Entscheider-Muster, die sich bewährt haben
- **Schießen oder herangehen:** Ziel in Reichweite, Schusslinie frei, Ziel kann zurückschießen → schießen.
  Herangehen nur, wenn es außer Reichweite ist oder die Linie blockiert. (Datei 22: 0 → 2 von 10 gewonnen.)
  In Knorke: `knorke_ai::memory::engage` (mit `Shot` vom Host und `Engage::Fire/CloseIn/Either`).
- **Gemeinsames Ziel und gemeinsames Vorrücken** (`sx_focus`, `sx_pace`) bleiben die Grundlage im Trupp.
- **Niemand geht allein voraus:** Wer einem Ziel, das zurückschießen kann, deutlich näher ist als die Mitte der
  Gruppe, geht nicht weiter heran. Sonst trifft die schnellste Einheit allein auf die Gegner und stirbt zuerst.
  Als Filter bauen (Kandidat fällt weg), nicht als Bewertung. (Datei 22: 2 → 5 von 10.)
- **Wer schießt, ist zuerst dran:** Das gemeinsame Ziel nur unter den Gegnern wählen, die gerade schussbereit in
  Reichweite sind, solange es solche gibt. Ein „festgehaltenes“ Ziel ohne gezogene Waffe kostet sonst die Gruppe.
  (Datei 22: 5 → 7 von 10.)

## 6. Was nicht half (und warum man es trotzdem aufschreibt)
- Stehen bleiben, wenn Gegner anrücken: Die Gegner kamen, aber der Trupp stand dann mitten in ihrer Reichweite.
- Zurückweichen auf Abstand (Kiten): Gegner sind gleich schnell, Zurückweichen kostet Schusszeit.
- Angeschlagene Ziele zuerst: kein messbarer Gewinn.
- Schutz vor Feuerkraft kaufen: Uzi-Agenten waren den Minigun-Gegnern unterlegen (Reichweite schlägt Panzer).
- Zu einer erreichbaren Stelle auf der Ebene des Ziels gehen: die Gehprüfung des Spiels fand von dort keinen Weg
  nach unten; das Problem war die Karte (fehlender Weg), nicht die Entscheidung.
Jede verworfene Idee mit Zahlen festhalten, sonst wird sie später noch einmal versucht.

## 7. Werkzeuge
- Zusammenfassung je Lauf als JSON-Zeile (Ergebnis, Frames, Überlebende, erledigte Gegner, Festhänger).
- Ein Testschalter, der die KI am Start N Frames warten lässt (Störung für chaotische Läufe).
- Ein Testschalter für die Reihenfolge (hier: welches Land zuerst), um jede Stelle einzeln zu messen.
- Ein Stapel-Skript: Variante × Störungen parallel, Ergebnis als Tabelle.

## 8. Ablauf in Kürze
1. Problem-Mission wählen, Spielstand davor sichern.
2. Vorher-Stand mit 10 Störungen messen (Siege, Mittel, frühe Tode).
3. Einen verlorenen Lauf mit feinem Log lesen; die Stelle finden, an der die KI etwas tut, was ein Spieler nie täte.
4. Die Spielregel dazu im Code nachlesen. Fehlt der KI ein Sinn, ihn vom Host holen.
5. Eine Änderung, wieder 10 Läufe. Nur übernehmen, was klar über dem Zufall liegt.
6. Frühere Missionen und die Kampagne von vorn gegenprüfen.
7. Behaltenes und Verworfenes mit Zahlen aufschreiben; Allgemeines nach Knorke, Spielregeln bleiben im Spiel.
