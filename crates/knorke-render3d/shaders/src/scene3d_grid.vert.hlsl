// Grid quads (3D-2 C3), sprite faces (C4) and transparent faces (C6, one draw each in depth order): six vertices
// per quad, split [0,1,2] [0,2,3] as the CPU's draw_quad. The quad's texture id is resolved through the frame's
// material table (animation frame, scroll offset), so a chunk is not uploaded again when only time moves.
#include "scene3d.hlsli"
#include "storage.hlsli"

// `GridQuad` of knorke-render3d (grid_chunks.rs).
struct GridQuad
{
    float4 p[4]; // corner xyz, u
    float4 v;    // v of the four corners
    float4 m;    // light, texture id (bits; bit 31 = repeat), column centre x and z (a billboard's axis)
    float4 n;    // front normal xyz, 1 = billboard sprite
};

// `Material` of knorke-render3d (material.rs), one per texture id.
struct Material
{
    uint4 m; // texture id to sample, du, dv (float bits), 1 = scrolls
};

STORAGE_BUFFER(GridQuad, Quads, t0, space0);
STORAGE_BUFFER(Material, Materials, t1, space0);

cbuffer GridDraw : register(b1, space1)
{
    float4 Eye2;  // eye x and z (as View), farthest column distance drawn (infinity = no limit),
                  // number of materials (bits)
    uint4 First;  // x: first quad of the draw (sprites share one buffer; SV_VertexID starts at 0 on every
                  // backend only without a first vertex, so the offset comes here)
};

static const uint kCorner[6] = { 0u, 1u, 2u, 0u, 2u, 3u };

SurfaceOut main(uint vertexId : SV_VertexID)
{
    GridQuad q = STORAGE_LOAD(GridQuad, Quads, First.x + vertexId / 6u);
    uint corner = kCorner[vertexId % 6u];
    SurfaceOut o;
    uint tex = asuint(q.m.y);
    // an id without a texture draws nothing, as on the CPU (the table holds at least one entry); bit 30 only
    // keeps a back face out of the shadow map
    bool known = (tex & 0x3fffffffu) < asuint(Eye2.w);
    uint id = known ? (tex & 0x3fffffffu) : 0u;
    Material mat = STORAGE_LOAD(Material, Materials, id);
    float2 uv = float2(q.p[corner].w, q.v[corner]);
    uint repeat = tex & 0x80000000u;
    if (mat.m.w != 0u) {
        // a scrolling face repeats (Textures::resolve_quad)
        precise float2 shifted = uv + float2(asfloat(mat.m.y), asfloat(mat.m.z));
        uv = shifted;
        repeat = 0x80000000u;
    }
    o.uv = uv;
    o.texture = mat.m.x | repeat;
    o.light = q.m.x;
    o.normal = q.n;
    o.axis = q.m.zw;
    float3 p = ToView(q.p[corner].xyz);
    o.near = Proj.w;
    // the face's level inputs as the CPU's draw_quad: centre depth (at least near), first edge, its |du|
    precise float3 centre = (q.p[0].xyz + q.p[1].xyz + q.p[2].xyz + q.p[3].xyz) * 0.25;
    precise float3 edge = q.p[1].xyz - q.p[0].xyz;
    precise float len = sqrt(edge.x * edge.x + edge.y * edge.y + edge.z * edge.z);
    // unshifted u: a scrolling face repeats and then picks per pixel, as on the CPU
    precise float du = abs(q.p[1].w - q.p[0].w);
    o.face = float4(du, len, max(ToView(centre).z, Proj.w), Proj.z);
    // draw distance per column, as the CPU grid loop
    precise float cx = q.m.z - Eye2.x;
    precise float cz = q.m.w - Eye2.y;
    precise float dist = sqrt(cx * cx + cz * cz);
    o.position = dist > Eye2.z || !known ? kCulled : ClipPosition(p);
    return o;
}
