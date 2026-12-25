// Meshes (3D-2 C3, transparent ones C6): one vertex per mesh vertex. The draw carries the resolved texture and its
// scroll offset (the CPU's draw_tris adds it to every vertex); meshes always repeat their texture.
#include "scene3d.hlsli"
#include "storage.hlsli"
#include "scene3d_strand.hlsli"

// `MeshVertex` of knorke-render3d (renderer.rs).
struct MeshVertex
{
    float4 a; // x, y, z, u
    float4 b; // v, face normal xyz
};

STORAGE_BUFFER(MeshVertex, Vertices, t0, space0);

cbuffer MeshDraw : register(b1, space1)
{
    float4 Draw; // du, dv, light, texture id (bits)
#ifdef SCENE3D_SMOOTH
    float4 Soaked; // up to which height (world y), how much, what shows through (r + 256 g + 65536 b), what is worn below (3 x 5 bits)
                   // and how much shows of both (4 bits each)
#endif
};

SurfaceOut main(uint vertexId : SV_VertexID)
{
    MeshVertex v = STORAGE_LOAD(MeshVertex, Vertices, vertexId);
    SurfaceOut o;
    precise float2 uv = float2(v.a.w, v.b.x) + Draw.xy;
    o.uv = uv;
    o.texture = asuint(Draw.w) | 0x80000000u;
    o.light = Draw.z;
    float3 normal = v.b.yzw;
    float2 wear = TakeWear(normal);
    float3 strand = TakeStrand(normal);
#ifdef SCENE3D_SMOOTH
    // water climbs a little in cloth: no hard line
    float climbs = Soaked.y * saturate((Soaked.x - v.a.y) / 0.08 + 0.5);
    o.strand = float4(strand, max(climbs, wear.x));
    uint under = uint(Soaked.z);
    uint lining = uint(Soaked.w);
    float4 skin = float4(uint3(under, under >> 8, under >> 16) & 255u, float((lining >> 15) & 15u) / 15.0);
    float4 worn = float4(uint3(lining, lining >> 5, lining >> 10) & 31u, 0.0) * (255.0 / 31.0);
    // where no water hit it nobody knows what is below
    worn.w = wear.x > 0.0 ? float((lining >> 19) & 15u) / 15.0 : 0.0;
    o.under = lerp(skin, worn, wear.y);
#endif
    o.normal = float4(normal, 0.0);
    o.axis = float2(0.0, 0.0);
    float3 p = ToView(v.a.xyz);
    o.near = Proj.w;
    o.face = float4(0.0, 0.0, Target.z, -Target.w); // meshes pick per pixel, as the CPU's draw_tris
    o.position = ClipPosition(p);
    return o;
}
