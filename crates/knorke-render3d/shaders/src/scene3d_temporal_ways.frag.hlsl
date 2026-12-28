// The ways of what moves by itself, as large as the full picture and for the open shutter, out of the map that
// `scene3d_temporal.frag` reads. The depth beside it is of the same sample.
#include "scene3d_motion.hlsli"

Texture2D<float2> Ways : register(t0, space2);
SamplerState WaysPoint : register(s0, space2);

float2 main(float4 position : SV_Position) : SV_Target0
{
    uint w, h;
    Ways.GetDimensions(w, h);
    int2 q = clamp(int2(position.xy * Raster.z + Raster.xy), 0, int2(w, h) - 1);
    float2 way = Ways.Load(int3(q, 0));
    return way.x < kNobody ? Bounded(Last.w * way) : way;
}
