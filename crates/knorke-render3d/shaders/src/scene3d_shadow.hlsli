// The shadow map programs (3D-3 C2 sun, C3 cube faces): casters seen from a light as the CPU's shadow map
// rasterizes them (knorke-lighting shadow.rs): the sun orthographic over the box `[-half, half]` around the origin, a
// cube face as a 90 degree perspective from the light, linear depth along the view's axis (to_light), nearest caster
// kept by the depth test, alpha test on the base level (alpha < 128 is a hole), no culling. See-through casters
// (alpha < 1, C4) keep a Bayer pattern of their texels instead.
#ifndef KNORKE_SCENE3D_SHADOW_HLSLI
#define KNORKE_SCENE3D_SHADOW_HLSLI

// Texture id (below the flag bits) of an untextured blocker: no alpha test (grid_chunks.rs SOLID).
#define SHADOW_SOLID 0x3fffffffu

struct ShadowOut
{
    float2 uv : TEXCOORD0;
    nointerpolation uint texture : TEXCOORD1; // resolved id, bit 31 = repeat
    float depth : TEXCOORD2;                  // light-space depth; linear on the map (orthographic)
    nointerpolation float alpha : TEXCOORD3;  // caster alpha: 1 opaque, below 1 stippled
    float4 position : SV_Position;
};

#ifndef SCENE3D_FRAGMENT

// `SunRows` of knorke-render3d (shadow.rs): the sun's box, or a cube face (half size 0, face_rows).
cbuffer Sun : register(b0, space1)
{
    float4 SunOrigin; // xyz (the light for a cube face), half size
    float4 SunRight;  // xyz, near depth
    float4 SunUp;     // xyz, far depth
    float4 SunFwd;    // xyz: depth axis
};

// Near plane of a cube face (the CPU's PERSP_NEAR).
#define CUBE_NEAR 0.01

// A cube face draws for a point light: shadow-only quads for the sun alone stay out.
bool CubeFace()
{
    return SunOrigin.w == 0.0;
}

// A world point on the map: light space as the CPU's to_light (dot products left to right). The sun's x and y over
// the box, depth range [near, far] mapped to [0, 1] for the depth test. A cube face divides by the depth (to_map)
// with the depth test on 1 - CUBE_NEAR / z, which clips at the CPU's near plane. The linear depth goes to the
// fragment; perspective-correct, it is the CPU's interpolated depth.
float4 SunClip(float3 world, out float depth)
{
    precise float3 d = world - SunOrigin.xyz;
    precise float x = d.x * SunRight.x + d.y * SunRight.y + d.z * SunRight.z;
    precise float y = d.x * SunUp.x + d.y * SunUp.y + d.z * SunUp.z;
    precise float z = d.x * SunFwd.x + d.y * SunFwd.y + d.z * SunFwd.z;
    depth = z;
    if (CubeFace()) {
        precise float zc = z - CUBE_NEAR;
        return float4(x, y, zc, z);
    }
    precise float zn = (z - SunRight.w) / (SunUp.w - SunRight.w);
    return float4(x / SunOrigin.w, y / SunOrigin.w, zn, 1.0);
}

#endif // SCENE3D_FRAGMENT

#endif
