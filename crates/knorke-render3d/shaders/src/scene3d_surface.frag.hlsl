// Opaque surface colour without light (3D-2 C3): the texel as TexelPool::sample reads it (nearest, repeat with
// rem_euclid or clamp), the CPU's alpha test (alpha < 128 is a hole) and the unlit colour of the CPU's shading:
// decoded sRGB times the clamped light, written linear (0..1) into the HDR target.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"

float4 main(SurfaceOut i) : SV_Target0
{
    uint4 info = TextureInfo(i.texture & 0x7fffffffu);
    uint texel = Sample(info, i.uv, (i.texture & 0x80000000u) != 0u);
    if ((texel >> 24) < 128u) {
        discard;
    }
    return float4(Decoded(texel) * saturate(i.light), 1.0);
}
