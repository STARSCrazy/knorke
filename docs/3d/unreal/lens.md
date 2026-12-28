# Was mit dem fertigen Bild geschieht

Paket `lens` der Arbeitsliste aus [Plan 17.20](../../plan.md#1720-grafik-arbeitsliste-aus-der-unreal-liste-2026-12-21). Aufbau wie [3D-3 C16 bis C22](../3d-3-gpu-licht.md). Alles gibt es nur auf der GPU, und ohne Angabe kostet es nichts: kein Durchgang, keine Karte, dasselbe Bild.

**Die Kette** (`renderer/after.rs`): Nach den durchsichtigen Flächen läuft das Bild durch eine Reihe von Durchgängen. Jeder liest, was der vor ihm geschrieben hat; dafür genügen zwei Bilder in voller Größe, bei nur einem Durchgang eines. Der letzte schreibt in das Ziel des Hosts oder in das Bild des Look-Passes, der danach Palette und Konturen zeichnet.

## Glatte Kanten

Stand 2026-12-28.

- **Angabe:** `Options3d::smooth_edges = true`.
- **Verfahren** (`scene3d_edges.frag`, nach der Idee von FXAA 3.11): Ein Pixel mit Helligkeitssprung sucht entlang der Kante bis zu 32 Pixel weit in beide Richtungen nach der nächsten Stufe. Daraus folgt, wie viel von der anderen Seite in ihn gehört. Einzelne helle Pixel und dünne Linien werden zusätzlich etwas gemildert.
- **Hart bleiben** Palette (`quantize` mit Palette schaltet es ab) und Konturen, denn die zeichnet erst der Look-Pass.
- **Test** (`a_slanted_edge_loses_its_steps_and_nothing_else_changes`, Vulkan und D3D12): Die aus den Mischpixeln berechnete Lage einer schrägen Kante liegt im Mittel weniger als 0,4-mal so weit daneben wie ohne. Ab zwei Pixeln neben der Kante ist das Bild bitgleich.
- **Grenzen:** Es kennt nur das fertige Bild. Was kleiner als ein Pixel ist, flimmert in Bewegung weiter, und feine Texturen verlieren eine Spur Schärfe. An Ecken werden gerade Kanten etwas weicher.
