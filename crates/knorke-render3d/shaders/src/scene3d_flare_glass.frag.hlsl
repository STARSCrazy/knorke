// The flare, last pass: what the glass makes of the spread light. The glow lies where the light is; ghosts are its
// images scaled through the middle of the picture; the halo is a ring around the middle, open towards the side the
// light is not on; dirt shows by the glow on it.
#include "scene3d_flare.hlsli"

// Each ghost: how far from the middle the light is that shows here (below 0 = on the other side), and its tint.
static const int kGhosts = 5;
static const float4 kGhost[kGhosts] = {
    float4(1.0, 0.55, 0.3, -2.3),
    float4(0.35, 0.9, 0.6, -1.25),
    float4(0.4, 0.55, 1.0, 1.7),
    float4(0.8, 0.45, 1.0, -0.7),
    float4(0.5, 0.9, 1.0, -4.0),
};
// Radius of the halo, in heights of the picture.
static const float kRing = 0.42;

// The light at `at` (0..1), fading out towards the picture's edge.
float3 LightAt(float2 at)
{
    float2 inside = saturate(8.0 * (0.5 - abs(at - 0.5)));
    return inside.x * inside.y * From.SampleLevel(FromLinear, at, 0).rgb;
}

// The light where `off` from the middle points, red drawn a little larger than blue.
float3 Parted(float2 off, float2 apart)
{
    return float3(LightAt(0.5 + off - apart).r, LightAt(0.5 + off).g, LightAt(0.5 + off + apart).b);
}

float Hash(float2 p)
{
    uint2 q = uint2(int2(p));
    uint h = (q.x * 1597334677u) ^ (q.y * 3812015801u);
    h = (h ^ (h >> 15)) * 2246822519u;
    return float((h ^ (h >> 13)) & 0xffffffu) / 16777216.0;
}

float Smear(float2 p)
{
    float2 i = floor(p), f = p - i;
    f = f * f * (3.0 - 2.0 * f);
    float2 e = float2(1.0, 0.0);
    return lerp(lerp(Hash(i), Hash(i + e.xy), f.x), lerp(Hash(i + e.yx), Hash(i + e.xx), f.x), f.y);
}

// How dirty the glass is at `at` (heights of the picture): wiped smears, and specks of dust in a loose grid.
float Dirt(float2 at)
{
    float2 wiped = float2(at.x + 0.6 * at.y, at.y - 0.3 * at.x);
    float dirt = smoothstep(0.45, 0.9, 0.6 * Smear(wiped * float2(3.0, 9.0)) + 0.4 * Smear(wiped * float2(9.0, 31.0)));
    for (int layer = 0; layer < 2; layer++) {
        float2 p = at * (layer == 0 ? 9.0 : 23.0) + 40.0 * float(layer);
        float2 cell = floor(p);
        float size = 0.08 + 0.3 * Hash(cell + 7.0);
        float2 middle = lerp(size, 1.0 - size, float2(Hash(cell + 100.0), Hash(cell + 200.0)));
        float speck = 1.0 - smoothstep(0.6 * size, size, length(p - cell - middle));
        dirt += speck * step(0.55, Hash(cell)) * Hash(cell + 300.0);
    }
    return dirt;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    float2 at = position.xy / FromSize();
    float2 off = at - 0.5;
    float3 glow = From.SampleLevel(FromLinear, at, 0).rgb;
    float3 c = Parts.y * glow;
    if (Glass.x > 0.0 && any(glow > 1e-4)) {
        c += Parts.y * Glass.x * glow * Dirt(at * float2(Glass.y, 1.0));
    }
    if (Parts.z > 0.0) {
        for (int k = 0; k < kGhosts; k++) {
            float2 there = off * kGhost[k].w;
            c += Parts.z * kGhost[k].rgb * Parted(there, 0.03 * there);
        }
    }
    if (Parts.w > 0.0) {
        float2 round = float2(Glass.y, 1.0);
        float2 way = off * round / max(length(off * round), 1e-4);
        c += Parts.w * Parted(off - kRing * way / round, 0.02 * way / round);
    }
    return float4(c, 1.0);
}
