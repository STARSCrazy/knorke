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
    int2 first = (p + kCoarse / 2) / kCoarse - 2;
    float3 color = 0.0;
    float hidden = 0.0, say = 0.0;
    for (int k = 0; k < 16; k++) {
        int2 t = clamp(first + int2(k & 3, k >> 2), 0, last);
        float w = max(1.0 - 8.0 * abs(DepthOf(PixelOf(t)) - z) / z, 1e-3);
        float4 mist = Map.Load(int3(t, 0));
        color += mist.rgb * (mist.a * w);
        hidden += mist.a * w;
        say += w;
    }
    return float4(color / max(hidden, 1e-6), hidden / say);
}
