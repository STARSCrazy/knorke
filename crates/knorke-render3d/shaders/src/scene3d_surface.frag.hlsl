// Opaque surface colour (3D-2 C3): the texel as TexelPool::sample reads it (nearest, repeat with rem_euclid or
// clamp), the CPU's alpha test (alpha < 128 is a hole) and the colour of the CPU's shading: decoded sRGB times the
// light factor (SurfaceLight: unlit, or lit, 3D-3 C1, with the sun shadow, C2, and point light shadows, C3), fogged
// and graded (C5, SurfaceColor and Grade), written linear (0..1) into the HDR target.
// With texture LOD (C7) the far level as the CPU picks it (SurfaceLevel). The second target takes the face normal
// and view depth for the outlines (3D-3 C6).
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"

cbuffer SurfaceDraw : register(b0, space3)
{
    float4 Lod; // texture LOD: on, bias, dither, per face (SurfaceLevel)
};

OpaqueOut main(SurfaceOut i)
{
    bool repeat = (i.texture & 0x80000000u) != 0u;
    uint4 info = TextureInfo(i.texture & 0x7fffffffu);
    info = SurfaceLevel(info, i.uv, i.position, i.near, i.face, repeat, Lod);
    if (i.face.w < 0.0) {
        uint2 pixel = uint2(i.position.xy) & 3u;
        uint rank = kBayer4[pixel.y][pixel.x];
        if (rank < i.face.z || rank >= -i.face.w) discard;
    }
    uint texel = Sample(info, i.uv, repeat);
    if ((texel >> 24) < 128u) {
        discard;
    }
    return Opaque(SurfaceColor(Decoded(texel), i.position, i.normal, i.axis, i.light, i.texture & 0x7fffffffu), i.normal.xyz, i.position);
}
