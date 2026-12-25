// Single hairs near the eye: from the points scene3d_hair.comp left, a ribbon that faces the eye. None is thinner than a
// pixel: the renderer draws the fewer of them for it. Tips cover only a share of their pixels (the coverage interval of
// scene3d_surface.frag, at another place for each hair, so that hairs over each other do not leave out the same).
#define SCENE3D_SMOOTH
#include "scene3d.hlsli"
#include "storage.hlsli"
#include "scene3d_hair.hlsli"
#include "scene3d_strand.hlsli"

STORAGE_BUFFER(uint4, Points, t0, space0);

cbuffer HairDraw : register(b1, space1)
{
    float4 Draw;   // points of a hair (bits), 1 = hairs shade each other, light, texture id (bits)
    float4 Soaked; // up to which height (world y), how much and slime (TakeMuch)
};

float3 At(uint i)
{
    return asfloat(STORAGE_LOAD(uint4, Points, i).xyz);
}

SurfaceOut main(uint vertexId : SV_VertexID)
{
    static const uint2 kCorners[6] = { uint2(0, 0), uint2(1, 1), uint2(0, 1), uint2(0, 0), uint2(1, 0), uint2(1, 1) };
    uint per = asuint(Draw.x);
    uint hair = vertexId / (6 * (per - 1));
    uint2 corner = kCorners[vertexId % 6];
    uint k = vertexId / 6 % (per - 1) + corner.x;
    uint i = hair * per + k;
    uint4 knot = STORAGE_LOAD(uint4, Points, i);
    float3 p = asfloat(knot.xyz);
    float share = float(k) / float(per - 1);
    float3 strand = normalize(At(k + 1 < per ? i + 1 : i) - At(k > 0 ? i - 1 : i) + float3(0.0, 1e-9, 0.0));

    SurfaceOut o = (SurfaceOut)0;
    float3 v = ToView(p);
    float3 along = float3(dot(strand, Right.xyz), dot(strand, Up.xyz), dot(strand, Forward.xyz));
    float3 across = cross(along, v);
    across /= max(length(across), 1e-9);
    float tip = saturate(4.0 * (1.02 - share));
    float width = float((knot.w >> 20) & 63u) * (0.0005 / 63.0) * tip;
    float pixel = max(v.z, Proj.w) / Proj.z;
    // what the whole piece shares is that of its first point
    uint4 root = STORAGE_LOAD(uint4, Points, i - corner.x);
    float3 seen = normalize(Eye.xyz - asfloat(root.xyz));
    bool behind = dot(UnpackNormal(root.w), seen) < -0.1;
    uint dice = hair * 2654435761u;
    uint ranks = uint(clamp(16.0 * max(tip, width / pixel), 1.0, 16.0));
    if (behind) { // as the cards, which show no back
        o.position = kCulled;
        return o;
    }
    uint first = ((dice >> 8) & 255u) * (17u - ranks) >> 8;
    o.face = float4(0.0, 0.0, first, -float(first + ranks));
    v += across * (max(width, pixel) * (float(corner.y) - 0.5));

    // root to tip down the texture
    o.uv = float2(0.5, share);
    o.texture = asuint(Draw.w);
    float bright = float(knot.w >> 26) * (2.0 / 63.0);
    o.light = Draw.z * bright * bright;
    // the hairstyle's normal; round its edge it turns back to the eye without a jump
    float3 normal = UnpackNormal(knot.w);
    float3 eye = normalize(Eye.xyz - p);
    normal -= eye * (2.0 * min(dot(normal, eye), 0.0));
    o.normal = float4(normal, 0.0);
    float3 slime;
    float much = TakeMuch(Soaked.y, slime);
    o.under = float4(slime, 1.0);
    o.strand = float4(strand, much * saturate((Soaked.x - p.y) / 0.08 + 0.5));
    o.near = Proj.w;
    o.axis = float2(Draw.y, 0.0);
    o.position = ClipPosition(v);
    return o;
}
