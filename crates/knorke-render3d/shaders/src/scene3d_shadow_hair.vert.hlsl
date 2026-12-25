// Single hairs into the finer sun shadow map or that of a lamp: as scene3d_hair.vert, but a ribbon that faces the light, no thinner than a
// texel.
#include "scene3d_shadow.hlsli"
#include "storage.hlsli"

STORAGE_BUFFER(uint4, Points, t0, space0);

cbuffer HairDraw : register(b1, space1)
{
    float4 Draw; // points of a hair (bits), texels of the map, unused, texture id (bits)
    float4 Pad;
};

ShadowOut main(uint vertexId : SV_VertexID)
{
    static const uint2 kCorners[6] = { uint2(0, 0), uint2(1, 1), uint2(0, 1), uint2(0, 0), uint2(1, 0), uint2(1, 1) };
    uint per = asuint(Draw.x);
    uint2 corner = kCorners[vertexId % 6];
    uint k = vertexId / 6 % (per - 1);
    uint i = vertexId / (6 * (per - 1)) * per + k;
    float3 a = asfloat(STORAGE_LOAD(uint4, Points, i).xyz);
    float3 b = asfloat(STORAGE_LOAD(uint4, Points, i + 1).xyz);
    float3 p = corner.x == 0u ? a : b;
    float3 to = CubeFace() ? p - SunOrigin.xyz : SunFwd.xyz;
    float3 across = cross(b - a, to);
    across /= max(length(across), 1e-9);
    // the map of a cone is wider or narrower than a cube face by the length of its axes
    float half_width = CubeFace() ? max(dot(to, SunFwd.xyz), 0.0) / length(SunRight.xyz) : SunOrigin.w;
    float texel = 2.0 * half_width / Draw.y;
    ShadowOut o;
    o.uv = float2(0.5, float(k + corner.x) / float(per - 1));
    o.texture = asuint(Draw.w);
    o.position = SunClip(p + across * (texel * (float(corner.y) - 0.5)), o.depth);
    o.alpha = 1.0;
    return o;
}
