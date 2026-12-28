# Atemgeräusche

Die vier Ausschnitte stammen aus den öffentlich angebotenen HQ-Vorschauen auf Freesound.
Alle drei Quellen stehen unter [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).

| Datei | Quelle | Einatmen in s | Ausatmen in s |
| --- | --- | --- | --- |
| pant.pcm | [OwlStorm (Ashe Kirk), Female Breathing Heavily (2)](https://freesound.org/people/OwlStorm/sounds/151215/) | 1,30–1,69 | 1,73–2,13 |
| puff.pcm | [OwlStorm, gleiche Aufnahme](https://freesound.org/people/OwlStorm/sounds/151215/) | 2,14–2,43 | 2,48–2,91 |
| breath.pcm | [Kuroseishin, breathing_female.wav](https://freesound.org/people/Kuroseishin/sounds/95567/) | 1,94–2,43 | 2,44–2,99 |
| sigh.pcm | [SpliceSound, Woman, female, inhale, exhale, sigh, breathing.wav](https://freesound.org/people/SpliceSound/sounds/218311/) | 0,45–1,40 | 1,84–3,25 |

Mono, 48 kHz, vorzeichenbehaftetes PCM mit 16 Bit, Little Endian, ohne Header.
Die Zeitangaben beziehen sich auf die Quellen. Die Ausschnitte sind gefiltert, auf
die Dauer aus `Cue::breath_times` gebracht, im Pegel angepasst und an den Rändern
weich ausgeblendet. Zwischen beiden Teilen liegen 40 ms Stille.

## Zusätzliche Stimme

Die drei Lautvarianten stammen aus [exhaustion / sighs / woman voice acting von mvVoiceActing](https://freesound.org/people/mvVoiceActing/sounds/855463/),
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). Aus der HQ-Vorschau
wurden die erkannten Abschnitte 0,63–1,16 s, 3,78–4,13 s und 5,77–6,09 s verwendet.
Sie sind jeweils 360 ms lang. Die Stille bis zur Ausatmung fügt das Spiel beim Laden hinzu.

Für eigene freigegebene Einzelaufnahmen Python 3 und FFmpeg verwenden.
`python prepare.py aufnahme.wav neuer_ordner --takes 1 2 3` erkennt Laute anhand
der Energie in 10-ms-Fenstern, trennt sie an Pausen, filtert, passt Tempo und
Pegel an und blendet die Ränder aus. Das Programm überschreibt keine Takes.
Drei geeignete Laute zwischen 180 und 720 ms Länge auswählen. Die Ausgabe vor
dem Einbinden als `voice0.pcm` bis `voice2.pcm` anhören und die Herkunft nachtragen.
Auch eine lokale Videodatei mit isolierter Tonspur ist als Quelle möglich.
Die Erkennung trennt keine überlappenden Stimmen oder Musik.

## Längere Laute

Die Aufnahmen für die längere Ausatmung stammen aus der HQ-Vorschau von
[Woman moaning.wav von Vidrik](https://freesound.org/people/Vidrik/sounds/384214/),
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/).

| Datei | Abschnitt in der Quelle | Dauer im Spiel |
| --- | --- | --- |
| long0.pcm | 0,53–2,42 s | 1,52 s |
| long1.pcm | 7,43–8,37 s | 0,94 s |
| long2.pcm | 10,71–11,90 s | 1,19 s |

Mono mit 48 kHz, Hochpass bei 135 Hz und Tiefpass bei 9 kHz.
Die erste Aufnahme wurde mit FFmpeg `atempo` gekürzt. Alle drei haben einen
weichen Anstieg über 100 ms und klingen über 160 ms aus. Das Format entspricht
den kurzen Lauten. `prepare.py` dient weiterhin nur den kurzen Aufnahmen.
`Cue::articulation` verwendet für die langen Laute die relative Energie aus
zehn gleich langen Abschnitten je Aufnahme. Bei Austausch die Dauern in
`tone_duration` und die Energieverläufe gemeinsam aktualisieren.

## Lokale Klangbanken

In einem eigenen Arbeitsordner außerhalb des Projekts freigegebene Einzelproben
als Mono-WAV mit 48 kHz und 16 Bit ablegen. Das Präfix vor dem ersten Bindestrich
steht für die Quelle. Pro Dauer sind zwei verschiedene Quellen nötig.
Beispiele für Dateinamen und geeignete Längen sind `a-01-tone.wav` (0,4 s),
`a-02-long.wav` (1,2 s), `a-03-air.wav` (0,55 s) und optional
`a-04-hum.wav` (0,4 s). Für Quelle b entsprechend weitere Laute ergänzen.
Python mit NumPy und SciPy sowie FFmpeg im Suchpfad verwenden.

```powershell
python voicebank.py D:\Stimmen\Proben D:\Stimmen\warm --profile warm --seed 41
```

Profile sind `warm`, `klar` und `sanft`. Der Startwert bestimmt die Auswahl.
Der neue Ordner enthält sechs PCM-Dateien für die Engine, `Vorschau.wav`
und die Zuordnung der Quellen in `bank.json`. Bestehende Ordner bleiben
erhalten. Die spektrale Mischung kann erkennbare Teile einer Stimme behalten.
Proben und Ergebnisse lokal aufbewahren. Zum [Laden und Wechseln](../../../../docs/3d/touch.md#eigene-stimmen)
die Variable `KNORKE_VOICE_BANKS` setzen.

## Weichere Atemvarianten

Die Varianten verwenden dieselben oben genannten CC0-Quellen. Der erste
Ausschnitt ist die Einatmung, der zweite die Ausatmung. Die Zeiten sind
Sekunden ab Anfang der Vorschau. Die Ausschnitte sind bandbegrenzt und
an beiden Enden weich ausgeblendet. Dazwischen liegen 40 ms Stille.

| Datei | Quelle | Einatmen | Ausatmen |
| --- | --- | --- | --- |
| pant-soft.pcm | OwlStorm 151215 | 0,54–0,82 | 3,39–3,85 |
| puff-soft.pcm | OwlStorm 151215 | 3,02–3,24 | 0,10–0,49 |
| breath-soft.pcm | SpliceSound 218311 | 0,58–1,00 | 1,96–2,65 |
| breath-light.pcm | SpliceSound 218311 | 3,55–3,97 | 5,08–5,77 |
| breath-low.pcm | Kuroseishin 95567 | 0,61–1,03 | 3,55–4,24 |

Die Einatmung aus breath-soft.pcm leitet auch die lange Atempause ein.
