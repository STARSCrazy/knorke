// Opaque surface colour (3D-2 C3): the texel as TexelPool::sample reads it (nearest, repeat with rem_euclid or
// clamp), the CPU's alpha test (alpha < 128 is a hole) and the colour of the CPU's shading: decoded sRGB times the
// light factor (SurfaceLight: unlit, or lit, 3D-3 C1, with the sun shadow, C2, and point light shadows, C3), fogged
// and graded (C5, SurfaceColor and Grade), written linear (0..1) into the HDR target.
// With texture LOD (C7) the far level as the CPU picks it (SurfaceLevel); a smooth texture mixes texels and levels
// (SmoothSample). The second target takes the face normal
// and view depth for the outlines (3D-3 C6).
#define SCENE3D_FRAGMENT
#define SCENE3D_SUN_SHADOW
#define SCENE3D_MIRROR
#include "scene3d.hlsli"
#include "scene3d_photo.hlsli"
#include "scene3d_texel.hlsli"
#define SCENE3D_LOOK b2
#include "scene3d_look.hlsli"
#include "scene3d_light.hlsli"
#include "scene3d_relief.hlsli"
#ifdef SCENE3D_LAYERS
#include "scene3d_layers.hlsli"
#endif

cbuffer SurfaceDraw : register(b0, space3)
{
    float4 Lod; // texture LOD: on, bias, dither, per face (SurfaceLevel)
};

// The colour of step n in the views that count.
float3 StepColor(uint n)
{
    static const float3 kColors[6] = { float3(0.5, 0.5, 0.5), float3(0.0, 1.0, 0.0), float3(1.0, 1.0, 0.0),
                                       float3(1.0, 0.25, 0.0), float3(1.0, 0.0, 0.0), float3(1.0, 0.0, 1.0) };
    return kColors[min(n, 5u)];
}

// The pixel in a view that shows no light: texture `id`, `whole` texels wide, read at a level `width` wide.
float3 Inspected(SurfaceOut i, uint id, uint whole, uint width)
{
    if (LookOn.w == kInspectLevels) {
        return StepColor(uint(round(log2(float(whole) / float(width)))));
    }
    if (LookOn.w == kInspectLamps) {
        return StepColor(LampsAt(i.position));
    }
    if (LookOn.w == kInspectSurfaces) {
        float2 surface = MappedSurface(id);
        return surface.x > 0.0 ? float3(0.0, surface) : float3(0.25, 0.0, 0.0);
    }
    // Geometry: how fine the page is and its brightness, which no other mesh has
    if (i.face.y > 0.0 || i.face.w <= 0.0) {
        return 0.5;
    }
    float t = 4.0 * i.face.z - 2.0;
    return saturate(float3(t, 2.0 - abs(t), -t)) * i.face.w;
}

#ifdef SCENE3D_SMOOTH
// How thick slime lies at `uv`, 0..1.
float Lumps(float2 uv)
{
    float2 q = uv * 26.0;
    q += 0.8 * sin(q.yx * float2(1.4, 0.9) + float2(0.6, 0.0));
    return 0.5 + 0.25 * (sin(q.x + 0.7 * sin(1.3 * q.y)) + sin(0.9 * q.y + 0.6 * q.x));
}

OpaqueOut main(SurfaceOut i, bool back : SV_IsFrontFace) // the CPU's front faces turn the other way
{
    i.normal.xyz = Normalized(i.normal.xyz) * (back ? -1.0 : 1.0);
#else
OpaqueOut main(SurfaceOut i)
{
#endif
    DitherShift = DitherTurn();
    bool repeat = (i.texture & 0x80000000u) != 0u;
    uint4 info = TextureInfo(i.texture & kTexture);
    uint whole = info.y;
    uint4 base_info = info;
    float foot = Footprint(info, i.uv, i.position, i.near);
#ifdef SCENE3D_SMOOTH
    // also which way the strands of hair run
    Grain grain = GrainAt(i.position, i.uv);
    float3 at = grain.at;
    float3 ax = grain.ax;
    float3 ay = grain.ay;
    float2 ux = grain.ux;
    float2 uy = grain.uy;
    float2 folds = float2(ddx_fine(i.under.x), ddy_fine(i.under.x));
    Strand = (ay * ux.x - ax * uy.x) * (ux.x * uy.y - uy.x * ux.y < 0.0 ? -1.0 : 1.0);
    Round = i.normal.xyz;
    Fine = i.axis.x;
    Finish = FinishOf(i.texture & kTexture);
    Shine = Round;
    Eye eye = (Eye)0;
    if (Finish == kEye) {
        eye = EyeAt(i.uv, at, ax, ay, ux, uy);
        i.uv = eye.uv;
        // Remap the pupil after corneal refraction. Keep the iris rim fixed.
        if (i.axis.y > 0.0) {
            float2 d = i.uv - 0.5;
            float centre = 1.0 - smoothstep(0.25, 0.95, length(d) / kIris);
            i.uv -= d * (0.32 * i.axis.y * centre);
        }
    }
#else
    Grain grain = (Grain)0;
    if (Counts.w != 0u) {
        grain = GrainAt(i.position, i.uv);
    }
#endif
    float2 dx = 0.0;
    float2 dy = 0.0;
#ifdef SCENE3D_PHOTOS
    dx = PhotoStep(ddx_fine(i.uv), Lod);
    dy = PhotoStep(ddy_fine(i.uv), Lod);
#endif
    info = SurfaceLevel(info, i.uv, i.position, i.near, i.face, repeat, Lod);
    if (i.face.w < 0.0) {
        uint rank = Bayer(i.position.xy);
        if (rank < i.face.z || rank >= -i.face.w) discard;
    }
    float4 normal = i.normal;
#ifdef SCENE3D_SMOOTH
    normal.w = 0.0; // how flushed a cheek is, no billboard
#endif
    float3 base;
    bool mixed = TextureSmooth(i.texture & kTexture);
    uint relief = normal.w != 0.0 ? 0u : ReliefOf(i.texture & kTexture);
    uint4 extras = ExtrasOf(i.texture & kTexture);
    Reading reading = { i.uv, foot, whole, mixed, repeat, i.position, Lod, dx, dy };
    if (relief != 0u && asfloat(extras.z) > 0.0) {
#ifdef SCENE3D_SMOOTH
        float3 front = back ? -normal.xyz : normal.xyz;
#else
        float3 front = normal.xyz;
#endif
        reading = Sunk(asfloat(extras.z), relief, front, grain, reading);
        i.uv = reading.uv;
        repeat = reading.repeat;
    }
#ifdef SCENE3D_LAYERS
    Ground ground = (Ground)0;
    ground.relief.z = 1.0;
#endif
    if (mixed) {
#ifdef SCENE3D_LAYERS
        // the shares do not go around the rim
        repeat = false;
#endif
        float4 c;
        if (!PhotoAt(PlaceOf(i.texture & kTexture), kPhotoColor, i.uv, repeat, dx, dy, c)) {
            c = SmoothSample(base_info, i.uv, repeat, Lod.x != 0.0 ? foot + Lod.y : 0.0);
        }
        // soft: of each 2 x 2 pixels as many as the texel covers, without the haze around the strands
        static const float kCut[4] = { 0.35, 0.55, 0.65, 0.45 };
        uint2 corner = uint2(i.position.xy) & 1u;
#ifdef SCENE3D_SMOOTH
        if (Finish == kReflector || Finish == kGlow) {
            // no hole: its alpha says how much of it is band
            Band = saturate((255.0 * c.a - 128.0) / 127.0);
            c.a = c.a < 0.45 ? 0.0 : 1.0;
        }
#endif
        if (c.a < ((LookOn.z & 1u) != 0u ? kCut[corner.y * 2u + corner.x] : 0.5)) {
            discard;
        }
        base = c.rgb;
#ifdef SCENE3D_LAYERS
        float3 shares = SmoothBytes(base_info, i.uv, false, 0.0).rgb;
        ground = GroundAt(Finish - kLayered, shares, i.uv, foot - log2(float(whole)), Lod, dx, dy);
        base = ground.base;
        Layered = ground.surface;
        Finish = 0u;
#endif
    } else {
        uint texel = Sample(info, i.uv, repeat);
        if ((texel >> 24) < 128u) {
            discard;
        }
        base = Decoded(texel);
    }
    float3 shines = GlowAt(extras, base, reading);
    Mapped = MappedAt(ExtrasRow(i.texture & kTexture, 1u), reading);
#ifdef SCENE3D_LAYERS
    {
        float3 n = ground.relief;
#else
    if (relief != 0u) {
        float3 n = ReliefAt(relief, reading);
#endif
#ifdef SCENE3D_SMOOTH
        normal.xyz = Leaned(normal.xyz, n, grain, back ? -1.0 : 1.0);
        Shine = normal.xyz;
        if (Finish == kSkin) {
            // light spreads inside the skin and washes the pores out; only the gloss shows them all
            normal.xyz = Normalized(lerp(normal.xyz, Round, 0.5));
        }
#else
        normal.xyz = LeanedFace(normal.xyz, n, grain);
#endif
    }
#ifdef SCENE3D_SMOOTH
    if (Finish == kSkin) {
        base *= lerp(float3(1.0, 1.0, 1.0), float3(1.24, 0.71, 0.75), saturate(i.normal.w));
    }
    if (any(i.strand.xyz != 0.0)) {
        Strand = i.strand.xyz;
    }
    Damp = Finish == kEye ? 0.0 : max(i.strand.w, 0.0);
    if (i.under.a < 0.0 && i.strand.w == 0.0) {
        // tight cloth pushed together: soft valleys. Each has its own depth, so they
        // end at different places, and none is finer than the pixels.
        float turn = i.under.x;
        float own = frac(sin(round(turn) * 12.9898) * 43758.5453);
        float deep = saturate(-1.5 * i.under.a - 0.6 * own) * saturate(2.0 - 4.0 * length(folds));
        float c = 0.5 + 0.5 * cos(6.2831853 * turn);
        // `deep` times 1.1 mm times c^2 down (Mikkelsen, as for the slime below)
        float slope = deep * 0.0011 * 6.2831853 * c * sin(6.2831853 * turn);
        float3 r1 = cross(ay, Round);
        float3 r2 = cross(Round, ax);
        float area = dot(ax, r1);
        normal.xyz = Normalized(abs(area) * normal.xyz - (area < 0.0 ? -slope : slope) * (folds.x * r1 + folds.y * r2));
        Shine = normal.xyz;
        base *= 1.0 - 0.2 * deep * c * c; // little light gets down there
    }
    if (Damp > 0.0) {
        // cloth and hair drink the water: light is caught between wet threads. Skin does not.
        float drinks = Finish == kSkin ? 0.12 : Finish == kHair ? 0.55 : 0.5;
        // thin cloth full of water scatters less: some of the skin below shows, in the cloth's own colour
        float3 skin = pow(abs(i.under.rgb) / 255.0, 2.2) * lerp(1.0, sqrt(saturate(base)), 0.6);
        base *= 1.0 - drinks * Damp * (1.0 - 0.35 * base);
        // it sticks in patches; between them it stands off in small folds, with air behind, and stays opaque
        float2 q = i.uv * 23.0;
        q += 0.9 * sin(q.yx * float2(1.3, 0.8) + float2(0.0, 1.7));
        float patches = 0.5 + 0.25 * (sin(q.x + 0.6 * sin(1.7 * q.y)) + sin(0.8 * q.y + 0.9 * q.x));
        float folds = pow(1.0 - abs(sin(1.7 * q.x + 0.5 * q.y + 1.4 * sin(0.9 * q.y))), 2.5);
        float sticks = lerp(0.55, 1.0, smoothstep(0.15, 0.7, patches)) * (1.0 - 0.3 * folds * (1.0 - patches));
        base = lerp(base, skin, i.under.a * sticks * smoothstep(0.35, 0.95, Damp));
    }
    if (i.strand.w < 0.0 && Finish != kEye) {
        // slime: opaque, in lumps, smooth over whatever is below
        float lumps = Lumps(i.uv);
        float slime = smoothstep(0.15, 0.4, 0.2 * (lumps - 0.5) - i.strand.w);
        base = lerp(base, pow(abs(i.under.rgb) / 255.0, 2.2) * (0.7 + 0.5 * lumps), slime);
        // the lumps stand out by millimetres (Mikkelsen, "Bump Mapping Unparametrized Surfaces on the GPU", 2010)
        float3 r1 = cross(ay, Round);
        float3 r2 = cross(Round, ax);
        float area = dot(ax, r1);
        float3 slope = (Lumps(i.uv + ux) - lumps) * r1 + (Lumps(i.uv + uy) - lumps) * r2;
        float3 lumpy = Normalized(abs(area) * Round - 0.012 * (area < 0.0 ? -1.0 : 1.0) * slope);
        normal.xyz = Normalized(lerp(normal.xyz, lumpy, 0.9 * slime));
        Shine = normal.xyz;
        Finish = slime > 0.5 ? 0u : Finish;
        Slimy = slime;
    }
    if (Finish == kEye) {
        base *= eye.tint;
        normal.xyz = eye.deep;
        Shine = eye.wet;
    }
#endif
#ifdef SCENE3D_CROWD
    base *= i.tint;
#endif
    if (LookOn.w >= kInspectLevels) {
        return Opaque(Inspected(i, i.texture & kTexture, whole, info.y), i.normal.xyz, i.position);
    }
    if (LookOn.w == kInspectLight) {
        base = 1.0;
        shines = 0.0;
    }
    float3 lit = SurfaceColor(base, i.position, normal, i.axis, i.light, i.texture);
    OpaqueOut o = Opaque(lit + shines, i.normal.xyz, i.position);
    bool bright = Strength(shines) > Strength(lit);
#ifdef SCENE3D_SMOOTH
    bright = bright || (Finish == kGlow && Band > 0.0);
#endif
    if (bright) {
        return Shining(o);
    }
#ifndef SCENE3D_SMOOTH
    if (normal.w != 0.0) {
        return Board(o);
    }
#endif
    return o;
}
