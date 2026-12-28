// The longest way of each block of the map of the ways, 0 where nothing moves by itself; and of each block of those.
#define MOTION_REGISTER register(b1, space3)
#include "scene3d_motion.hlsli"

Texture2D<float2> Ways : register(t0, space2);
SamplerState WaysPoint : register(s0, space2);

cbuffer Block : register(b0, space3)
{
    int4 Side; // pixels in x
};

float2 main(float4 position : SV_Position) : SV_Target0
{
    uint w, h;
    Ways.GetDimensions(w, h);
    int2 from = int2(position.xy) * Side.x;
    int2 to = min(from + Side.x, int2(w, h));
    float2 longest = 0.0;
    for (int y = from.y; y < to.y; y++) {
        for (int x = from.x; x < to.x; x++) {
            float2 way = Ways.Load(int3(x, y, 0));
            if (way.x < kNobody && dot(way, way) > dot(longest, longest)) {
                longest = way;
            }
        }
    }
    return longest;
}
