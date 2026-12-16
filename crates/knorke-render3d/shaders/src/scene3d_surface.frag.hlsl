// Opaque surface colour without light (3D-2 C3): the texel as TexelPool::sample reads it (nearest, repeat with
// rem_euclid or clamp), the CPU's alpha test (alpha < 128 is a hole) and the unlit colour of the CPU's shading:
// decoded sRGB times the clamped light, written linear (0..1) into the HDR target.
#define SCENE3D_FRAGMENT
#include "scene3d.hlsli"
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

float Linear(uint code)
{
    return STORAGE_LOAD(Decode, Srgb, code >> 2u).d[code & 3u];
}

float4 main(SurfaceOut i) : SV_Target0
{
    uint4 info = STORAGE_LOAD(TexInfo, Infos, i.texture & 0x7fffffffu).info;
    int w = int(info.y);
    int h = int(info.z);
    precise float fu = i.uv.x * float(w);
    precise float fv = i.uv.y * float(h);
    int x = int(floor(fu));
    int y = int(floor(fv));
    if ((i.texture & 0x80000000u) != 0u) {
        x = ((x % w) + w) % w;
        y = ((y % h) + h) % h;
    } else {
        x = clamp(x, 0, w - 1);
        y = clamp(y, 0, h - 1);
    }
    uint k = info.x + uint(y * w + x);
    uint texel = STORAGE_LOAD(Texels, Pool, k >> 2u).t[k & 3u];
    if ((texel >> 24) < 128u) {
        discard;
    }
    float3 c = float3(Linear(texel & 255u), Linear((texel >> 8) & 255u), Linear((texel >> 16) & 255u));
    return float4(c * saturate(i.light), 1.0);
}
