// The flare, first pass: the light above the threshold, as a tent over 8 x 8 pixels, so that a light that moves by a
// pixel moves smoothly in the map. Each pixel is held to the threshold by itself: a mean of a few would pass or not by
// how a small light lies among them. Very bright ones count less, else one alone would flicker.
#include "scene3d_flare.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 last = int2(FromSize()) - 1, first = 4 * int2(position.xy) - 2;
    float3 sum = 0.0;
    float say = 0.0;
    for (int k = 0; k < 64; k++) {
        int2 t = int2(k & 7, k >> 3);
        float3 c = From.Load(int3(clamp(first + t, 0, last), 0)).rgb;
        float light = max(c.r, max(c.g, c.b));
        float2 tent = 4.0 - abs(float2(t) - 3.5);
        float w = tent.x * tent.y / (1.0 + light);
        sum += w * c * saturate(4.0 * (light / Parts.x - 1.0));
        say += w;
    }
    return float4(sum / say, 1.0);
}
