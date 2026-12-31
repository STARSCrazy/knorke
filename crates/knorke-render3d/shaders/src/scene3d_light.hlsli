// The frame's light (3D-3 C1) in the surface programs, as the CPU light (knorke-lighting light_at_impl) computes it
// per sample and the CPU renderer (shade.rs surface_h) applies it: ambient, the sun with Lambert and its hard shadow
// (C2, SunShadow), the frame's point lights with Lambert, falloff and their hard shadow (C3, PointShadow; billboards
// as facing each light), times the draw light, stepped by the light levels and clamped. Soft shadows (C4) take the
// CPU's stepped 3x3 pattern (SoftShadow). Without lighting the unlit factor: the clamped draw light, stepped. Fog
// (C5, SurfaceColor) needs scene3d_look.hlsli included first. Materials (C7, no CPU counterpart) need
// scene3d_texel.hlsli: a texture with a surface adds a specular term (Specular, AmbientSpecular). An environment
// (Environment of light.rs, no CPU counterpart either) takes the place of the ambient light: EnvAround for the
// diffuse light, EnvAlong for what a surface mirrors. A probe (Probe of light.rs, renderer/probe.rs) takes the place
// of both with pictures of the scene itself: ProbeAround and ProbeAlong.
#ifndef KNORKE_SCENE3D_LIGHT_HLSLI
#define KNORKE_SCENE3D_LIGHT_HLSLI

#include "storage.hlsli"

#define MAX_LIGHTS 16
#define MAX_ROOMS 8

// A vertex program that needs the table alone, with Falloff and ConeFactor, says so with its place, SCENE3D_LIGHT_ONLY.
#ifdef SCENE3D_LIGHT_ONLY
#define SCENE3D_LIGHT_SLOT SCENE3D_LIGHT_ONLY
#else
#define SCENE3D_LIGHT_SLOT b1, space3
#endif

// Panels, masks before the lights, the lamps beyond the first 16, what textures bring as extras (pool.rs) and rooms
// with pictures of their own are in programs of their own (RICH of renderer.rs), because code for them slows a program
// down even where nothing uses it.
#ifdef SCENE3D_RICH
static const bool kRich = true;
#else
static const bool kRich = false;
#endif

// `LightUniform` of knorke-render3d (light.rs).
cbuffer Light : register(SCENE3D_LIGHT_SLOT)
{
    float4 LightEye;     // view as ViewUniform: eye xyz
    float4 LightRight;   // xyz
    float4 LightUp;      // xyz
    float4 LightForward; // xyz
    float4 LightProj;    // cx, cy, focal, near (pixels)
    float4 Ambient;      // linear rgb; w: 1 = lighting on, 2 = and light goes beyond white
    float4 SunDir;       // normalized direction the light travels; w: 1 = sun
    float4 SunColor;     // colour times strength; w: mask and light channels (MaskOf, Lit)
    uint4 Counts;        // point lights, light levels, point light soft width (float bits), first surface entry
                         // of the texture table (0 = every texture is matte)
    float4 ShadowOrigin; // sun shadow box (shadow.rs SunRows): origin xyz, half size
    float4 ShadowRight;  // map x axis, near depth
    float4 ShadowUp;     // map y axis, far depth
    float4 Shadow;       // 1 = sun shadow on, bias, map size in texels; the depth axis is SunDir
    float4 SunSoft;      // SunDir normalized once more (the soft pattern's axis), sun soft width
    float4 EnvZenith;    // linear rgb times strength; w: 1 = environment on
    float4 EnvHorizon;   // linear rgb times strength
    float4 EnvGround;    // linear rgb times strength
    float4 ProbeAt;      // where the probe was taken; w: its strength, 0 = no probe
    float4 ProbeMin;     // lower corner of the box its pictures lie on; w: texels a side of a face on level 0
    float4 ProbeMax;     // upper corner (not above the lower one: no box); w: levels
    float4 ShadowNear[3]; // the finer sun shadow boxes, the finest first: origin, half size (0 = none); map k lies
                          // k + 1 maps right of the wide one
    float4 Points[2 * MAX_LIGHTS]; // per light: position, radius; colour times flickered strength, top of its
                                   // maps in the cube atlas + 1
    float4 Cones[3 * MAX_LIGHTS];  // per light its cone (ConeShape): axis, scale (0 = none); map x axis, offset; map
                                   // y axis, left edge of its maps in the atlas
    float4 MirrorEye;     // the view of the last frame's picture (Mirrored), in its pixels: eye; w: 1 = there is one
    float4 MirrorRight;   // xyz; w: width
    float4 MirrorUp;      // xyz; w: height
    float4 MirrorForward; // xyz
    float4 MirrorProj;    // cx, cy, focal, near
    float4 PlaceMin;      // the places the probe's light was taken at (Places of light.rs): the first; w: its entry
    float4 PlaceStep;     // 1 / distance of two neighbours; w: how many of the Rooms there are
    float4 PlaceCount;    // how many each way; w: how much they count beside the one place
    float4 Rooms[3 * MAX_ROOMS]; // per room with pictures of its own (Room of light.rs): where they were taken, their
                                 // first entry in the probe's table; lower corner, 1 / soft width; upper corner
    float4 SunMaskU;      // the sun's mask (SunLight): u of its texture is the sum of x, y and z times these and w
    float4 SunMaskV;      // v
    float4 Extras[MAX_LIGHTS]; // per light its mask and light channels (MaskOf, Lit), how much wider its shadow map is
                               // than the slide of its mask (0 = a profile), texels a side of a face of it
    float4 Panels[2 * MAX_LIGHTS]; // per light with a panel: its middle to its right side and w = 1, its middle to its
                                   // upper side (knorke_scene3d::light::Panel::sides)
    float4 ManyGrid; // the lamps beyond these (many.rs): cells per pixel across and down, layers per doubling of the
                     // distance, layer at 1
    uint4 ManyRows;  // rows of ManyRow: the first cell, the first lamp number; how many lamps (0 = none)
#ifdef SCENE3D_RICH
    float4 SunEdges; // half the sun's width one unit away, number of kept boxes; w: 1 = edges as wide as they are by
                     // nature
    float4 LevelsAt; // the kept boxes: their middle; w: the share of a box around it that its map holds for sure
    float4 Levels[8];    // each, the finest first: the middle of its map, half its side
    uint4 LevelTurns[2]; // the texel each map starts at, x | y << 16: it goes around its edges
#endif
};

// A point light as the table has it.
struct Lamp
{
    float4 at;    // Points
    float4 color;
    float4 axis;  // Cones
    float4 right;
    float4 up;
    float4 extra; // Extras
    float4 wide;  // Panels
    float4 high;
};

Lamp LampAt(uint k)
{
    Lamp lamp = { Points[2u * k], Points[2u * k + 1u], Cones[3u * k], Cones[3u * k + 1u], Cones[3u * k + 2u],
                  Extras[k], Panels[2u * k], Panels[2u * k + 1u] };
    return lamp;
}

#ifndef SCENE3D_LIGHT_ONLY
#ifdef SCENE3D_RICH
#ifndef SCENE3D_MANY
#if defined(SCENE3D_MIRROR) || defined(SCENE3D_BEHIND)
#define SCENE3D_MANY t7
#else
#define SCENE3D_MANY t6
#endif
#endif
struct ManyRow
{
    uint4 r;
};
STORAGE_BUFFER(ManyRow, Many, SCENE3D_MANY, space2);

// The lamp at place j of a run (ManyRun).
Lamp ManyLamp(uint j)
{
    uint row = 8u * STORAGE_LOAD(ManyRow, Many, ManyRows.y + (j >> 2u)).r[j & 3u];
    float4 r[8];
    [unroll] for (uint k = 0u; k < 8u; k++) {
        r[k] = asfloat(STORAGE_LOAD(ManyRow, Many, row + k).r);
    }
    Lamp lamp = { r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7] };
    return lamp;
}

// Where the numbers of the lamps stand that reach the cell of a pixel at depth z, and how many there are: many.rs.
uint2 ManyRun(float2 pixel, float z)
{
    static const uint3 kCells = uint3(16u, 9u, 24u);
    uint2 at = min(uint2(pixel * ManyGrid.xy), kCells.xy - 1u);
    uint layer = uint(clamp(log2(z) * ManyGrid.z + ManyGrid.w, 0.0, float(kCells.z - 1u)));
    uint cell = (layer * kCells.y + at.y) * kCells.x + at.x;
    uint4 two = STORAGE_LOAD(ManyRow, Many, ManyRows.x + (cell >> 1u)).r;
    return (cell & 1u) != 0u ? two.zw : two.xy;
}
#endif

// The sun shadow map (R32F, linear depth along SunDir), read with Load only.
// A program with samplers of its own says where the maps come after them.
#ifndef SCENE3D_SUN_MAP
#define SCENE3D_SUN_MAP t0
#define SCENE3D_CUBE_MAP t1
#endif
Texture2D<float> SunShadowMap : register(SCENE3D_SUN_MAP, space2);
// The cube atlas (R32F): per shadowing point light a row of its six faces, +x -x +y -y +z -z, linear depth along
// each face's axis.
Texture2D<float> CubeShadowMap : register(SCENE3D_CUBE_MAP, space2);

// The probe's table (scene3d_probe.comp.hlsl): the scene around ProbeAt as six pictures, +x -x +y -y +z -z, level
// after level of half the size down to one texel a face, then per side the light of a matte surface facing it.
// After the texel pool's three buffers.
struct ProbeTexel
{
    uint t; // 10 bits per channel of the square root of the linear colour, r lowest
};
#if defined(SCENE3D_MIRROR) || defined(SCENE3D_BEHIND)
#ifndef SCENE3D_PROBE
#define SCENE3D_PROBE t6
#define SCENE3D_LAST t2
#endif
STORAGE_BUFFER(ProbeTexel, Probe, SCENE3D_PROBE, space2);
// The last frame's opaque picture and its view depth, 0 = nothing (scene3d_mirror.frag.hlsl); with SCENE3D_BEHIND this
// frame's, in full size.
Texture2D<float4> Mirrored : register(SCENE3D_LAST, space2);
#else
#ifndef SCENE3D_PROBE
#define SCENE3D_PROBE t5
#endif
STORAGE_BUFFER(ProbeTexel, Probe, SCENE3D_PROBE, space2);
#endif
#endif // SCENE3D_LIGHT_ONLY

// Vec3::dot, left to right.
float Dot3(float3 a, float3 b)
{
    precise float d = a.x * b.x + a.y * b.y + a.z * b.z;
    return d;
}

// How strong a light is: by its brightest channel, as the light levels count.
float Strength(float3 light)
{
    return max(light.r, max(light.g, light.b));
}

// Vec3::cross.
float3 Cross3(float3 a, float3 b)
{
    precise float3 c = float3(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x);
    return c;
}

#ifndef SCENE3D_LIGHT_ONLY
// knorke_scene3d::light::slope_bias of the frame's bias for n.l = ndl.
float SlopeBias(float ndl)
{
    precise float bias = Shadow.y + 2.0 * Shadow.y * (1.0 - saturate(ndl));
    return bias;
}

// How much nearer to the light than the receiver a blocker must be, per world unit of a soft tap's sideways offset
// (knorke-lighting shadow.rs TAP_CONE).
#define TAP_CONE 2.0

static const uint kNearBoxes = 3u;

// The finest sun box that holds `pos` (kNearBoxes = the wide one), and in `share` how much of the light its map
// decides: over its outer tenth ever less, the next coarser box the rest, so that no line shows between two boxes.
uint SunBoxAt(float3 pos, out float share)
{
    share = 1.0;
    for (uint k = 0u; k < kNearBoxes && ShadowNear[k].w > 0.0; k++) {
        float3 e = pos - ShadowNear[k].xyz;
        float out_ = max(abs(Dot3(e, ShadowRight.xyz)), abs(Dot3(e, ShadowUp.xyz))) / ShadowNear[k].w;
        // four texels less than the map: room for soft edges
        float room = 1.0 - 8.0 / Shadow.z - out_;
        if (room > 0.0) {
            share = min(10.0 * room, 1.0);
            return k;
        }
    }
    return kNearBoxes;
}

// knorke-lighting shadow.rs lookup_tap for the sun map: 1 lit, 0 in shadow; outside the map's area or depth range
// lit. A tap `lateral` world units beside the receiver point `centre` counts a blocker only in front of the nearer of
// both depths by bias plus TAP_CONE * lateral; lateral 0 is the hard lookup. The finest box that holds `pos` counts,
// but none finer than `from`. Not for the kept boxes.
float BoxTap(uint from, float3 pos, float3 centre, float lateral, float bias)
{
    precise float3 d = pos - ShadowOrigin.xyz;
    precise float lx = Dot3(d, ShadowRight.xyz);
    precise float ly = Dot3(d, ShadowUp.xyz);
    precise float lz = Dot3(d, SunDir.xyz);
    if (lz < ShadowRight.w || lz > ShadowUp.w) {
        return 1.0;
    }
    float halfSize = ShadowOrigin.w;
    float n = Shadow.z;
    precise float x = (lx / halfSize * 0.5 + 0.5) * n;
    precise float y = (0.5 - ly / halfSize * 0.5) * n;
    if (!(x >= 0.0 && y >= 0.0 && x < n && y < n)) {
        return 1.0;
    }
    for (uint k = from; k < kNearBoxes && ShadowNear[k].w > 0.0; k++) {
        // all origins lie in the plane through 0 across the sun's direction, so the depth is the same
        float3 e = pos - ShadowNear[k].xyz;
        float2 at = float2(0.5 + 0.5 * Dot3(e, ShadowRight.xyz) / ShadowNear[k].w,
                           0.5 - 0.5 * Dot3(e, ShadowUp.xyz) / ShadowNear[k].w) * n;
        if (all(at >= 0.0) && all(at < n)) {
            x = n * float(k + 1u) + at.x;
            y = at.y;
            break;
        }
    }
    float blocker = SunShadowMap.Load(int3(int(x), int(y), 0));
    precise float z = lz;
    if (lateral > 0.0) {
        precise float3 c = centre - ShadowOrigin.xyz;
        z = min(lz, Dot3(c, SunDir.xyz));
    }
    precise float behind = z - bias - TAP_CONE * lateral;
    return behind > blocker ? 0.0 : 1.0;
}

// knorke-lighting shadow.rs lookup_cube_tap: the face by the largest axis of world - light (cube_face, ties to x,
// then y), the point in its light space with the exact axis swaps of cube_light, then as SunTap on the lamp's part of the atlas;
// the centre's depth along the tap's face axis (cube_depth).
// Light `lamp` with a cone has one map instead, along the cone's axis.
float CubeTap(float3 world, float3 centre, float3 light, float lateral, float bias, uint lamp)
{
    precise float3 d = world - light;
    int2 corner = int2(int(Cones[3u * lamp + 2u].w), int(Points[2u * lamp + 1u].w) - 1);
    float4 axis = Cones[3u * lamp];
    float4 up = Cones[3u * lamp + 2u];
    bool cone = axis.w != 0.0;
    float ax = abs(d.x);
    float ay = abs(d.y);
    float az = abs(d.z);
    uint face = 0u;
    float3 l;
    if (cone) {
        l = float3(Dot3(d, Cones[3u * lamp + 1u].xyz), Dot3(d, up.xyz), Dot3(d, axis.xyz));
    } else if (ax >= ay && ax >= az) {
        face = d.x >= 0.0 ? 0u : 1u;
        l = d.x >= 0.0 ? float3(-d.z, d.y, d.x) : float3(d.z, d.y, -d.x);
    } else if (ay >= az) {
        face = d.y >= 0.0 ? 2u : 3u;
        l = d.y >= 0.0 ? float3(-d.x, d.z, d.y) : float3(d.x, d.z, -d.y);
    } else {
        face = d.z >= 0.0 ? 4u : 5u;
        l = d.z >= 0.0 ? d : float3(-d.x, d.y, -d.z);
    }
    if (l.z <= 0.0) {
        return 1.0;
    }
    float n = Extras[lamp].z;
    precise float iw = 1.0 / l.z;
    precise float x = (l.x * iw * 0.5 + 0.5) * n;
    precise float y = (0.5 - l.y * iw * 0.5) * n;
    if (!(x >= 0.0 && y >= 0.0 && x < n && y < n)) {
        return 1.0;
    }
    corner.x += int(face * uint(n));
    float blocker = CubeShadowMap.Load(int3(corner + int2(int(x), int(y)), 0));
    precise float z = l.z;
    if (lateral > 0.0) {
        precise float3 c = centre - light;
        float depth = face < 2u ? c.x : (face < 4u ? c.y : c.z);
        depth = (face & 1u) != 0u ? -depth : depth;
        z = min(l.z, cone ? Dot3(c, axis.xyz) : depth);
    }
    precise float behind = z - bias - TAP_CONE * lateral;
    return behind > blocker ? 0.0 : 1.0;
}

// Vec3Ext::normalized: times 1 / length, zero for zero.
float3 Normalized(float3 v)
{
    precise float l = sqrt(Dot3(v, v));
    precise float3 n = l > 0.0 ? v * (1.0 / l) : float3(0.0, 0.0, 0.0);
    return n;
}

// One tap of the soft pattern: the sun map from box `lamp` on (cube false) or the maps of point light `lamp` at
// `light`, with the normal offset `off` on tap and centre (soft_point).
float Tap(bool cube, float3 p, float3 centre, float lateral, float bias, float3 light, float3 off, uint lamp)
{
    if (cube) {
        precise float3 q = p + off;
        precise float3 c = centre + off;
        return CubeTap(q, c, light, lateral, bias, lamp);
    }
    return BoxTap(lamp, p, centre, lateral, bias);
}

// knorke-lighting shadow.rs soft_shadow: 0, 1/3, 2/3 or 1 at `pos` (normal n) for light along `f` (unit, with the
// basis right, up of light_basis): nine taps on a 3x3 grid `soft` wide, each slid along f onto the receiver plane;
// centre and corners first, all equal = no edge. The lit fraction in thirds, the screen dither picks between the two
// neighbouring steps.
float SoftShadow(float3 pos, float3 n, float3 f, float3 right, float3 up, float soft, float dither, bool cube,
                 float bias, float3 light, float3 off, uint lamp)
{
    precise float nf = Dot3(n, f);
    precise float h = soft * 0.5;
    float centre = Tap(cube, pos, pos, 0.0, bias, light, off, lamp);
    float cone = centre > 0.0 ? h : 0.0;
    // (a, b) of the taps: corners, then edges; sqrt(a^2 + b^2) as the CPU's correctly rounded square root
    static const float2 kTaps[8] = { float2(-1.0, -1.0), float2(1.0, -1.0), float2(-1.0, 1.0), float2(1.0, 1.0),
                                     float2(0.0, -1.0), float2(-1.0, 0.0), float2(1.0, 0.0), float2(0.0, 1.0) };
    float sum = centre;
    for (uint k = 0u; k < 8u; k++) {
        if (k == 4u && (sum == 0.0 || sum == 5.0)) {
            return sum / 5.0;
        }
        float a = kTaps[k].x;
        float b = kTaps[k].y;
        precise float ah = a * h;
        precise float bh = b * h;
        precise float3 d = right * ah + up * bh;
        float t = 0.0;
        if (abs(nf) > 1e-4) {
            precise float raw = -Dot3(n, d) / nf;
            t = isnan(raw) ? 0.0 : clamp(raw, -2.0 * soft, 2.0 * soft);
        }
        precise float3 p = pos + d + f * t;
        precise float lateral = (k < 4u ? 1.41421356 : 1.0) * cone;
        sum += Tap(cube, p, pos, lateral, bias, light, off, lamp);
    }
    precise float v = sum / 3.0;
    float step = floor(v);
    precise float frac = v - step;
    float level = step + (frac > dither + 1e-4 ? 1.0 : 0.0);
    return saturate(level / 3.0);
}

// The ordered dither threshold (0..1) of screen pixel `position` (scene.rs dither_at, the colour dither's matrix).
float DitherAt(float4 position)
{
    return (float(Bayer(position.xy)) + 0.5) / 16.0;
}

#ifdef SCENE3D_RICH
#include "scene3d_penumbra.hlsli"
#endif

// BoxTap, or the same in the kept boxes.
float SunTap(uint from, float3 pos, float3 centre, float lateral, float bias)
{
#ifdef SCENE3D_RICH
    if (SunEdges.y != 0.0) {
        return LevelTap(pos, bias);
    }
#endif
    return BoxTap(from, pos, centre, lateral, bias);
}

// The sun's shadow on a surface point (n.l = ndl) by the maps from box `from` on: hard, or soft over SunSoft.w
// (soft_sun).
float SunShadowFrom(uint from, float4 position, float3 pos, float3 n, float ndl)
{
    float bias = SlopeBias(ndl);
    if (SunSoft.w > 0.0) {
        float3 none = float3(0.0, 0.0, 0.0);
        return SoftShadow(pos, n, SunSoft.xyz, ShadowRight.xyz, ShadowUp.xyz, SunSoft.w, DitherAt(position), false,
                          bias, none, none, from);
    }
    return BoxTap(from, pos, pos, 0.0, bias);
}

float SunShadow(float4 position, float3 pos, float3 n, float ndl)
{
    if (Shadow.x == 0.0) {
        return 1.0;
    }
#ifdef SCENE3D_RICH
    if (SunEdges.w + SunEdges.y != 0.0) {
        return SoftSun(position, pos, n);
    }
#endif
    float share;
    uint box = SunBoxAt(pos, share);
    float lit = SunShadowFrom(box, position, pos, n, ndl);
    return share < 1.0 ? lerp(SunShadowFrom(box + 1u, position, pos, n, ndl), lit, share) : lit;
}

#ifdef SCENE3D_SMOOTH
// The normal between the vertices without a normal map; the program sets it before SurfaceColor.
static float3 Round = float3(0.0, 1.0, 0.0);

// 1 = a single hair among others that cast: it lies nearer to what shades it than any other surface.
static float Fine = 0.0;

// The sun's shadow on a round mesh: the lit share of a square SunSoft.w wide, each texel by how much of it lies in the
// square, so no texel shows. The mesh is flat between its vertices and would shade itself triangle by triangle where
// Round is not: `pos` is lifted off (RoundSunShadow). By the maps from box `from` on.
float RoundSunFrom(uint from, float3 pos, float ndl)
{
    float n = Shadow.z;
    float3 d = pos - ShadowOrigin.xyz;
    float z = Dot3(d, SunDir.xyz);
    float size = 2.0 * ShadowOrigin.w / n;
    float2 at = float2(0.5 * n + Dot3(d, ShadowRight.xyz) / size, 0.5 * n - Dot3(d, ShadowUp.xyz) / size);
    float left = 0.0;
    for (uint k = from; k < kNearBoxes && ShadowNear[k].w > 0.0; k++) {
        float3 e = pos - ShadowNear[k].xyz;
        float fine = 2.0 * ShadowNear[k].w / n;
        float2 by = float2(0.5 * n + Dot3(e, ShadowRight.xyz) / fine, 0.5 * n - Dot3(e, ShadowUp.xyz) / fine);
        if (all(by >= 4.0) && all(by < n - 4.0)) {
            at = by;
            size = fine;
            left = n * float(k + 1u);
            break;
        }
    }
    if (z < ShadowRight.w || z > ShadowUp.w || any(at < 4.0) || any(at >= n - 4.0)) {
        return 1.0;
    }
    float h = clamp(0.5 * SunSoft.w / size, 0.5, 3.5);
    // how the depth of the surface grows from texel to texel
    float2 slope = float2(Dot3(Round, ShadowRight.xyz), -Dot3(Round, ShadowUp.xyz)) / max(ndl, 0.3) * size;
    float bias = 0.006 - 0.0045 * Fine + 0.5 * size;
    int2 lo = int2(at - h);
    int2 hi = int2(at + h);
    float lit = 0.0;
    for (int y = lo.y; y <= hi.y; y++) {
        for (int x = lo.x; x <= hi.x; x++) {
            float2 t = float2(x, y);
            float2 part = min(at + h, t + 1.0) - max(at - h, t);
            float2 off = t + 0.5 - at;
            float mine = z + dot(slope, off) - bias - 0.5 * size * length(off);
            lit += SunShadowMap.Load(int3(int(left) + x, y, 0)) < mine ? 0.0 : part.x * part.y;
        }
    }
    return lit / (4.0 * h * h);
}

// The sun's shadow on a round mesh at `pos`, lifted off along Round, more where the light grazes.
float RoundSunShadow(float4 position, float3 pos)
{
    if (Shadow.x == 0.0) {
        return 1.0;
    }
    float ndl = saturate(-Dot3(Round, SunDir.xyz));
    pos += Round * ((0.004 + 0.012 * (1.0 - ndl)) * (1.0 - 0.8 * Fine));
#ifdef SCENE3D_RICH
    if (SunEdges.w + SunEdges.y != 0.0) {
        return SoftSun(position, pos, any(Face != 0.0) ? Face : Round);
    }
#endif
    float share;
    uint box = SunBoxAt(pos, share);
    float lit = RoundSunFrom(box, pos, ndl);
    return share < 1.0 ? lerp(RoundSunFrom(box + 1u, pos, ndl), lit, share) : lit;
}
#endif

// The shadow of point light `k` (at `lp`, distance d, n.l = ndl) on a surface point, as light_at_impl: pushed about one
// texel at its distance along the normal (normal offset); a billboard (normal.w 1) looks up on its axis at the pixel's
// height, about one texel towards the light (billboard_point_shadow), where its own caster stands.
float PointShadow(uint k, float4 position, float3 pos, float3 n, float4 normal, float2 axis, float3 lp, float d,
                  float ndl)
{
    // how wide the light's map is against a cube face
    float wide = 1.0;
    float face = Extras[k].z;
    if (Cones[3u * k].w != 0.0) {
        float3 right = Cones[3u * k + 1u].xyz;
        wide = 1.0 / max(sqrt(Dot3(right, right)), 1e-6);
    }
    if (normal.w != 0.0) {
        precise float3 q = float3(axis.x, pos.y, axis.y);
        precise float3 to = lp - q;
        precise float3 h = float3(to.x, 0.0, to.z);
        precise float hl = sqrt(Dot3(h, h));
        precise float3 hn = hl > 1e-6 ? h * (1.0 / hl) : float3(0.0, 0.0, 0.0);
        precise float texel = 2.0 * sqrt(Dot3(to, to)) / face * wide;
        precise float3 p = q + hn * (1.5 * texel);
        return CubeTap(p, p, lp, 0.0, SlopeBias(1.0), k);
    }
#ifdef SCENE3D_RICH
    if (SunEdges.w != 0.0 && Panels[2u * k + 1u].w > 0.0) {
#ifdef SCENE3D_SMOOTH
        pos += n * (0.004 + 0.012 * (1.0 - saturate(ndl)));
        n = any(Face != 0.0) ? Face : n;
#endif
        return SoftLamp(k, position, pos, n, lp, sqrt(Panels[2u * k + 1u].w));
    }
#endif
    float soft = asfloat(Counts.z);
    if (soft > 0.0) {
        // soft_point: the pattern across the direction from the light, the normal offset on every tap
        precise float k3 = 3.0 * d / face * wide;
        precise float3 off = n * k3;
        precise float3 fwd = pos - lp;
        float3 f = Normalized(fwd);
        float3 ref = abs(f.y) > 0.99 ? float3(0.0, 0.0, 1.0) : float3(0.0, 1.0, 0.0);
        float3 right = Normalized(Cross3(ref, f));
        float3 up = Cross3(f, right);
        return SoftShadow(pos, n, f, right, up, soft, DitherAt(position), true, SlopeBias(ndl), lp, off, k);
    }
    precise float texel = 2.0 * d / face * wide;
    precise float3 p = pos + n * (1.5 * texel);
    return CubeTap(p, p, lp, 0.0, SlopeBias(ndl), k);
}

#endif // SCENE3D_LIGHT_ONLY

// knorke_scene3d::light::falloff: (1 - (d/r)^2)^2 inside the radius, 0 outside.
float Falloff(float d, float r)
{
    if (!(r > 0.0) || !(d < r)) {
        return 0.0;
    }
    precise float q = d / r;
    precise float t = 1.0 - q * q;
    precise float f = t * t;
    return f;
}

bool IsPanel(Lamp lamp)
{
    return kRich && lamp.wide.w != 0.0;
}

// Falloff of the lamp's light at a distance d, as PointLight::reach. A panel's thins out by itself (PanelShare); its
// radius only ends it.
float LampFalloff(Lamp lamp, float d)
{
    float r = lamp.at.w;
    bool bulb = kRich && lamp.high.w != 0.0;
    float fall = IsPanel(lamp) || bulb ? Falloff(d * d, r * r) : Falloff(d, r);
    return bulb ? fall / max(d * d, lamp.high.w) : fall;
}

// knorke_scene3d::light ConeShape::factor: the share of the light that the lamp's cone lets through towards a point `d`
// away; `to` leads from the point to the light. 1 without a cone.
float ConeFactor(Lamp lamp, float3 to, float d)
{
    if (lamp.axis.w == 0.0) {
        return 1.0;
    }
    precise float c = -Dot3(lamp.axis.xyz, to) / d;
    precise float t = saturate(c * lamp.axis.w + lamp.right.w);
    precise float f = t * t;
    return f;
}

// How much of the view a panel fills from a point `d` from its middle, its solid angle over pi: a small one far away
// lights a surface that faces it by that much of its own brightness. 0 behind it. `to` leads to the middle.
float PanelShare(Lamp lamp, float3 to, float d)
{
    float seen = -4.0 * Dot3(Cross3(lamp.wide.xyz, lamp.high.xyz), to) / d;
    return seen > 0.0 ? seen / (3.14159265 * d * d + 0.5 * seen) : 0.0;
}

#ifndef SCENE3D_LIGHT_ONLY
// Whether a light can reach `pos`; `at` as in Points.
bool Reaches(float4 at, float3 pos)
{
    precise float3 to = at.xyz - pos;
    float r2 = at.w * at.w * 1.001;
    return !(Dot3(to, to) > r2);
}

// The share of its light that a lamp sends to pos past its reach and its cone, before any shadow; `to` leads from pos to
// the lamp, d far. A panel's still thins out by PanelShare.
float LampReach(Lamp lamp, float3 pos, out float3 to, out float d)
{
    precise float3 way = lamp.at.xyz - pos;
    precise float far = sqrt(Dot3(way, way));
    to = way;
    d = far;
    float fall = LampFalloff(lamp, far);
    return fall <= 0.0 || far <= 0.0 ? 0.0 : fall * ConeFactor(lamp, way, far);
}

// How many point lights have a pixel in range, in their cone and before their panel (`Inspect::Lamps`).
uint LampsAt(float4 position)
{
    float2 s = float2(position.x - LightProj.x, LightProj.y - position.y) / LightProj.z;
    float3 pos = LightEye.xyz
        + (LightForward.xyz + LightRight.xyz * s.x + LightUp.xyz * s.y) * (LightProj.w / position.z);
    uint2 run = 0u;
#ifdef SCENE3D_RICH
    if (ManyRows.z != 0u) {
        run = ManyRun(position.xy, LightProj.w / position.z);
    }
#endif
    uint n = 0u;
    for (uint k = 0u; k < Counts.x + run.y; k++) {
        Lamp lamp;
#ifdef SCENE3D_RICH
        if (k >= Counts.x) {
            lamp = ManyLamp(run.x + k - Counts.x);
        } else
#endif
        {
            lamp = LampAt(k);
        }
        float3 to;
        float d;
        if (LampReach(lamp, pos, to, d) > 0.0 && (!IsPanel(lamp) || PanelShare(lamp, to, d) > 0.0)) {
            n++;
        }
    }
    return n;
}

// The texture id + 1 of a light's mask, 0 = none; `bits` also holds the light channels that it does not light.
uint MaskOf(float bits)
{
    return kRich ? asuint(bits) & kTexture : 0u;
}

// Whether a draw is lit by the light with `bits`: they share a light channel. `texture` as the draw passed it on.
bool Lit(uint texture, float bits)
{
    return (((texture | asuint(bits)) >> 23) & 255u) != 255u;
}

// The share of each colour that the lamp's mask (knorke_scene3d::light::LightMask) lets through towards the point that
// `to` leads from.
float3 MaskShare(Lamp lamp, float3 to)
{
    uint id = MaskOf(lamp.extra.x);
    if (id == 0u) {
        return 1.0;
    }
    uint4 info = TextureInfo(id - 1u);
    // right of the lamp as it looks, above and ahead of it; its map's x axis points left
    float3 p = float3(Dot3(to, lamp.right.xyz), -Dot3(to, lamp.up.xyz), -Dot3(to, lamp.axis.xyz));
    if (lamp.extra.y > 0.0) {
        return SmoothSample(info, 0.5 + float2(0.5, -0.5) * lamp.extra.y * p.xy / max(p.z, 1e-6), false, 0.0).rgb;
    }
    // the middles of the first and last row are the lamp's middle and its back, that of the first column its map's x
    static const float kPi = 3.14159265;
    // a cone's right and up are as long as its map is narrow
    float ahead = p.z * length(lamp.right.xyz);
    float down = atan2(length(p.xy), ahead) / kPi * float(info.z - 1u) + 0.5;
    float around = p.x == 0.0 && p.y == 0.0 ? 0.0 : atan2(p.y, -p.x) / (2.0 * kPi) * float(info.y);
    return SmoothSample(info, float2(around + 0.5, down) / float2(info.yz), true, 0.0).rgb;
}

// The next corner `p` of a polygon around a point (Lambert, 1760): adds the arc of the unit sphere from the corner
// before, its length over 2 pi along the normal of its plane, by the fit of Heitz and Hill ("Real-Time Area Lighting: a
// Journey from Research to Production", 2016) instead of acos, which is too coarse on GPUs.
void PanelCorner(float3 p, inout float3 sum, inout float4 last)
{
    p = Normalized(p);
    if (last.w != 0.0) {
        float x = Dot3(last.xyz, p);
        float y = abs(x);
        float a = 0.8543985 + (0.4965155 + 0.0145206 * y) * y;
        float b = 3.4175940 + (4.1616724 + y) * y;
        float arc = x > 0.0 ? a / b : 0.5 / sqrt(max(1.0 - x * x, 1e-7)) - a / b;
        sum += Cross3(last.xyz, p) * arc;
    }
    last = float4(p, 1.0);
}

// The light of the panel on a matte surface facing unit direction n, as a vector: its dot product with n is the share
// of a surface as bright as the panel all around. Exact, also where the panel dips below the surface's horizon.
float3 PanelLight(Lamp lamp, float3 to, float3 n)
{
    float3 r = lamp.wide.xyz;
    float3 u = lamp.high.xyz;
    float3 corners[4] = { to - r - u, to - r + u, to + r + u, to + r - u };
    float3 sum = 0.0;
    float4 last = 0.0;
    float3 first = 0.0;
    // the last side ends at the first corner above the horizon
    for (uint k = 0u; k < 4u; k++) {
        float3 a = corners[k];
        float3 b = corners[(k + 1u) & 3u];
        float da = Dot3(a, n);
        float db = Dot3(b, n);
        if (da > 0.0) {
            first = last.w == 0.0 ? a : first;
            PanelCorner(a, sum, last);
        }
        if ((da > 0.0) != (db > 0.0)) {
            float3 at = a + (b - a) * (da / (da - db));
            first = last.w == 0.0 ? at : first;
            PanelCorner(at, sum, last);
        }
    }
    if (last.w != 0.0) {
        PanelCorner(first, sum, last);
    }
    return sum;
}

// The way from a surface to the point of the panel its highlight comes from (Karis, "Real Shading in Unreal Engine 4",
// 2013): where the mirrored view direction `r` meets the panel, or the point of the panel next to that.
float3 PanelPoint(Lamp lamp, float3 to, float3 r)
{
    float3 facing = Cross3(lamp.wide.xyz, lamp.high.xyz);
    // a direction past the plane goes on along it, to the side of the panel it is nearest to
    float3 off = r * (Dot3(facing, to) / min(Dot3(facing, r), -1e-3 * length(facing))) - to;
    float2 at = float2(Dot3(off, lamp.wide.xyz) / Dot3(lamp.wide.xyz, lamp.wide.xyz),
                       Dot3(off, lamp.high.xyz) / Dot3(lamp.high.xyz, lamp.high.xyz));
    at = clamp(at, -1.0, 1.0);
    return to + lamp.wide.xyz * at.x + lamp.high.xyz * at.y;
}

// What the sun's mask (knorke_scene3d::light::SunMask) leaves of each colour at `pos`; it must have one.
float3 SunShare(float3 pos)
{
    float2 uv = float2(Dot3(pos, SunMaskU.xyz) + SunMaskU.w, Dot3(pos, SunMaskV.xyz) + SunMaskV.w);
    return SmoothSample(TextureInfo(MaskOf(SunColor.w) - 1u), uv, true, 0.0).rgb;
}

// The sun's colour at `pos`.
float3 SunLight(float3 pos)
{
    return MaskOf(SunColor.w) == 0u ? SunColor.rgb : SunColor.rgb * SunShare(pos);
}

// knorke_scene3d::light::step_light: levels steps by the strongest channel, keeping the hue.
float3 StepLight(float3 l, uint levels)
{
    if (levels == 0u) {
        return l;
    }
    float m = max(max(l.x, l.y), l.z);
    if (!(m > 0.0)) {
        return float3(0.0, 0.0, 0.0);
    }
    float n = float(levels);
    precise float s = RoundAway(m * n) / n / m;
    precise float3 o = l * s;
    return o;
}

// Whether light goes beyond white (Options3d::open_light).
bool Open()
{
    return Ambient.w > 1.0;
}

// Light as the picture takes it: up to white, or as bright as it is.
float3 Cut(float3 c)
{
    return Open() ? max(c, 0.0) : saturate(c);
}

// The surface of texture `id` (pool.rs, TexelPool::surfaces): roughness (0 = matte) and metallic.
float2 SurfaceOf(uint id)
{
    if (Counts.w == 0u) {
        return float2(0.0, 0.0);
    }
    return asfloat(STORAGE_LOAD(TexInfo, Infos, Counts.w + id).info.xy);
}

// The normal map of texture `id` (pool.rs): its id, how often it repeats in the upper half; 0 = none.
uint ReliefOf(uint id)
{
    return Counts.w == 0u ? 0u : STORAGE_LOAD(TexInfo, Infos, Counts.w + id).info.w;
}

// One of the two rows of extras of texture `id` (pool.rs); 0 = none.
uint4 ExtrasRow(uint id, uint row)
{
    if (!kRich) {
        return 0u;
    }
    uint z = Counts.w == 0u ? 0u : STORAGE_LOAD(TexInfo, Infos, Counts.w + id).info.z;
    return (z >> 31) != 0u ? STORAGE_LOAD(TexInfo, Infos, ((z & 0x7fffffffu) >> 4) + row).info : 0u;
}

// The map of its glow + 1 (0 = itself), the strength of that, the depth of its relief, how much varnish lies on it.
uint4 ExtrasOf(uint id)
{
    return ExtrasRow(id, 0u);
}

// What the map of a surface (Textures::set_surface_map) says at the place seen: the share of the light from all around
// that gets there, and factors on roughness and metallic. The program sets it before SurfaceColor.
static float3 Mapped = float3(1.0, 1.0, 1.0);

// The share of the sun that the relief of the surface itself lets through; the program sets it before SurfaceColor.
static float SunIn = 1.0;

#ifndef SCENE3D_SMOOTH
// Whether a normal map leans the normal of a flat face, and that face's own, towards the eye; the program sets both
// before SurfaceColor. Shadows fall on the face: its relief is not in the maps.
static bool Leans = false;
static float3 Facet = float3(0.0, 1.0, 0.0);
#endif

#ifdef SCENE3D_SMOOTH
// `Finish` of knorke-scene3d. The program sets both before SurfaceColor; Strand is the direction in the world in
// which the texture's v grows (any length).
static const uint kSkin = 1u;
static const uint kHair = 2u;
static const uint kEye = 3u;
static const uint kReflector = 4u;
static const uint kGlow = 5u;
static const uint kCloth = 6u;
static uint Finish = 0u;
#ifdef SCENE3D_LAYERS
// Roughness and metallic of the mix (scene3d_layers.hlsli) in place of the texture's own, and how much of it mirrors.
static float3 Layered = float3(0.0, 0.0, 0.0);
#endif
// How much of a texel with one of the last two is band.
static float Band = 0.0;
// How wet it is, 0..1.
static float Damp = 0.0;
// How much slime is on it.
static float Slimy = 0.0;
// The normal that mirrors, where it is not the one that scatters.
static float3 Shine = float3(0.0, 1.0, 0.0);
static float3 Strand = float3(0.0, 1.0, 0.0);

uint FinishOf(uint id)
{
    uint z = Counts.w == 0u ? 0u : STORAGE_LOAD(TexInfo, Infos, Counts.w + id).info.z;
    return (z >> 31) != 0u ? z & 15u : z;
}

// An eyeball: its texture shows the iris in the middle, kIris of its width in radius.
static const float kIris = 0.24;

struct Eye
{
    float2 uv;   // where the texture is seen, through the cornea
    float3 tint; // of the texture's colour
    float3 deep; // the normal that scatters: the iris is a bowl, lit on the side away from the light
    float3 wet;  // the normal that mirrors: the cornea stands out of the ball
};

// The eyeball at `uv`, `at` from the camera (world); the rest is how both change to the next pixel right and down.
Eye EyeAt(float2 uv, float3 at, float3 ax, float3 ay, float2 ux, float2 uy)
{
    Eye e;
    e.uv = uv;
    e.tint = 1.0;
    e.deep = Round;
    e.wet = Round;
    float turn = ux.x * uy.y - uy.x * ux.y;
    if (abs(turn) < 1e-12) {
        return e;
    }
    // the world along u and v
    float3 pu = (ax * uy.y - ay * ux.y) / turn;
    float3 pv = (ay * ux.x - ax * uy.x) / turn;
    float2 d = uv - 0.5;
    float r = length(d) / kIris;
    float3 off = pu * d.x + pv * d.y;
    float3 away = Normalized(off - Round * Dot3(off, Round));
    float wide = kIris * sqrt(Dot3(pu, pu)); // the iris' radius in the world
    float inside = 1.0 - smoothstep(0.92, 1.12, r);
    e.wet = Normalized(Round + away * (0.45 * min(r, 1.0) * inside));
    e.deep = Normalized(Round - away * (0.7 * min(r, 1.0) * inside));
    // down through the cornea to the iris behind it
    float3 ray = refract(Normalized(at), e.wet, 1.0 / 1.336);
    float down = max(-Dot3(ray, Round), 0.3);
    float3 slip = (ray + Round * down) * (0.4 * wide * saturate(1.0 - r * r) / down);
    e.uv = uv + float2(Dot3(slip, pu) / max(Dot3(pu, pu), 1e-12), Dot3(slip, pv) / max(Dot3(pv, pv), 1e-12));
    // redder and darker towards the lids, the most below the upper one
    float lid = smoothstep(0.9, 2.0, r);
    e.tint = lerp(float3(1.0, 1.0, 1.0), float3(0.70, 0.50, 0.45), lid);
    e.tint *= 1.0 - 0.5 * smoothstep(0.25, 1.15, off.y / wide);
    return e;
}

// The highlight of strands along unit vector t (Kajiya and Kay, "Rendering Fur with Three Dimensional Textures",
// 1989), in two bands as Marschner et al. measured them ("Light Scattering from Human Hair Fibers", 2003): a white one
// off the outside, and further along the strand a wider one that went through and took on the hair's colour.
float3 HairSpecular(float3 n, float3 v, float3 l, float3 base)
{
    float3 h = Normalized(v + l);
    float3 t = Normalized(Strand - n * Dot3(n, Strand));
    // each strand lies a little differently; how bright it is beside the others tells them apart, in any colour
    float turn = 0.08 * sin(3.0 * log2(max(base.g, 1e-4)));
    float a = Dot3(Normalized(t + n * (turn + 0.08)), h);
    float b = Dot3(Normalized(t + n * (turn - 0.12)), h);
    float outer = pow(saturate(1.0 - a * a), 90.0);
    float inner = pow(saturate(1.0 - b * b), 14.0);
    return float3(0.14, 0.13, 0.12) * outer + base * (2.2 * inner);
}

// Light from behind through the strands towards the eye, in the hair's colour.
float3 HairGlow(float3 v, float3 l, float3 base)
{
    float through = saturate(-Dot3(v, l));
    through *= through;
    return sqrt(base) * (0.8 * through * through);
}

// Factor on a Lambert term n.l = ndl > 0 of skin: light that seeps through it, red the furthest, fills the slope
// towards the shadow. It ends with the Lambert term, so the shadow maps need no exception.
float3 SkinLight(float ndl)
{
    return pow(max(ndl, 1e-3), float3(-0.24, -0.10, -0.06));
}

// Factor on the Lambert term of rough cloth: brighter where light or eye graze it (Burley, "Physically Based Shading at
// Disney", 2012, at roughness 0.9).
float ClothLight(float ndl, float ndv, float ldh)
{
    float most = 0.8 * ldh * ldh;
    float a = pow(1.0 - saturate(ndl), 5.0);
    float b = pow(1.0 - saturate(ndv), 5.0);
    return 0.92 * (1.0 + (most - 0.1) * a) * (1.0 + (most - 0.1) * b);
}
#endif

// What a surface (normal n, reflectance f0 at normal incidence, roughness) mirrors towards the eye (unit v) of light
// from unit direction l with n.l = ndl > 0, as a factor on that light's Lambert term: GGX, height-correlated Smith
// and Schlick, times pi because the Lambert term carries no 1/pi either.
float3 Specular(float3 n, float3 v, float3 l, float ndl, float3 f0, float rough)
{
    float3 h = Normalized(v + l);
    float ndv = max(Dot3(n, v), 1e-4);
    float ndh = saturate(Dot3(n, h));
    float vdh = saturate(Dot3(v, h));
    float a = rough * rough;
    float a2 = a * a;
    float d = ndh * ndh * (a2 - 1.0) + 1.0;
    float vis = 0.5 / (ndl * sqrt(ndv * ndv * (1.0 - a2) + a2) + ndv * sqrt(ndl * ndl * (1.0 - a2) + a2));
    float w = 1.0 - vdh;
    float w2 = w * w;
    float3 f = f0 + (1.0 - f0) * (w2 * w2 * w);
    return f * (a2 / (d * d) * vis);
}

#ifdef SCENE3D_SMOOTH
// What light `e` from unit direction l, `shadow` of it arriving, adds to the light on a round mesh and to what it
// mirrors, by the Finish. n scatters, `Shine` mirrors.
void AddLight(float3 e, float shadow, float3 n, float3 v, float3 l, float3 f0, float rough, inout float3 lit,
              inout float3 spec)
{
    float ndl = Dot3(n, l);
    float glance = Dot3(Shine, l);
    if (Finish == kHair) {
        // strands scatter all around themselves: light reaches past the edge a solid thing has
        lit += e * (shadow * saturate((ndl + 0.25) / 1.25));
        spec += e * shadow * (HairSpecular(n, v, l, f0) * saturate(glance + 0.1) + HairGlow(v, l, f0));
        return;
    }
    if (ndl > 0.0) {
        // where a shadow ends, light seeps on under the skin, red the furthest
        if (Finish == kSkin) {
            lit += e * ndl * SkinLight(ndl) * pow(shadow, float3(0.7, 1.05, 1.15));
        } else {
            float by = Finish == kCloth ? ClothLight(ndl, Dot3(n, v), Dot3(l, Normalized(v + l))) : 1.0;
            lit += e * (ndl * shadow * by);
        }
    }
    if (Finish == kReflector && ndl > 0.0) {
        // small beads send light back within a narrow cone, wide enough here for a lamp beside the eye
        spec += e * (shadow * Band * 5.0 * pow(saturate(Dot3(v, l)), 60.0) * saturate(4.0 * ndl));
    }
    if (rough > 0.0 && glance > 0.0) {
        if (Finish == kEye) {
            // The spark that makes an eye look alive. The sun's own often lies under the upper lid and in the shade of
            // brow and lashes, so it moves half way to the middle and keeps a part of its strength there.
            l = Normalized(l + v * 1.2);
            glance = saturate(Dot3(Shine, l));
            shadow = max(shadow, 0.6) * 4.0;
            rough = max(rough, 0.2);
        }
        float3 m = Specular(Shine, v, l, glance, f0, rough);
        if (Finish == kSkin) {
            // a thin film of oil over the matte skin
            m = lerp(m, Specular(Shine, v, l, glance, f0, 0.6 * rough), 0.25);
        }
        spec += e * (glance * shadow) * m;
    }
}
#endif

// What the surface mirrors of the ambient light, taken as the same from every direction (Karis, "Physically Based
// Shading on Mobile", 2014: a fit of the pre-integrated environment term). Keeps metals from going black where no
// lamp reflects.
float3 AmbientSpecular(float3 f0, float rough, float ndv)
{
    float4 r = rough * float4(-1.0, -0.0275, -0.572, 0.022) + float4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * ndv)) * r.x + r.y;
    float2 ab = float2(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

// The environment seen along unit direction d: from the horizon up to the zenith, most of the change near the
// horizon as in a real sky, and the ground a little below the horizon.
float3 EnvAlong(float3 d)
{
    if (d.y >= 0.0) {
        return lerp(EnvHorizon.rgb, EnvZenith.rgb, sqrt(d.y));
    }
    return lerp(EnvHorizon.rgb, EnvGround.rgb, saturate(-8.0 * d.y));
}

// The environment's light on a matte surface facing unit direction n, also what a fully rough surface mirrors
// along n: the ground from below, the mean sky from above, half of each sideways.
float3 EnvAround(float3 n)
{
    float3 sky = 0.5 * (EnvZenith.rgb + EnvHorizon.rgb);
    return lerp(EnvGround.rgb, sky, 0.5 * n.y + 0.5);
}

// The views the probe's pictures were taken with (renderer/probe.rs FACES): forward, right and up of each face.
static const float3 ProbeForward[6] = {
    float3(1.0, 0.0, 0.0), float3(-1.0, 0.0, 0.0), float3(0.0, 1.0, 0.0),
    float3(0.0, -1.0, 0.0), float3(0.0, 0.0, 1.0), float3(0.0, 0.0, -1.0)
};
static const float3 ProbeRight[6] = {
    float3(0.0, 0.0, 1.0), float3(0.0, 0.0, -1.0), float3(1.0, 0.0, 0.0),
    float3(1.0, 0.0, 0.0), float3(-1.0, 0.0, 0.0), float3(1.0, 0.0, 0.0)
};
static const float3 ProbeUp[6] = {
    float3(0.0, 1.0, 0.0), float3(0.0, 1.0, 0.0), float3(0.0, 0.0, 1.0),
    float3(0.0, 0.0, -1.0), float3(0.0, 1.0, 0.0), float3(0.0, 1.0, 0.0)
};

// The face of the probe direction d (any length) runs through.
uint ProbeFace(float3 d)
{
    float3 a = abs(d);
    if (a.x >= a.y && a.x >= a.z) {
        return d.x > 0.0 ? 0u : 1u;
    }
    if (a.y >= a.z) {
        return d.y > 0.0 ? 2u : 3u;
    }
    return d.z > 0.0 ? 4u : 5u;
}

// Where d crosses `face` (its own), in texels of a level with n a side from the picture's top left corner: the pixel
// of the face's view, right of and below its centre, as SurfaceLight turns a pixel into a ray.
float2 ProbeSpot(float3 d, uint face, float n)
{
    float depth = max(Dot3(d, ProbeForward[face]), 1e-20);
    return (float2(Dot3(d, ProbeRight[face]), -Dot3(d, ProbeUp[face])) * (0.5 / depth) + 0.5) * n;
}

// Entry k of the probe's table as linear colour.
float3 ProbeColor(uint k)
{
    uint t = STORAGE_LOAD(ProbeTexel, Probe, k).t;
    float3 c = float3(float(t & 1023u), float((t >> 10u) & 1023u), float((t >> 20u) & 1023u)) * (1.0 / 1023.0);
    return c * c * exp2(4.0 * float(t >> 30u));
}

// Where the pictures that ProbeLevel reads start in the table: the probe's own, or those of a room.
static uint ProbeFirst = 0u;

// The probe's picture along d on one level: the four texels around the spot, mixed. A texel beyond an edge of the
// face is the neighbouring face's, so the pictures join without a seam; beyond a corner there is none (three faces
// meet there) and the other three share its part.
float3 ProbeLevel(float3 d, uint level)
{
    uint face = ProbeFace(d);
    uint whole = uint(ProbeMin.w);
    int n = int(whole >> level);
    // the levels before this one hold 6 * (whole^2 + (whole/2)^2 + ...) texels; a level goes face after face, row
    // after row
    uint first = ProbeFirst + 8u * (whole * whole - uint(n * n));
    float2 t = ProbeSpot(d, face, float(n)) - 0.5;
    float2 f = floor(t);
    float2 w = t - f;
    int2 p = int2(f);
    if (p.x >= 0 && p.y >= 0 && p.x < n - 1 && p.y < n - 1) {
        // all four in this face, as nearly always
        uint k = first + uint((int(face) * n + p.y) * n + p.x);
        float3 top = lerp(ProbeColor(k), ProbeColor(k + 1u), w.x);
        float3 bottom = lerp(ProbeColor(k + uint(n)), ProbeColor(k + uint(n) + 1u), w.x);
        return lerp(top, bottom, w.y);
    }
    float3 sum = float3(0.0, 0.0, 0.0);
    float total = 0.0;
    for (int c = 0; c < 4; c++) {
        float2 corner = float2(float(c & 1), float(c >> 1));
        int2 q = p + int2(c & 1, c >> 1);
        bool beyondX = q.x < 0 || q.x >= n;
        bool beyondY = q.y < 0 || q.y >= n;
        if (beyondX && beyondY) {
            continue;
        }
        float2 part = lerp(1.0 - w, w, corner);
        uint from = face;
        if (beyondX || beyondY) {
            // through the texel's centre, which lies on the plane of this face beside it
            float2 s = (float2(q) + 0.5) * (2.0 / float(n)) - 1.0;
            float3 through = ProbeForward[face] + ProbeRight[face] * s.x - ProbeUp[face] * s.y;
            from = ProbeFace(through);
            q = clamp(int2(floor(ProbeSpot(through, from, float(n)))), 0, n - 1);
        }
        sum += ProbeColor(first + uint((int(from) * n + q.y) * n + q.x)) * (part.x * part.y);
        total += part.x * part.y;
    }
    return sum / total;
}

// What a surface of roughness `rough` mirrors of the probe along d: the rougher, the higher the level and the wider
// the blur (the curve is Unity's for a chain of halved levels).
float3 ProbeAlong(float3 d, float rough)
{
    float last = ProbeMax.w - 1.0;
    float level = rough * (1.7 - 0.7 * rough) * last;
    uint l0 = min(uint(level), uint(last));
    uint l1 = min(l0 + 1u, uint(last));
    return lerp(ProbeLevel(d, l0), ProbeLevel(d, l1), saturate(level - float(l0))) * ProbeAt.w;
}

// The probe's light on a matte surface facing unit direction n: the table ends with that light for the six sides
// (scene3d_probe.comp.hlsl), and the squares of n mix the three sides the surface faces.
float3 ProbeSides(uint first, float3 n)
{
    float3 w = n * n;
    float3 c = ProbeColor(first + (n.x > 0.0 ? 0u : 1u)) * w.x
        + ProbeColor(first + (n.y > 0.0 ? 2u : 3u)) * w.y
        + ProbeColor(first + (n.z > 0.0 ? 4u : 5u)) * w.z;
    return c * ProbeAt.w;
}

// How much a surface at `pos` facing n takes from room k: all inside, less and less beside it. From a little before the
// surface, so that the far side of a wall takes nothing.
float RoomShare(uint k, float3 pos, float3 n)
{
    float4 lo = Rooms[3u * k + 1u];
    float3 p = pos + n / lo.w;
    float3 beside = max(max(lo.xyz - p, p - Rooms[3u * k + 2u].xyz), 0.0);
    return saturate(1.0 - length(beside) * lo.w);
}

uint RoomCount()
{
    return kRich ? uint(PlaceStep.w) : 0u;
}

// Of a place's entries in the table (scene3d_probe.comp.hlsl): directions a side of the distances, entries in all.
static const uint kPlaceNodes = 9u;
static const uint kPlaceBlock = 6u + 6u * kPlaceNodes * kPlaceNodes;

// How much a surface facing n takes from the place whose entries start at `first`; `way` leads there. A hundredth from
// behind it, for one that has no other, and little where something stands between, by how far away things are around
// that direction (the bound of Chebyshev, as in variance shadow maps). No distance was kept beyond `reach`.
float PlaceSeen(uint first, float3 way, float3 n, float reach)
{
    float d = length(way);
    // to a little before the surface, or it would hide itself
    float3 ray = n * (0.1 * d) - way;
    float gone = min(length(ray), reach);
    uint face = ProbeFace(ray);
    float2 t = clamp(ProbeSpot(ray, face, float(kPlaceNodes - 1u)), 0.0, float(kPlaceNodes - 1u));
    float2 f = min(floor(t), float(kPlaceNodes - 2u));
    float2 w = t - f;
    uint k = first + 6u + (face * kPlaceNodes + uint(f.y)) * kPlaceNodes + uint(f.x);
    float2 sum = 0.0; // the mean of the distances and of their squares
    for (uint c = 0u; c < 4u; c++) {
        uint2 corner = uint2(c & 1u, c >> 1u);
        float2 part = lerp(1.0 - w, w, float2(corner));
        uint two = STORAGE_LOAD(ProbeTexel, Probe, k + corner.y * kPlaceNodes + corner.x).t;
        float mean = f16tof32(two & 0xffffu);
        float differ = f16tof32(two >> 16u);
        sum += part.x * part.y * float2(mean, mean * mean + differ * differ);
    }
    // fades in over the first tenth of the way before the surface
    float seen = max(saturate(10.0 * Dot3(way, n) / d), 0.01);
    if (gone > sum.x) {
        float spread = max(sum.y - sum.x * sum.x, 1e-4 * sum.x * sum.x);
        // the bound never says none, and it can be a hundred times brighter outside
        float past = saturate(1.25 * spread / (spread + (gone - sum.x) * (gone - sum.x)) - 0.25);
        seen *= past * past * past;
    }
    return seen;
}

// The same at `pos`: mixed from the eight places around it, where the light was taken at places.
float3 ProbeAround(float3 pos, float3 n)
{
    float3 one = 0.0;
    if (PlaceCount.w < 1.0) {
        uint whole = uint(ProbeMin.w);
        uint sides = 8u * whole * whole - 2u;
        uint rooms = RoomCount();
        if (rooms == 0u) {
            one = ProbeSides(sides, n);
        } else {
            float total = 0.0;
            float most = 0.0;
            [loop] for (uint j = 0u; j <= rooms; j++) {
                // the probe last, as ProbeMirrored
                float share = j < rooms ? RoomShare(j, pos, n) : 1.0 - most;
                if (share > 0.0) {
                    one += share * ProbeSides(sides + (j < rooms ? uint(Rooms[3u * j].w) : 0u), n);
                    total += share;
                    most = max(most, share);
                }
            }
            one /= total;
        }
        if (PlaceCount.w <= 0.0) {
            return one;
        }
    }
    float3 last = PlaceCount.xyz - 1.0;
    float3 t = clamp((pos - PlaceMin.xyz) * PlaceStep.xyz, 0.0, last);
    float3 lo = min(floor(t), max(last - 1.0, 0.0));
    float3 w = t - lo;
    // Places::reach
    float3 apart = select(PlaceStep.xyz > 0.0, 1.0 / max(PlaceStep.xyz, 1e-9), 0.0);
    float reach = any(apart > 0.0) ? 2.0 * length(apart) : 1000.0;
    // whether a place is seen counts a little nearer to the eye, which is on the right side of every wall: at the foot of
    // one a place behind it would not be told from one before it
    float3 eye = LightEye.xyz - pos;
    float3 open = pos + eye * min(0.1 * reach / max(length(eye), 1e-6), 0.5);
    float3 sum = 0.0;
    float total = 0.0;
    for (uint k = 0u; k < 8u; k++) {
        float3 corner = float3(float(k & 1u), float((k >> 1u) & 1u), float(k >> 2u));
        float3 part = lerp(1.0 - w, w, corner);
        float share = part.x * part.y * part.z;
        if (share > 0.0) {
            float3 p = lo + corner;
            uint first = uint(PlaceMin.w) + kPlaceBlock * uint((p.z * PlaceCount.y + p.y) * PlaceCount.x + p.x);
            // where no place is seen, all count; it can be a thousand times brighter outside
            share *= PlaceSeen(first, PlaceMin.xyz + p * apart - open, n, reach) + 1e-7;
            sum += share * ProbeSides(first, n);
            total += share;
        }
    }
    return lerp(one, sum / total, PlaceCount.w);
}

// Where to look up pictures taken at `at` in the box lo, hi for a ray from `pos` along unit direction r: towards the
// point where the ray leaves the box, seen from where they were taken. So the mirror image of a wall on the box sits
// where the wall is, wherever the mirror is. A surface on a wall of the box or beyond it mirrors as the nearest point
// of the box. Without a box r itself: the scene is far away.
float3 ProbeDir(float3 pos, float3 r, float3 at, float3 lo, float3 hi)
{
    if (any(hi <= lo)) {
        return r;
    }
    float3 from = clamp(pos, lo, hi);
    float3 wall = float3(r.x > 0.0 ? hi.x : lo.x, r.y > 0.0 ? hi.y : lo.y, r.z > 0.0 ? hi.z : lo.z);
    float3 t = float3(
        abs(r.x) > 1e-6 ? (wall.x - from.x) / r.x : 3.0e38,
        abs(r.y) > 1e-6 ? (wall.y - from.y) / r.y : 3.0e38,
        abs(r.z) > 1e-6 ? (wall.z - from.z) / r.z : 3.0e38);
    return from + r * min(t.x, min(t.y, t.z)) - at;
}

// What a surface at `pos` with the normal m and roughness `rough` mirrors along r of the rooms and, as far as none is
// near, of the probe. One loop over both: a second place that reads pictures makes the driver compile much longer.
float3 ProbeMirrored(float3 pos, float3 m, float3 r, float rough)
{
    float3 mix = 0.0;
    float total = 0.0;
    float most = 0.0;
    uint rooms = RoomCount();
    [loop] for (uint k = 0u; k <= rooms; k++) {
        float share = 1.0 - most;
        float3 at = ProbeAt.xyz;
        float3 lo = ProbeMin.xyz;
        float3 hi = ProbeMax.xyz;
        ProbeFirst = 0u;
        if (k < rooms) {
            share = RoomShare(k, pos, m);
            most = max(most, share);
            at = Rooms[3u * k].xyz;
            lo = Rooms[3u * k + 1u].xyz;
            hi = Rooms[3u * k + 2u].xyz;
            ProbeFirst = uint(Rooms[3u * k].w);
        }
        if (share > 0.0) {
            mix += share * ProbeAlong(ProbeDir(pos, r, at, lo, hi), rough);
            total += share;
        }
    }
    return mix / total;
}

#ifdef SCENE3D_MIRROR
// How far a mirror looks for things, and in how many steps.
static const float kMirrorFar = 12.0;
static const int kMirrorSteps = 48;

// What a smooth surface at `pos` sees along unit direction d in the last frame's picture, alpha = how sure: 0 where
// that picture does not show it, and what the probe knows stands. A step over the picture at a time, so that nothing
// is skipped near by and nothing is walked twice far off; `dither` (0..1) hides the steps.
float4 MirrorAlong(float3 pos, float3 d, float rough, float dither)
{
    float sure = 1.0 - smoothstep(0.2, 0.4, rough);
    if (MirrorEye.w == 0.0 || sure <= 0.0) {
        return 0.0;
    }
    float3 from = pos - MirrorEye.xyz;
    float3 a = float3(Dot3(from, MirrorRight.xyz), Dot3(from, MirrorUp.xyz), Dot3(from, MirrorForward.xyz));
    float3 b = float3(Dot3(d, MirrorRight.xyz), Dot3(d, MirrorUp.xyz), Dot3(d, MirrorForward.xyz));
    // a ray back to the eye would need the far side of things
    sure *= saturate(1.0 + 3.0 * b.z);
    float nearest = 2.0 * MirrorProj.w;
    if (a.z <= nearest || sure <= 0.0) {
        return 0.0;
    }
    b = a + b * (b.z < 0.0 ? min(kMirrorFar, 0.99 * (nearest - a.z) / b.z) : kMirrorFar);
    // x, y and 1 / depth change evenly over the picture
    float3 p = float3(MirrorProj.xy + float2(a.x, -a.y) * (MirrorProj.z / a.z), 1.0 / a.z);
    float3 q = float3(MirrorProj.xy + float2(b.x, -b.y) * (MirrorProj.z / b.z), 1.0 / b.z);
    float2 size = float2(MirrorRight.w, MirrorUp.w);
    // only as far as the picture goes
    float2 way = q.xy - p.xy;
    float2 room = float2(way.x > 0.0 ? size.x - p.x : p.x, way.y > 0.0 ? size.y - p.y : p.y);
    float part = saturate(min(room.x / max(abs(way.x), 1e-3), room.y / max(abs(way.y), 1e-3)));
    float3 by = (q - p) * part;
    int n = int(clamp(max(abs(by.x), abs(by.y)), 1.0, float(kMirrorSteps)));
    by /= float(n);
    float last = a.z;
    for (int k = 0; k < n; k++) {
        float3 s = p + by * (float(k) + dither);
        float z = 1.0 / s.z;
        float there = Mirrored.Load(int3(int2(s.xy), 0)).a;
        // behind what is drawn, but not so far that it passes behind it
        float slack = 0.01 + 0.01 * z;
        if (there > 0.0 && z > there + slack && min(last, z) < there + 0.25) {
            float3 lo = s - by;
            float3 hi = s;
            for (int j = 0; j < 4; j++) {
                float3 mid = 0.5 * (lo + hi);
                float t = Mirrored.Load(int3(int2(mid.xy), 0)).a;
                if (t > 0.0 && 1.0 / mid.z > t + slack) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            // rougher and farther away: wider
            float wide = 0.4 * rough * abs(1.0 / hi.z - a.z) * MirrorProj.z * hi.z;
            // without what stands before the thing hit
            float4 c = 0.0;
            for (int j = 0; j < 5; j++) {
                float2 off = j == 0 ? 0.0 : wide * float2(j < 3 ? 1.0 : -1.0, (j & 1) != 0 ? 1.0 : -1.0);
                float4 t = Mirrored.Load(int3(int2(clamp(hi.xy + off, 0.0, size - 1.0)), 0));
                c += t.a > 1.0 / hi.z - 0.3 ? float4(t.rgb, 1.0) : 0.0;
            }
            if (c.a == 0.0) {
                break;
            }
            float2 edge = saturate(10.0 * min(hi.xy, size - hi.xy) / size);
            return float4(c.rgb / c.a, sure * edge.x * edge.y);
        }
        last = z;
    }
    return 0.0;
}
#endif

// What a surface at pos with the normal m mirrors along the way to the eye, unit v with m.v = ndv.
float3 MirroredLight(float4 position, float3 pos, float3 m, float3 v, float ndv, float rough)
{
    float3 r = m * (2.0 * ndv) - v;
    float3 around = Ambient.rgb;
    if (ProbeAt.w != 0.0) {
        around = ProbeMirrored(pos, m, r, rough);
    } else if (EnvZenith.w != 0.0) {
        // a rough surface gathers light from all around the mirrored view direction
        around = lerp(EnvAlong(r), EnvAround(r), rough);
    }
#ifdef SCENE3D_MIRROR
#ifdef SCENE3D_SMOOTH
    if (Finish == 0u)
#endif
    {
        float4 seen = MirrorAlong(pos, r, rough, DitherAt(position));
        around = lerp(around, seen.rgb, seen.a);
    }
#endif
    return around;
}

// How much varnish lies on the surface (Surface::coat), as SurfaceColor sets it, and what SurfaceLight finds that it
// mirrors, before the share, and takes from the light below. It lies over the relief, facing Film.
static float Coat = 0.0;
static float3 Varnish = float3(0.0, 0.0, 0.0);
static float Veil = 0.0;
static float3 Film = float3(0.0, 1.0, 0.0);
static const float kFilm = 0.1; // its roughness

// Light e from unit direction l in the varnish.
void AddVarnish(float3 e, float3 v, float3 l)
{
    float g = Dot3(Film, l);
    if (Coat > 0.0 && g > 0.0) {
        Varnish += e * g * Specular(Film, v, l, g, float3(0.04, 0.04, 0.04), kFilm);
    }
}

// The light from all around on a matte surface at pos with the normal n.
float3 Around(float3 pos, float3 n)
{
    if (ProbeAt.w != 0.0) {
        return ProbeAround(pos, n);
    }
    return EnvZenith.w != 0.0 ? EnvAround(n) : Ambient.rgb;
}

// The way to where the highlight of a panel lies on a surface that faces m, and how much of its light is in it: spread
// over the panel it is as much wider as the panel looks, and as much weaker, for a mirror shows the panel as bright as
// it is. A lobe covers 4 pi a^2 n.v, less at a glance.
float PanelGloss(Lamp lamp, float3 to, float share, float3 m, float3 v, float rough, out float3 way)
{
    float ndv = Dot3(m, v);
    way = Normalized(PanelPoint(lamp, to, m * (2.0 * ndv) - v));
    float a = rough * rough;
    float lobe = a * a * max(ndv, 1e-2);
    return share * lobe / (lobe + 0.25 * share);
}

// Adds light k of the frame, or one without a shadow, to the light `l` on a surface and to what it mirrors, `s`.
void AddLamp(Lamp lamp, uint k, float4 position, float3 pos, float3 n, float3 v, float4 normal, float2 axis, float3 f0,
             float rough, inout float3 l, inout float3 s)
{
    precise float3 to;
    precise float d;
    float fall = LampReach(lamp, pos, to, d);
    bool panel = IsPanel(lamp);
    float share = panel ? PanelShare(lamp, to, d) : 1.0;
    if (fall <= 0.0 || share <= 0.0) {
        return;
    }
    float3 color = lamp.color.rgb;
    if (MaskOf(lamp.extra.x) != 0u) {
        color *= MaskShare(lamp, to);
    }
    precise float ndl = normal.w != 0.0 ? 1.0 : Dot3(n, to) / d;
    float3 sum = 0.0;
    float much = 0.0;
    if (panel) {
        // a billboard faces it: Panel::share
        sum = normal.w != 0.0 ? n * (share / (1.0 + 0.5 * share)) : PanelLight(lamp, to, n);
        much = length(sum);
        if (much <= 0.0) {
            return;
        }
    }
#ifndef SCENE3D_SMOOTH
    else if (ndl <= 0.0) {
        if (Coat <= 0.0) {
            return;
        }
        ndl = 0.0;
    }
#endif
    float3 front = n;
    float facing = ndl;
#ifndef SCENE3D_SMOOTH
    if (Leans) {
        front = Facet;
        facing = Dot3(Facet, to) / d;
    }
#endif
    float shadow =
        lamp.color.w == 0.0 ? 1.0 : PointShadow(k, position, pos, front, normal, axis, lamp.at.xyz, d, max(facing, 0.0));
#ifndef SCENE3D_SMOOTH
    if (Leans) {
        shadow *= saturate(8.0 * facing);
    }
#endif
    if (panel) {
        float3 e = color * fall;
#ifdef SCENE3D_SMOOTH
        float3 none = 0.0;
        AddLight(e * much, shadow, n, v, sum / much, f0, 0.0, l, none);
        float3 m = Shine;
#else
        e *= shadow;
        l += e * Dot3(sum, n);
        float3 m = n;
#endif
        if (rough > 0.0) {
            float3 way;
            e *= PanelGloss(lamp, to, share, m, v, rough, way);
#ifdef SCENE3D_SMOOTH
            AddLight(e, shadow, n, v, way, f0, rough, none, s);
#else
            float glance = Dot3(n, way);
            if (glance > 0.0) {
                s += e * glance * Specular(n, v, way, glance, f0, rough);
            }
#endif
        }
        if (Coat > 0.0) {
            float3 way;
            float gloss = PanelGloss(lamp, to, share, Film, v, kFilm, way);
            AddVarnish(color * (fall * shadow * gloss), v, way);
        }
        return;
    }
    AddVarnish(color * (fall * shadow), v, to / d);
#ifdef SCENE3D_SMOOTH
    AddLight(color * fall, shadow, n, v, to / d, f0, rough, l, s);
#else
    precise float3 e = color * ndl * fall * shadow;
    l += e;
    if (rough > 0.0) {
        s += e * Specular(n, v, to / d, ndl, f0, rough);
    }
#endif
}

// The light factor of a lit surface pixel (SV_Position `position`), with its front normal (xyz, w = 1 billboard), a
// billboard's axis and the draw light. With rough > 0 `spec` takes the mirrored light of a surface with reflectance
// f0 (stepped and clamped like the factor, to add to the colour); else 0. `texture` as the draw passed it on.
float3 SurfaceLight(float4 position, float4 normal, float2 axis, float light, float3 f0, float rough, uint texture,
                    out float3 spec)
{
    // the world position as the CPU's world_pos: the ray through the pixel centre (position.xy) to the view depth,
    // which is near / depth (reverse-Z)
    precise float z = LightProj.w / position.z;
    precise float sx = (position.x - LightProj.x) / LightProj.z;
    precise float sy = (LightProj.y - position.y) / LightProj.z;
    precise float3 ray = LightForward.xyz + LightRight.xyz * sx + LightUp.xyz * sy;
    precise float len = sqrt(Dot3(ray, ray));
    precise float3 r = len > 0.0 ? ray * (1.0 / len) : float3(0.0, 0.0, 0.0);
    precise float3 pos = LightEye.xyz + r * (z / Dot3(r, LightForward.xyz));
#ifdef SCENE3D_SMOOTH
    if (Dot3(Shine, r) > 0.0) {
        Shine = Normalized(Shine - r * Dot3(Shine, r));
    }
#endif
#if defined(SCENE3D_SMOOTH) && defined(SCENE3D_RICH)
    Face = FaceNormal(position);
#endif
    // the normal faces the eye, as the CPU's light samples
    float3 n = normal.xyz;
    float away = Dot3(n, pos - LightEye.xyz);
    if (away > 0.0) {
#ifdef SCENE3D_SMOOTH
        // near the outline a normal between vertices may point past it: back to the edge of what the eye sees
        n = Normalized(n - r * Dot3(n, r));
#else
        n = -n;
#endif
    }
    bool env = EnvZenith.w != 0.0;
    bool probe = ProbeAt.w != 0.0;
    precise float3 l = Around(pos, n) * Mapped.x;
#ifdef SCENE3D_SMOOTH
    if (Finish == kSkin) {
        // light from all around comes back out of the skin warmer, or shade makes it grey
        l *= float3(1.10, 0.98, 0.88);
    }
#endif
    float3 v = float3(0.0, 0.0, 0.0);
    float3 s = float3(0.0, 0.0, 0.0);
    Film = n;
    if (rough > 0.0) {
        v = Normalized(LightEye.xyz - pos);
#ifdef SCENE3D_SMOOTH
        float3 m = Shine;
#else
        float3 m = n;
#endif
        float ndv = Dot3(m, v);
        float facing = 0.0;
        if (Coat > 0.0) {
            // smooth over the relief below
#ifdef SCENE3D_SMOOTH
            Film = Normalized(Round - r * max(Dot3(Round, r), 0.0));
#else
            Film = Leans ? Facet : n;
#endif
            facing = saturate(Dot3(Film, v));
            Veil = 0.04 + 0.96 * pow(1.0 - facing, 5.0);
        }
        // the surface, then its varnish: in a loop for the reason ProbeMirrored has one
        [loop] for (int k = Coat > 0.0 ? 1 : 0; k >= 0; k--) {
            float seen = k > 0 ? facing : ndv;
            float gloss = k > 0 ? kFilm : rough;
            Varnish = s;
            s = MirroredLight(position, pos, k > 0 ? Film : m, v, seen, gloss)
                * AmbientSpecular(k > 0 ? float3(0.04, 0.04, 0.04) : f0, gloss, saturate(seen)) * Mapped.x;
        }
#ifdef SCENE3D_SMOOTH
        if (Finish == kEye) {
            s *= 2.0; // the sky in the cornea, a little plainer than it is
        }
        if (Finish == kCloth) {
            float sunward = 0.0;
            if (SunDir.w != 0.0) {
                // the sky is brightest around the sun, which the six sides of the probe do not tell: without this a
                // leg in the shade is one flat grey
                sunward = smoothstep(-1.0, 0.6, -Dot3(n, SunDir.xyz));
                l *= lerp(0.68, 1.36, sunward);
            }
            // the threads that stand up at the edge
            float edge = 1.0 - saturate(ndv);
            s = l * (lerp(0.06, 0.18, sunward) * edge * edge * edge);
        }
        if (Finish == kHair) {
            // strands mirror a whole ring of the surroundings each, which leaves no picture of them
            s = l * f0 * 0.3;
        }
#endif
    }
    if (SunDir.w != 0.0 && Lit(texture, SunColor.w)) {
        float3 sun = SunLight(pos);
#ifdef SCENE3D_SMOOTH
        float shadow = RoundSunShadow(position, pos);
        AddLight(sun, shadow * SunIn, n, v, -SunDir.xyz, f0, rough, l, s);
        AddVarnish(sun * shadow, v, -SunDir.xyz);
#else
        float ndl = max(-Dot3(n, SunDir.xyz), 0.0);
        if (ndl > 0.0 || Coat > 0.0) {
            // one call for both: the driver compiles each copy of it for seconds
            float facing = Leans ? -Dot3(Facet, SunDir.xyz) : ndl;
            float shadow = SunShadow(position, pos, Leans ? Facet : n, facing);
            if (Leans) {
                shadow *= saturate(8.0 * facing);
            }
            AddVarnish(sun * shadow, v, -SunDir.xyz);
            if (Leans) {
                shadow *= SunIn;
            }
            precise float3 e = sun * ndl * shadow;
            l += e;
            if (rough > 0.0) {
                s += e * Specular(n, v, -SunDir.xyz, ndl, f0, rough);
            }
        }
#endif
    }
    uint lamps = Counts.x;
#ifdef SCENE3D_RICH
    uint2 run = 0u;
    if (ManyRows.z != 0u) {
        run = ManyRun(position.xy, z);
    }
    lamps += run.y;
#endif
    // one loop for both kinds: the driver compiles each copy of AddLamp for seconds
    [loop] for (uint k = 0u; k < lamps; k++) {
        Lamp lamp;
        uint shaded = k;
#ifdef SCENE3D_RICH
        if (k >= Counts.x) {
            lamp = ManyLamp(run.x + k - Counts.x);
            shaded = 0u;
        } else
#endif
        {
            lamp = LampAt(k);
        }
        if (Reaches(lamp.at, pos) && Lit(texture, lamp.extra.x)) {
            AddLamp(lamp, shaded, position, pos, n, v, normal, axis, f0, rough, l, s);
        }
    }
#ifdef SCENE3D_SMOOTH
    if (Finish == kSkin && !Open()) {
        // red is full first; cut off by itself it would turn bright skin green
        l /= max(max(l.x, max(l.y, l.z)), 1.0);
    }
#endif
    precise float3 lit = l * light;
    spec = Cut(StepLight(s * light, Counts.y));
    return Cut(StepLight(lit, Counts.y));
}

// SurfaceOf with what its map says there.
float2 MappedSurface(uint id)
{
    float2 surface = SurfaceOf(id);
    // MIN_ROUGHNESS of pool.rs; 0 = matte
    return float2(surface.x > 0.0 ? max(surface.x * Mapped.y, 0.045) : 0.0, surface.y * Mapped.z);
}

// shade.rs surface_h: the colour of a surface pixel of linear colour `base` under the frame's light and fog (C5).
// Unlit, the light levels step light times fog together, and the fog colour fills what the distance took away.
// Lit, a `texture` (as the draw passed it on) with a surface (C7) keeps base * (1 - metallic) for the diffuse light and adds what it
// mirrors; billboards stay matte (they face every light, so they have no highlight).
float3 SurfaceColor(float3 base, float4 position, float4 normal, float2 axis, float light, uint texture)
{
    float z = ViewDepth(position);
    bool fogOn = FogColor.w != 0.0;
    if (Ambient.w == 0.0) {
        // the legacy directional shading by the face normal, unlit only (C6)
        float l = light;
        if (LegacySun.w > 0.0) {
            precise float lam = max(-Dot3(normal.xyz, LegacySun.xyz), 0.0);
            precise float s = 1.0 - LegacySun.w + LegacySun.w * lam;
            precise float ls = l * s;
            l = ls;
        }
        l = saturate(l);
        float f = fogOn ? FogBlend(z) : 1.0;
        precise float lf = l * f;
        if (Counts.y > 0u) {
            float n = float(Counts.y);
            precise float s = RoundAway(lf * n) / n;
            lf = s;
            precise float r = lf / l;
            f = l > 0.0 ? min(r, 1.0) : 1.0;
        }
        float fade = fogOn ? 1.0 - min(f, 1.0) : 0.0;
        precise float3 c = base * lf + FogColor.rgb * fade;
        return c;
    }
#ifdef SCENE3D_LAYERS
    float2 surface = Layered.xy;
#else
    float2 surface = normal.w != 0.0 ? float2(0.0, 0.0) : MappedSurface(texture & kTexture);
#endif
    float3 f0 = lerp(float3(0.04, 0.04, 0.04), base, surface.y);
#ifdef SCENE3D_SMOOTH
    if (Finish == kCloth) {
        base *= 0.85; // no dyed or bleached thread is as white as paper
    }
    if (Finish == kHair) {
        f0 = base; // HairSpecular tints with it
    } else if (Finish == kSkin) {
        // lips: thin and moist, so red and glossy
        surface.x *= 1.0 - 0.55 * smoothstep(2.3, 3.2, base.r / max(base.g, 0.01));
    }
    if (Damp > 0.0) {
        // a film of water: smooth over skin, broken by the threads of cloth
        float film = Finish == kSkin ? 0.22 : 0.42;
        surface.x = lerp(surface.x > 0.0 ? surface.x : 1.0, min(surface.x > 0.0 ? surface.x : 1.0, film), Damp);
    }
    surface.x = lerp(surface.x, 0.16, Slimy);
#endif
    Coat = surface.x > 0.0 && normal.w == 0.0 ? asfloat(ExtrasOf(texture & kTexture).w) : 0.0;
    float3 spec;
    float3 l = SurfaceLight(position, normal, axis, light, f0, surface.x, texture, spec);
#ifdef SCENE3D_LAYERS
    spec *= Layered.z;
#endif
    float f = fogOn ? FogBlend(z) : 1.0;
    if (surface.x > 0.0) {
        float3 m = base * (1.0 - surface.y) * l + spec;
        if (Coat > 0.0) {
            m = m * (1.0 - Coat * Veil) + Coat * Cut(StepLight(Varnish * light, Counts.y));
        }
#ifdef SCENE3D_SMOOTH
        if (Finish == kGlow) {
            m += base * (1.5 * Band);
        }
        if (Finish != 0u && !Open()) {
            // too bright: paler, not another hue
            m /= max(max(m.x, max(m.y, m.z)), 1.0);
        }
#endif
        m = Cut(m);
        return m * f + FogColor.rgb * (1.0 - f);
    }
    precise float3 c = base * l * f + FogColor.rgb * (1.0 - f);
    return c;
}

#endif // SCENE3D_LIGHT_ONLY

#endif
