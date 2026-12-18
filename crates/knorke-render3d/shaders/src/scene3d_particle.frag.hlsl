// Opaque particle colour without light (3D-2 C4), as the CPU's draw_particle: the texel clamped to the texture
// rectangle (a solid square without texture), alpha < 128 is a hole, the decoded texel times the particle's tint
// (its light, 3D-3 C1), fogged as a pre-lit colour and graded (C5).
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b0
#include "scene3d_look.hlsli"

struct ParticleIn
{
    nointerpolation float4 texture : TEXCOORD0;
    nointerpolation uint id : TEXCOORD1;
    nointerpolation float3 tint : TEXCOORD2;
    nointerpolation float2 blend : TEXCOORD3; // alpha, 1 = additive (scene3d_particle_blend)
    float4 position : SV_Position;
};

float4 main(ParticleIn i) : SV_Target0
{
    float3 c = i.tint;
    if (i.id != 0xffffffffu) {
        float px = floor(i.position.x);
        float py = floor(i.position.y);
        precise float u = (px + 0.5 - i.texture.x) / i.texture.z;
        precise float v = (py + 0.5 - i.texture.y) / i.texture.w;
        uint texel = Sample(TextureInfo(i.id), float2(u, v), false);
        if ((texel >> 24) < 128u) {
            discard;
        }
        c = Decoded(texel) * i.tint;
    }
    return float4(Grade(Fogged(c, ViewDepth(i.position))), 1.0);
}
