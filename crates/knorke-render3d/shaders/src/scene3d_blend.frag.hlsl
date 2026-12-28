// Transparent surface colour (3D-2 C6), as the CPU's fragments blended in Renderer::end: the texel as
// scene3d_surface reads it, its alpha StepAlpha(draw alpha, texel alpha) (0 draws nothing). Alpha mode mixes the
// decoded texel times the light factor of scene3d_surface (pipeline SRC_ALPHA / ONE_MINUS_SRC_ALPHA); additive adds
// the decoded texel times alpha and the fog factor and ignores light (pipeline ONE + ONE), as the CPU's blend_pixel.
// Both are graded (C5): the grade is linear, so the target's blend gives the CPU's graded pixel.
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#include "scene3d.hlsli"
#include "scene3d_photo.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_relief.hlsli"

cbuffer BlendDraw : register(b0, space3)
{
    float4 Blend; // draw alpha, 1 = additive, unused, unused
    float4 Lod;   // texture LOD as scene3d_surface
};

float4 main(SurfaceOut i) : SV_Target0
{
    if (LookOn.w == kInspectOverdraw) {
        return kLayer;
    }
    DitherShift = DitherTurn();
    bool repeat = (i.texture & 0x80000000u) != 0u;
    uint4 info = TextureInfo(i.texture & kTexture);
    uint whole = info.y;
    float foot = Footprint(info, i.uv, i.position, i.near);
    Grain grain = (Grain)0;
    if (Counts.w != 0u) {
        grain = GrainAt(i.position, i.uv);
    }
    info = SurfaceLevel(info, i.uv, i.position, i.near, i.face, repeat, Lod);
    // these programs read every texture texel by texel
    Reading reading = { i.uv, foot, whole, false, repeat, i.position, Lod, (float2)0, (float2)0 };
    uint relief = i.normal.w != 0.0 ? 0u : ReliefOf(i.texture & kTexture);
    uint4 extras = ExtrasOf(i.texture & kTexture);
    if (relief != 0u && asfloat(extras.z) > 0.0) {
        reading = Sunk(asfloat(extras.z), relief, i.normal.xyz, grain, reading);
    }
    uint texel = Sample(info, reading.uv, reading.repeat);
    float a = StepAlpha(Blend.x, texel >> 24);
    if (a <= 0.0) {
        discard;
    }
    if (Blend.y != 0.0) {
        precise float fade = a * FogFactor(ViewDepth(i.position));
        return float4(Grade(Decoded(texel) * fade), 1.0);
    }
    float3 base = Decoded(texel);
    float3 shines = GlowAt(extras, base, reading);
    Mapped = MappedAt(ExtrasRow(i.texture & kTexture, 1u), reading);
    if (relief != 0u) {
        i.normal.xyz = LeanedFace(i.normal.xyz, ReliefAt(relief, reading), grain);
    }
    float3 c = SurfaceColor(base, i.position, i.normal, i.axis, i.light, i.texture) + shines;
    return float4(Grade(c), a);
}
