// A band through points (`Ribbon` of knorke-scene3d) that turns its flat side to the eye.
#include "scene3d.hlsli"
#include "scene3d_swarm.hlsli"
#include "storage.hlsli"

struct RibbonPoint
{
    float4 at;    // xyz, width
    float4 color; // linear rgb and opacity
};

STORAGE_BUFFER(RibbonPoint, RibbonPoints, t0, space0);

cbuffer RibbonDraw : register(b1, space1)
{
    uint4 Band;  // first point, how many, texture, 1 = additive
    float4 Soft; // distance it fades over before a surface
};

SwarmOut main(uint vertexId : SV_VertexID)
{
    static const uint2 kCorner[6] = { uint2(0u, 0u), uint2(1u, 0u), uint2(1u, 1u),
                                      uint2(0u, 0u), uint2(1u, 1u), uint2(0u, 1u) };
    uint2 corner = kCorner[vertexId % 6u];
    uint k = vertexId / 6u + corner.x;
    RibbonPoint p = STORAGE_LOAD(RibbonPoint, RibbonPoints, Band.x + k);
    float3 before = STORAGE_LOAD(RibbonPoint, RibbonPoints, Band.x + max(k, 1u) - 1u).at.xyz;
    float3 after = STORAGE_LOAD(RibbonPoint, RibbonPoints, Band.x + min(k + 1u, Band.y - 1u)).at.xyz;
    float3 side = cross(after - before, p.at.xyz - Eye.xyz);
    // no narrower than a pixel, and paler for it
    float pixel = max(ToView(p.at.xyz).z, Proj.w) / Proj.z;
    float wide = max(p.at.w, pixel);
    SwarmOut o;
    o.uv = float2(float(k) / float(Band.y - 1u), float(corner.y));
    o.frame = float4(0.0, 0.0, 1.0, 1.0);
    o.texture = Band.z;
    o.look = float4(Band.w, Soft.x, 1.0, 0.0);
    o.color = float4(p.color.rgb, p.color.a * p.at.w / wide);
    o.position = ClipPosition(ToView(p.at.xyz + side * ((float(corner.y) - 0.5) * wide / max(length(side), 1e-9))));
    return o;
}
