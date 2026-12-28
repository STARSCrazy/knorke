// The pattern of the clouds (scene3d_clouds.frag.hlsl): a cube of kCube texels a side that repeats, its slices side by
// side in one texture. After Schneider, "The Real-Time Volumetric Cloudscapes of Horizon Zero Dawn" (SIGGRAPH 2015).
// r: heaps, torn by smooth noise; g, b: small heaps and smaller ones; a: smooth noise for where clouds are at all.
#include "scene3d_clouds.hlsli"

float3 Random(int3 cell, int period)
{
    uint3 u = uint3((cell % period + period) % period);
    uint h = (u.x | (u.y << 8) | (u.z << 16)) + uint(period) * 7919u;
    uint3 v = h * uint3(747796405u, 1597334677u, 3812015801u) + 2891336453u;
    v = ((v >> ((v >> 28) + 4u)) ^ v) * 277803737u;
    return float3(((v >> 22) ^ v) & 0xffffffu) / 16777216.0;
}

// 1 in the middle of a heap, 0 between them; `cells` of them along the cube.
float Heaps(float3 p, int cells)
{
    p *= float(cells);
    int3 c = int3(floor(p));
    float least = 1.0;
    for (int k = 0; k < 27; k++) {
        int3 at = c + int3(k % 3, k / 3 % 3, k / 9) - 1;
        float3 way = float3(at) + Random(at, cells) - p;
        least = min(least, dot(way, way));
    }
    return 1.0 - sqrt(least);
}

float HeapsInHeaps(float3 p, int cells)
{
    return saturate(0.625 * Heaps(p, cells) + 0.25 * Heaps(p, 2 * cells) + 0.125 * Heaps(p, 4 * cells));
}

// Smooth noise around 0.
float Smooth(float3 p, int cells)
{
    p *= float(cells);
    int3 c = int3(floor(p));
    float3 f = p - floor(p);
    float3 s = f * f * f * (f * (6.0 * f - 15.0) + 10.0);
    float sum = 0.0;
    for (int k = 0; k < 8; k++) {
        int3 corner = int3(k & 1, k >> 1 & 1, k >> 2);
        float3 lean = 2.0 * Random(c + corner, cells) - 1.0;
        float3 share = lerp(1.0 - s, s, float3(corner));
        sum += share.x * share.y * share.z * dot(lean, f - float3(corner));
    }
    return sum;
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 at = int2(position.xy);
    int2 slice = at / kCell3;
    // the rim holds the texels of the other side
    float3 p = (float3(at - slice * kCell3 - 1, slice.y * kSlices + slice.x) + 0.5) / float(kCube);
    float smooth_ = 0.0;
    float by = 1.0;
    for (int cells = 4; cells <= 16; cells *= 2) {
        smooth_ += by * Smooth(p, cells);
        by *= 0.5;
    }
    float torn = saturate(0.5 + 0.8 * smooth_);
    float heaps = HeapsInHeaps(p, 4);
    // smooth noise with the heaps as its floor, spread over 0..1
    float body = saturate((lerp(heaps, 1.0, torn) - 0.5) / 0.42);
    float2 small = saturate((float2(HeapsInHeaps(p, 6), HeapsInHeaps(p, 12)) - 0.25) / 0.47);
    return float4(body, small, saturate(0.5 + 1.1 * Smooth(p, 3) + 0.4 * Smooth(p, 7)));
}
