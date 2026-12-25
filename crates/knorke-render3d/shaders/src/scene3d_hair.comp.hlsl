// Puts the points of single hairs (knorke_scene3d::Hairs) where the posed cards of the hairstyle are, one thread per
// point.
#include "storage.hlsli"
#include "scene3d_strand.hlsli"
#include "scene3d_hair.hlsli"

// `MeshVertex` of knorke-render3d (renderer.rs).
struct MeshVertex
{
    float4 a; // x, y, z, u
    float4 b; // v, normal xyz
};

// Triangle; shares of its edges, -4 to 4; metres outwards and the root of its light; width (16 bits each).
STORAGE_BUFFER(uint4, Docks, t0, space0);
STORAGE_BUFFER(MeshVertex, Cards, t1, space0);
RWByteAddressBuffer Points : register(u0, space1);
cbuffer Job : register(b0, space2) { uint Count; uint3 Pad; };

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint i = group.x * 64 + lane;
    if (i >= Count) {
        return;
    }
    uint4 d = STORAGE_LOAD(uint4, Docks, i);
    MeshVertex a = STORAGE_LOAD(MeshVertex, Cards, 3 * d.x);
    MeshVertex b = STORAGE_LOAD(MeshVertex, Cards, 3 * d.x + 1);
    MeshVertex c = STORAGE_LOAD(MeshVertex, Cards, 3 * d.x + 2);
    float2 share = float2(d.y & 0xffffu, d.y >> 16) / 65535.0 * 8.0 - 4.0;
    // `HairPoint::REACH` either way
    float off = (float(d.z & 0xffffu) / 65535.0 * 2.0 - 1.0) * 0.125;
    uint2 look = uint2(d.w & 0xffffu, d.z >> 16) * 63u + 32767u;
    look /= 65535u;
    float3 na = a.b.yzw, nb = b.b.yzw, nc = c.b.yzw;
    TakeStrand(na);
    TakeStrand(nb);
    TakeStrand(nc);
    float3 n = normalize(na * (1.0 - share.x - share.y) + nb * share.x + nc * share.y);
    float3 e = b.a.xyz - a.a.xyz;
    float3 p = a.a.xyz + e * share.x + (c.a.xyz - a.a.xyz) * share.y;
    p += n * off;
    Points.Store4(16 * i, uint4(asuint(p), PackNormal(n) | look.x << 20 | look.y << 26));
}
