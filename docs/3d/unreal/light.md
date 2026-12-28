# Mehr und besseres Licht (Paket `light`)

Stand 2026-12-28. Plan 17.20. Alles hier kann nur der GPU-Renderer; das CPU-Licht ist eingefroren (ADR 0014). Die Tests stehen in
`gpu_scene3d_light.rs` (Vulkan und D3D12). Mit `KNORKE_LOOK=1` schreiben sie Bilder nach `target/look`.

## Sonnenschatten in mehreren Kästen

Unreal: Cascaded Shadow Maps.

- **Problem:** Es gab eine weite Schattenkarte und eine feine vor dem Auge. Dazwischen war nichts, und am Rand der feinen sprang die
  Schärfe sichtbar.
- **Angabe:** `Options3d::shadow_cascades`, 1 bis 3, nur mit `shadow_near`. 1 = wie bisher ein feiner Kasten. Die Kästen wachsen von
  `shadow_near` bis `shadow_half` immer um denselben Faktor.
- **Verfahren:** Die Karten liegen nebeneinander in einer Textur, links die weite, dann vom feinsten zum gröbsten Kasten. Jeder Punkt
  nimmt den feinsten Kasten, in dem er liegt. Im äußeren Zehntel geht dessen Schatten in den des nächsten über, nur dort liest der
  Shader zwei Karten. Flache und runde Netze machen es gleich. Jeder Kasten rückt nur um ganze Texel, damit Kanten beim Gehen stehen
  bleiben.
- **Test:** ein Lattenzaun, zu fein für die weite Karte. Drei Kästen liegen nah und in der Mitte richtig, einer nur nah. Der Übergang
  liegt genau im Randstreifen, sonst gibt es keine Zwischentöne. Beim Verschieben um 23 einzelne Pixel wandert keine Kante. Ohne
  `shadow_near` ist das Bild bitgleich, egal was `shadow_cascades` sagt.
- **Grenzen:** Jeder Kasten zeichnet alle Schattenwerfer noch einmal. Einzelhaare werfen nur in den feinsten Schatten. Dunst und Meer
  nehmen die Kästen ohne weichen Übergang.
