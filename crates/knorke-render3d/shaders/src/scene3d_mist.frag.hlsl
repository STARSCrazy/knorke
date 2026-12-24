// Mist in the light (`Mist` of look.rs), first of two passes: how much of the picture behind it the mist hides and
// what it shows instead, for one pixel in 4 x 4. The ray from the eye to the surface is walked in steps; at each the
// sun and the lamps light the mist through the same shadow maps as the surfaces, so a pillar cuts a dark bar into
// their beams. Steps are short near the eye and start a little further on in each pixel of a 4 x 4 block;
// scene3d_mist_lay.frag takes the mean of a block.
// rgb: the colour of the mist; a: the share it hides.
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#define SCENE3D_SUN_MAP t1
#define SCENE3D_CUBE_MAP t2
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_mist.hlsli"

static const int kSteps = 32;

// The share of light on its way along `to` that small drops send on along `out` (Henyey and Greenstein, "Diffuse
// Radiation in the Galaxy", 1941), 1 = as if they sent it everywhere alike.
float Onward(float3 to, float3 on)
{
    float g = Grain.z;
    float a = 1.0 + g * g - 2.0 * g * dot(to, on);
    return (1.0 - g * g) / (a * sqrt(a));
}

float4 main(float4 position : SV_Position) : SV_Target0
{
    int2 texel = int2(position.xy);
    int2 q = PixelOf(texel);
    float z = DepthOf(q);
    float3 ray = LightForward.xyz + LightRight.xyz * ((float(q.x) + 0.5 - MistProj.x) / MistProj.z)
        + LightUp.xyz * ((MistProj.y - float(q.y) - 0.5) / MistProj.z);
    float along = length(ray);
    float3 back = -ray / along;
    // light from everywhere: the mean of above and around
    float3 around = Glow.x * (EnvZenith.w != 0.0 ? 0.5 * (EnvZenith.rgb + EnvHorizon.rgb) : Ambient.rgb);
    float3 sun = SunColor.rgb * (0.25 * Onward(SunDir.xyz, back));
    float first = (float(kBayer4[texel.y & 3][texel.x & 3]) + 0.5) / 16.0;
    float left = 1.0;
    float3 seen = 0.0;
    float from = 0.0;
    for (int s = 0; s < kSteps; s++) {
        float u = (float(s) + 1.0) / float(kSteps);
        float to = z * u * u;
        float3 pos = LightEye.xyz + ray * lerp(from, to, first);
        float thick = Thick.x * exp(-max(pos.y - Thick.y, 0.0) * Thick.z);
        float passed = exp(-thick * (to - from) * along);
        from = to;
        float3 light = around;
        if (SunDir.w != 0.0) {
            light += sun * (Shadow.x != 0.0 ? SunTap(pos, pos, 0.0, 0.0) : 1.0);
        }
        for (uint k = 0u; k < Counts.x; k++) {
            float4 p = Points[2u * k];
            float4 c = Points[2u * k + 1u];
            float3 way = p.xyz - pos;
            float d = length(way);
            float share = Falloff(d, p.w) * ConeFactor(k, way, d);
            if (share > 0.0) {
                share *= c.w != 0.0 ? CubeTap(pos, pos, p.xyz, 0.0, 0.0, k) : 1.0;
                light += c.rgb * (0.25 * Glow.y * share * Onward(-way / d, back));
            }
        }
        seen += light * (left * (1.0 - passed));
        left *= passed;
    }
    float hidden = 1.0 - left;
    return float4(Grade(seen / max(hidden, 1e-6)), hidden);
}
