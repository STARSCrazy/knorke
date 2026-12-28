// Shared parts of the 3D scene programs (3D-2): the view uniform, the projection both rasterizers share and the
// varyings of an opaque surface. Every step mirrors the CPU renderer (knorke-render raster.rs and
// knorke-scene3d view.rs) operation by operation; `precise` keeps the compiler from fusing or reordering them.
#ifndef KNORKE_SCENE3D_HLSLI
#define KNORKE_SCENE3D_HLSLI

// With SCENE3D_SMOOTH the normal runs from vertex to vertex (meshes with a normal each, C13).
#ifdef SCENE3D_SMOOTH
#define SCENE3D_NORMAL
#else
#define SCENE3D_NORMAL nointerpolation
#endif

struct SurfaceOut
{
    float2 uv : TEXCOORD0;                     // perspective-correct, as the CPU's u/z, v/z and 1/z
    nointerpolation uint texture : TEXCOORD1;  // resolved texture id, bit 31 = repeat (else clamp)
    nointerpolation float light : TEXCOORD2;
    // texture LOD (C7): the near plane, so 1/z = depth / near in the fragment program (a noperspective u/z would
    // be another varying for the same value)
    nointerpolation float near : TEXCOORD3;
    // one level per face: |du| along the first edge, the edge length, the centre depth and the focal length;
    // edge length 0 = per pixel
    nointerpolation float4 face : TEXCOORD4;
    // the light (3D-3 C1): front normal of the face, w = 1 for a billboard sprite
    SCENE3D_NORMAL float4 normal : TEXCOORD5;
    // a billboard's axis x and z: point lights look up its shadow there (C3)
    nointerpolation float2 axis : TEXCOORD6;
#ifdef SCENE3D_SMOOTH
    float4 strand : TEXCOORD7; // the way the strands of hair run, 0 = the texture's v; w: how wet, 0..1, or below 0 how much slime is on it
    float4 under : TEXCOORD8;  // what shows through where it is wet: sRGB 0..255, and how much of it; or the slime
#endif
#ifdef SCENE3D_CROWD
    nointerpolation float3 tint : TEXCOORD9; // linear factor on the colour
#endif
    float4 position : SV_Position;
};

// knorke_math::BAYER4: the ordered-dither thresholds of the texture levels, the soft shadows, the stipple and the
// palette dither, indexed [y & 3][x & 3].
static const uint kBayer4[4][4] = { { 0u, 8u, 2u, 10u }, { 12u, 4u, 14u, 6u }, { 3u, 11u, 1u, 9u }, { 15u, 7u, 13u, 5u } };

// By how much the pattern is moved: frames that gather to one picture (`Options3d::temporal`) go through all thresholds.
static uint2 DitherShift = uint2(0u, 0u);

// The threshold of a pixel, 0..15.
uint Bayer(float2 pixel)
{
    uint2 p = (uint2(pixel) + DitherShift) & 3u;
    return kBayer4[p.y][p.x];
}

// Rounds half away from zero, exactly as Rust's f32::round (HLSL's round leaves halves to the implementation).
float RoundAway(float x)
{
    precise float t = trunc(x);
    precise float frac = x - t; // exact
    return abs(frac) >= 0.5 ? t + sign(x) : t;
}

// Alpha of a transparent fragment as the CPU's: knorke_math::step_alpha of draw alpha times texel alpha
// (`alpha * a as f32 / 255.0`), in eighths; 0 (draws nothing) for none or NaN.
float StepAlpha(float alpha, uint texelAlpha)
{
    precise float a = alpha * float(texelAlpha) / 255.0;
    if (!(a > 0.0)) {
        return 0.0;
    }
    return RoundAway(min(a, 1.0) * 8.0) / 8.0;
}

// Fragment programs include only the varyings.
#ifndef SCENE3D_FRAGMENT

// `ViewUniform` of knorke-render3d (view.rs).
cbuffer View : register(b0, space1)
{
    float4 Eye;     // xyz
    float4 Right;   // xyz
    float4 Up;      // xyz
    float4 Forward; // xyz, how far the eye is behind where it looks from
    float4 Proj;    // cx, cy, focal, near (pixels)
    float4 Target;  // width, height (pixels), optional mesh coverage interval
};

// View space of a world point: x right, y up, z depth (View::to_view, dot products left to right).
float3 ToView(float3 world)
{
    precise float3 d = world - Eye.xyz;
    precise float x = d.x * Right.x + d.y * Right.y + d.z * Right.z;
    precise float y = d.x * Up.x + d.y * Up.y + d.z * Up.z;
    precise float z = d.x * Forward.x + d.y * Forward.y + d.z * Forward.z;
    return float3(x, y, z);
}

// Clip position of a view-space point. In front of the near plane the screen position is rounded to 1/16 pixel
// as `project_sub` does, so coverage matches the CPU raster; behind it the plain linear projection, which the
// hardware clips at the near plane. Depth is reverse-Z with an infinite far plane: near / z.
float4 ClipPosition(float3 p)
{
    float2 size = Target.xy;
    if (p.z >= Proj.w) {
        precise float invZ = 1.0 / p.z;
        precise float sx = Proj.x + p.x * invZ * Proj.z;
        precise float sy = Proj.y - p.y * invZ * Proj.z;
        float2 px = float2(RoundAway(sx * 16.0), RoundAway(sy * 16.0)) / 16.0;
        float2 ndc = float2(px.x / size.x * 2.0 - 1.0, 1.0 - px.y / size.y * 2.0);
        return float4(ndc * p.z, Proj.w, p.z);
    }
    float x = (2.0 * Proj.x / size.x - 1.0) * p.z + 2.0 * Proj.z / size.x * p.x;
    float y = (1.0 - 2.0 * Proj.y / size.y) * p.z + 2.0 * Proj.z / size.y * p.y;
    return float4(x, y, Proj.w, p.z);
}

// A vertex the rasterizer drops (outside the depth range).
static const float4 kCulled = float4(0.0, 0.0, -1.0, 1.0);

#endif // SCENE3D_FRAGMENT

#endif
