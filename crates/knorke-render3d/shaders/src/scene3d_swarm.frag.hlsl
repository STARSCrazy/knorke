// The colour of a particle of a swarm or of a band: its texture, mixed between texels, times its colour, fading before
// what stands behind it; fogged and graded as scene3d_particle_blend.
#define SCENE3D_FRAGMENT
#define SCENE3D_AFTER_SAMPLER
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b0
#include "scene3d_look.hlsli"
#include "scene3d_swarm.hlsli"

// Near / z of the opaque picture, 0 = nothing there.
Texture2D<float> Behind : register(t0, space2);
SamplerState BehindSampler : register(s0, space2);

float4 main(SwarmOut i) : SV_Target0
{
    if (LookOn.w == kInspectOverdraw) {
        return kLayer;
    }
    float2 q = 2.0 * i.uv - 1.0;
    float2 ux = ddx(i.uv);
    float2 uy = ddy(i.uv);
    float4 c = i.color;
    if (i.texture != 0xffffffffu) {
        uint4 info = TextureInfo(i.texture);
        float2 size = float2(info.yz);
        float2 half_texel = 0.5 / size;
        float2 uv = clamp(i.uv, i.frame.xy + half_texel, i.frame.zw - half_texel);
        float level = log2(max(max(length(ux * size), length(uy * size)), 1e-6));
        c *= SmoothSample(info, uv, false, level);
    } else {
        float r = i.look.z != 0.0 ? q.y * q.y : dot(q, q);
        float edge = saturate(1.0 - r);
        c.a *= edge * edge;
    }
    float z = ViewDepth(i.position);
    if (i.look.y > 0.0) {
        float behind = Behind.Load(int3(i.position.xy, 0));
        c.a *= behind > 0.0 ? saturate((Fog.w / behind - z) / i.look.y) : 1.0;
    }
    if (c.a <= 0.001) {
        discard;
    }
    c.a = min(c.a, 1.0);
    if (i.look.x != 0.0) {
        return float4(Grade(c.rgb * (c.a * FogFactor(z))), 1.0);
    }
    return float4(Grade(Fogged(c.rgb, z)), c.a);
}
