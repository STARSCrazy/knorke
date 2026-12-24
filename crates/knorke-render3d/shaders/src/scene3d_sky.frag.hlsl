// The sun and the clouds (`Sky` of sea.rs) over the background, where nothing is drawn.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_SEA b0, space3
#include "scene3d_sea.hlsli"

Texture2D<float> Z : register(t0, space2);
SamplerState ZPoint : register(s0, space2);

float4 main(float4 position : SV_Position) : SV_Target0
{
    if (Z.Load(int3(position.xy, 0)) > 0.0) {
        discard;
    }
    float3 n = normalize(LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
                         + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z));
    float3 zenith = Sky.rgb * SkyTint.rgb;
    float3 sun = SunColor.rgb * SunDir.w;
    float3 c = ClearSky(n, zenith, Sky.w, SunDir.xyz, sun);
    // the disc: half a degree wide, so bright that it stays white
    c += sun * (Back.w * 12.0 * smoothstep(0.99996, 0.99999, -dot(n, SunDir.xyz)));
    float4 cloud = CloudsTo(n, SunDir.xyz, sun, lerp(Back.rgb, zenith, 0.4), 6);
    return float4(Grade(lerp(c, cloud.rgb, cloud.a)), 1.0);
}
