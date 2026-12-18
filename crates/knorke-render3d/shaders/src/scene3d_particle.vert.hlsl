// Particles (3D-2 C4, transparent ones C6): the pixel rectangle of knorke-scene3d `particle_rect`, worked out on the CPU, as two
// triangles whose edges lie on pixel edges, so exactly the pixels with centres inside are covered. Depth near / z
// of the particle centre for the whole rectangle, as the CPU's per-pixel depth test.
#include "scene3d.hlsli"
#include "storage.hlsli"

// `GpuParticle` of knorke-render3d (renderer.rs).
struct GpuParticle
{
    float4 rect;    // x0, y0, x1, y1 (pixels)
    float4 texture; // left, top, width, height of the texture (pixels)
    float4 m;       // depth (near / z), texture id (bits, -1 = solid), alpha, 1 = additive (transparent only)
    float4 tint;    // linear rgb
};

STORAGE_BUFFER(GpuParticle, Particles, t0, space0);

cbuffer ParticleDraw : register(b1, space1)
{
    uint4 First; // x: first particle of the draw (one buffer per frame)
};

struct ParticleOut
{
    nointerpolation float4 texture : TEXCOORD0;
    nointerpolation uint id : TEXCOORD1;
    nointerpolation float3 tint : TEXCOORD2;
    nointerpolation float2 blend : TEXCOORD3; // alpha, 1 = additive (scene3d_particle_blend)
    nointerpolation float3 normal : TEXCOORD4; // -forward, as the CPU's particle normal (C6 outlines)
    float4 position : SV_Position;
};

static const uint kCorner[6] = { 0u, 1u, 2u, 0u, 2u, 3u };

ParticleOut main(uint vertexId : SV_VertexID)
{
    GpuParticle p = STORAGE_LOAD(GpuParticle, Particles, First.x + vertexId / 6u);
    uint c = kCorner[vertexId % 6u];
    // corners top-left, top-right, bottom-right, bottom-left
    float2 px = float2(c == 1u || c == 2u ? p.rect.z : p.rect.x, c >= 2u ? p.rect.w : p.rect.y);
    ParticleOut o;
    o.texture = p.texture;
    o.id = asuint(p.m.y);
    o.tint = p.tint.rgb;
    o.blend = p.m.zw;
    o.normal = -Forward.xyz;
    o.position = float4(px.x / Target.x * 2.0 - 1.0, 1.0 - px.y / Target.y * 2.0, p.m.x, 1.0);
    return o;
}
