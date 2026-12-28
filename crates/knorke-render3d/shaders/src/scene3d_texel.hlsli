// The texel pool of knorke-render3d (pool.rs) in a fragment program: texture table, texels and the sRGB decode
// table, read as TexelPool does.
#ifndef KNORKE_SCENE3D_TEXEL_HLSLI
#define KNORKE_SCENE3D_TEXEL_HLSLI

#include "storage.hlsli"

struct TexInfo
{
    uint4 info; // first texel, width, height, next level
};

struct Texels
{
    uint4 t; // four RGBA8 texels (r in the low byte)
};

struct Decode
{
    float4 d; // linear value of four sRGB codes
};

// The lit surface programs read the sun shadow map and the cube atlas as storage textures t0 and t1
// (scene3d_light.hlsli); SDL binds storage textures before storage buffers, so the pool moves up by two there.
// A program with samplers of its own says where the pool comes after them.
#ifndef SCENE3D_INFOS
#if defined(SCENE3D_MIRROR) || defined(SCENE3D_BEHIND)
// and the picture of the last frame as t2
#define SCENE3D_INFOS t3
#define SCENE3D_POOL t4
#define SCENE3D_SRGB t5
#elif defined(SCENE3D_SKY_PICTURE) || defined(SCENE3D_AFTER_SAMPLER)
// after the depth buffer
#define SCENE3D_INFOS t1
#define SCENE3D_POOL t2
#define SCENE3D_SRGB t3
#elif defined(SCENE3D_SUN_SHADOW)
#define SCENE3D_INFOS t2
#define SCENE3D_POOL t3
#define SCENE3D_SRGB t4
#else
#define SCENE3D_INFOS t0
#define SCENE3D_POOL t1
#define SCENE3D_SRGB t2
#endif
#endif
STORAGE_BUFFER(TexInfo, Infos, SCENE3D_INFOS, space2);
STORAGE_BUFFER(Texels, Pool, SCENE3D_POOL, space2);
STORAGE_BUFFER(Decode, Srgb, SCENE3D_SRGB, space2);

uint4 TextureInfo(uint id)
{
    uint4 info = STORAGE_LOAD(TexInfo, Infos, id).info;
    info.z &= 0xffffu;
    return info;
}

// The texture id in what a draw passes on; above it in 8 bits the light channels it is not lit by (Lit in
// scene3d_light.hlsli) and in the highest whether the texture repeats.
static const uint kTexture = 0x7fffffu;

// A photo or painting (pool.rs SMOOTH): SmoothSample in place of Sample.
bool TextureSmooth(uint id)
{
    return (STORAGE_LOAD(TexInfo, Infos, id).info.z >> 31) != 0u;
}

// Where a photo lies among the hardware textures (scene3d_photo.hlsli).
uint PlaceOf(uint id)
{
    return (STORAGE_LOAD(TexInfo, Infos, id).info.z >> 16) & 0x7fffu;
}

// Texel (x, y) of a texture, both inside it; RGBA8 with r in the low byte.
uint TexelAt(uint4 info, int x, int y)
{
    uint k = info.x + uint(y * int(info.y) + x);
    return STORAGE_LOAD(Texels, Pool, k >> 2u).t[k & 3u];
}

// Texture::sample: the texel at (u, v), repeated with rem_euclid (`repeat`) or clamped to the edge.
uint Sample(uint4 info, float2 uv, bool repeat)
{
    int w = int(info.y);
    int h = int(info.z);
    precise float fu = uv.x * float(w);
    precise float fv = uv.y * float(h);
    int x = int(floor(fu));
    int y = int(floor(fv));
    if (repeat) {
        x = ((x % w) + w) % w;
        y = ((y % h) + h) % h;
    } else {
        x = clamp(x, 0, w - 1);
        y = clamp(y, 0, h - 1);
    }
    return TexelAt(info, x, y);
}

// Texture::level: the entry for a footprint of `lod` = log2(texels per pixel), the smallest level still at least
// width / 2^floor(lod) wide (levels widest first, linked through info.w); the texture itself below 1 (or NaN).
uint4 Level(uint4 info, float lod)
{
    if (!(lod >= 1.0) || info.w == 0u) {
        return info;
    }
    precise float need = float(info.y) / float(1u << uint(min(lod, 30.0)));
    uint4 best = info;
    uint k = info.w;
    [loop] while (k != 0u) {
        uint4 m = TextureInfo(k);
        if (float(m.y) < need - 0.5) {
            break;
        }
        best = m;
        k = m.w;
    }
    return best;
}

// The level of a pixel as the CPU raster picks it (raster.rs): `l` between two levels takes the farther one where its
// fraction beats the pixel's ordered-dither threshold (knorke_math::BAYER4), or 0.5 without dither.
uint4 PickLevel(uint4 info, float l, float2 pixel, bool dither)
{
    precise float fl = floor(l);
    precise float frac = l - fl;
    float thr = 0.5;
    if (dither) {
        uint2 p = uint2(pixel) & 3u;
        thr = (float(kBayer4[p.y][p.x]) + 0.5) / 16.0;
    }
    return Level(info, frac > thr ? fl + 1.0 : fl);
}

// log2 of the texels per pixel around a surface pixel, from u/z, v/z and 1/z here and one pixel right and down (affine
// on screen, so the neighbours are one derivative step away, as the CPU's edge functions). 1/z is the depth (near / z)
// over near. Call it in uniform control flow.
float Footprint(uint4 info, float2 uv, float4 position, float near)
{
    precise float iz = position.z / near;
    precise float3 uvz = float3(uv.x * iz, uv.y * iz, iz);
    float3 dx = ddx_fine(uvz);
    float3 dy = ddy_fine(uvz);
    precise float z = 1.0 / uvz.z;
    precise float u = uvz.x * z;
    precise float v = uvz.y * z;
    precise float3 ax = uvz + dx;
    precise float3 ay = uvz + dy;
    precise float zx = ax.z > 0.0 ? 1.0 / ax.z : z;
    precise float zy = ay.z > 0.0 ? 1.0 / ay.z : z;
    precise float tw = float(info.y);
    precise float th = float(info.z);
    precise float ux = (ax.x * zx - u) * tw;
    precise float vx = (ax.y * zx - v) * th;
    precise float uy = (ay.x * zy - u) * tw;
    precise float vy = (ay.y * zy - v) * th;
    precise float fx = sqrt(ux * ux + vx * vx);
    precise float fy = sqrt(uy * uy + vy * vy);
    precise float l = log2(max(max(fx, fy), 1e-6));
    return l;
}

// The texture or level a surface pixel samples (Options3d texture LOD: x on, y bias, z dither, w one level per face).
// Per face: texels per pixel at the face centre along the texture's u axis. Per pixel: its Footprint.
uint4 SurfaceLevel(uint4 info, float2 uv, float4 position, float near, float4 face, bool repeat, float4 lod)
{
    float2 pixel = position.xy;
    // first, in uniform control flow
    precise float foot = Footprint(info, uv, position, near);
    if (lod.x == 0.0) {
        return info;
    }
    bool dither = lod.z != 0.0;
    if (lod.w != 0.0 && !repeat && face.y > 0.0 && face.x > 0.0) {
        precise float t = float(info.y) * face.x / face.y * face.z / face.w;
        precise float l = log2(max(t, 1e-6)) + lod.y;
        return PickLevel(info, l, pixel, dither);
    }
    precise float l = foot + lod.y;
    return PickLevel(info, l, pixel, dither);
}

// The mean of the four texels around (u, v), weighted by nearness: sRGB codes and alpha, 0..1.
float4 Mixed(uint4 info, float2 uv, bool repeat)
{
    float2 size = float2(info.yz);
    float2 at = uv * size - 0.5;
    float2 part = frac(at);
    float2 low = (floor(at) + 0.5) / size;
    float2 high = low + 1.0 / size;
    float4 c[4];
    uint t[4] = { Sample(info, low, repeat), Sample(info, float2(high.x, low.y), repeat),
                  Sample(info, float2(low.x, high.y), repeat), Sample(info, high, repeat) };
    for (uint k = 0u; k < 4u; k++) {
        c[k] = float4(t[k] & 255u, (t[k] >> 8) & 255u, (t[k] >> 16) & 255u, t[k] >> 24) / 255.0;
    }
    return lerp(lerp(c[0], c[1], part.x), lerp(c[2], c[3], part.x), part.y);
}

// A smooth texture at a footprint of 2^l texels: mixed within the two levels around it and between them. Bytes as
// they are, 0..1.
float4 SmoothBytes(uint4 info, float2 uv, bool repeat, float l)
{
    float fl = floor(max(l, 0.0));
    float4 c = Mixed(Level(info, fl), uv, repeat);
    if (l > 0.0) {
        c = lerp(c, Mixed(Level(info, fl + 1.0), uv, repeat), l - fl);
    }
    return c;
}

// The linear colour of sRGB codes, 0..1; alpha as it is.
float4 FromCodes(float4 c)
{
    float3 low = c.rgb / 12.92;
    float3 high = pow((c.rgb + 0.055) / 1.055, 2.4);
    return float4(select(c.rgb <= 0.04045, low, high), c.a);
}

// SmoothBytes as linear colour, alpha 0..1.
float4 SmoothSample(uint4 info, float2 uv, bool repeat, float l)
{
    return FromCodes(SmoothBytes(info, uv, repeat, l));
}

// Linear 0..1 colour of a texel (the CPU's decode table, scaled).
float3 Decoded(uint texel)
{
    uint r = texel & 255u;
    uint g = (texel >> 8) & 255u;
    uint b = (texel >> 16) & 255u;
    return float3(STORAGE_LOAD(Decode, Srgb, r >> 2u).d[r & 3u], STORAGE_LOAD(Decode, Srgb, g >> 2u).d[g & 3u],
                  STORAGE_LOAD(Decode, Srgb, b >> 2u).d[b & 3u]);
}

#endif
