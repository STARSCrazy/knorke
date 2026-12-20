// Meshes into the sun shadow map (3D-3 C2): the resolved texture and scroll offset of the draw, repeated, as the
// CPU's draw_tris records its casters, with the caster alpha of the draw (C4).
#include "scene3d_shadow.hlsli"
#include "storage.hlsli"

struct MeshVertex
{
    float4 a; // x, y, z, u
    float4 b; // v, face normal xyz
};

STORAGE_BUFFER(MeshVertex, Vertices, t0, space0);

cbuffer MeshDraw : register(b1, space1)
{
    float4 Draw; // du, dv, caster alpha, texture id (bits)
    float4 Page; // translation xyz, first vertex (bits), all zero for ordinary meshes
};

ShadowOut main(uint vertexId : SV_VertexID)
{
    MeshVertex v = STORAGE_LOAD(MeshVertex, Vertices, vertexId + asuint(Page.w));
    ShadowOut o;
    precise float2 uv = float2(v.a.w, v.b.x) + Draw.xy;
    o.uv = uv;
    o.texture = asuint(Draw.w) | 0x80000000u;
    float depth;
    o.position = SunClip(v.a.xyz + Page.xyz, depth);
    o.depth = depth;
    o.alpha = Draw.z;
    return o;
}
