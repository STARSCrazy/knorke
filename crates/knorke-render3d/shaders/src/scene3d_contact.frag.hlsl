// Contact shadows (`Options3d::contact_shadows`), first of two passes: what stands right before a surface in the light of
// the sun (r) and of the lamp that is the strongest there (g), 1 = nothing. The shadow maps miss it: a pebble is smaller
// than their texels, and their bias lifts every shadow off the foot of the thing that casts it. The pixel walks towards
// the light through the frame's depth buffer, in short steps first, and starts each at another place in every pixel of a
// 4 x 4 block; scene3d_relight.frag.hlsl takes the mean of a block.
#define SCENE3D_SURFACE t1
#include "scene3d_relight.hlsli"

static const int kSteps = 12;
// A thing is taken to be this deep behind what the picture shows of it, as a share of the reach. What stands farther
// before the ray lets the light by.
static const float kDeep = 0.5;

// 1 = lit, 0 = shaded: the light from the unit direction l, up to `far` away, on the spot of pixel p.
float Lit(int2 p, Spot s, float3 l, float far, float first)
{
    if (dot(s.n, l) <= 0.0) {
        return 1.0; // none arrives
    }
    if (l.z < 0.0) {
        far = min(far, 0.9 * (s.at.z - Proj.w) / -l.z); // the ray ends before the eye
    }
    float3 end = s.at + l * far;
    // x, y and 1 / depth change evenly over the picture
    float3 a = float3(float2(p) + 0.5, 1.0 / s.at.z);
    float3 b = float3(Proj.x + end.x * Proj.z / end.z, Proj.y - end.y * Proj.z / end.z, 1.0 / end.z);
    float pixels = length(b.xy - a.xy);
    if (!(far > 0.0) || pixels < 1.0) {
        return 1.0;
    }
    for (int k = 0; k < kSteps; k++) {
        float t = (float(k) + first) / float(kSteps);
        float3 r = lerp(a, b, max(t * t, 1.0 / pixels));
        int2 q = int2(floor(r.xy));
        float z = Deep(DepthAt(q));
        float behind = 1.0 / r.z - z;
        float3 v = Place(q, z) - s.at;
        // clearly above the spot's own face and by more than a pixel, or the face and the flat sides of a round thing
        // would shade themselves
        if (z > 0.0 && behind > 0.0 && behind < kDeep * far && dot(v, s.n) > max(s.at.z / Proj.z, 0.1 * length(v))) {
            // fades out towards the end of the reach and at the picture's edge, beyond which nothing is known
            float gone = length(float3((r.x - Proj.x) / Proj.z, (Proj.y - r.y) / Proj.z, 1.0) / r.z - s.at) / far;
            float2 edge = saturate(20.0 * min(r.xy, Reach.zw - r.xy) / Reach.zw);
            return 1.0 - saturate(3.0 - 3.0 * gone) * edge.x * edge.y;
        }
    }
    return 1.0;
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
        lit.x = Lit(p, s, -FromWorld(SunDir.xyz), Spare.x, first);
    }
    float most = 0.0;
    float3 lamp = 0.0;
    for (uint k = 0u; k < Counts.x; k++) {
        float3 to;
        float d, ndl;
        float e = Strength(LampLight(k, s, to, d, ndl));
        if (e > most) {
            most = e;
            lamp = to;
        }
    }
    if (most > 0.0) {
        float d = length(lamp);
        lit.y = Lit(p, s, FromWorld(lamp / d), min(Spare.x, d), first);
    }
    return float4(lit, 0.0, 0.0);
}
