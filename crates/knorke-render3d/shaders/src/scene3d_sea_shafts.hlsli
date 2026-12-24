// Light that the waves gather, for `scene3d_sea_under.frag` and the surface seen from below. Needs `Foam`, `FoamLinear`.
#ifndef KNORKE_SCENE3D_SEA_SHAFTS_HLSLI
#define KNORKE_SCENE3D_SEA_SHAFTS_HLSLI

// How far the lens is under water at a pixel; not above 0: it is dry there. The lens is as near as the nearest thing
// the picture shows, so what is cut off there and this meet.
float Drowned(float2 px)
{
    float high = LightForward.y + LightRight.y * ((px.x - SeaProj.x) / SeaProj.z)
        + LightUp.y * ((SeaProj.y - px.y) / SeaProj.z);
    return SeaSize.w != 0.0 ? SeaSize.z - LightEye.y - high * SeaProj.w : -1.0;
}

float Pattern(float2 xz, float width)
{
    return Foam.SampleLevel(FoamLinear, clamp(frac(xz / width), 0.5 / 512.0, 1.0 - 0.5 / 512.0), 0.0).a;
}

// How much light the waves gather at `p`: where the ray of the sun to it came through the surface.
float Gathered(float3 p, float3 l)
{
    float2 xz = p.xz + l.xz / max(l.y, 0.2) * max(Water.x - p.y, 0.0);
    float s = min(Pattern(xz + 0.11 * Finest.z, 2.9), Pattern(xz.yx - 0.13 * Finest.z, 3.7));
    return s * s;
}

// Shafts: the same light on what floats in the water, along the first metres of the view.
float3 Shafts(float3 way, float far, float3 sun, float3 l, float2 px)
{
    static const int kSteps = 10;
    float reach = min(far, 9.0);
    float start = frac(52.9829189 * frac(dot(px, float2(0.06711056, 0.00583715))));
    float sum = 0.0;
    for (int k = 0; k < kSteps; k++) {
        float t = reach * (float(k) + start) / float(kSteps);
        float3 p = LightEye.xyz + way * t;
        if (p.y < Water.x) {
            sum += Gathered(p, l) * exp(-0.35 * (Water.x - p.y) - 0.18 * t);
        }
    }
    float towards = 0.35 + 0.65 * pow(saturate(dot(way, l)), 2.0);
    return sun * float3(0.10, 0.22, 0.22) * (sum * reach / float(kSteps) * towards * 0.55);
}

#endif
