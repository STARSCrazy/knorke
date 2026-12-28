// Mist in the light (`Mist` of look.rs), second pass: lays the coarse map of scene3d_mist.frag over the picture, drawn
// with alpha blending into its RGB. A pixel takes the mean of the 4 x 4 texels around it, one of each start of the
// steps, those at another depth counting less and less: else the mist behind a figure would run over its edge.
#include "scene3d_mist.hlsli"

Texture2D<float4> Map : register(t1, space2);
SamplerState MapPoint : register(s1, space2);

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float z = DepthOf(p);
    int2 last = (int2(Grain.xy) + kCoarse - 1) / kCoarse - 1;
#ifdef SCENE3D_SMOOTH_LAY
    float2 at = float2(p - kCoarse / 2) / float(kCoarse);
#ifdef SCENE3D_CLOUD_LAY
    // the near ones of them count most (a cubic B-spline): a cloud has sharp rims, and its steps show little
    const int side = 4;
    int2 first = int2(floor(at)) - 1;
    float2 f = at - floor(at);
    float2 g = 1.0 - f;
    float2 share[side] = { g * g * g, 4.0 - 6.0 * f * f + 3.0 * f * f * f, 4.0 - 6.0 * g * g + 3.0 * g * g * g, f * f * f };
#else
    // the same square of 4 x 4 texels, but it goes on with the pixel: of the outer texels a part each
    const int side = 5;
    at -= 1.5;
    int2 first = int2(floor(at));
    float2 part = at - floor(at);
    float2 share[side] = { 1.0 - part, (float2)1.0, (float2)1.0, (float2)1.0, part };
#endif
#else
    const int side = 4;
    int2 first = (p + kCoarse / 2) / kCoarse - 2;
#endif
    float3 color = 0.0;
    float hidden = 0.0, say = 0.0;
    for (int k = 0; k < side * side; k++) {
        int2 step_ = int2(k % side, k / side);
        int2 t = clamp(first + step_, 0, last);
        float off = abs(DepthOf(PixelOf(t)) - z) / z;
        float w = max(1.0 - 8.0 * off, 1e-3);
#ifdef SCENE3D_SMOOTH_LAY
        // where none is as far, as on flat land near the horizon, the nearest: else the clouds of the sky lie on it
        w /= 1.0 + off * off;
        w *= share[step_.x].x * share[step_.y].y;
#endif
        float4 mist = Map.Load(int3(t, 0));
        color += mist.rgb * (mist.a * w);
        hidden += mist.a * w;
        say += w;
    }
    return float4(color / max(hidden, 1e-6), hidden / say);
}
