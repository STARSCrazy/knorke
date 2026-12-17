// Light rows (ADR 0019): the light with the shadow looked up in the lamp's row. Two texels per angle hold the four
// runs (rn, rf, base, top); a run blocks if the heights the ray passes over its piece before the receiver meet its
// interval (ADR 0019, "Die Lichtzeile"). As in Chiaro's trace the last texel before the receiver does not count.
// A lamp with a size reads two more texels, written by lightrow_edge.frag, and is soft along and across the ray.
// A partly transparent run that blocks multiplies the light by its transmittance, once per run as Chiaro once per
// crossing (shadow_trace.hlsli). For a lamp with a size that is decided on the ray to the lamp's middle and the result
// is the smaller of it and the opaque runs' sight, as Chiaro's min(visibility, transmittance): Chiaro's thin fringe
// outside such a shadow (opening narrowed by the opacity) is left out, its edge stays hard.
// A pattern obstacle is such a run; where the pattern pass found its crossing, the pattern at the height of this
// pixel's ray there takes the place of the run's transmittance (lightrow_pattern.hlsli), as Chiaro's crossing. For a
// lamp with a size it is the pattern's mean over the patch the lamp's square shines through towards the receiver
// (half-width size (r - q) / r at a crossing q from the lamp), so the pattern's shadow blurs as the lamp's many rays
// would blur it, and not on that one ray's verdict alone.
// lightrow_light.frag, lightrow_light_exact.frag and lightrow_light_direction.frag are this file for the three
// target layouts of the light pass (surface_light.hlsli); lightrow_light_flat.frag for a frame without surface and
// material buffer (KNORKE_FLAT in lightrow_surface.hlsli).
// The *_mask programs (CHI_LIGHT_MASK with CHI_POINT_LIGHTS, masked point and spot lights) multiply by the mask as
// Chiaro's (surface_light.hlsli); a window mask's ray ends at the window: the runs nearer the lamp than the window
// do not count (`Clip`). The lamp keeps its size, as Chiaro's ray to the window keeps the angle of the lamp's.
// The profile atlas after all other samplers, as in Chiaro's light_sdf_surface.frag: a lamp without a profile does
// not read it (profile.hlsli); the mask atlas after the pattern resources.
// The *_medium programs (CHI_MEDIUM) multiply by the transmittance of the medium world map from the receiver to the
// lamp's nearest point as Chiaro's (surface_light.hlsli, light_sdf.frag); its map after every other sampler, its
// block after the pattern block.
#ifdef CHI_MATERIAL_EXACT
#define CHI_PROFILE_SLOT 8
#else
#define CHI_PROFILE_SLOT 7
#endif
#if defined(CHI_LIGHT_MASK) && defined(CHI_MATERIAL_EXACT)
#define CHI_MASK_SLOT 11
#define CHI_MEDIUM_MAP_SLOT 12
#elif defined(CHI_LIGHT_MASK)
#define CHI_MASK_SLOT 10
#define CHI_MEDIUM_MAP_SLOT 11
#elif defined(CHI_MATERIAL_EXACT)
#define CHI_MEDIUM_MAP_SLOT 11
#else
#define CHI_MEDIUM_MAP_SLOT 10
#endif
#define CHI_MEDIUM_MAP_PARAMS_SLOT 3
#include "lightrow_surface.hlsli"
#include "storage.hlsli"

Texture2D<float4> RowFirst : register(t3, space2);
Texture2D<float4> RowSecond : register(t4, space2);
SamplerState RowFirstSampler : register(s3, space2);  // nearest
SamplerState RowSecondSampler : register(s4, space2); // nearest
Texture2D<float4> EdgeFirst : register(t5, space2);   // lightrow_edge.frag; read for lamps with a size only
Texture2D<float4> EdgeSecond : register(t6, space2);
SamplerState EdgeFirstSampler : register(s5, space2);  // nearest
SamplerState EdgeSecondSampler : register(s6, space2); // nearest

// After the profile atlas, read only on angles with a partly transparent run in a frame with pattern obstacles: the
// crossings of the pattern pass, Chiaro's pattern atlas, the records and the polygon corners (`Through`).
#include "lightrow_pattern.hlsli"
#define ROW_PATTERN_RESOURCES(cross, atlas, obstacles, patterns, data)                                         Texture2D<float4> RowCross : register(t##cross, space2);                                               SamplerState RowCrossSampler : register(s##cross, space2);                                             Texture2D<float4> PatternAtlas : register(t##atlas, space2);                                           SamplerState PatternAtlasSampler : register(s##atlas, space2);                                         STORAGE_BUFFER(GpuPatternObstacle, PatternObstacles, t##obstacles, space2);                STORAGE_BUFFER(GpuPattern, Patterns, t##patterns, space2); STORAGE_BUFFER(uint, PatternData, t##data, space2);
// The storage buffers follow all samplers, the mask atlas and the medium map too.
#if defined(CHI_MEDIUM) && defined(CHI_LIGHT_MASK) && defined(CHI_MATERIAL_EXACT)
ROW_PATTERN_RESOURCES(9, 10, 13, 14, 15)
#elif defined(CHI_MEDIUM) && defined(CHI_LIGHT_MASK)
ROW_PATTERN_RESOURCES(8, 9, 12, 13, 14)
#elif defined(CHI_MEDIUM) && defined(CHI_MATERIAL_EXACT)
ROW_PATTERN_RESOURCES(9, 10, 12, 13, 14)
#elif defined(CHI_MEDIUM)
ROW_PATTERN_RESOURCES(8, 9, 11, 12, 13)
#elif defined(CHI_LIGHT_MASK) && defined(CHI_MATERIAL_EXACT)
ROW_PATTERN_RESOURCES(9, 10, 12, 13, 14)
#elif defined(CHI_LIGHT_MASK)
ROW_PATTERN_RESOURCES(8, 9, 11, 12, 13)
#elif defined(CHI_MATERIAL_EXACT)
ROW_PATTERN_RESOURCES(9, 10, 11, 12, 13)
#else
ROW_PATTERN_RESOURCES(8, 9, 10, 11, 12)
#endif

// `PatternParams` of knorke-light2d; all 0 in a frame without pattern obstacles.
cbuffer PatternParams : register(b2, space3)
{
    float4 PatternMaskToWorldX;
    float4 PatternMaskToWorldY;
    float4 PatternAtlasSize; // xy 1 / atlas size, zw atlas size
};

#define ROW_PATTERN_GEOMETRY
#define ROW_PATTERN_LIGHT
#include "lightrow_pattern.hlsli"
#include "lightrow_runs.hlsli"

// The crossings of angle texel `a` (lightrow_pattern.frag); none without a partly transparent run.
float4 Crossings(float a, float row, float4 pass)
{
    if (PatternAtlasSize.z <= 0.0 || all(pass <= 0.0)) {
        return float4(0.0, 0.0, 0.0, 0.0);
    }
    return RowCross.SampleLevel(RowCrossSampler, RowUV(a, row, RowSize.y), 0.0);
}

// Where the heights a run sees end on the receiver's side: up to the last texel that counts, but down to the receiver
// for the run the receiver stands in, as Chiaro's first sample (one texel from a receiver in an obstacle) sweeps the
// heights back to the receiver (zBack in shadow_trace.hlsli). Else a receiver just below the top of the obstacle it
// stands on is lit by a ray that dips under that top only within the last texel (Syndicate m1, plan 17). Only where
// the obstacle reaches four texels towards the lamp: at a rim the row's run is wider than the texels Chiaro samples
// (figure tops of wet_street lit in Chiaro).
float NearEnd(float4 run, float r)
{
    return run.y >= r && run.x <= r - 4.0 * RowSize.z ? r : min(run.y, r - RowSize.z);
}

// slope: the ray's height at distance q from the lamp is zl - slope * q. NearEnd only under a lamp above the receiver:
// one below it sees the receiver's height on the far side of the ray, and Chiaro lights such a place (the cut-open
// hall's wall tops in iso_night cutaway).
bool Blocks(float4 run, float zl, float slope, float r)
{
    if (run.y <= 0.0 || run.x >= r - RowSize.z) {
        return false; // empty slot, or the run begins behind the place
    }
    float a = zl - slope * run.x;
    float b = zl - slope * (slope > 0.0 ? NearEnd(run, r) : min(run.y, r - RowSize.z));
    return max(a, b) >= run.z && min(a, b) < run.w - RowSize.w;
}

// The lamp heights from which a run hides the place (r, z), as (from, to); empty if from >= to. The ray from height
// c' reaches height c at distance q if c' = (c - z q / r) / (1 - q / r); over the run's piece that is a stretch
// of heights between the values at its two ends. With the lamp's own height this is `Blocks`.
float2 Hidden(float4 run, float z, float r)
{
    if (run.y <= 0.0 || run.x >= r - RowSize.z) {
        return float2(1e30, 1e30);
    }
    // At the receiver itself (q = 1) every lamp height or none hides it; stop just short of it.
    float2 q = float2(run.x, min(NearEnd(run, r), r - 1e-2)) / r;
    float2 from = (run.z - z * q) / (1.0 - q);
    float2 to = (run.w - RowSize.w - z * q) / (1.0 - q);
    return float2(min(from.x, from.y), max(to.x, to.y));
}

// A window mask's ray ends `from` texels from the lamp (0: at the lamp): the part of a run nearer the lamp does not
// count, a run wholly nearer is an empty slot.
float4 Clip(float4 run, float from)
{
    return run.y <= from ? float4(0.0, 0.0, 0.0, 0.0) : float4(max(run.x, from), run.yzw);
}

void ClipRuns(inout float4 runs[kRuns], float from)
{
    for (int k = 0; k < kRuns; ++k) {
        runs[k] = Clip(runs[k], from);
    }
}

// What the blocking runs let through: all of them (`hard`), or the partly transparent ones only. A run with a
// crossing reads its pattern at the height the ray has there. A hard lamp seeks the entry on its own ray (`ground`,
// `dir`) around the stored crossing, which is that of the angle's middle ray: the interpolated pattern shows the
// difference (probe "zaun hart"). A ray that leaves the run's interval before that crossing (rising out through the
// top, falling out through the bottom) never reaches it: coming from the receiver it enters where it leaves, so a
// hard lamp seeks its entry around the last quarter texel still inside, as Chiaro and lightrow_truth.frag do. A lamp
// with a size keeps the stored crossing: its one ray stands for many that blur the pattern, and the sharper entry
// measured worse there (probe "zaun weich"). A tile grid's crossing does not store the entered cell, so every lamp
// seeks it. `size`: the lamp's (0: a hard lamp).
float Through(float4 runs[kRuns], float4 pass, float4 crossings, float2 ground, float2 dir, float zl, float slope,
              float r, float size)
{
    bool hard = size <= 0.0;
    float through = 1.0;
    for (int k = 0; k < kRuns; ++k) {
        if ((hard || pass[k] > 0.0) && Blocks(runs[k], zl, slope, r)) {
            float open = pass[k];
            for (int c = 0; c < 2; ++c) {
                float f = crossings[2 * c];
                float whole = floor(f);
                if (f > 0.0 && floor(whole / 65536.0) == float(k)) {
                    uint id = uint(whole) & 0xFFFFu;
                    float q = runs[k].y - ((f - whole) * 4.0 - 1.0);
                    float3 exit = float3(q, crossings[2 * c + 1], 0.0);
                    float h = zl - slope * q;
                    float top = runs[k].w - RowSize.w;
                    if (hard && (h >= top || h < runs[k].z)) {
                        float leave = (zl - (h >= top ? top : runs[k].z)) / slope;
                        q = (ceil(leave * 4.0) - 1.0) * 0.25;
                    }
                    if (hard || STORAGE_LOAD(GpuPatternObstacle, PatternObstacles, id - 1u).kind.x == kPatternTileGrid) {
                        exit = PatternExit(id, PatternWorld(ground), PatternWorldStep(dir), q - 1.0, q + 1.0);
                    }
                    open = PatternPass(id, exit.y, uint(exit.z), zl - slope * exit.x, open, size * (r - exit.x) / r);
                }
            }
            through *= open;
        }
    }
    return through;
}

static const float kFar = 1e30;

// The part of the lamp a run hides from the place (r, z), as (across from, across to, share of the heights): the
// lamp is a square, across the ray in mask texels within +-wide, upright within zl +- size cut at the ground (a lamp
// on the ground, as in a flat frame, would otherwise light half its shadow from under the obstacles). `angles` are the
// angles from the place's ray to the obstacle's outline on either side, `along` where on the run (0 near end, 1 far
// end) each outline stands; a lamp point x texels across sees the place past an outline at distance d
// x (1 - d / r) / d off that ray.
float3 Part(float4 run, float2 angles, float2 along, float zl, float size, float wide, float z, float r)
{
    float2 h = Hidden(run, z, r);
    float low = max(zl - size, 0.0);
    float share = (min(h.y, zl + size) - max(h.x, low)) / max(zl + size - low, 1e-6);
    if (share <= 0.0) {
        return float3(0.0, 0.0, 0.0);
    }
    float2 d = max(lerp(run.x, min(run.y, r - RowSize.z), along), 0.25);
    return float3(clamp(angles * d * r / (r - d), -wide, wide), share);
}

// The hidden area of one half of the lamp, as a length across times a share of the heights. The row's runs hide
// from the middle out to reach[k] with share[k]; the neighbouring angles' run hides from `begin` out to `wide` with
// `other`. Where several hide, the largest share counts: obstacles standing on the ground hide the lamp from below
// upward, so the shares lie in one another (not so for floating ones, which is accepted).
float Half(float reach[kRuns], float share[kRuns], float begin, float other, float wide)
{
    for (int p = 0; p < kRuns - 1; ++p) {
        for (int q = 0; q < kRuns - 1 - p; ++q) {
            if (reach[q + 1] > reach[q]) { // farthest first
                float t = reach[q];
                reach[q] = reach[q + 1];
                reach[q + 1] = t;
                t = share[q];
                share[q] = share[q + 1];
                share[q + 1] = t;
            }
        }
    }
    float area = 0.0;
    float outer = wide;
    float most = 0.0;
    for (int k = 0; k <= kRuns; ++k) {
        float inner = k < kRuns ? reach[k] : 0.0;
        float beyond = max(0.0, outer - max(inner, begin)); // the piece of [inner, outer] the other run hides too
        area += beyond * max(most, other) + (outer - inner - beyond) * most;
        most = k < kRuns ? max(most, share[k]) : most;
        outer = inner;
    }
    return area;
}

// The lit part of a lamp with a size: one minus the part of its square the runs hide together. The row's four runs
// reach as far across as the edge pass counted; the nearest run of the angles to the left and to the right that
// this angle does not hold begins where it was found.
float SoftSight(SurfaceLightVaryings l, float2 toPlace, float turn, float z, float r, float from)
{
    float zl = ROW_HEIGHT(l);
    float size = ROW_SIZE(l);
    float2 across = float2(-toPlace.y, toPlace.x) / r;
    float wide = size / length(float2(dot(WorldFromMask.xy, across), dot(WorldFromMask.zw, across)));
    float a = floor(turn);
    float f = turn - a;
    float4 runs[kRuns];
    float4 pass;
    Runs(a, ROW_SLOT(l), runs, pass);
    ClipRuns(runs, from);
    float through = Through(runs, pass, Crossings(a, ROW_SLOT(l), pass), ROW_GROUND(l), toPlace / r, zl, (zl - z) / r,
                            r, size);
    OpaqueOnly(runs, pass);
    float2 uv = RowUV(a, ROW_SLOT(l), RowSize.y);
    float4 first = EdgeFirst.SampleLevel(EdgeFirstSampler, uv, 0.0);
    float angle = kTwoPi / RowAngles(ROW_SLOT(l));
    float scale = RowScale(ROW_SLOT(l));
    float left[kRuns];
    float right[kRuns];
    float share[kRuns];
    float where = first.w;
    bool some = false;
    for (int k = 0; k < kRuns; ++k) {
        float both = k < 2 ? first.x : first.y;
        both = (k & 1) != 0 ? floor(both / 4096.0) : both;
        float2 same = float2(fmod(both, 64.0), fmod(floor(both / 64.0), 64.0)); // to the left, to the right
        float2 along = float2(fmod(where, 8.0), fmod(floor(where / 8.0), 8.0)) / 7.0;
        where = floor(where / 64.0);
        float2 angles = float2(same.x >= kEdgeFar ? -kFar : -(same.x + f) * angle,
                               same.y >= kEdgeFar ? kFar : (same.y + 1.0 - f) * angle);
        float3 part = Part(runs[k], angles, along, zl, size, wide, z, r);
        if (part.z >= 0.9999 && part.x <= -wide && part.y >= wide) {
            return 0.0; // most shadowed places: one run hides all of the lamp
        }
        left[k] = -part.x;
        right[k] = part.y;
        share[k] = part.z;
        some = some || part.z > 0.0;
    }
    float2 begin = float2(wide, wide); // of the neighbouring angles' runs, on the left and on the right half
    float2 other = float2(0.0, 0.0);
    if (first.z > 0.0) { // most angles have no such run: the second texel is read for the others only
        float4 second = EdgeSecond.SampleLevel(EdgeSecondSampler, uv, 0.0);
        float2 away = float2(fmod(first.z, 64.0), floor(first.z / 64.0));
        float2 middle = float2(0.5, 0.5);
        if (away.x > 0.0) {
            float2 angles = float2(-kFar, (1.0 - away.x - f) * angle);
            float3 part = Part(Clip(UnpackRun(second.xy, HeightCode, scale), from), angles, middle, zl, size, wide, z, r);
            begin.x = -part.y;
            other.x = part.z;
        }
        if (away.y > 0.0) {
            float2 angles = float2((away.y - f) * angle, kFar);
            float3 part = Part(Clip(UnpackRun(second.zw, HeightCode, scale), from), angles, middle, zl, size, wide, z, r);
            begin.y = part.x;
            other.y = part.z;
        }
    }
    if (!some && all(other <= 0.0)) {
        return through; // most lit places: nothing hides any of it
    }
    float area = Half(left, share, begin.x, other.x, wide) + Half(right, share, begin.y, other.y, wide);
    return min(through, 1.0 - area / (2.0 * wide));
}

// Line and rect lights: the mean of the hard sight from four points on the emitter, each with its own row (the
// middles of four equal pieces; SUPPORT_TS of `knorke_light2d::rows`). Chiaro traces one ray to the nearest point.
static const float2 kSupports[2][4] = {
    {float2(-0.75, 0.0), float2(-0.25, 0.0), float2(0.25, 0.0), float2(0.75, 0.0)},
    {float2(-0.5, -0.5), float2(0.5, -0.5), float2(-0.5, 0.5), float2(0.5, 0.5)},
};

float HardSight(float2 ground, float zl, float row, float2 start, float z, float from)
{
    float2 d = start - ground;
    float r = length(d);
    if (r < 1e-3) {
        return 1.0;
    }
    float a = floor(frac(atan2(d.y, d.x) / kTwoPi) * RowAngles(row));
    float4 runs[kRuns];
    float4 pass;
    Runs(a, row, runs, pass);
    ClipRuns(runs, from);
    return Through(runs, pass, Crossings(a, row, pass), ground, d / r, zl, (zl - z) / r, r, 0.0);
}

float Sight(SurfaceLightVaryings l, float2 start, float z, float r, float from)
{
#ifndef CHI_POINT_LIGHTS
    if (l.directionType.w > 1.5) {
        int rect = l.directionType.w > 2.5 ? 1 : 0;
        float sum = 0.0;
        [unroll] for (int k = 0; k < 4; ++k) {
            float2 ground;
            float zl;
            EmitterPoint(l, kSupports[rect][k], ground, zl);
            sum += HardSight(ground, zl, l.profile[k], start, z, 0.0);
        }
        return sum * 0.25;
    }
#endif
    float2 d = start - ROW_GROUND(l);
    float turn = frac(atan2(d.y, d.x) / kTwoPi) * RowAngles(ROW_SLOT(l)); // texel a holds the ray at a + 0.5
    if (ROW_SIZE(l) > 0.0) {
        return SoftSight(l, d, turn, z, r, from);
    }
    return HardSight(ROW_GROUND(l), ROW_HEIGHT(l), ROW_SLOT(l), start, z, from);
}
