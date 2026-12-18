// Transparent surface colour (3D-2 C6), as the CPU's fragments blended in Renderer::end: the texel as
// scene3d_surface reads it, its alpha StepAlpha(draw alpha, texel alpha) (0 draws nothing). Alpha mode mixes the
// decoded texel times the light factor of scene3d_surface (pipeline SRC_ALPHA / ONE_MINUS_SRC_ALPHA); additive adds
// the decoded texel times alpha and ignores light (pipeline ONE + ONE), as the CPU's blend_pixel.
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#include "scene3d_light.hlsli"

cbuffer BlendDraw : register(b0, space3)
{
    float4 Blend; // draw alpha, 1 = additive, unused, unused
    float4 Lod;   // texture LOD as scene3d_surface
};

float4 main(SurfaceOut i) : SV_Target0
{
    bool repeat = (i.texture & 0x80000000u) != 0u;
    uint4 info = TextureInfo(i.texture & 0x7fffffffu);
    info = SurfaceLevel(info, i.uv, i.position, i.near, i.face, repeat, Lod);
    uint texel = Sample(info, i.uv, repeat);
    float a = StepAlpha(Blend.x, texel >> 24);
    if (a <= 0.0) {
        discard;
    }
    if (Blend.y != 0.0) {
        return float4(Decoded(texel) * a, 1.0);
    }
    return float4(Decoded(texel) * SurfaceLight(i.position, i.normal, i.axis, i.light), a);
}
