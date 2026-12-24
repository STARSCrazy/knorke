// Exposure (`Exposure` of look.rs), first of two passes: how bright the picture is, as the mean of the logarithm over
// 32 x 32 spots, those in the middle counting more. One pixel, blended over what it held before by the share of the
// way the eye adapts in this frame.
#include "scene3d_lens.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    float sum = 0.0, say = 0.0;
    for (int k = 0; k < 1024; k++) {
        float2 at = (float2(k & 31, k >> 5) + 0.5) / 32.0;
        float2 off = 2.0 * at - 1.0;
        float w = 1.0 - 0.4 * dot(off, off);
        float3 c = Picture.Load(int3(at * Meter.xy, 0)).rgb;
        sum += w * log2(dot(c, kLuma) + 1e-3);
        say += w;
    }
    return float4((sum / say).xxx, Meter.z);
}
