// What lies before the thing in focus (`Focus::near` of look.rs), in a map of half the size: each point near the eye
// spreads over a disc, and a pixel gathers those that reach it. In alpha the share of the pixel they cover, so the
// front thins out over what is sharp behind its edge; the colour is times alpha.
#include "scene3d_lens.hlsli"

static const int kTaps = 96;

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 last = int2(Meter.xy) - 1;
    float3 sum = 0.0;
    float say = 0.0;
    for (int k = 0; k < kTaps; k++) {
        float2 off = Sharp.z * Spiral(k, kTaps);
        int2 q = clamp(int2(2.0 * position.xy + off), 0, last);
        float spread = SpreadNear(q), r = length(off);
        // the ground this tap stands for, as a share of the disc its point spreads over
        float wide = max(spread, 1.0);
        float w = InFront(spread) * saturate(spread - r + 1.0) * 2.0 * r * Sharp.z / (float(kTaps) * wide * wide);
        if (w > 0.0) {
            sum += w * Picture.Load(int3(q, 0)).rgb;
            say += w;
        }
    }
    float covered = saturate(say);
    return float4(sum * covered / max(say, 1e-6), covered);
}
