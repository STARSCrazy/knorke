// A point of a hair in the scene, four words (renderer/hair.rs): x, y, z, then the normal of the hairstyle there
// (octahedral, 10 bits each), the hair's width (6 bits up to half a millimetre) and the root of its light (6 bits, light up to 4).
#ifndef KNORKE_SCENE3D_HAIR_HLSLI
#define KNORKE_SCENE3D_HAIR_HLSLI

uint PackNormal(float3 n)
{
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    float2 o = n.z >= 0.0 ? n.xy : (1.0 - abs(n.yx)) * select(n.xy >= 0.0, 1.0, -1.0);
    uint2 b = uint2(saturate(o * 0.5 + 0.5) * 1023.0 + 0.5);
    return b.x | b.y << 10;
}

float3 UnpackNormal(uint w)
{
    float2 o = float2(w & 1023u, (w >> 10) & 1023u) / 1023.0 * 2.0 - 1.0;
    float3 n = float3(o, 1.0 - abs(o.x) - abs(o.y));
    if (n.z < 0.0) {
        n.xy = (1.0 - abs(n.yx)) * select(n.xy >= 0.0, 1.0, -1.0);
    }
    return normalize(n);
}

#endif
