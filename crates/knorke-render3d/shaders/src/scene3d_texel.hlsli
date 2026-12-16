// The texel pool of knorke-render3d (pool.rs) in a fragment program: texture table, texels and the sRGB decode
// table, read as TexelPool does.
#ifndef KNORKE_SCENE3D_TEXEL_HLSLI
#define KNORKE_SCENE3D_TEXEL_HLSLI

#include "storage.hlsli"

struct TexInfo
{
    uint4 info; // first texel, width, height, unused
};

struct Texels
{
    uint4 t; // four RGBA8 texels (r in the low byte)
};

struct Decode
{
    float4 d; // linear value of four sRGB codes
};

STORAGE_BUFFER(TexInfo, Infos, t0, space2);
STORAGE_BUFFER(Texels, Pool, t1, space2);
STORAGE_BUFFER(Decode, Srgb, t2, space2);

uint4 TextureInfo(uint id)
{
    return STORAGE_LOAD(TexInfo, Infos, id).info;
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
