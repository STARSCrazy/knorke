// Upscaling, second of two passes: takes some of the four neighbours away from each pixel, as much as leaves it within
// their range. Where there is no contrast nothing changes, and no edge gets a bright or dark seam.
#include "scene3d_upscale.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 p = int2(position.xy);
    float3 e = Texel(p, Size.zw);
    float3 b = Texel(p - int2(0, 1), Size.zw), h = Texel(p + int2(0, 1), Size.zw);
    float3 d = Texel(p - int2(1, 0), Size.zw), f = Texel(p + int2(1, 0), Size.zw);
    float3 low = min(min(b, d), min(f, h)), high = max(max(b, d), max(f, h));
    // light may be brighter than 1
    float white = max(max(max(high.r, e.r), max(high.g, e.g)), max(max(high.b, e.b), 1.0));
    float3 dark = min(low, e) / max(4.0 * high, 1e-6);
    float3 bright = (white - max(high, e)) / min(4.0 * low - 4.0 * white, -1e-6);
    float3 most = max(-dark, bright);
    float lobe = How.x * max(-0.1875, min(max(most.r, max(most.g, most.b)), 0.0));
    float3 o = (lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0);
    o = clamp(o, min(low, e), max(high, e));
    return float4(o * o, 1.0);
}
