// The sun shadow map programs (3D-3 C2): casters seen along the sun as the CPU's shadow map rasterizes them
// (knorke-lighting shadow.rs): orthographic over the box `[-half, half]` around the origin, linear depth along the
// sun direction (to_light), nearest caster kept by the depth test, alpha test on the base level (alpha < 128 is a
// hole), no culling.
#ifndef KNORKE_SCENE3D_SHADOW_HLSLI
#define KNORKE_SCENE3D_SHADOW_HLSLI

// Texture id (below the flag bits) of an untextured blocker: no alpha test (grid_chunks.rs SOLID).
#define SHADOW_SOLID 0x3fffffffu

struct ShadowOut
{
    float2 uv : TEXCOORD0;
    nointerpolation uint texture : TEXCOORD1; // resolved id, bit 31 = repeat
    float depth : TEXCOORD2;                  // light-space depth; linear on the map (orthographic)
    float4 position : SV_Position;
};

#ifndef SCENE3D_FRAGMENT

// `SunRows` of knorke-render3d (shadow.rs).
cbuffer Sun : register(b0, space1)
{
    float4 SunOrigin; // xyz, half size
    float4 SunRight;  // xyz, near depth
    float4 SunUp;     // xyz, far depth
    float4 SunFwd;    // xyz: depth axis
};

// A world point on the map: light space as the CPU's to_light (dot products left to right), x and y over the box,
// depth range [near, far] mapped to [0, 1] for the depth test; the linear depth goes to the fragment.
float4 SunClip(float3 world, out float depth)
{
    precise float3 d = world - SunOrigin.xyz;
    precise float x = d.x * SunRight.x + d.y * SunRight.y + d.z * SunRight.z;
    precise float y = d.x * SunUp.x + d.y * SunUp.y + d.z * SunUp.z;
    precise float z = d.x * SunFwd.x + d.y * SunFwd.y + d.z * SunFwd.z;
    depth = z;
    precise float zn = (z - SunRight.w) / (SunUp.w - SunRight.w);
    return float4(x / SunOrigin.w, y / SunOrigin.w, zn, 1.0);
}

#endif // SCENE3D_FRAGMENT

#endif
