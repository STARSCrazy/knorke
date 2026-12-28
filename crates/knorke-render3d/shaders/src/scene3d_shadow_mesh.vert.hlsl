// Meshes into the sun shadow map (3D-3 C2): the resolved texture and scroll offset of the draw, repeated, as the
// CPU's draw_tris records its casters, with the caster alpha of the draw (C4).
#include "scene3d_shadow.hlsli"
#include "storage.hlsli"
#ifdef SCENE3D_CROWD
#include "scene3d_crowd.hlsli"
#endif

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

#ifdef SCENE3D_CROWD
ShadowOut main(uint vertexId : SV_VertexID, uint instance : SV_InstanceID)
#else
ShadowOut main(uint vertexId : SV_VertexID)
#endif
{
    MeshVertex v = STORAGE_LOAD(MeshVertex, Vertices, vertexId + asuint(Page.w));
#ifdef SCENE3D_CROWD
    Stand(STORAGE_LOAD(Place, Places, instance), v.a.xyz, v.b.yzw);
#endif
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
