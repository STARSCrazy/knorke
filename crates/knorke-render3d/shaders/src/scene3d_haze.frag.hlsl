// The air between the eye and what is drawn (`Air` of air.rs), with alpha blending into the picture's RGB: far hills
// turn blue, at dusk red before the sun.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_AIR b0, space3
#define SCENE3D_AIR_THROUGH t1
#define SCENE3D_AIR_THROUGH_S s1
#define SCENE3D_AIR_AGAIN t2
#define SCENE3D_AIR_AGAIN_S s2
#include "scene3d_air.hlsli"

Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);

float4 main(float4 position : SV_Position) : SV_Target0
{
    float d = Z.Load(int3(position.xy, 0));
    if (d <= 0.0) {
        discard;
    }
    float3 ray = LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
        + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z);
    float along = length(ray);
    // without the first metres, whose air hardly shows: near things cost nothing, and no edge shows where it starts
    float far = 0.001 * along * LightProj.w / d - 0.002 / (kRayleigh.b + kDust.y * AirEye.y);
    if (far <= 0.0) {
        discard;
    }
    float3 left;
    float3 c = AirAlong(AirEye.x, ray / along, far, 8, left);
    float hidden = 1.0 - dot(left, 1.0 / 3.0);
    return float4(Grade(c) / max(hidden, 1e-6), hidden);
}
