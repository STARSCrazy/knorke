// Transparent particle colour without light (3D-2 C6), as the CPU's draw_particle and blend_pixel: the colour of
// scene3d_particle (texel clamped to the rectangle times the tint, the tint alone without texture), alpha
// StepAlpha(particle alpha, texel alpha) (a solid particle's texel alpha is 255), mixed by alpha or added times
// alpha (the pipeline's blend state picks which). Mixed ones are fogged as pre-lit colours, added ones times the fog
// factor, both graded (C5), as blend_pixel.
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
    nointerpolation float2 blend : TEXCOORD3; // alpha, 1 = additive
    nointerpolation float3 normal : TEXCOORD4; // -forward, as the CPU's particle normal (C6 outlines)
    float4 position : SV_Position;
};

float4 main(ParticleIn i) : SV_Target0
{
    if (LookOn.w == kInspectOverdraw) {
        return kLayer;
    }
    float3 c = i.tint;
    uint texelAlpha = 255u;
    if (i.id != 0xffffffffu) {
        float px = floor(i.position.x);
        float py = floor(i.position.y);
        precise float u = (px + 0.5 - i.texture.x) / i.texture.z;
        precise float v = (py + 0.5 - i.texture.y) / i.texture.w;
        uint texel = Sample(TextureInfo(i.id), float2(u, v), false);
        texelAlpha = texel >> 24;
        c = Decoded(texel) * i.tint;
    }
    float a = StepAlpha(i.blend.x, texelAlpha);
    if (a <= 0.0) {
        discard;
    }
    float z = ViewDepth(i.position);
    if (i.blend.y != 0.0) {
        precise float fade = a * FogFactor(z);
        return float4(Grade(c * fade), 1.0);
    }
    return float4(Grade(Fogged(c, z)), a);
}
