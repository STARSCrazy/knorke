// Meshes (3D-2 C3, transparent ones C6): one vertex per mesh vertex. The draw carries the resolved texture and its
// scroll offset (the CPU's draw_tris adds it to every vertex); meshes always repeat their texture.
#include "scene3d.hlsli"
#include "storage.hlsli"
#include "scene3d_strand.hlsli"
#ifdef SCENE3D_CROWD
#include "scene3d_crowd.hlsli"
#endif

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
    float4 Soaked; // up to which height (world y), how much and slime (TakeMuch), what shows through (r + 256 g + 65536 b), what is worn below (3 x 5 bits)
                   // and how much shows of both (4 bits each)
    float4 CheekL; // world position, flush
    float4 CheekR; // world position, perspiration
    float4 Pupil;  // dilation in x
#endif
};

#ifdef SCENE3D_CROWD
SurfaceOut main(uint vertexId : SV_VertexID, uint instance : SV_InstanceID)
#else
SurfaceOut main(uint vertexId : SV_VertexID)
#endif
{
    MeshVertex v = STORAGE_LOAD(MeshVertex, Vertices, vertexId);
    SurfaceOut o;
#ifdef SCENE3D_CROWD
    Place place = STORAGE_LOAD(Place, Places, instance);
    Stand(place, v.a.xyz, v.b.yzw);
    o.tint = place.tint.rgb;
#endif
    precise float2 uv = float2(v.a.w, v.b.x) + Draw.xy;
    o.uv = uv;
    o.texture = asuint(Draw.w) | 0x80000000u;
    o.light = Draw.z;
    float3 normal = v.b.yzw;
    float2 crease = TakeCrease(normal);
    float2 wear = TakeWear(normal);
    float3 strand = TakeStrand(normal);
#ifdef SCENE3D_SMOOTH
    // water climbs a little in cloth: no hard line
    float3 slime;
    float much = TakeMuch(Soaked.y, slime);
    float climbs = much * saturate((Soaked.x - v.a.y) / 0.08 + 0.5);
    float wet = abs(climbs) > abs(wear.x) ? climbs : wear.x;
    o.strand = float4(strand, wet);
    uint under = uint(Soaked.z);
    uint lining = uint(Soaked.w);
    float4 skin = float4(uint3(under, under >> 8, under >> 16) & 255u, float((lining >> 15) & 15u) / 15.0);
    float4 worn = float4(uint3(lining, lining >> 5, lining >> 10) & 31u, 0.0) * (255.0 / 31.0);
    // where no water hit it nobody knows what is below
    worn.w = wear.x > 0.0 ? float((lining >> 19) & 15u) / 15.0 : 0.0;
    // also beside the slime, or its rim takes the colour of the skin
    o.under = wet < 0.0 || (wet == 0.0 && any(slime > 0.0)) ? float4(slime, 1.0) : lerp(skin, worn, wear.y);
    if (wet == 0.0 && crease.x > 0.0) {
        o.under = float4(crease.x, 0.0, 0.0, -crease.y);
    }
#endif
    o.normal = float4(normal, 0.0);
    o.axis = float2(0.0, 0.0);
#ifdef SCENE3D_SMOOTH
    // Normal.w is unused for smooth meshes. Interpolate the mask with the skin,
    // then clear it before lighting (the billboard flag for other surfaces).
    if (CheekL.w > 0.0 || CheekR.w > 0.0) {
        float d = min(length(v.a.xyz - CheekL.xyz), length(v.a.xyz - CheekR.xyz));
        o.normal.w = saturate(CheekL.w) * (1.0 - smoothstep(0.008, 0.048, d));
        float film = saturate(CheekR.w) * (1.0 - smoothstep(0.044, 0.12, d));
        if (wet >= 0.0) o.strand.w = max(wet, film);
    }
    o.axis.y = saturate(Pupil.x);
#endif
    float3 p = ToView(v.a.xyz);
    o.near = Proj.w;
    o.face = float4(0.0, 0.0, Target.z, -Target.w); // meshes pick per pixel, as the CPU's draw_tris
    o.position = ClipPosition(p);
#ifdef SCENE3D_CROWD
    float shown = Shown(place, Eye.xyz + Forward.xyz * Forward.w);
    if (shown < 16.0) {
        o.face.zw = float2(0.0, -shown);
        o.position = shown > 0.0 ? o.position : kCulled;
    }
#endif
    return o;
}
