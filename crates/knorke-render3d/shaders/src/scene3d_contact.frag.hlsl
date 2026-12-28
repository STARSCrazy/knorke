// Contact shadows (`Options3d::contact_shadows`), first of two passes: what stands right before a surface in the light of
// the sun (r) and of the lamp that is the strongest there (g), 1 = nothing. The shadow maps miss it: a pebble is smaller
// than their texels, and their bias lifts every shadow off the foot of the thing that casts it. The pixel walks towards
// the light through the frame's depth buffer, in short steps first, and starts each at another place in every pixel of a
// 4 x 4 block; scene3d_relight.frag.hlsl takes the mean of a block.
#define SCENE3D_SURFACE t1
#define SCENE3D_INFOS t2
#define SCENE3D_POOL t3
#define SCENE3D_SRGB t4
#include "scene3d_relight.hlsli"

// 1 = lit, 0 = shaded: the light from the unit direction l, up to `far` away, on the spot of pixel p.
float Open(int2 p, Spot s, float3 l, float far, float first)
{
    int2 q;
    return 1.0 - Meet(p, s, l, far, 12, first, q);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    Spot s;
    float2 lit = 1.0;
    if (!SpotAt(p, s)) {
        return float4(lit, 0.0, 0.0);
    }
    float first = (float(kBayer4[p.y & 3][p.x & 3]) + 0.5) / 16.0;
    if (SunDir.w != 0.0) {
        lit.x = Open(p, s, -FromWorld(SunDir.xyz), Spare.x, first);
    }
    float most = 0.0;
    float3 lamp = 0.0;
    for (uint k = 0u; k < Counts.x; k++) {
        float3 to;
        float d, ndl;
        float e = Strength(LampLight(LampAt(k), s, to, d, ndl));
        if (e > most) {
            most = e;
            lamp = to;
        }
    }
    if (most > 0.0) {
        float d = length(lamp);
        lit.y = Open(p, s, FromWorld(lamp / d), min(Spare.x, d), first);
    }
    return float4(lit, 0.0, 0.0);
}
