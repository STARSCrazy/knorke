// A caster texel of the sun shadow map (3D-3 C2): the alpha test of the CPU's shadow raster on the texture's base
// level (Texture::sample, alpha < 128 is a hole; untextured blockers have none), the linear depth into R32F.
#define SCENE3D_FRAGMENT
#include "scene3d_shadow.hlsli"
#include "scene3d_texel.hlsli"

float main(ShadowOut i) : SV_Target0
{
    uint id = i.texture & 0x3fffffffu;
    if (id != SHADOW_SOLID) {
        uint texel = Sample(TextureInfo(id), i.uv, (i.texture & 0x80000000u) != 0u);
        if ((texel >> 24) < 128u) {
            discard;
        }
    }
    return i.depth;
}
