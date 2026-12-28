// A picture as the texels of a texture of the pool and all its levels (renderer/picture.rs), one thread per texel:
// the mean of the part of the picture it covers, as RGBA8 with sRGB codes, opaque.
Texture2D<float4> Picture : register(t0, space0);
SamplerState LinearClamp : register(s0, space0);
RWByteAddressBuffer Texels : register(u0, space1);
cbuffer Size : register(b0, space2) { uint4 Levels[32]; }; // first texel, width, height (0 = no more)

[numthreads(64,1,1)]
void main(uint3 group : SV_GroupID, uint lane : SV_GroupIndex) {
    uint index = group.x * 64 + lane;
    uint3 level = Levels[0].xyz;
    for (uint i = 1; i < 32 && Levels[i].y != 0 && index >= Levels[i].x; i++) {
        level = Levels[i].xyz;
    }
    uint k = index - level.x;
    if (k >= level.y * level.z) {
        return; // the last group reaches past the end
    }
    float2 size;
    Picture.GetDimensions(size.x, size.y);
    float2 origin = float2(k % level.y, k / level.y);
    // a linear tap between four texels takes their mean, so half as many a side do; 64 are enough for the smallest levels
    uint2 taps = uint2(clamp(ceil(size / (2.0 * float2(level.yz))), 1.0, 64.0));
    float3 c = float3(0.0, 0.0, 0.0);
    for (uint t = 0; t < taps.x * taps.y; t++) {
        float2 at = origin + (float2(t % taps.x, t / taps.x) + 0.5) / float2(taps);
        c += Picture.SampleLevel(LinearClamp, at / float2(level.yz), 0).rgb;
    }
    c = saturate(c / float(taps.x * taps.y));
    c = select(c <= 0.0031308, 12.92 * c, 1.055 * pow(c, 1.0 / 2.4) - 0.055);
    uint3 q = uint3(255.0 * c + 0.5);
    Texels.Store(index * 4, q.x | (q.y << 8) | (q.z << 16) | 0xff000000u);
}
