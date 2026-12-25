// Poses the vertices of a skinned mesh (3D-3 C13), one thread per vertex: rest pose in, MeshVertex of
// scene3d_mesh.vert out, so every later pass draws the result like any other mesh. Joints are rigid and blend as dual
// quaternions (Kavan et al., "Skinning with Dual Quaternions", 2007): bent knees and hips keep their volume, which a
// mean of the moved points loses.
#include "storage.hlsli"
#include "scene3d_strand.hlsli"

// `SkinVertex` of knorke-render3d (renderer/skin.rs).
struct SkinVertex
{
    float4 a; // x, y, z, u
    float4 b; // v, normal xyz
    uint4 c;  // four joints, then four weights, 16 bits each
    uint4 d;  // `Clung`: xyz by how much wet cloth moves; normal there 3 x 9 bits, covered 4 bits, bit 31: cloth
};

struct Joint
{
    float4 turn; // unit quaternion xyzw
    float4 move; // xyz
};

STORAGE_BUFFER(SkinVertex, Rest, t0, space0);
STORAGE_BUFFER(Joint, Joints, t1, space0);
RWByteAddressBuffer Posed : register(u0, space1);
cbuffer Job : register(b0, space2)
{
    uint Count;
    uint First;
    uint SoakCount;
    uint Pad;
    float4 Soaks[32]; // `Soak`: middle, radius; how far it ran down, how much (below 0: slime)
};

// How wet a place of the rest pose is, below 0 how much slime is on it (Soak::wets), with an uneven edge.
float Soaked(float3 p)
{
    float wet = 0.0;
    float uneven = 1.0 + 0.09 * sin(61.0 * p.x + 3.0 * sin(37.0 * p.y)) + 0.09 * sin(53.0 * p.z + 2.0 * sin(71.0 * p.x));
    for (uint i = 0; i < SoakCount; i++) {
        float4 s = Soaks[2 * i];
        float3 off = p - s.xyz;
        off.y = off.y < 0.0 ? min(off.y + Soaks[2 * i + 1].x * uneven, 0.0) : off.y;
        float r = s.w * uneven;
        float here = Soaks[2 * i + 1].y * smoothstep(0.0, 1.0, (r - length(off)) / (0.3 * r + 1e-6));
        wet = abs(here) > abs(wet) ? here : wet;
    }
    return wet;
}

float3 Turn(float4 q, float3 p)
{
    return p + 2.0 * cross(q.xyz, cross(q.xyz, p) + q.w * p);
}

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex)
{
    uint i = group.x * 64 + lane;
    if (i >= Count) {
        return;
    }
    SkinVertex v = STORAGE_LOAD(SkinVertex, Rest, i);
    float wet = SoakCount > 0 ? Soaked(v.a.xyz) : 0.0;
    float covered = 1.0;
    float3 rest = v.b.yzw;
    if (wet > 0.0 && (v.d.w >> 31) != 0) {
        covered = float((v.d.w >> 27) & 15u) / 8.0;
        float3 n = float3(v.d.w & 511u, (v.d.w >> 9) & 511u, (v.d.w >> 18) & 511u) / 255.0 - 1.0;
        // damp cloth only darkens, soaked cloth is heavy and sticks
        float clings = smoothstep(0.25, 0.9, wet);
        v.a.xyz += asfloat(v.d.xyz) * clings;
        // of hair, whose normal tells the strand too, it stays
        rest = dot(rest, rest) > 1.1 ? rest : normalize(lerp(rest, n, clings));
    }
    if (wet < 0.0 && dot(rest, rest) < 1.1) {
        // slime lies on it so thick
        v.a.xyz += rest * (0.004 * smoothstep(0.2, 0.8, -wet));
    }
    float4 turn = float4(0.0, 0.0, 0.0, 0.0);
    float4 dual = float4(0.0, 0.0, 0.0, 0.0);
    float4 side = float4(0.0, 0.0, 0.0, 0.0);
    for (uint k = 0; k < 4; k++) {
        uint shift = 16 * (k & 1);
        float w = float((v.c[2 + k / 2] >> shift) & 0xffffu);
        if (w == 0.0) {
            continue;
        }
        Joint j = STORAGE_LOAD(Joint, Joints, First + ((v.c[k / 2] >> shift) & 0xffffu));
        // q and -q are the same turn: all on the side of the first
        if (dot(side, side) == 0.0) {
            side = j.turn;
        }
        w = dot(j.turn, side) < 0.0 ? -w : w;
        float3 t = j.move.xyz;
        turn += w * j.turn;
        dual += w * 0.5 * float4(t * j.turn.w + cross(t, j.turn.xyz), -dot(t, j.turn.xyz));
    }
    // the weights need no sum of 1: the length divides it out
    float s = 1.0 / length(turn);
    turn *= s;
    dual *= s;
    float3 p = Turn(turn, v.a.xyz) + 2.0 * (turn.w * dual.xyz - dual.w * turn.xyz + cross(turn.xyz, dual.xyz));
    Posed.Store4(32 * i, asuint(float4(p, v.a.w)));
    float3 normal = rest;
    float3 strand = TakeStrand(normal);
    bool strands = any(strand != 0.0);
    normal = Turn(turn, normal);
    if (strands) {
        normal = WithStrand(normal, Turn(turn, strand));
    } else {
        normal = WithWear(normal, wet, covered);
    }
    Posed.Store4(32 * i + 16, asuint(float4(v.b.x, normal)));
}
