// The look of the frame (3D-3 C5) in every colour program: distance fog as the CPU renderer's shade.rs (fog_blend,
// fog_factor), the colour grade of knorke_scene3d::look (Look::grade), and for the background the sky gradient
// (Look::sky) and the sky tint. The grade is linear in the colour, so grading every layer before the target blends
// it equals the CPU's grade of the blended pixel. Define SCENE3D_LOOK as the program's uniform slot first.
#ifndef KNORKE_SCENE3D_LOOK_HLSLI
#define KNORKE_SCENE3D_LOOK_HLSLI

// `LookUniform` of knorke-render3d (look.rs).
cbuffer Look : register(SCENE3D_LOOK, space3)
{
    float4 FogColor;  // linear rgb; w: 1 = fog on
    float4 Fog;       // start, end, min (clamped to 0..1), near plane
    float4 GradeTint; // factor per channel; w: saturation
    float4 Sky;       // zenith linear rgb; w: sine of the gradient height, 0 = no gradient
    float4 SkyTint;   // linear rgb
    float4 Luma;      // LUMA_709
    uint4 LookOn;     // x: grade on, y: sky tint on (lighting), z: soft cutouts, + 2 x and 8 x how far the dither is turned, w: the view in place of the picture (kInspect*)
    float4 LegacySun; // the CPU's sun_dir (normalized, the way the light travels); w: sun_strength, 0 = off (C6)
};

// How far this frame turns the dither (`DitherShift` of scene3d.hlsli).
uint2 DitherTurn()
{
    return uint2(LookOn.z >> 1u, LookOn.z >> 3u) & 3u;
}

// The view depth of a fragment: depth is near / z (reverse-Z).
float ViewDepth(float4 position)
{
    precise float z = Fog.w / position.z;
    return z;
}

// shade.rs fog_blend for active fog: 1 = no fog.
float FogBlend(float z)
{
    precise float t = saturate((z - Fog.x) / (Fog.y - Fog.x));
    precise float f = 1.0 - t * (1.0 - Fog.z);
    return f;
}

// shade.rs fog_factor: 1 without fog.
float FogFactor(float z)
{
    return FogColor.w != 0.0 ? FogBlend(z) : 1.0;
}

// A finished (pre-lit) colour at view depth z under fog: surface_h for pre-lit samples.
float3 Fogged(float3 c, float z)
{
    float f = FogFactor(z);
    precise float3 o = c * f + FogColor.rgb * (1.0 - f);
    return o;
}

// Look::grade: saturation around the luma, then the factor.
float3 Grade(float3 c)
{
    if (LookOn.x == 0u) {
        return c;
    }
    precise float y = c.r * Luma.x + c.g * Luma.y + c.b * Luma.z;
    precise float3 o = (y + (c - y) * GradeTint.w) * GradeTint.rgb;
    return o;
}

// The targets of an opaque program (C6): the colour and, for the outlines of the look pass and what lights the picture
// once more, the face normal and the view depth as the CPU's G-buffer holds them (depth 0 = nothing drawn). Passes
// without either have no second target, and its write is dropped.
struct OpaqueOut
{
    float4 color : SV_Target0;
    float4 surface : SV_Target1;
};

// `Inspect` of knorke-render3d (inspect.rs, C11), 0 = the picture.
static const uint kInspectDepth = 1u;
static const uint kInspectNormals = 2u;
static const uint kInspectLight = 3u;
static const uint kInspectLevels = 4u;
static const uint kInspectLamps = 5u;
static const uint kInspectSurfaces = 6u;
static const uint kInspectGeometry = 7u;
static const uint kInspectOverdraw = 8u;

// What a transparent draw adds to a pixel under `Inspect::Overdraw`.
static const float4 kLayer = float4(1.0 / 4.0, 1.0 / 16.0, 1.0 / 64.0, 1.0);

OpaqueOut Opaque(float3 color, float3 normal, float4 position)
{
    OpaqueOut o;
    o.color = float4(Grade(color), 1.0);
    if (LookOn.w == kInspectDepth) {
        o.color.rgb = 1.0 / (1.0 + ViewDepth(position));
    } else if (LookOn.w == kInspectNormals) {
        // the linear value of the sRGB value
        float3 s = 0.5 * normal + 0.5;
        o.color.rgb = lerp(pow((s + 0.055) / 1.055, 2.4), s / 12.92, step(s, 0.04045));
    } else if (LookOn.w == kInspectOverdraw) {
        o.color.rgb = 0.0;
    }
    o.surface = float4(normal, ViewDepth(position));
#ifdef SCENE3D_SMOOTH
    o.surface.w = -o.surface.w; // round between its vertices: it took its sun shadow another way (scene3d_relight.hlsli)
#endif
    return o;
}

// Marks in the second target for scene3d_relight.hlsli, as the length of the normal, which SurfaceAt of the look
// pass gives back to the bit. Two long: a pixel with light of its own, not to be taken for what falls on it.
OpaqueOut Shining(OpaqueOut o)
{
    o.surface.xyz *= 2.0;
    return o;
}

// Half as long: a billboard, which lamps light as if it faced them.
OpaqueOut Board(OpaqueOut o)
{
    o.surface.xyz *= 0.5;
    return o;
}

#endif
