// The colour table (`Lut` of knorke-render3d). Define SCENE3D_LUT as its buffer's slot first.
#ifndef KNORKE_SCENE3D_LUT_HLSLI
#define KNORKE_SCENE3D_LUT_HLSLI

#include "common.hlsli"
#include "storage.hlsli"

// The smallest colour, w: steps a side; the largest; then the table, red fastest.
STORAGE_BUFFER(float4, LutTable, SCENE3D_LUT, space2);

float3 LutAt(int3 i, int side)
{
    return STORAGE_LOAD(float4, LutTable, 2 + i.x + side * (i.y + side * i.z)).rgb;
}

// What the table makes of the linear colour c. The cell is cut into six corners along its grey diagonal, so a grey is
// mixed from greys only. Light brighter than the table knows keeps what it has more.
float3 Graded(float3 c)
{
    float4 low = STORAGE_LOAD(float4, LutTable, 0);
    float3 high = STORAGE_LOAD(float4, LutTable, 1).rgb;
    int side = int(low.w);
    float3 at = saturate((LinearToSrgb(c) - low.rgb) / (high - low.rgb)) * (low.w - 1.0);
    int3 i = min(int3(at), side - 2);
    float3 f = at - float3(i);
    // the corners after the way along the farthest axis, then along the next
    float3 g = step(f.yzx, f.xyz), l = 1.0 - g;
    int3 first = int3(min(g, l.zxy)), second = int3(max(g, l.zxy));
    float most = max(f.x, max(f.y, f.z)), least = min(f.x, min(f.y, f.z));
    float middle = f.x + f.y + f.z - most - least;
    float3 o = (1.0 - most) * LutAt(i, side) + (most - middle) * LutAt(i + first, side)
        + (middle - least) * LutAt(i + second, side) + least * LutAt(i + 1, side);
    return SrgbToLinear(o) + max(c - SrgbToLinear(high), 0.0);
}

#endif
