// Grid quads, shadow-only quads and sprite casters into the sun shadow map (3D-3 C2): six vertices per quad as
// scene3d_grid.vert, the texture resolved through the material table (animation frame, scroll) as the CPU's caster
// takes it. Back faces (bit 30) and unknown ids cast nothing, shadow-only quads for the sun alone (normal w 2) only
// into the sun map (C3); the draw distance per column as the CPU grid loop records its casters. Quads of the caster
// buffer carry their caster alpha in place of the light (C4).
#include "scene3d_shadow.hlsli"
#include "storage.hlsli"

struct GridQuad
{
    float4 p[4]; // corner xyz, u
    float4 v;    // v of the four corners
    float4 m;    // light, texture id (bits; bit 31 = repeat, bit 30 = no caster), column centre x and z
    float4 n;    // front normal xyz, 1 = billboard sprite, 2 = sun only
};

struct Material
{
    uint4 m; // texture id to sample, du, dv (float bits), 1 = scrolls
};

STORAGE_BUFFER(GridQuad, Quads, t0, space0);
STORAGE_BUFFER(Material, Materials, t1, space0);

cbuffer ShadowDraw : register(b1, space1)
{
    float4 Eye2; // eye x and z, farthest column distance (infinity = no limit), number of materials (bits)
    uint4 First; // x: first quad of the draw, y: 1 = the light row holds the caster alpha
};

static const uint kCorner[6] = { 0u, 1u, 2u, 0u, 2u, 3u };
static const float4 kDropped = float4(0.0, 0.0, -1.0, 1.0);

ShadowOut main(uint vertexId : SV_VertexID)
{
    GridQuad q = STORAGE_LOAD(GridQuad, Quads, First.x + vertexId / 6u);
    uint corner = kCorner[vertexId % 6u];
    ShadowOut o;
    uint tex = asuint(q.m.y);
    uint id = tex & 0x3fffffffu;
    float2 uv = float2(q.p[corner].w, q.v[corner]);
    uint repeat = tex & 0x80000000u;
    bool solid = id == SHADOW_SOLID;
    bool known = solid || id < asuint(Eye2.w);
    if (known && !solid) {
        Material mat = STORAGE_LOAD(Material, Materials, id);
        if (mat.m.w != 0u) {
            precise float2 shifted = uv + float2(asfloat(mat.m.y), asfloat(mat.m.z));
            uv = shifted;
            repeat = 0x80000000u;
        }
        id = mat.m.x;
    }
    o.uv = uv;
    o.texture = id | repeat;
    float depth;
    float4 clip = SunClip(q.p[corner].xyz, depth);
    o.depth = depth;
    o.alpha = First.y != 0u ? q.m.x : 1.0;
    precise float cx = q.m.z - Eye2.x;
    precise float cz = q.m.w - Eye2.y;
    precise float dist = sqrt(cx * cx + cz * cz);
    bool cast = known && (tex & 0x40000000u) == 0u && !(dist > Eye2.z) && !(CubeFace() && q.n.w == 2.0);
    o.position = cast ? clip : kDropped;
    return o;
}
