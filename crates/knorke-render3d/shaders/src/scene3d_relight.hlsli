// What the programs share that light a pixel of the finished opaque picture once more (contact shadows, relight): its
// place in the world out of the depth buffer, the way its face looks as the opaque programs wrote it, and the sun and the
// frame's lamps on it.
#ifndef KNORKE_SCENE3D_RELIGHT_HLSLI
#define KNORKE_SCENE3D_RELIGHT_HLSLI

#define SCENE3D_FRAGMENT
#define SCENE3D_SMOOTH // for RoundSunShadow
#include "scene3d.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_ambient.hlsli"

// The second target of the opaque programs (OpaqueOut).
Texture2D<float4> Surface : register(SCENE3D_SURFACE, space2);

// A pixel's point and its normal, in view space (x right, y up, z into the picture) and in the world.
struct Spot
{
    bool round; // of a mesh with a normal per vertex
    float3 at;
    float3 n;
    float3 pos;
    float3 normal;
};

float3 ToWorld(float3 v)
{
    return LightRight.xyz * v.x + LightUp.xyz * v.y + LightForward.xyz * v.z;
}

float3 FromWorld(float3 v)
{
    return float3(dot(v, LightRight.xyz), dot(v, LightUp.xyz), dot(v, LightForward.xyz));
}

// What pixel p shows; false for nothing.
bool SpotAt(int2 p, out Spot s)
{
    s = (Spot)0;
    float z = Deep(DepthAt(p));
    float4 surface = Surface.Load(int3(p, 0));
    if (z <= 0.0 || surface.w == 0.0) {
        return false;
    }
    s.at = Place(p, z);
    s.pos = LightEye.xyz + ToWorld(s.at);
    s.round = surface.w < 0.0;
    // towards the eye, as SurfaceLight turns it
    float3 ray = normalize(ToWorld(s.at));
    float away = dot(surface.xyz, ray);
    s.normal = surface.xyz;
    if (away > 0.0) {
        s.normal = s.round ? Normalized(s.normal - ray * away) : -s.normal;
    }
    s.n = FromWorld(s.normal);
    return true;
}

// The light of the sun on the spot of pixel `position`, past its shadow map.
float3 SunLight(float4 position, Spot s)
{
    float ndl = SunDir.w != 0.0 ? -dot(s.normal, SunDir.xyz) : 0.0;
    if (ndl <= 0.0) {
        return 0.0;
    }
    Round = s.normal;
    return SunColor.rgb * (ndl * (s.round ? RoundSunShadow(s.pos) : SunShadow(position, s.pos, s.normal, ndl)));
}

// The light of lamp k on the spot before any shadow; `to` leads from the spot to the lamp, d far, ndl = n.l.
float3 LampLight(uint k, Spot s, out float3 to, out float d, out float ndl)
{
    float share = LampShare(k, s.pos, to, d);
    ndl = share > 0.0 ? saturate(dot(s.normal, to) / d) : 0.0;
    return Points[2u * k + 1u].rgb * (share * ndl);
}

// How strong a light is: by its brightest channel, as the light levels count.
float Strength(float3 light)
{
    return max(light.r, max(light.g, light.b));
}

#endif
