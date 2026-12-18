// A caster texel of a shadow map (3D-3 C2): the alpha test of the CPU's shadow raster on the texture's base level
// (Texture::sample, alpha < 128 is a hole; untextured blockers have none), the linear depth into R32F. A see-through
// caster (alpha < 1, C4) keeps a texel by the Bayer pattern instead, as the CPU's stipple_keeps: draw alpha times
// texel alpha in eighths, at the texel's place in light space (the anchor of the map).
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_shadow.hlsli"
#include "scene3d_texel.hlsli"

cbuffer Stipple : register(b0, space3)
{
    int4 Anchor; // x + texel column and y - texel row, mod 4: the place in the pattern (shadow.rs anchor)
};

float main(ShadowOut i) : SV_Target0
{
    uint id = i.texture & 0x3fffffffu;
    uint alpha = 255u;
    if (id != SHADOW_SOLID) {
        alpha = Sample(TextureInfo(id), i.uv, (i.texture & 0x80000000u) != 0u) >> 24;
    }
    if (i.alpha < 1.0) {
        int2 p = int2(i.position.xy);
        uint x = uint(p.x + Anchor.x) & 3u;
        uint y = uint(Anchor.y - p.y) & 3u;
        float eighths = StepAlpha(i.alpha, alpha) * 8.0;
        if (!(float(kBayer4[y][x]) < 2.0 * eighths)) {
            discard;
        }
    } else if (alpha < 128u) {
        discard;
    }
    return i.depth;
}
