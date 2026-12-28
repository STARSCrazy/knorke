// What an eye below the surface sees of all that stands in the water: less red the farther away, then only the water's
// own blue, with strings of light on what lies near the surface and shafts of light where the waves gather the sun.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_SEA b0, space3
#define SCENE3D_AIR b3, space3
#include "scene3d_sea.hlsli"

Texture2D<float4> Foam : register(t0, space2);
SamplerState FoamLinear : register(s0, space2);
Texture2D<float4> Ground : register(t1, space2); // scene3d_sea_ground.frag.hlsl
SamplerState GroundPoint : register(s1, space2);

#include "scene3d_sea_shafts.hlsli"

float4 main(float4 position : SV_Position) : SV_Target0
{
    float wet = Drowned(position.xy);
    if (wet <= 0.0) {
        discard;
    }
    float4 ground = Ground.Load(int3(position.xy, 0));
    float3 ray = LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
        + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z);
    float depth = ground.a > 0.0 ? ground.a : 1e3;
    float3 at = LightEye.xyz + ray * depth;
    float far = length(ray) * depth;
    float3 l = -SunDir.xyz;
    float3 sun = SunColor.rgb * SunDir.w;
    float3 light = WaterLight(sun, l);
    float down = max(Water.x - at.y, 0.0);
    float3 c = ground.rgb * exp(-Absorbs.rgb * down * 0.8);
    c *= 1.0 + smoothstep(0.05, 0.4, down) * exp(-down / 2.5) * exp(-far / 9.0) * (1.9 * Gathered(at, l) - 0.2);
    c = ThroughWater(c, light, LightEye.y, ray / length(ray), far);
    c += Shafts(ray / length(ray), far, sun, l, position.xy);
    // the water climbs a little up the lens: a dark line
    c *= lerp(0.45, 1.0, smoothstep(0.0, 0.0012, wet));
    return float4(Grade(c), 1.0);
}
