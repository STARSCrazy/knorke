// The sky as the air makes it (`Air` of air.rs) with the sun and the clouds of `Sky`, where nothing is drawn. Drawn with
// alpha blending into the picture's RGB: in the dark the background shines through, and the backdrop's stars.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#define SCENE3D_SEA b0, space3
#define SCENE3D_AIR b3, space3
#define SCENE3D_AIR_SKY t1
#define SCENE3D_AIR_SKY_S s1
#define SCENE3D_AIR_THROUGH t2
#define SCENE3D_AIR_THROUGH_S s2
#define SCENE3D_AIR_AGAIN t3
#define SCENE3D_AIR_AGAIN_S s3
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
    float4 sky = AirSky(n);
    float3 c = sky.rgb;
    // the disc, a pixel soft, where it stands over the horizon
    float off = length(n - ToSun.xyz);
    float disc = 1.0 - smoothstep(kSunWide, kSunWide + 1.5 / LightProj.z, off);
    if (disc > 0.0 && n.y > Horizon(AirEye.x)) {
        c += AirEye.z * 12.0 * disc * SunlightAt(AirEye.x, max(n.y, ToSun.y));
    }
    float4 cloud = CloudsTo(n, SunDir.xyz, SunColor.rgb * SunDir.w, lerp(Back.rgb, AirZenith.rgb, 0.4), 6);
    c = lerp(c, cloud.rgb, cloud.a);
    float dark = sky.a * (1.0 - cloud.a);
    return float4(Grade(c) / (1.0 - min(dark, 0.999)), 1.0 - min(dark, 0.999));
}
