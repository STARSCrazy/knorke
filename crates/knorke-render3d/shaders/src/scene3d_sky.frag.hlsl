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

#ifdef SCENE3D_SKY_PICTURE
cbuffer Picture : register(b3, space3)
{
    uint4 PictureOf;  // texture id; y: 1 = its texels have a common exponent (Texture::radiance)
    float4 PictureBy; // turn (share of the round), brightness
};

// The light of texel (x, y), which goes on round the picture's sides but not over its ends.
float3 LightOf(uint4 info, int x, int y)
{
    int w = int(info.y);
    uint t = TexelAt(info, (x % w + w) % w, clamp(y, 0, int(info.z) - 1));
    if (PictureOf.y == 0u) {
        return Decoded(t);
    }
    float3 c = float3(t & 255u, (t >> 8) & 255u, (t >> 16) & 255u) + 0.5;
    uint e = t >> 24;
    return e == 0u ? 0.0 : c * exp2(float(e) - 136.0);
}

// The picture towards n at a level whose texels are about as large as a pixel.
float3 PictureSky(float3 n)
{
    uint4 info = TextureInfo(PictureOf.x);
    float wide = float(info.y) / (2.0 * kPi * LightProj.z);
    info = Level(info, log2(max(wide, 1.0)));
    float2 uv = float2(atan2(n.x, -n.z) / (2.0 * kPi) + 0.5 - PictureBy.x, 0.5 - asin(clamp(n.y, -1.0, 1.0)) / kPi);
    float2 at = uv * float2(info.yz) - 0.5;
    int2 c = int2(floor(at));
    float2 f = at - floor(at);
    float3 upper = lerp(LightOf(info, c.x, c.y), LightOf(info, c.x + 1, c.y), f.x);
    float3 lower = lerp(LightOf(info, c.x, c.y + 1), LightOf(info, c.x + 1, c.y + 1), f.x);
    // a photographed sun may be brighter than a 16-bit float can be
    return min(PictureBy.y * lerp(upper, lower, f.y), 3.0e4);
}
#endif

float4 main(float4 position : SV_Position) : SV_Target0
{
    if (Z.Load(int3(position.xy, 0)) > 0.0) {
        discard;
    }
    float3 n = normalize(LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
                         + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z));
    float3 zenith = Sky.rgb * SkyTint.rgb;
    float3 sun = SunColor.rgb * SunDir.w;
#ifdef SCENE3D_SKY_PICTURE
    float3 c = PictureSky(n);
#else
    float3 c = ClearSky(n, zenith, Sky.w, SunDir.xyz, sun);
#endif
    // the disc: half a degree wide, so bright that it stays white
    c += sun * (Back.w * 12.0 * smoothstep(0.99996, 0.99999, -dot(n, SunDir.xyz)));
    float4 cloud = CloudsTo(n, SunDir.xyz, sun, lerp(Back.rgb, zenith, 0.4), 6);
    return float4(Grade(lerp(c, cloud.rgb, cloud.a)), 1.0);
}
