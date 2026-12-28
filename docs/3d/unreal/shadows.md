# Feinere Schatten (Paket `shadows`)

Stand 2026-12-28. Plan 17.20. Alles hier kann nur der GPU-Renderer und ist ohne Angabe aus. Die Tests stehen in
`gpu_scene3d_shadows.rs` (Vulkan und D3D12). Mit `KNORKE_LOOK=1` schreiben sie Bilder nach `target/look`.

## Schattenkanten, die mit dem Abstand weicher werden

Unreal: Contact Hardening, Shadow Map Ray Tracing, Source Angle, Source Radius.

- **Problem:** Eine Schattenkante war überall gleich weich. Am Fuß eines Pfostens wirkte sie dann zu weich oder weit weg zu hart.
- **Angabe:** `Options3d::penumbra = Some(0.53)`: so viele Grad breit steht die Sonne am Himmel (0,53 ist die echte). Bei Lampen zählt
  `PointLight::bulb` als Radius dessen, was glüht. `shadow_soft`, `point_shadow_soft` und `shadow_bias` gelten für diese Schatten nicht.
  Lampen ohne `bulb` und Flächenlicht behalten den alten Schatten.
- **Verfahren** (`scene3d_penumbra.hlsli`): 33 Blicke in die Karte suchen, was vor dem Licht steht, von einem Texel bis zur größten
  möglichen Breite in jeder Verdopplung gleich viele. Aus dem mittleren Abstand folgt die Breite der Kante (Fernando 2005, PCSS), dann
  zählen 24 gemischte Stellen auf dieser Scheibe. Jedes Texel wird mit der Tiefe verglichen, die die Fläche genau dort hat. Deshalb
  braucht es fast keinen Abstandshalter, der den Schatten vom Fuß einer Wand abschneidet. Das Muster dreht sich von Pixel zu Pixel mit
  `DitherAt` und steht still, solange nichts sich bewegt.
- **Test:** Breite der Kante (10 bis 90 % Licht) gegen die Formel für eine runde Scheibe, höchstens 20 % daneben: Sonne 1 m und 5 m
  hinter dem Pfosten, Glühbirne mit 0,1 Radius über einem Brett in drei Höhen, je für flache und runde Netze. Unter einer Sonne, die nur
  7° hoch steht, hat ein leerer Boden keine Streifen und eine Wand keinen hellen Spalt am Fuß. Beim Gleiten wandert keine Kante.
- **Grenzen:** Keine Kante wird schmaler als etwa zwei Texel der Karte. Einzelne Pixel weichen in der Kante bis zu 0,14 vom
  richtigen Licht ab, das ist ein feines Korn. Werfen zwei Dinge in verschiedener Entfernung auf dieselbe Stelle, gilt ihr mittlerer
  Abstand. Was mehr als 100 Einheiten weg ist, zählt als so weit. Was näher an der Lampe steht als ein Viertel des Weges, zählt als
  dort. Dunst, Meer, Partikel und Billboards behalten den harten Schatten.
