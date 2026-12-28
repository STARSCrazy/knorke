// What a texture brings beside its colour, for the surface programs: its normal map (Textures::set_relief, set_depth)
// and the light it gives off (Textures::set_glow). Needs scene3d_photo.hlsli, scene3d_texel.hlsli, scene3d_look.hlsli
// and scene3d_light.hlsli.
#ifndef KNORKE_SCENE3D_RELIEF_HLSLI
#define KNORKE_SCENE3D_RELIEF_HLSLI

// How the place seen, from the eye, and the texture change from one pixel to the next one right and down.
struct Grain
{
    float3 at;
    float3 ax;
    float3 ay;
    float2 ux;
    float2 uy;
};

// Call it in uniform control flow.
Grain GrainAt(float4 position, float2 uv)
{
    Grain g;
    g.at = (LightForward.xyz + LightRight.xyz * ((position.x - LightProj.x) / LightProj.z)
            + LightUp.xyz * ((LightProj.y - position.y) / LightProj.z)) * (LightProj.w / position.z);
    g.ax = ddx_fine(g.at);
    g.ay = ddy_fine(g.at);
    g.ux = ddx_fine(uv);
    g.uy = ddy_fine(uv);
    return g;
}

// How a program reads a texture, for the maps that belong to it.
struct Reading
{
    float2 uv;
    float foot; // its footprint
    uint whole; // its width in texels
    bool mixed; // between its texels, or one texel of one level
    bool repeat;
    float4 position; // of the pixel
    float4 lod;
    float2 dx; // how a photo's coordinates change to the next pixels (PhotoStep)
    float2 dy;
};

// The step `d` of the coordinates to the next pixel as photos take it for their level.
float2 PhotoStep(float2 d, float4 lod)
{
    return lod.x != 0.0 ? d * exp2(lod.y) : 0.0;
}

// The bytes, 0..1, of texture `id` that goes `often` into the one that is read, from the pool.
float4 MapAt(uint id, float often, Reading r)
{
    uint4 map = TextureInfo(id);
    float l = r.foot + log2(often * float(map.y) / float(r.whole)) + r.lod.y;
    if (r.mixed) {
        return SmoothBytes(map, r.uv * often, r.repeat || often > 1.0, r.lod.x != 0.0 ? l : 0.0);
    }
    if (r.lod.x != 0.0) {
        map = PickLevel(map, l, r.position.xy, r.lod.z != 0.0);
    }
    uint t = Sample(map, r.uv * often, r.repeat || often > 1.0);
    return float4(t & 255u, (t >> 8) & 255u, (t >> 16) & 255u, t >> 24) / 255.0;
}

// The normal of the map `relief` (ReliefOf), if that is a photo.
bool PhotoRelief(uint relief, float2 uv, float2 dx, float2 dy, out float3 n)
{
    uint place = PlaceOf(relief & 0xffffu);
    float often = float(relief >> 16);
    float4 c;
    bool is = PhotoAt(place, kPhotoNormal, uv * often, true, dx * often, dy * often, c);
    if (!is && PhotoAt(place, kPhotoData, uv * often, true, dx * often, dy * often, c)) {
        is = true;
        c = c * 2.0 - 1.0;
    }
    n = c.rgb;
    return is;
}

// The normal of the map `relief` (ReliefOf).
float3 ReliefAt(uint relief, Reading r)
{
    float3 n;
    if (PhotoRelief(relief, r.uv, r.dx, r.dy, n)) {
        return n;
    }
    return MapAt(relief & 0xffffu, float(relief >> 16), r).rgb * 2.0 - 1.0;
}

// A relief map as its heights are read: of a photo the place (else 0) and level, else the entry of the level.
struct Heights
{
    uint4 info;
    uint place;
    float level;
};

// The height, 0..1, of a relief that goes `often` into the texture.
float HeightAt(Heights h, float often, float2 uv, bool mixed)
{
#ifdef SCENE3D_PHOTOS
    if (h.place != 0u) {
        float layer = float(2u * (h.place & 0x3ffu) + 1u);
        return PhotoDataLevel(h.place, float3(uv * often, layer), h.level).g;
    }
#endif
    return mixed ? Mixed(h.info, uv * often, true).a : float(Sample(h.info, uv * often, true) >> 24) / 255.0;
}

// Where the eye, at the pixel of `g`, sees the relief (ReliefOf) of a texture that is `depth` map widths deep: its
// coordinates there, which go on over the rim of a face. `normal` is the surface's own, to its front; from behind there
// is nothing to see. Sets SunIn. (Tatarchuk, "Practical Parallax Occlusion Mapping", 2006.)
Reading Sunk(float depth, uint relief, float3 normal, Grain g, Reading r)
{
    float turn = g.ux.x * g.uy.y - g.uy.x * g.ux.y;
    float3 eye = Normalized(g.at);
    float down = -Dot3(eye, normal);
    if (abs(turn) < 1e-12 || down <= 0.0) {
        return r;
    }
    // the world along u and v, and how far a way in the surface leads along each
    float3 pu = (g.ax * g.uy.y - g.ay * g.ux.y) / turn;
    float3 pv = (g.ay * g.ux.x - g.ax * g.uy.x) / turn;
    float3 du = cross(pv, normal);
    float3 dv = cross(normal, pu);
    du /= dot(pu, du);
    dv /= dot(pv, dv);
    Heights map = { TextureInfo(relief & 0xffffu), 0u, 0.0 };
    float often = float(relief >> 16);
    // in the world; gone where it would be a pixel deep, and flatter where the eye grazes it, for the way through it
    // would have no end
    float deep = depth * length(pu) / often;
    deep *= smoothstep(1.0, 4.0, deep * LightProj.z / length(g.at)) * min(down / 0.2, 1.0);
    if (!(deep > 0.0)) {
        return r;
    }
    if (r.lod.x != 0.0) {
        float l = r.foot + log2(often * float(map.info.y) / float(r.whole)) + r.lod.y;
        map.info = PickLevel(map.info, l, r.position.xy, !r.mixed && r.lod.z != 0.0);
    }
    float2 size = float2(map.info.yz);
#ifdef SCENE3D_PHOTOS
    uint place = PlaceOf(relief & 0xffffu);
    if (IsPhoto(place, kPhotoData)) {
        float side = float(512u << ((place >> 10) & 3u));
        map.place = place;
        map.level = max(log2(max(length(r.dx), length(r.dy)) * often * side + 1e-6), 0.0);
        size = side / exp2(map.level);
    }
#endif
    float3 way = (eye + normal * down) * (deep / down);
    float2 span = float2(dot(way, du), dot(way, dv));
    float texels = length(span * often * size);
    int n = int(clamp(1.5 * texels, 4.0, 40.0));
    // the shares of the way down between which the eye meets the relief, and how far above it the eye is there
    float lo = 0.0;
    float hi = 0.0;
    float over = 1.0 - HeightAt(map, often, r.uv, r.mixed);
    float under = over;
    for (int k = 1; k <= n && under > 0.0; k++) {
        lo = hi;
        over = under;
        hi = float(k) / float(n);
        under = 1.0 - hi - HeightAt(map, often, r.uv + span * hi, r.mixed);
    }
    for (int j = 0; j < 4 && hi > 0.0; j++) {
        float mid = 0.5 * (lo + hi);
        float gap = 1.0 - mid - HeightAt(map, often, r.uv + span * mid, r.mixed);
        if (gap > 0.0) {
            lo = mid;
            over = gap;
        } else {
            hi = mid;
            under = gap;
        }
    }
    // a texel has upright sides: the eye is at its near one
    float s = r.mixed && over > under ? lerp(lo, hi, saturate(over / (over - under))) : hi;
    float2 uv = r.uv + span * s;
    float up = -Dot3(SunDir.xyz, normal);
    if (SunDir.w != 0.0 && Shadow.x != 0.0 && up > 0.0 && s > 0.0) {
        way = (-SunDir.xyz - normal * up) * (deep / max(up, 0.1));
        span = float2(dot(way, du), dot(way, dv)) * s;
        texels = length(span * often * size);
        n = int(clamp(1.5 * texels, 4.0, 24.0));
        float above = 0.0;
        for (int i = 1; i <= n; i++) {
            float t = float(i) / float(n);
            above = max(above, HeightAt(map, often, uv + span * t, r.mixed) - (1.0 - s + s * t));
        }
        SunIn = 1.0 - smoothstep(0.02, 0.12, above);
    }
    r.uv = uv;
    r.repeat = true;
    return r;
}

// The light the texture with these ExtrasOf gives off, `base` its colour.
float3 GlowAt(uint4 extras, float3 base, Reading r)
{
    float strength = asfloat(extras.y);
    if (strength <= 0.0) {
        return 0.0;
    }
    if (extras.x != 0u) {
        float4 c;
        if (!PhotoAt(PlaceOf(extras.x - 1u), kPhotoColor, r.uv, r.repeat, r.dx, r.dy, c)) {
            c = FromCodes(MapAt(extras.x - 1u, 1.0, r));
        }
        base = c.rgb;
    }
    return base * (strength * FogFactor(ViewDepth(r.position)));
}

// Mapped for the map `row` (ExtrasRow 1) names.
float3 MappedAt(uint4 row, Reading r)
{
    if (row.x == 0u) {
        return 1.0;
    }
    float4 c;
    bool photo = PhotoAt(PlaceOf(row.x - 1u), kPhotoData, r.uv, r.repeat, r.dx, r.dy, c);
    return photo ? c.rgb : MapAt(row.x - 1u, 1.0, r).rgb;
}

// `normal` leaned by `n` of a normal map: along u and against v in the world, square to the normal. Seen from behind
// (`side` -1, `normal` already turned to the eye) the relief is pressed in.
float3 Leaned(float3 normal, float3 n, Grain g, float side)
{
    float turn = g.ux.x * g.uy.y - g.uy.x * g.ux.y < 0.0 ? -1.0 : 1.0;
    float3 along = (g.ax * g.uy.y - g.ay * g.ux.y) * turn;
    float3 down = (g.ay * g.ux.x - g.ax * g.uy.x) * turn;
    float3 t = Normalized(along - normal * Dot3(along, normal)) * side;
    float3 b = Normalized(down - normal * Dot3(down, normal)) * -side;
    return Normalized(t * n.x + b * n.y + normal * n.z);
}

#ifndef SCENE3D_SMOOTH
// The same for a flat face, which SurfaceLight has to know as well.
float3 LeanedFace(float3 normal, float3 n, Grain g)
{
    float side = Dot3(normal, g.at) > 0.0 ? -1.0 : 1.0;
    Leans = true;
    Facet = normal * side;
    float3 leaned = Leaned(Facet, n, g, side);
    // what leans away from the eye is not seen: back to the edge
    float3 r = Normalized(g.at);
    return Normalized(leaned - r * max(Dot3(leaned, r) + 0.01, 0.0));
}
#endif

#endif
