// The lens (`Exposure` and `Focus` of look.rs), second pass: the finished picture, blurred where it lies behind what
// is in focus, times the factor scene3d_meter.frag found.
#include "scene3d_lens.hlsli"

// The frame's depth buffer: near / view depth, 0 = nothing drawn.
Texture2D<float> Z : register(t1, space2);
SamplerState ZPoint : register(s1, space2);
Texture2D<float4> Met : register(t2, space2);
SamplerState MetPoint : register(s2, space2);

static const int kTaps = 48;

// How far a point at pixel p spreads, in pixels: as with a real lens, more the farther behind the sharp part, to a
// limit.
float Spread(int2 p)
{
    return Sharp.z * saturate(1.0 - Sharp.y * Z.Load(int3(p, 0)) / Sharp.x);
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float3 c = Picture.Load(int3(p, 0)).rgb;
    float wide = Sharp.z > 0.0 ? Spread(p) : 0.0;
    if (wide > 0.5) {
        // taps in a sunflower's pattern; what is sharp does not run into the blur behind it
        float say = 1.0;
        for (int k = 1; k < kTaps; k++) {
            float r = wide * sqrt(float(k) / float(kTaps));
            float a = 2.3999632 * float(k);
            int2 q = clamp(p + int2(round(r * float2(cos(a), sin(a)))), 0, int2(Meter.xy) - 1);
            float w = saturate(Spread(q) - r + 1.0);
            c += w * Picture.Load(int3(q, 0)).rgb;
            say += w;
        }
        c /= say;
    }
    if (Aim.w != 0.0) {
        float e = clamp(Aim.x / exp2(Met.Load(int3(0, 0, 0)).r), Aim.y, Aim.z);
        // brighter: white stays white, and what is near it does not burn out
        c *= e / (1.0 + max(e - 1.0, 0.0) * saturate(max(c.r, max(c.g, c.b))));
    }
    return float4(c, 1.0);
}
